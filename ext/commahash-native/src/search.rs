//! Full-text search and backlinks over the open folders.
//!
//! Files are read on all cores off the UI thread; only the lines that match cross into TSX.

use std::{
    path::{Component, Path, PathBuf},
    sync::atomic::{AtomicUsize, Ordering},
};

use nsh_core::prelude::*;

use crate::{
    textio::read_text_file,
    vault::{NativeVaultFile, scan_vault_sync_internal},
    word, workbook,
};

/// Files above this are left out: reading them would hold up the rest.
const MAX_FILE_BYTES: u64 = 64 * 1024 * 1024;
/// How many lines of one file are reported; the count goes on.
const MAX_LINES_PER_FILE: usize = 50;
/// How much of a line shows around a match, in characters.
const CONTEXT_CHARS: usize = 60;

/// One matching line, cut to the part around its first match.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct NativeSearchLine {
    /// The line in the file, from 1.
    pub line: u32,
    /// The text before the match.
    pub before: String,
    /// The match as the file writes it.
    pub matched: String,
    /// The text after the match.
    pub after: String,
}

/// A file with matches.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct NativeSearchFile {
    /// The absolute path.
    pub path: String,
    /// The file name.
    pub name: String,
    /// The path from the open folder, with forward slashes.
    pub relative_path: String,
    /// The document kind.
    pub kind: String,
    /// How many matches the file has.
    pub count: u32,
    /// The first matching lines.
    pub lines: Vec<NativeSearchLine>,
}

/// What a search found.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct NativeSearchResult {
    /// The files with matches, in the order of the folders.
    pub files: Vec<NativeSearchFile>,
    /// The matches in all of them.
    pub total: u32,
    /// Whether there are files beyond the limit.
    pub truncated: bool,
}

/// Where a query is in a line: byte offsets.
type Span = (usize, usize);

/// A query made ready to compare.
struct Needle {
    text: String,
    lower: Vec<char>,
    match_case: bool,
}

impl Needle {
    fn new(query: &str, match_case: bool) -> Self {
        Self {
            text: query.to_owned(),
            lower: query.chars().flat_map(char::to_lowercase).collect(),
            match_case,
        }
    }

    /// Every place of the query in the line, none overlapping another.
    fn find_all(&self, line: &str) -> Vec<Span> {
        if self.text.is_empty() {
            return Vec::new();
        }
        if self.match_case {
            return line
                .match_indices(&self.text)
                .map(|(at, found)| (at, at + found.len()))
                .collect();
        }
        if self.text.is_ascii() {
            // An ASCII byte is never a part of another character in UTF-8.
            return find_ascii(line.as_bytes(), self.text.as_bytes());
        }
        self.find_folded(line)
    }

    /// Ignores case in every script, though a letter's other case may take more bytes.
    fn find_folded(&self, line: &str) -> Vec<Span> {
        let letters: Vec<(char, usize, usize)> = line
            .char_indices()
            .flat_map(|(at, c)| {
                let end = at + c.len_utf8();
                c.to_lowercase().map(move |low| (low, at, end))
            })
            .collect();
        let mut found = Vec::new();
        let mut i = 0;
        while i + self.lower.len() <= letters.len() {
            let window = &letters[i..i + self.lower.len()];
            if window.iter().zip(&self.lower).all(|((c, ..), q)| c == q) {
                found.push((window[0].1, window[window.len() - 1].2));
                i += self.lower.len();
            } else {
                i += 1;
            }
        }
        found
    }
}

fn find_ascii(line: &[u8], query: &[u8]) -> Vec<Span> {
    let mut found = Vec::new();
    let mut i = 0;
    while i + query.len() <= line.len() {
        if line[i].eq_ignore_ascii_case(&query[0])
            && line[i..i + query.len()].eq_ignore_ascii_case(query)
        {
            found.push((i, i + query.len()));
            i += query.len();
        } else {
            i += 1;
        }
    }
    found
}

fn cut_line(line: &str, line_number: usize, (start, end): Span) -> NativeSearchLine {
    let before = &line[..start];
    let from = before
        .char_indices()
        .rev()
        .nth(CONTEXT_CHARS - 1)
        .map_or(0, |(at, _)| at);
    let after = &line[end..];
    let to = after
        .char_indices()
        .nth(CONTEXT_CHARS * 2)
        .map_or(after.len(), |(at, _)| at);
    let lead = before[from..].trim_start();
    NativeSearchLine {
        line: line_number as u32,
        before: if from > 0 {
            format!("…{lead}")
        } else {
            lead.to_owned()
        },
        matched: line[start..end].to_owned(),
        after: after[..to].trim_end().to_owned(),
    }
}

/// The text of a document, as search sees it.
fn searchable_text(file: &NativeVaultFile) -> Option<String> {
    let size = std::fs::metadata(&file.path).ok()?.len();
    if size > MAX_FILE_BYTES {
        return None;
    }
    match file.kind.as_str() {
        "docx" => word::text_of_file(&file.path).ok(),
        "xlsx" => workbook::text_of_file(&file.path).ok(),
        _ => read_text_file(&file.path).ok().map(|(text, _)| text),
    }
}

fn hit(file: &NativeVaultFile, count: usize, lines: Vec<NativeSearchLine>) -> NativeSearchFile {
    NativeSearchFile {
        path: file.path.clone(),
        name: file.name.clone(),
        relative_path: file.relative_path.clone(),
        kind: file.kind.clone(),
        count: count as u32,
        lines,
    }
}

/// Runs `look` over the files on all cores and gives back what it found, in the order of the files.
fn over_files(
    files: &[NativeVaultFile],
    look: impl Fn(&NativeVaultFile) -> Option<NativeSearchFile> + Sync,
) -> Vec<NativeSearchFile> {
    let next = AtomicUsize::new(0);
    let workers = std::thread::available_parallelism()
        .map_or(4, usize::from)
        .min(files.len().max(1));
    let mut found: Vec<(usize, NativeSearchFile)> = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..workers)
            .map(|_| {
                scope.spawn(|| {
                    let mut mine = Vec::new();
                    loop {
                        let at = next.fetch_add(1, Ordering::Relaxed);
                        let Some(file) = files.get(at) else {
                            return mine;
                        };
                        if let Some(result) = look(file) {
                            mine.push((at, result));
                        }
                    }
                })
            })
            .collect();
        handles
            .into_iter()
            .flat_map(|handle| handle.join().unwrap_or_default())
            .collect()
    });
    found.sort_unstable_by_key(|(at, _)| *at);
    found.into_iter().map(|(_, file)| file).collect()
}

fn files_of(roots: Vec<String>) -> Vec<NativeVaultFile> {
    roots
        .into_iter()
        .flat_map(|root| scan_vault_sync_internal(root).all_files)
        .collect()
}

fn search_files(
    roots: Vec<String>,
    query: &str,
    match_case: bool,
    limit: usize,
) -> NativeSearchResult {
    let needle = Needle::new(query, match_case);
    let files = files_of(roots);
    let mut found = over_files(&files, |file| {
        let text = searchable_text(file)?;
        let mut count = 0;
        let mut lines = Vec::new();
        for (i, line) in text.lines().enumerate() {
            let spans = needle.find_all(line);
            let Some(first) = spans.first() else {
                continue;
            };
            count += spans.len();
            if lines.len() < MAX_LINES_PER_FILE {
                lines.push(cut_line(line, i + 1, *first));
            }
        }
        (count > 0).then(|| hit(file, count, lines))
    });
    let truncated = found.len() > limit;
    found.truncate(limit);
    NativeSearchResult {
        total: found.iter().map(|file| file.count).sum(),
        files: found,
        truncated,
    }
}

/// A path without `.` and `..`, in one letter case where the system ignores it.
fn path_key(path: &Path) -> String {
    let mut clean = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                clean.pop();
            }
            other => clean.push(other),
        }
    }
    let text = clean.to_string_lossy().replace('\\', "/");
    if cfg!(target_os = "linux") {
        text
    } else {
        text.to_lowercase()
    }
}

fn percent_decoded(href: &str) -> String {
    let bytes = href.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let code = (bytes[i] == b'%')
            .then(|| href.get(i + 1..i + 3))
            .flatten()
            .and_then(|hex| u8::from_str_radix(hex, 16).ok());
        if let Some(byte) = code {
            out.push(byte);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).unwrap_or_else(|_| href.to_owned())
}

/// The target of a Markdown link and the place of its `)`. `text` starts behind the `(`.
fn link_target(text: &str) -> Option<(&str, usize)> {
    let start = text.len() - text.trim_start().len();
    let (target, end) = match text[start..].strip_prefix('<') {
        Some(inner) => {
            let target = inner.split('>').next().unwrap_or_default();
            (target, start + 1 + target.len())
        }
        None => {
            // Brackets that come in pairs are part of the target.
            let mut open = 0;
            let end = text[start..].find(|c: char| {
                open += i32::from(c == '(') - i32::from(c == ')');
                open < 0 || c.is_whitespace()
            });
            let end = end.map_or(text.len(), |len| start + len);
            (&text[start..end], end)
        }
    };
    Some((target, end + text[end..].find(')')?))
}

/// The links of a line: where each is, and the target it names. Wikilinks say so.
fn links_in(line: &str) -> Vec<(Span, String, bool)> {
    let mut links = Vec::new();
    let mut at = 0;
    while let Some(open) = line[at..].find("[[") {
        let start = at + open;
        let Some(close) = line[start..].find("]]") else {
            break;
        };
        let end = start + close + 2;
        let inner = &line[start + 2..end - 2];
        let target = inner.split(['|', '#']).next().unwrap_or_default();
        // In a table the line before an alias is written `\|`.
        let target = target.trim_end_matches('\\').trim();
        links.push(((start, end), target.to_owned(), true));
        at = end;
    }
    at = 0;
    while let Some(open) = line[at..].find("](") {
        let start = at + open + 2;
        let Some((target, close)) = link_target(&line[start..]) else {
            break;
        };
        let end = start + close;
        let target = target.split('#').next().unwrap_or_default();
        if !target.is_empty() && !target.contains("://") {
            let label = line[..start - 2].rfind('[').unwrap_or(start - 2);
            links.push(((label, end + 1), percent_decoded(target), false));
        }
        at = end;
    }
    links
}

fn without_doc_extension(name: &str) -> &str {
    match name.rsplit_once('.') {
        Some((stem, ext)) if crate::vault::classify_doc_ext(&format!("x.{ext}")).is_some() => stem,
        _ => name,
    }
}

fn find_backlinks(roots: Vec<String>, target: &str) -> Vec<NativeSearchFile> {
    let files = files_of(roots);
    let target_path = Path::new(target);
    let target_key = path_key(target_path);
    let name = target_path
        .file_name()
        .map(|name| name.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let stem = without_doc_extension(&name).to_owned();
    let relative = files
        .iter()
        .find(|file| path_key(Path::new(&file.path)) == target_key)
        .map(|file| file.relative_path.to_lowercase())
        .unwrap_or_else(|| name.clone());

    over_files(&files, |file| {
        if !matches!(file.kind.as_str(), "markdown" | "mdx") {
            return None;
        }
        if path_key(Path::new(&file.path)) == target_key {
            return None;
        }
        let folder = Path::new(&file.path).parent()?;
        let leads_here = |link: &str, wiki: bool| {
            if wiki {
                let link = link.replace('\\', "/").to_lowercase();
                let link = link.trim_start_matches("./").trim_start_matches('/');
                return link == name
                    || link == stem
                    || link == relative
                    || link == without_doc_extension(&relative);
            }
            let key = path_key(&folder.join(link));
            key == target_key || without_doc_extension(&target_key) == key
        };
        let text = searchable_text(file)?;
        let mut count = 0;
        let mut lines = Vec::new();
        for (i, line) in text.lines().enumerate() {
            let mut first = None;
            for (span, link, wiki) in links_in(line) {
                if leads_here(&link, wiki) {
                    count += 1;
                    first.get_or_insert(span);
                }
            }
            if let Some(span) = first
                && lines.len() < MAX_LINES_PER_FILE
            {
                lines.push(cut_line(line, i + 1, span));
            }
        }
        (count > 0).then(|| hit(file, count, lines))
    })
}

/// Search over the documents of the open folders.
#[module]
pub struct SearchNative;

#[module]
impl SearchNative {
    /// Finds `query` in every document of the folders. At most `limit` files come back.
    pub async fn search_files(
        roots: Vec<String>,
        query: String,
        match_case: bool,
        limit: u32,
    ) -> Result<NativeSearchResult, String> {
        blocking(move || search_files(roots, &query, match_case, limit as usize))
            .await
            .map_err(|err| format!("The search failed: {err}"))
    }

    /// The notes of the folders that link to the document at `target`, with the lines that do.
    pub async fn backlinks(
        roots: Vec<String>,
        target: String,
    ) -> Result<Vec<NativeSearchFile>, String> {
        blocking(move || find_backlinks(roots, &target))
            .await
            .map_err(|err| format!("The links could not be read: {err}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str, files: &[(&str, &str)]) -> String {
        let root =
            std::env::temp_dir().join(format!("commahash-search-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        for (path, text) in files {
            let file = root.join(path);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, text).unwrap();
        }
        root.to_string_lossy().into_owned()
    }

    #[test]
    fn finds_text_in_every_folder_and_script() {
        let one = folder(
            "one",
            &[
                ("a.md", "first\nBudget and budget\n"),
                ("sub/b.csv", "x,BUDGET\n"),
            ],
        );
        let two = folder("two", &[("c.md", "ação ÉPICA\n"), ("d.md", "nothing\n")]);
        let roots = vec![one.clone(), two.clone()];

        let found = search_files(roots.clone(), "budget", false, 100);
        assert_eq!(found.total, 3);
        assert_eq!(found.files.len(), 2);
        let line = found.files.iter().find(|f| f.name == "a.md").unwrap();
        assert_eq!((line.count, line.lines[0].line), (2, 2));
        assert_eq!(line.lines[0].matched, "Budget");
        assert_eq!(line.lines[0].after, " and budget");

        assert_eq!(search_files(roots.clone(), "budget", true, 100).total, 1);
        let folded = search_files(roots.clone(), "épica", false, 100);
        assert_eq!(folded.files[0].lines[0].matched, "ÉPICA");
        let limited = search_files(roots, "budget", false, 1);
        assert!(limited.truncated);
        for root in [one, two] {
            std::fs::remove_dir_all(root).unwrap();
        }
    }

    #[test]
    fn finds_the_notes_that_link_here() {
        let root = folder(
            "links",
            &[
                ("Plan.md", "# Plan\n[[Plan]]\n"),
                ("wiki.md", "see [[plan|the plan]] and [[Plan#Goals]]\n"),
                (
                    "sub/rel.md",
                    "go [there](../Plan.md) or [web](https://x.y/Plan.md)\n",
                ),
                ("sub/encoded.md", "[x](<../Plan.md>)\n"),
                ("other.md", "[[Planner]] plan\n"),
                (
                    "table.md",
                    "| [[Plan\\|the plan]] | [x](Plan.md \"see (it)\") |\n",
                ),
                ("Copy (1).md", "[it](Copy%20(1).md)\n"),
                (
                    "copies.md",
                    "([a](Copy%20(1).md), [b](<Copy (1).md>)) and [[Copy (1)]]\n",
                ),
            ],
        );
        let target = Path::new(&root).join("Plan.md");
        let found = find_backlinks(vec![root.clone()], &target.to_string_lossy());
        let mut names: Vec<_> = found.iter().map(|f| (f.name.as_str(), f.count)).collect();
        names.sort_unstable();
        assert_eq!(
            names,
            [
                ("encoded.md", 1),
                ("rel.md", 1),
                ("table.md", 2),
                ("wiki.md", 2)
            ]
        );

        let target = Path::new(&root).join("Copy (1).md");
        let found = find_backlinks(vec![root.clone()], &target.to_string_lossy());
        let names: Vec<_> = found.iter().map(|f| (f.name.as_str(), f.count)).collect();
        assert_eq!(names, [("copies.md", 3)]);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn long_lines_are_cut_between_characters() {
        let line = format!("{}needle{}", "é".repeat(200), "ü".repeat(300));
        let span = Needle::new("NEEDLE", false).find_all(&line)[0];
        let cut = cut_line(&line, 1, span);
        assert_eq!(cut.matched, "needle");
        assert!(cut.before.starts_with('…') && cut.before.chars().count() == CONTEXT_CHARS + 1);
        assert_eq!(cut.after.chars().count(), CONTEXT_CHARS * 2);
    }
}
