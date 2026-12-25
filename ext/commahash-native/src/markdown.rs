//! Reads Markdown as Obsidian writes it: properties, headings, checkboxes, the sections Reading view shows and the
//! blocks that the PDF, the DOCX file and the A4 pages are made from.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::sync::Arc;

use nsh_core::prelude::*;

use crate::export::{NativeExportOptions, breaks_anywhere};
use crate::textio::{NativeTextFormat, read_text_file, write_text_file};
use crate::workbook::NativePrintResult;

/// Document reading statistics computed in a single UTF-8 pass.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct NativeDocumentStats {
    /// Total whitespace-delimited words in the body (excluding frontmatter).
    pub words: u32,
    /// Total UTF-16 code units in the body (matches JS `String.length`).
    pub characters: u32,
    /// Total lines in the full source document.
    pub lines: u32,
    /// Estimated reading duration in minutes (minimum 1).
    pub reading_minutes: u32,
}

/// Extracted heading entry for document outline navigation.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct NativeHeading {
    /// Heading level (`1..=6`).
    pub level: u32,
    /// Plain heading text with trailing `#` trimmed.
    pub text: String,
    /// One-based line number in the source.
    pub line: u32,
}

/// Virtualizable top-level Markdown section chunk for Reading View `<List>`.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct NativeReadingChunk {
    /// Stable list item key (`sec-0`, `sec-1`, ...).
    pub key: String,
    /// Chunk Markdown source text.
    pub markdown: String,
    /// The lines of the note's body it has: the first, and the one after the last.
    pub first_line: u32,
    pub end_line: u32,
    /// Whether this chunk carries the document's YAML frontmatter block.
    pub has_frontmatter: bool,
}

/// Frontmatter property serialized across the Rust-to-JS boundary with explicit type tag.
#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct NativeFrontmatterProp {
    /// YAML property key.
    pub key: String,
    /// Value kind: `"string"`, `"number"`, `"boolean"`, or `"array"`.
    pub value_kind: String,
    /// String representation (populated for `"string"`).
    pub str_val: String,
    /// Numeric value (populated for `"number"`).
    pub num_val: f64,
    /// Boolean value (populated for `"boolean"`).
    pub bool_val: bool,
    /// String array items (populated for `"array"`).
    pub list_val: Vec<String>,
    /// Its first line in the YAML, and the line after its last.
    pub line: u32,
    pub end: u32,
    /// Whether the value above is all there is, so that writing it anew loses nothing.
    pub is_whole: bool,
}

/// Extracted YAML frontmatter result.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct NativeExtractedFrontmatter {
    /// Parsed frontmatter properties.
    pub properties: Vec<NativeFrontmatterProp>,
    /// Raw YAML inside `---` fences, or `null` if absent.
    pub raw_yaml: Option<String>,
    /// Markdown body following the closing `---` fence.
    pub body: String,
}

/// A press on a checkbox in a view of a note or of a section of it.
#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct NativeTaskPress {
    /// The text behind every checkbox in the view.
    pub shown: Vec<String>,
    /// Which of them was pressed.
    pub index: u32,
    /// Whether it is to be ticked.
    pub checked: bool,
    /// The lines of the note's body in the view: the first, and the one after the last. All without the second.
    pub first_line: u32,
    pub end_line: Option<u32>,
}

/* ── What the exports are made from ── */

/// Text in one look.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Run {
    pub(crate) text: String,
    pub(crate) bold: bool,
    pub(crate) italic: bool,
    pub(crate) code: bool,
    pub(crate) strike: bool,
    pub(crate) highlight: bool,
    /// The address or the note a link goes to.
    pub(crate) link: Option<String>,
}

impl Run {
    fn plain(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            ..Self::default()
        }
    }

    fn looks_like(&self, other: &Self) -> bool {
        (
            self.bold,
            self.italic,
            self.code,
            self.strike,
            self.highlight,
            &self.link,
        ) == (
            other.bold,
            other.italic,
            other.code,
            other.strike,
            other.highlight,
            &other.link,
        )
    }
}

/// What stands before an item of a list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Marker {
    Bullet,
    Number(u32),
    Task(bool),
    /// Another paragraph of the item above.
    None,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ListItem {
    /// The lines of the note its text is in.
    pub(crate) lines: Range<usize>,
    /// How many lists it is in. Text in a quote can be in none.
    pub(crate) depth: usize,
    pub(crate) marker: Marker,
    pub(crate) runs: Vec<Run>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Align {
    Left,
    Center,
    Right,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct TableRow {
    pub(crate) line: usize,
    pub(crate) cells: Vec<Vec<Run>>,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum BlockKind {
    Properties(Vec<NativeFrontmatterProp>),
    Heading {
        level: u32,
        runs: Vec<Run>,
    },
    Paragraph(Vec<Run>),
    Quote(Vec<ListItem>),
    Callout {
        tone: &'static str,
        title: Vec<Run>,
        body: Vec<ListItem>,
    },
    Code {
        language: String,
        /// Each with the line of the note it is.
        lines: Vec<(usize, String)>,
    },
    List(Vec<ListItem>),
    Table {
        head: Vec<Vec<Run>>,
        rows: Vec<TableRow>,
        aligns: Vec<Align>,
    },
    Image {
        src: String,
        alt: String,
        /// The width the note asks for, in points.
        width: Option<u32>,
    },
    Rule,
    PageBreak,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Block {
    /// The lines of the note it is written in.
    pub(crate) lines: Range<usize>,
    pub(crate) kind: BlockKind,
}

/* ── Frontmatter Bounds & YAML Parsing ── */

struct FrontmatterBounds {
    yaml_start: usize,
    yaml_end: usize,
    body_start: usize,
}

fn find_frontmatter_bounds(md: &str) -> Option<FrontmatterBounds> {
    let bytes = md.as_bytes();
    let start = if md.starts_with('\u{FEFF}') { 3 } else { 0 };
    if bytes.len().saturating_sub(start) < 7 {
        return None;
    }
    if &bytes[start..start + 3] != b"---" {
        return None;
    }
    let yaml_start = if bytes.get(start + 3) == Some(&b'\r') && bytes.get(start + 4) == Some(&b'\n')
    {
        start + 5
    } else if bytes.get(start + 3) == Some(&b'\n') {
        start + 4
    } else {
        return None;
    };

    let mut pos = yaml_start;
    while pos < bytes.len() {
        let mut nl = pos;
        while nl < bytes.len() && bytes[nl] != b'\n' {
            nl += 1;
        }
        let content_end = if nl > pos && bytes[nl - 1] == b'\r' {
            nl - 1
        } else {
            nl
        };
        if content_end - pos == 3 && &bytes[pos..content_end] == b"---" {
            let mut yaml_end = pos.saturating_sub(1);
            if yaml_end > yaml_start && bytes[yaml_end - 1] == b'\r' {
                yaml_end -= 1;
            }
            let body_start = if nl < bytes.len() {
                nl + 1
            } else {
                bytes.len()
            };
            let yaml_end = yaml_end.max(yaml_start);
            // Between two rules can be any text. Without a property in it, it is no header.
            let yaml = &md[yaml_start..yaml_end];
            let is_header =
                yaml.trim().is_empty() || yaml.lines().any(|line| yaml_key(line).is_some());
            return is_header.then_some(FrontmatterBounds {
                yaml_start,
                yaml_end,
                body_start,
            });
        }
        if nl >= bytes.len() {
            break;
        }
        pos = nl + 1;
    }
    None
}

/// Where a YAML comment starts, or the end of the text. A `#` in quotes is no comment.
fn without_yaml_comment(text: &str) -> &str {
    let mut quote = None;
    let mut before = ' ';
    let mut last_sign = None;
    let mut escaped = false;
    for (at, c) in text.char_indices() {
        match quote {
            Some(_) if escaped => escaped = false,
            Some('"') if c == '\\' => escaped = true,
            Some(open) if c == open => quote = None,
            Some(_) => {}
            None if c == '#' && before.is_whitespace() && at > 0 => return text[..at].trim_end(),
            None if matches!(c, '"' | '\'') && matches!(last_sign, None | Some('[' | ',')) => {
                quote = Some(c);
            }
            None => {}
        }
        before = c;
        if !c.is_whitespace() {
            last_sign = Some(c);
        }
    }
    text
}

/// The text of a YAML scalar, with or without quotes.
fn yaml_text(raw: &str) -> String {
    let text = raw.trim();
    let within = |quote: char| {
        text.strip_prefix(quote)
            .and_then(|rest| rest.strip_suffix(quote))
    };
    if let Some(inner) = within('"') {
        // Its escapes are those of JSON, and a few that are hardly ever used.
        return serde_json::from_str(text).unwrap_or_else(|_| inner.to_owned());
    }
    within('\'').map_or_else(|| text.to_owned(), |inner| inner.replace("''", "'"))
}

/// The items of a YAML list in brackets. A comma in quotes or inner brackets parts nothing.
fn yaml_items(inner: &str) -> Vec<String> {
    let mut items = Vec::new();
    let mut start = 0;
    let mut quote = None;
    let mut escaped = false;
    let mut depth = 0u32;
    for (at, c) in inner.char_indices() {
        match (quote, c) {
            (Some(_), _) if escaped => escaped = false,
            (Some('"'), '\\') => escaped = true,
            (Some(open), _) if c == open => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'') if inner[start..at].trim().is_empty() => quote = Some(c),
            (None, '[' | '{') => depth += 1,
            (None, ']' | '}') => depth = depth.saturating_sub(1),
            (None, ',') if depth == 0 => {
                items.push(yaml_text(&inner[start..at]));
                start = at + 1;
            }
            (None, _) => {}
        }
    }
    let last = &inner[start..];
    if !last.trim().is_empty() {
        items.push(yaml_text(last));
    }
    items
}

fn text_prop(key: String, text: String) -> NativeFrontmatterProp {
    NativeFrontmatterProp {
        key,
        value_kind: "string".to_owned(),
        str_val: text,
        is_whole: true,
        ..Default::default()
    }
}

fn list_prop(key: String, items: Vec<String>) -> NativeFrontmatterProp {
    NativeFrontmatterProp {
        key,
        value_kind: "array".to_owned(),
        list_val: items,
        is_whole: true,
        ..Default::default()
    }
}

fn scalar_prop(key: String, raw: &str) -> NativeFrontmatterProp {
    if let Ok(value) = raw.parse::<bool>() {
        return NativeFrontmatterProp {
            key,
            value_kind: "boolean".to_owned(),
            bool_val: value,
            is_whole: true,
            ..Default::default()
        };
    }
    // A number only when it is written as it would be shown: `007`, `1.10` and long ids stay as they are.
    if raw.starts_with(|c: char| c.is_ascii_digit() || c == '-')
        && let Ok(value) = raw.parse::<f64>()
        && value.to_string() == raw
        && raw != "-0"
        // JavaScript shows others with an exponent.
        && (value == 0.0 || (1e-6..1e21).contains(&value.abs()))
    {
        return NativeFrontmatterProp {
            key,
            value_kind: "number".to_owned(),
            num_val: value,
            is_whole: true,
            ..Default::default()
        };
    }
    text_prop(key, yaml_text(raw))
}

fn parse_yaml_properties(yaml: &str) -> Vec<NativeFrontmatterProp> {
    let lines: Vec<&str> = yaml.lines().collect();
    let mut props = Vec::new();
    let mut at = 0;
    while at < lines.len() {
        let start = at;
        at += 1;
        let Some((key, value)) = yaml_key(lines[start]) else {
            continue;
        };
        let value = yaml_value(value);
        at = yaml_value_end(value, &lines, at);
        let prop = read_yaml_value(key, value, &lines[start + 1..at]);
        props.push(NativeFrontmatterProp {
            line: start as u32,
            end: at as u32,
            ..prop
        });
    }
    props
}

/// What stands in a line after the colon, without a comment. `#work` and `#ff0000` are kept, though YAML has them
/// for comments too.
fn yaml_value(text: &str) -> &str {
    let text = text.trim();
    let is_comment = text
        .strip_prefix('#')
        .is_some_and(|rest| rest.is_empty() || rest.starts_with([' ', '\t']));
    if is_comment {
        ""
    } else {
        without_yaml_comment(text)
    }
}

/// Whether a line is only a comment or empty.
fn is_yaml_text(line: &str) -> bool {
    let text = line.trim_start();
    !text.is_empty() && !text.starts_with('#')
}

/// The brackets that are open after a line, and the quote that is, when so many and that one were before it.
fn yaml_open_after(line: &str, (mut depth, mut quote): (u32, Option<char>)) -> (u32, Option<char>) {
    let mut last = ',';
    let mut escaped = false;
    for c in line.chars() {
        match (quote, c) {
            (Some(_), _) if escaped => escaped = false,
            (Some('"'), '\\') => escaped = true,
            (Some(open), _) if c == open => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'') if matches!(last, ',' | '[' | '{' | ':') => quote = Some(c),
            (None, '[' | '{') => depth += 1,
            (None, ']' | '}') => depth = depth.saturating_sub(1),
            (None, _) => {}
        }
        if !c.is_whitespace() {
            last = c;
        }
    }
    (depth, quote)
}

/// Where a property ends whose value starts right before the line `start`: behind the brackets it opens, or else
/// behind what is set in or listed below it.
fn yaml_value_end(value: &str, lines: &[&str], start: usize) -> usize {
    if value.starts_with(['[', '{']) {
        let mut open = yaml_open_after(value, (0, None));
        for (at, line) in lines.iter().enumerate().skip(start) {
            if open.0 == 0 {
                break;
            }
            open = yaml_open_after(without_yaml_comment(line), open);
            if open.0 == 0 {
                return at + 1;
            }
        }
    }
    let mut end = start;
    for (at, line) in lines.iter().enumerate().skip(start) {
        if line.trim().is_empty() || line.starts_with('#') {
            continue;
        }
        if !line.starts_with([' ', '\t']) && yaml_list_item(line).is_none() {
            break;
        }
        end = at + 1;
    }
    end
}

/// The value of a property: what stands behind its colon, and the lines below that belong to it.
fn read_yaml_value(key: String, value: &str, below: &[&str]) -> NativeFrontmatterProp {
    // Its text with all lines, of which this app cannot write every form.
    let in_part = |prop: NativeFrontmatterProp| NativeFrontmatterProp {
        is_whole: false,
        ..prop
    };
    let texts = || below.iter().copied().filter(|line| is_yaml_text(line));
    let in_brackets = |text: &str| {
        let inner = text
            .strip_prefix('[')
            .and_then(|text| text.strip_suffix(']'));
        inner.map(yaml_items)
    };

    let header = value.trim_start_matches(['|', '>']);
    let is_block = value.len() == header.len() + 1
        && header
            .bytes()
            .all(|b| matches!(b, b'+' | b'-' | b'0'..=b'9'));
    if is_block {
        let filled = below.iter().filter(|line| !line.trim().is_empty());
        let column = filled.map(|line| indent_of(line).0).min().unwrap_or(0);
        let text: Vec<String> = below.iter().map(|line| outdented(line, column)).collect();
        return in_part(text_prop(key, text.join("\n").trim_end().to_owned()));
    }
    if texts().next().is_none() {
        return match in_brackets(value) {
            Some(items) => list_prop(key, items),
            None => scalar_prop(key, value),
        };
    }

    let first_item = texts().next().filter(|line| yaml_list_item(line).is_some());
    if value.is_empty()
        && let Some(first) = first_item
    {
        let column = indent_of(first).0;
        let mut items: Vec<String> = Vec::new();
        let mut is_whole = true;
        for line in texts() {
            let item = yaml_list_item(line).filter(|_| indent_of(line).0 == column);
            if let Some(item) = item {
                let item = yaml_value(item);
                let is_text = yaml_key(item).is_none()
                    && !item.is_empty()
                    && !item.starts_with(['[', '{', '|', '>', '&', '*', '!']);
                is_whole &= is_text;
                items.push(yaml_text(item));
            } else if let Some(last) = items.last_mut() {
                is_whole = false;
                last.push_str(", ");
                last.push_str(line.trim());
            }
        }
        let prop = list_prop(key, items);
        return if is_whole { prop } else { in_part(prop) };
    }
    let is_map = value.is_empty();
    let lines = std::iter::once(value).chain(texts().map(|line| without_yaml_comment(line.trim())));
    let lines: Vec<&str> = lines.filter(|line| !line.is_empty()).collect();
    let text = lines.join(if is_map { ", " } else { " " });
    in_part(match in_brackets(&text) {
        Some(items) => list_prop(key, items),
        None => text_prop(key, yaml_text(&text)),
    })
}

/// YAML with more items in one of its lists, each given as it is to be written. Every line there was stays. `None`
/// where the list is written over several lines in brackets, or is none.
fn add_to_yaml_list(yaml: &str, key: &str, items: &[String]) -> Option<String> {
    let mut lines: Vec<String> = yaml.split('\n').map(str::to_owned).collect();
    let prop = parse_yaml_properties(yaml)
        .into_iter()
        .find(|prop| prop.key == key && prop.value_kind == "array")?;
    let (start, end) = (prop.line as usize, prop.end as usize);
    let first = lines[start + 1..end]
        .iter()
        .find(|line| yaml_list_item(line).is_some());
    let head = &lines[start];
    let value = yaml_value(yaml_key(head)?.1);
    if value.is_empty()
        && let Some(first) = first
    {
        let indent = first[..first.len() - first.trim_start().len()].to_owned();
        let added = items.iter().map(|item| format!("{indent}- {item}"));
        lines.splice(end..end, added.collect::<Vec<_>>());
        return Some(lines.join("\n"));
    }
    let inner = value.strip_prefix('[')?.strip_suffix(']')?;
    // The value is a part of its line.
    let close = value.as_ptr() as usize - head.as_ptr() as usize + value.len() - 1;
    let between = match inner.trim_end() {
        "" => "",
        inner if inner.ends_with(',') => " ",
        _ => ", ",
    };
    let line = format!(
        "{}{between}{}{}",
        &head[..close],
        items.join(", "),
        &head[close..]
    );
    lines[start] = line;
    Some(lines.join("\n"))
}

/// The property a line starts and what follows its colon.
fn yaml_key(line: &str) -> Option<(String, &str)> {
    let first = line.chars().next()?;
    if first.is_whitespace() || first == '#' || yaml_list_item(line).is_some() {
        return None;
    }
    let ends_here = |rest: &str| rest.is_empty() || rest.starts_with([' ', '\t']);
    let end = if matches!(first, '"' | '\'') {
        1 + line[1..].find(first)? + 1
    } else {
        line.match_indices(':')
            .map(|(at, _)| at)
            .find(|at| ends_here(&line[at + 1..]))?
    };
    let (key, rest) = line.split_at(end);
    let value = rest
        .trim_start()
        .strip_prefix(':')
        .filter(|rest| ends_here(rest))?;
    let key = yaml_text(key);
    (!key.is_empty()).then_some((key, value))
}

fn yaml_list_item(line: &str) -> Option<&str> {
    let item = line.trim_start().strip_prefix('-')?;
    (item.is_empty() || item.starts_with([' ', '\t'])).then(|| item.trim())
}

/* ── Lines ── */

/// The signs around a block of code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Fence {
    sign: char,
    count: usize,
}

impl Fence {
    /// The fence a line opens and the text after it.
    fn open(line: &str) -> Option<(Self, &str)> {
        let text = line.trim_start();
        let sign = text.chars().next().filter(|c| matches!(c, '`' | '~'))?;
        let info = text.trim_start_matches(sign);
        let count = text.len() - info.len();
        // ```x``` is code in a line.
        let opens = count >= 3 && !(sign == '`' && info.contains('`'));
        opens.then(|| (Self { sign, count }, info.trim()))
    }

    fn is_closed_by(self, line: &str) -> bool {
        let text = line.trim();
        text.len() >= self.count && text.chars().all(|c| c == self.sign)
    }
}

/// What a line of a block of code is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CodeLine {
    Open,
    Inside,
    Close,
}

/// A line of a note without the comments in it.
struct Line<'a> {
    /// Where the line starts in the text it was read from.
    start: usize,
    text: Cow<'a, str>,
    /// Where comments were taken out of the text, and how long they were.
    cuts: Vec<(usize, usize)>,
    code: Option<CodeLine>,
    /// Nothing but a comment.
    hidden: bool,
    /// Starts inside a comment.
    in_comment: bool,
}

impl Line<'_> {
    /// Where a byte of the shown text is in the text that was read.
    fn source_byte(&self, at: usize) -> usize {
        let cut = self.cuts.iter().filter(|(place, _)| *place <= at);
        self.start + at + cut.map(|(_, length)| length).sum::<usize>()
    }

    fn is_quote(&self) -> bool {
        self.text.trim_start().starts_with('>')
    }

    /// The line as it is inside the quote it belongs to. Quotes further in than anyone writes count as one.
    fn in_quote(&self) -> Line<'_> {
        const MOST: usize = 32;
        let (depth, _) = unquoted(&self.text, usize::MAX);
        Line {
            start: self.start,
            text: Cow::Borrowed(unquoted(&self.text, depth.saturating_sub(MOST).max(1)).1),
            cuts: Vec::new(),
            code: self.code,
            hidden: self.hidden,
            in_comment: self.in_comment,
        }
    }
}

/// The columns a line is set in, and the text after them.
fn indent_of(line: &str) -> (usize, &str) {
    let text = line.trim_start_matches([' ', '\t']);
    let columns = line[..line.len() - text.len()]
        .chars()
        .fold(0, |column, c| {
            if c == '\t' {
                (column / 4 + 1) * 4
            } else {
                column + 1
            }
        });
    (columns, text)
}

/// A line without the marks of up to `most` quotes it is in, and how many there were.
fn unquoted(line: &str, most: usize) -> (usize, &str) {
    let mut text = line;
    let mut depth = 0;
    while depth < most
        && let Some(rest) = text.trim_start().strip_prefix('>')
    {
        text = rest.strip_prefix(' ').unwrap_or(rest);
        depth += 1;
    }
    (depth, text)
}

/// The length of the code in a line that starts with backticks, and the code.
fn code_span(text: &str) -> Option<(usize, &str)> {
    let count = text.len() - text.trim_start_matches('`').len();
    let mut at = count;
    while let Some(found) = text[at..].find('`') {
        let start = at + found;
        let run = text[start..].len() - text[start..].trim_start_matches('`').len();
        at = start + run;
        if run == count {
            return Some((at, &text[count..start]));
        }
    }
    None
}

/// Where the next `%%` outside code is.
fn next_comment_mark(text: &str) -> Option<usize> {
    let mut at = 0;
    while let Some(found) = text[at..].find(['%', '`', '\\']) {
        at += found;
        let rest = &text[at..];
        if rest.starts_with("%%") {
            return Some(at);
        }
        at += if rest.starts_with('`') {
            code_span(rest).map_or_else(
                || rest.len() - rest.trim_start_matches('`').len(),
                |(length, _)| length,
            )
        } else if let Some(escaped) = rest.strip_prefix('\\') {
            1 + escaped.chars().next().map_or(0, char::len_utf8)
        } else {
            1
        };
    }
    None
}

/// Reads the lines of a text and takes out Obsidian's `%%comments%%`, which can go on over several lines.
fn read_lines(text: &str) -> Vec<Line<'_>> {
    let mut start = 0;
    let raw: Vec<(usize, &str)> = text
        .split('\n')
        .map(|line| {
            let at = start;
            start += line.len() + 1;
            (at, line.strip_suffix('\r').unwrap_or(line))
        })
        .collect();
    let mut lines = Vec::with_capacity(raw.len());
    let mut fence: Option<(Fence, usize)> = None;
    let mut in_comment = false;
    // The quotes the last text is in, and the column that the text of its list starts in.
    let mut list = (0, 0);

    for (i, &(start, line)) in raw.iter().enumerate() {
        let mut read = Line {
            start,
            text: Cow::Borrowed(line),
            cuts: Vec::new(),
            code: None,
            hidden: false,
            in_comment,
        };
        if !in_comment {
            if let Some((open, quotes)) = fence {
                let (depth, inner) = unquoted(line, quotes);
                // Code ends with the quote it is in.
                if depth == quotes {
                    let closes = open.is_closed_by(inner);
                    if closes {
                        fence = None;
                    }
                    read.code = Some(if closes {
                        CodeLine::Close
                    } else {
                        CodeLine::Inside
                    });
                    lines.push(read);
                    continue;
                }
                fence = None;
            }
            let (depth, inner) = unquoted(line, usize::MAX);
            let (indent, text) = indent_of(inner);
            let column = if list.0 == depth { list.1 } else { 0 };
            // Set in further than that, it is code of its own kind.
            let is_far_in = indent >= column + 4;
            if !text.is_empty() {
                let (content, text) = after_marks(inner);
                let is_item = text.len() < inner.trim_start().len();
                let content = if is_item && !is_far_in {
                    content
                } else {
                    column.min(indent)
                };
                list = (depth, content);
            }
            if let Some((open, _)) = Fence::open(after_marks(inner).1).filter(|_| !is_far_in) {
                fence = Some((open, depth));
                read.code = Some(CodeLine::Open);
                lines.push(read);
                continue;
            }
        }
        if !in_comment && !line.contains("%%") {
            lines.push(read);
            continue;
        }

        let mut shown = String::with_capacity(line.len());
        let mut at = 0;
        loop {
            if in_comment {
                let Some(end) = line[at..].find("%%") else {
                    if at < line.len() {
                        read.cuts.push((shown.len(), line.len() - at));
                    }
                    break;
                };
                // The mark that opened it was counted already.
                read.cuts.push((shown.len(), end + 2));
                at += end + 2;
                in_comment = false;
            }
            let Some(mark) = next_comment_mark(&line[at..]).map(|found| at + found) else {
                shown.push_str(&line[at..]);
                break;
            };
            shown.push_str(&line[at..mark]);
            at = mark + 2;
            // A comment in a text ends in the same paragraph. One that begins a line can go on to the end.
            let closes = line[at..].contains("%%")
                || raw[i + 1..]
                    .iter()
                    .take_while(|(_, next)| !next.trim().is_empty())
                    .any(|(_, next)| next.contains("%%"));
            if closes || shown.trim().is_empty() {
                read.cuts.push((shown.len(), 2));
                in_comment = true;
            } else {
                shown.push_str("%%");
            }
        }
        if !read.cuts.is_empty() || read.in_comment {
            read.hidden = shown.trim().is_empty();
            read.text = Cow::Owned(shown);
        }
        lines.push(read);
    }
    lines
}

/// Where the block of code that starts at a line ends.
fn code_end(lines: &[Line<'_>], start: usize) -> usize {
    (start..lines.len())
        .find(|at| lines[*at].code == Some(CodeLine::Close))
        .map_or(lines.len(), |at| at + 1)
}

/// Where the quote that starts at a line ends.
fn quote_end(lines: &[Line<'_>], start: usize) -> usize {
    (start..lines.len())
        .find(|at| !lines[*at].hidden && !lines[*at].is_quote())
        .unwrap_or(lines.len())
}

fn is_pagebreak_line(trimmed: &str) -> bool {
    if trimmed.eq_ignore_ascii_case("---pagebreak---")
        || trimmed.eq_ignore_ascii_case("\\pagebreak")
    {
        return true;
    }
    if let Some(inner) = trimmed
        .strip_prefix("<!--")
        .and_then(|s| s.strip_suffix("-->"))
    {
        return inner.trim().eq_ignore_ascii_case("pagebreak");
    }
    false
}

fn callout_default_label(raw_type: &str) -> String {
    match raw_type.trim().to_ascii_lowercase().as_str() {
        "note" => "Note".to_owned(),
        "abstract" => "Abstract".to_owned(),
        "summary" => "Summary".to_owned(),
        "tldr" => "TL;DR".to_owned(),
        "info" => "Info".to_owned(),
        "todo" => "Todo".to_owned(),
        "tip" => "Tip".to_owned(),
        "hint" => "Hint".to_owned(),
        "important" => "Important".to_owned(),
        "success" => "Success".to_owned(),
        "check" => "Check".to_owned(),
        "done" => "Done".to_owned(),
        "question" => "Question".to_owned(),
        "help" => "Help".to_owned(),
        "faq" => "FAQ".to_owned(),
        "warning" => "Warning".to_owned(),
        "caution" => "Caution".to_owned(),
        "attention" => "Attention".to_owned(),
        "failure" => "Failure".to_owned(),
        "fail" => "Fail".to_owned(),
        "missing" => "Missing".to_owned(),
        "danger" => "Danger".to_owned(),
        "error" => "Error".to_owned(),
        "bug" => "Bug".to_owned(),
        "example" => "Example".to_owned(),
        "quote" => "Quote".to_owned(),
        "cite" => "Cite".to_owned(),
        _ => {
            let mut chars = raw_type.chars();
            match chars.next() {
                Some(first) => {
                    let mut s = first.to_uppercase().to_string();
                    s.push_str(chars.as_str());
                    s
                }
                None => "Note".to_owned(),
            }
        }
    }
}

/// Parses `> [!type](+|-)? Title` at the start of a line.
fn parse_callout_header(line: &str) -> Option<(&str, Option<char>, &str)> {
    let rest = line.strip_prefix('>')?.trim_start();
    let after_open = rest.strip_prefix("[!")?;
    let close = after_open.find(']')?;
    let raw_type = &after_open[..close];
    if raw_type.is_empty()
        || !raw_type
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    {
        return None;
    }
    let mut tail = &after_open[close + 1..];
    let fold = if let Some(r) = tail.strip_prefix('+') {
        tail = r;
        Some('+')
    } else if let Some(r) = tail.strip_prefix('-') {
        tail = r;
        Some('-')
    } else {
        None
    };
    let title = if tail.is_empty() {
        ""
    } else if tail.as_bytes()[0].is_ascii_whitespace() {
        tail.trim()
    } else {
        return None;
    };
    Some((raw_type, fold, title))
}

fn callout_tone(raw_type: &str) -> &'static str {
    match raw_type.trim().to_ascii_lowercase().as_str() {
        "abstract" | "summary" | "tldr" | "tip" | "hint" | "important" => "tip",
        "success" | "check" | "done" => "success",
        "question" | "help" | "faq" | "warning" | "caution" | "attention" => "warning",
        "failure" | "fail" | "missing" | "danger" | "error" | "bug" => "danger",
        "example" => "example",
        "quote" | "cite" => "quote",
        _ => "info",
    }
}

/// Matches a Markdown heading `^(#{1,6})\s+(.+?)\s*#*$` on a trimmed line.
fn parse_heading_line(trimmed: &str) -> Option<(u32, &str)> {
    let b = trimmed.as_bytes();
    if b.is_empty() || b[0] != b'#' {
        return None;
    }
    let mut hashes = 0usize;
    while hashes < b.len() && hashes < 6 && b[hashes] == b'#' {
        hashes += 1;
    }
    if hashes >= b.len() || !b[hashes].is_ascii_whitespace() {
        return None;
    }
    let rest = trimmed[hashes..].trim();
    if rest.is_empty() {
        return None;
    }
    let stripped = rest.trim_end_matches('#').trim();
    if stripped.is_empty() {
        return None;
    }
    Some((hashes as u32, stripped))
}

fn is_horizontal_rule(trimmed: &str) -> bool {
    let b = trimmed.as_bytes();
    if b.len() < 3 {
        return false;
    }
    let mut marker: Option<u8> = None;
    let mut count = 0u32;
    for &ch in b {
        if ch == b' ' || ch == b'\t' {
            continue;
        }
        if ch == b'-' || ch == b'*' || ch == b'_' {
            match marker {
                None => marker = Some(ch),
                Some(m) if m == ch => {}
                _ => return false,
            }
            count += 1;
        } else {
            return false;
        }
    }
    count >= 3
}

fn is_table_separator(line: &str) -> bool {
    let trimmed = line.trim();
    if !trimmed.contains('-') || !trimmed.contains('|') {
        return false;
    }
    strip_ends(trimmed, '|').split('|').all(|cell| {
        let dashes = strip_ends(cell.trim(), ':');
        !dashes.is_empty() && dashes.bytes().all(|b| b == b'-')
    })
}

/// `text` without one `mark` at its start and one at its end, each where it is there.
fn strip_ends(text: &str, mark: char) -> &str {
    let text = text.strip_prefix(mark).unwrap_or(text);
    text.strip_suffix(mark).unwrap_or(text)
}

fn split_table_row(line: &str) -> Vec<String> {
    let inner = strip_ends(line.trim(), '|');

    if !inner.contains("\\|") {
        return inner.split('|').map(|c| c.trim().to_owned()).collect();
    }

    let mut cells = Vec::new();
    let mut cur = String::new();
    let mut chars = inner.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\\' && chars.peek() == Some(&'|') {
            chars.next();
            cur.push('|');
        } else if ch == '|' {
            cells.push(cur.trim().to_owned());
            cur.clear();
        } else {
            cur.push(ch);
        }
    }
    cells.push(cur.trim().to_owned());
    cells
}

/// The start of an item of a list.
struct ItemLine<'a> {
    indent: usize,
    /// The column its text starts in: what is set in as far belongs to it.
    content: usize,
    mark: u8,
    number: u32,
    text: &'a str,
}

fn list_item(line: &str) -> Option<ItemLine<'_>> {
    let (indent, text) = indent_of(line);
    let digits = text.bytes().take_while(u8::is_ascii_digit).count();
    let mark = *text.as_bytes().get(digits)?;
    let is_mark = match digits {
        0 => matches!(mark, b'-' | b'*' | b'+'),
        1..=9 => matches!(mark, b'.' | b')'),
        _ => false,
    };
    if !is_mark {
        return None;
    }
    let after = &text[digits + 1..];
    let rest = after.trim_start_matches([' ', '\t']);
    let gap = after.len() - rest.len();
    // Further from its mark, the text is code that starts after one blank.
    let gap = if rest.is_empty() || gap > 4 { 1 } else { gap };
    (after.is_empty() || rest.len() < after.len()).then(|| ItemLine {
        indent,
        content: indent + digits + 1 + gap,
        mark,
        number: text[..digits].parse().unwrap_or(0),
        text: if rest.is_empty() { rest } else { &after[gap..] },
    })
}

/// Whether the text of an item starts with a checkbox, if that is ticked, and the text after it.
fn task_of(text: &str) -> Option<(bool, &str)> {
    let rest = text.strip_prefix('[')?;
    let checked = match rest.chars().next()? {
        ' ' => false,
        'x' | 'X' => true,
        _ => return None,
    };
    let after = rest[1..].strip_prefix(']')?;
    let text = after.trim_start_matches([' ', '\t']);
    (text.len() < after.len() && !text.is_empty()).then_some((checked, text))
}

/// The column of the text after the marks of the items a line starts, and that text.
fn after_marks(line: &str) -> (usize, &str) {
    let (mut column, mut text) = indent_of(line);
    while let Some(item) = list_item(text) {
        column += item.content;
        text = item.text;
    }
    (column, text)
}

/// A list that a line can be in.
struct Level {
    /// The column its text starts in.
    content: usize,
    mark: u8,
    next: u32,
}

/// The lists around a line, the outermost first.
#[derive(Default)]
struct Lists {
    levels: Vec<Level>,
    /// The line before is text that can go on.
    in_text: bool,
}

impl Lists {
    /// The column that text in the innermost list starts in.
    fn column(&self) -> usize {
        self.levels.last().map_or(0, |level| level.content)
    }

    /// Leaves the lists that a line set in this far does not belong to.
    fn leave(&mut self, indent: usize) {
        self.levels.retain(|level| level.content <= indent);
        self.in_text = false;
    }

    /// The item a line starts, and how many of the lists it is in.
    fn find_item<'a>(&self, line: &'a str) -> Option<(ItemLine<'a>, usize)> {
        let item = list_item(line)?;
        let around = |level: &&Level| level.content <= item.indent;
        let depth = self.levels.iter().take_while(around).count();
        let column = depth.checked_sub(1).map_or(0, |at| self.levels[at].content);
        // Set in further, it is code or belongs to the text above.
        let is_far_in = item.indent >= column + 4;
        // Right under a text only a bullet or a 1 starts a list.
        let is_ordered = matches!(item.mark, b'.' | b')');
        let is_text = self.in_text
            && depth == self.levels.len()
            && (item.text.is_empty() || is_ordered && item.number != 1);
        (!is_far_in && !is_text).then_some((item, depth))
    }

    /// The item a line starts, with the number it has in its list.
    fn enter_item<'a>(&mut self, line: &'a str) -> Option<ItemLine<'a>> {
        let (mut item, depth) = self.find_item(line)?;
        let before = self.levels.drain(depth..).next();
        if let Some(list) = before.filter(|list| list.mark == item.mark) {
            item.number = list.next;
        }
        self.levels.push(Level {
            content: item.content,
            mark: item.mark,
            next: item.number + 1,
        });
        self.in_text = !item.text.is_empty();
        Some(item)
    }
}

/// A checkbox of a note.
struct TaskBox {
    /// The lines of its text.
    lines: Range<usize>,
    /// The byte of its sign in the note's text.
    at: usize,
}

impl TaskBox {
    /// The letters and digits of its text, by which it is known in a view.
    fn letters(&self, lines: &[Line<'_>], links: &Links) -> String {
        let quoted = |line: &Line<'_>| unquoted(&line.text, usize::MAX).1.to_owned();
        let first = quoted(&lines[self.lines.start]);
        let (_, text) = after_marks(&first);
        let text = task_of(text).map_or("", |(_, text)| text);
        let text = joined(text, &lines[self.lines.start + 1..self.lines.end], false);
        let runs = inline_runs(&text, links);
        runs.iter().map(|run| letters_of(&run.text)).collect()
    }
}

fn letters_of(text: &str) -> String {
    text.chars().filter(|c| c.is_alphanumeric()).collect()
}

/// The checkboxes as Reading view numbers them.
///
/// It does not count those in callouts, nor what only looks like a checkbox in code and comments.
fn task_boxes(lines: &[Line<'_>]) -> Vec<TaskBox> {
    let box_of = |line: &Line<'_>, goes_on: bool| {
        let (_, quoted) = unquoted(&line.text, usize::MAX);
        let (_, text) = after_marks(quoted);
        let is_item = text.len() < quoted.trim_start().len();
        let at = line.text.len() - text.len() + 1;
        let is_task = task_of(text).is_some() || goes_on && matches!(text, "[ ]" | "[x]" | "[X]");
        (is_item && is_task).then(|| line.source_byte(at))
    };
    let mut boxes = Vec::new();
    let mut lists = Lists::default();
    let mut at = 0;
    while at < lines.len() {
        let line = &lines[at];
        let start = at;
        at += 1;
        if line.hidden {
            continue;
        }
        let (indent, text) = indent_of(&line.text);
        if text.is_empty() {
            lists.in_text = false;
        } else if line.is_quote() {
            lists.leave(indent);
            at = quote_end(lines, start);
            if parse_callout_header(text).is_none() {
                let quoted =
                    (start..at).filter(|at| !lines[*at].hidden && lines[*at].code.is_none());
                boxes.extend(quoted.filter_map(|line| {
                    let at = box_of(&lines[line], false)?;
                    let lines = line..line + 1;
                    Some(TaskBox { lines, at })
                }));
            }
        } else if line.code.is_some() {
            if lists.enter_item(&line.text).is_none() {
                lists.leave(indent);
            }
            at = code_end(lines, start);
        } else if parse_heading_line(text).is_some() || is_horizontal_rule(text) {
            lists.leave(indent);
        } else if lists.enter_item(&line.text).is_some() {
            // The text after a checkbox can start in the next line.
            let end = text_end(lines, at, &lists);
            boxes.extend(box_of(line, end > at).map(|at| TaskBox {
                lines: start..end,
                at,
            }));
        } else if !lists.in_text {
            lists.leave(indent);
            // Set in this far it is code, which has no next line.
            lists.in_text = indent < lists.column() + 4;
        }
    }
    boxes
}

/* ── Links and images ── */

/// Text without the backslashes that keep its signs from being Markdown.
fn unescaped(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match chars.peek() {
            Some(next) if c == '\\' && next.is_ascii_punctuation() => {
                out.push(*next);
                chars.next();
            }
            _ => out.push(c),
        }
    }
    out
}

/// Where the bracket that was opened before the text closes.
fn closing_bracket(text: &str) -> Option<usize> {
    let mut depth = 0u32;
    let mut at = 0;
    while at < text.len() {
        let rest = &text[at..];
        let c = rest.chars().next()?;
        at += match c {
            '\\' => 1 + rest[1..].chars().next().map_or(0, char::len_utf8),
            '`' => code_span(rest).map_or_else(
                || rest.len() - rest.trim_start_matches('`').len(),
                |(length, _)| length,
            ),
            ']' if depth == 0 => return Some(at),
            ']' => {
                depth -= 1;
                1
            }
            '[' => {
                depth += 1;
                1
            }
            _ => c.len_utf8(),
        };
    }
    None
}

/// The address a text starts with, written bare or as `<address>`, and what follows it.
fn address_at(text: &str) -> Option<(String, &str)> {
    if let Some(inner) = text.strip_prefix('<') {
        let (address, rest) = inner.split_once('>')?;
        return Some((unescaped(address), rest));
    }
    let mut depth = 0u32;
    let mut escaped = false;
    let end = text
        .char_indices()
        .find(|(_, c)| {
            if std::mem::take(&mut escaped) {
                return false;
            }
            match c {
                '\\' => escaped = true,
                '(' => depth += 1,
                ')' if depth == 0 => return true,
                ')' => depth -= 1,
                _ => return c.is_whitespace(),
            }
            false
        })
        .map_or(text.len(), |(at, _)| at);
    (end > 0 && depth == 0).then(|| (unescaped(&text[..end]), &text[end..]))
}

/// What follows the title of a link, if a text starts with one.
fn after_title(text: &str) -> Option<&str> {
    let close = match text.chars().next() {
        Some(quote @ ('"' | '\'')) => quote,
        Some('(') => ')',
        _ => return Some(text),
    };
    let mut escaped = false;
    let end = text.char_indices().skip(1).find(|(_, c)| {
        let ends = *c == close && !escaped;
        escaped = *c == '\\' && !escaped;
        ends
    });
    end.map(|(at, _)| text[at + 1..].trim_start())
}

/// The address in the parentheses of a link, `(address "title")`, and how long they are.
fn target_at(text: &str) -> Option<(String, usize)> {
    let (address, rest) = address_at(text.strip_prefix('(')?.trim_start())?;
    let rest = after_title(rest.trim_start())?.strip_prefix(')')?;
    Some((address, text.len() - rest.len()))
}

fn parse_leading_width(s: &str) -> Option<u32> {
    let t = s.trim();
    let end = t.bytes().take_while(|b| b.is_ascii_digit()).count();
    if end == 0 {
        return None;
    }
    t[..end].parse::<u32>().ok()
}

fn is_image_ext(path: &str) -> bool {
    let Some(dot) = path.rfind('.') else {
        return false;
    };
    let ext = &path[dot + 1..];
    ext.eq_ignore_ascii_case("png")
        || ext.eq_ignore_ascii_case("jpg")
        || ext.eq_ignore_ascii_case("jpeg")
        || ext.eq_ignore_ascii_case("gif")
        || ext.eq_ignore_ascii_case("webp")
        || ext.eq_ignore_ascii_case("svg")
        || ext.eq_ignore_ascii_case("bmp")
}

struct ImageAt {
    src: String,
    alt: String,
    width: Option<u32>,
    /// How much of the text it takes.
    length: usize,
}

/// The image a text starts with, as `![alt|width](address)` or `![[file|width]]`.
fn image_at(text: &str) -> Option<ImageAt> {
    if let Some(rest) = text.strip_prefix("![[") {
        let (inner, _) = rest.split_once("]]")?;
        let (target, size) = inner.split_once('|').unwrap_or((inner, ""));
        let target = target.trim();
        let width = parse_leading_width(size);
        let alt = if width.is_none() { size.trim() } else { "" };
        return is_image_ext(target).then(|| ImageAt {
            src: target.to_owned(),
            alt: alt.to_owned(),
            width,
            length: inner.len() + 5,
        });
    }
    let rest = text.strip_prefix("![")?;
    let label = &rest[..closing_bracket(rest)?];
    let (src, target_length) = target_at(&rest[label.len() + 1..])?;
    let sized = label
        .rsplit_once('|')
        .and_then(|(alt, size)| Some((alt, parse_leading_width(size)?)));
    let (alt, width) = sized.map_or((label, None), |(alt, width)| (alt, Some(width)));
    Some(ImageAt {
        src,
        alt: unescaped(alt.trim()),
        width,
        length: label.len() + 3 + target_length,
    })
}

/// Where the links written as `[text][name]` go, by name.
/// The addresses that links name, and the numbers of the footnotes, whose names start with `^`.
type Links = HashMap<String, String>;

/// The name of a link's target or a footnote, however its letters and blanks are written.
fn definition_name(name: &str) -> String {
    let words: Vec<&str> = name.split_whitespace().collect();
    words.join(" ").to_lowercase()
}

/// A footnote (`[^name]: text`) or the target of links (`[name]: address`).
struct Definition {
    name: String,
    lines: Range<usize>,
    /// Where links to it go. A footnote has none.
    address: Option<String>,
}

/// The name a line defines and what follows it.
fn definition_at(line: &str) -> Option<(String, &str)> {
    let (indent, text) = indent_of(line);
    let (name, rest) = text.strip_prefix('[')?.split_once("]:")?;
    let is_name = !name.trim().is_empty() && !name.contains(['[', ']']);
    (indent < 4 && is_name).then(|| (definition_name(name), rest.trim()))
}

fn link_definition(line: &str) -> Option<(String, String)> {
    let (name, target) = definition_at(line).filter(|(name, _)| !name.starts_with('^'))?;
    let (address, rest) = address_at(target)?;
    let is_whole = after_title(rest.trim_start())?.is_empty();
    is_whole.then_some((name, address))
}

fn definitions(lines: &[Line<'_>]) -> Vec<Definition> {
    let is_text = |line: &Line<'_>| line.code.is_none() && !line.hidden;
    let mut found = Vec::new();
    for (i, line) in lines.iter().enumerate().filter(|(_, line)| is_text(line)) {
        if let Some((name, address)) = link_definition(&line.text) {
            found.push(Definition {
                name,
                lines: i..i + 1,
                address: Some(address),
            });
        } else if let Some((name, _)) =
            definition_at(&line.text).filter(|(name, _)| name.starts_with('^'))
        {
            // It goes on to an empty line, and after one with what is set in.
            let mut end = i + 1;
            let mut after_blank = false;
            for (at, next) in lines.iter().enumerate().skip(end) {
                let (indent, text) = indent_of(&next.text);
                if text.is_empty() {
                    after_blank = true;
                    continue;
                }
                if after_blank && indent < 4 || definition_at(&next.text).is_some() {
                    break;
                }
                end = at + 1;
            }
            found.push(Definition {
                name,
                lines: i..end,
                address: None,
            });
        }
    }
    found
}

/// What links and footnotes go by. Footnotes have numbers in the order in which the text names them.
fn links_of(lines: &[Line<'_>], definitions: &[Definition]) -> Links {
    let mut links = Links::new();
    for definition in definitions.iter().rev() {
        if let Some(address) = &definition.address {
            links.insert(definition.name.clone(), address.clone());
        }
    }
    let notes = definitions.iter().filter(|one| one.address.is_none());
    let mut left: HashSet<&str> = notes.clone().map(|one| one.name.as_str()).collect();
    if left.is_empty() {
        return links;
    }
    let texts = lines
        .iter()
        .filter(|line| line.code.is_none() && !line.hidden);
    let named = texts.flat_map(|line| {
        line.text.match_indices("[^").filter_map(|(at, _)| {
            let (name, after) = line.text[at + 1..].split_once(']')?;
            let is_note = after.starts_with(':') && line.text[..at].trim().is_empty();
            (!is_note).then(|| definition_name(name))
        })
    });
    let mut number = 0;
    for name in named.chain(notes.map(|one| one.name.clone())) {
        if left.remove(name.as_str()) {
            number += 1;
            links.insert(name, number.to_string());
        }
    }
    links
}

/// The definitions of a note by their names. The first of a name counts.
fn by_name(definitions: &[Definition]) -> HashMap<&str, &Definition> {
    let named = definitions.iter().rev();
    named.map(|one| (one.name.as_str(), one)).collect()
}

/// The definitions that a piece of a note names but does not hold, to put after it.
fn missing_definitions(
    piece: &str,
    held: &Range<usize>,
    lines: &[Line<'_>],
    all: &HashMap<&str, &Definition>,
) -> String {
    let mut out = String::new();
    if all.is_empty() {
        return out;
    }
    let names_in = |text: &str| -> Vec<String> {
        text.match_indices('[')
            .filter_map(|(at, _)| {
                let inner = &text[at + 1..];
                let name = &inner[..inner.find(['[', ']'])?];
                Some(definition_name(name))
            })
            .collect()
    };
    let mut wanted = names_in(piece);
    let mut seen = HashSet::new();
    while let Some(name) = wanted.pop() {
        let definition = all.get(name.as_str());
        let Some(definition) = definition.filter(|_| seen.insert(name)) else {
            continue;
        };
        if held.contains(&definition.lines.start) {
            continue;
        }
        for line in &lines[definition.lines.clone()] {
            out.push('\n');
            out.push_str(&line.text);
            // A footnote can name others.
            wanted.extend(names_in(&line.text));
        }
        out.push('\n');
    }
    if out.is_empty() {
        out
    } else {
        format!("\n{out}")
    }
}

/* ── Text with looks ── */

/// Signs that can start or end a look, such as `**`.
#[derive(Clone, Copy)]
struct Mark {
    sign: char,
    /// How many there were, and how many no look has used yet.
    count: usize,
    left: usize,
    opens: bool,
    closes: bool,
}

struct Piece {
    run: Run,
    mark: Option<Mark>,
    /// Where the piece is in the text that was read, if it shows just what is there.
    source: Option<usize>,
}

fn mark_at(text: &str, at: usize) -> Option<Mark> {
    let sign = text[at..].chars().next()?;
    let after_run = text[at..].trim_start_matches(sign);
    let count = text.len() - at - after_run.len();
    if matches!(sign, '~' | '=') && count != 2 {
        return None;
    }
    let before = text[..at].chars().next_back();
    let after = after_run.chars().next();
    let is_blank = |c: Option<char>| c.is_none_or(char::is_whitespace);
    let is_sign = |c: Option<char>| c.is_some_and(|c| !c.is_alphanumeric() && !c.is_whitespace());
    let starts = !is_blank(after) && (!is_sign(after) || is_blank(before) || is_sign(before));
    let ends = !is_blank(before) && (!is_sign(before) || is_blank(after) || is_sign(after));
    // An underscore inside a word is only that.
    let in_words = sign != '_';
    Some(Mark {
        sign,
        count,
        left: count,
        opens: starts && (in_words || !ends || is_sign(before)),
        closes: ends && (in_words || !starts || is_sign(after)),
    })
}

/// Gives the text between marks that belong together its look, as CommonMark pairs them.
fn apply_marks(pieces: &mut [Piece]) {
    // Up to where nothing pairs with marks of a kind, so that no two look through the same pieces.
    let mut tried: HashMap<(char, bool, usize), usize> = HashMap::new();
    let mut at = 0;
    while at < pieces.len() {
        let Some(close) = pieces[at].mark.filter(|mark| mark.closes && mark.left > 0) else {
            at += 1;
            continue;
        };
        let pairs = |open: Mark| {
            let is_odd = (open.closes || close.opens)
                && (open.count + close.count).is_multiple_of(3)
                && !(open.count.is_multiple_of(3) && close.count.is_multiple_of(3));
            open.sign == close.sign && open.opens && open.left > 0 && !is_odd
        };
        let kind = (close.sign, close.opens, close.count % 3);
        let start = (tried.get(&kind).copied().unwrap_or(0)..at)
            .rev()
            .find(|start| pieces[*start].mark.is_some_and(pairs));
        let Some(start) = start else {
            tried.insert(kind, at);
            at += 1;
            continue;
        };
        let open_left = pieces[start].mark.map_or(0, |mark| mark.left);
        let used = open_left.min(close.left).min(2);
        for piece in &mut pieces[start + 1..at] {
            match close.sign {
                '~' => piece.run.strike = true,
                '=' => piece.run.highlight = true,
                _ if used == 2 => piece.run.bold = true,
                _ => piece.run.italic = true,
            }
            // What is between them pairs with nothing outside.
            if let Some(mark) = &mut piece.mark {
                mark.opens = false;
                mark.closes = false;
            }
        }
        for end in [start, at] {
            if let Some(mark) = &mut pieces[end].mark {
                mark.left -= used;
            }
        }
    }
    for piece in pieces {
        if let Some(mark) = piece.mark {
            piece.run.text = String::from(mark.sign).repeat(mark.left);
        }
    }
}

/// The length of a bare web address a text starts with.
fn web_address(text: &str) -> Option<usize> {
    let scheme = ["https://", "http://"]
        .iter()
        .find(|scheme| text.starts_with(**scheme))?;
    let end = text
        .find(|c: char| c.is_whitespace() || matches!(c, '<' | '>' | '|' | '"'))
        .unwrap_or(text.len());
    let mut address = &text[..end];
    // The signs of the sentence around it do not belong to it.
    while address.ends_with([
        '.', ',', ':', ';', '!', '?', '*', '_', '~', '=', '\'', ')', ']',
    ]) && !(address.ends_with(')')
        && address.matches(')').count() <= address.matches('(').count())
    {
        address = &address[..address.len() - 1];
    }
    (address.len() > scheme.len()).then_some(address.len())
}

/// A link a text starts with: how long it is and what it shows.
///
/// `depth` is how many links it is in, of which nobody writes many.
fn link_at(text: &str, links: &Links, depth: usize) -> Option<(usize, Vec<Run>)> {
    if let Some(rest) = text.strip_prefix("[[") {
        let (inner, _) = rest.split_once("]]")?;
        let (target, label) = inner.split_once('|').unwrap_or((inner, ""));
        let (target, label) = (target.trim(), label.trim());
        let mut run = Run::plain(if label.is_empty() { target } else { label });
        run.link = Some(target.to_owned());
        return (!inner.trim().is_empty()).then(|| (inner.len() + 4, vec![run]));
    }
    if let Some(rest) = text.strip_prefix('<') {
        let (inner, _) = rest.split_once('>')?;
        let is_mail = inner.contains('@') && !inner.contains([':', '/']);
        let is_address = inner.contains("://") || inner.starts_with("mailto:") || is_mail;
        let mut run = Run::plain(inner);
        run.link = Some(if is_mail {
            format!("mailto:{inner}")
        } else {
            inner.to_owned()
        });
        let is_link = is_address && !inner.contains(char::is_whitespace);
        return is_link.then(|| (inner.len() + 2, vec![run]));
    }
    let inner = text.strip_prefix('[').filter(|_| depth < 4)?;
    let label = &inner[..closing_bracket(inner)?];
    if label.starts_with('^') {
        return None;
    }
    let after = &inner[label.len() + 1..];
    let (address, target_length) = target_at(after).or_else(|| {
        let name = after
            .strip_prefix('[')
            .and_then(|rest| rest.split_once(']'))
            .map(|(name, _)| name)
            .filter(|name| !name.starts_with('^'));
        let length = name.map_or(0, |name| name.len() + 2);
        let name = name.filter(|name| !name.trim().is_empty()).unwrap_or(label);
        Some((links.get(&definition_name(name))?.clone(), length))
    })?;
    let mut runs = merged(read_inline(label, links, depth + 1));
    if runs.is_empty() {
        runs.push(Run::plain(address.as_str()));
    }
    for run in &mut runs {
        run.link = Some(address.clone());
    }
    Some((label.len() + 2 + target_length, runs))
}

/// The raised number of the footnote `[^name]` that a text starts with, as in `¹`. The note itself starts with
/// `[^name]:`.
fn footnote_at(text: &str, links: &Links, is_start: bool) -> Option<(usize, Vec<Run>)> {
    let (name, after) = text.strip_prefix('[')?.split_once(']')?;
    let number = name
        .starts_with('^')
        .then(|| links.get(&definition_name(name)))??;
    let raised = number.bytes().map(|digit| match digit {
        b'1' => '¹',
        b'2' => '²',
        b'3' => '³',
        digit => char::from_u32(0x2070 + u32::from(digit - b'0')).unwrap_or('⁰'),
    });
    let is_note = is_start && after.starts_with(':');
    Some((
        name.len() + 2 + usize::from(is_note),
        vec![Run::plain(raised.collect::<String>())],
    ))
}

/// The text of a paragraph, a cell or an item with its looks and links.
fn inline_runs(text: &str, links: &Links) -> Vec<Run> {
    merged(read_inline(text, links, 0))
}

/// Pieces that look the same as one.
fn merged(pieces: Vec<Piece>) -> Vec<Run> {
    let mut runs: Vec<Run> = Vec::new();
    for Piece { run, .. } in pieces {
        match runs.last_mut() {
            _ if run.text.is_empty() => {}
            Some(last) if last.looks_like(&run) => last.text.push_str(&run.text),
            _ => runs.push(run),
        }
    }
    runs
}

fn read_inline(text: &str, links: &Links, depth: usize) -> Vec<Piece> {
    let mut pieces: Vec<Piece> = Vec::new();
    // What is only text, up to `at`.
    let mut plain = String::new();
    let mut at = 0;
    let flush = |plain: &mut String, at: usize, pieces: &mut Vec<Piece>| {
        if !plain.is_empty() {
            pieces.push(Piece {
                source: Some(at - plain.len()),
                run: Run::plain(std::mem::take(plain)),
                mark: None,
            });
        }
    };
    while let Some(c) = text[at..].chars().next() {
        let rest = &text[at..];
        let mut mark = None;
        let found = match c {
            '\\' => {
                let next = rest[1..].chars().next();
                next.filter(char::is_ascii_punctuation)
                    .map(|sign| (2, vec![Run::plain(sign)]))
            }
            '`' => {
                let Some((length, code)) = code_span(rest) else {
                    let signs = rest.len() - rest.trim_start_matches('`').len();
                    plain.push_str(&rest[..signs]);
                    at += signs;
                    continue;
                };
                let padded = code
                    .strip_prefix(' ')
                    .and_then(|code| code.strip_suffix(' '))
                    .filter(|code| !code.trim().is_empty());
                let mut run = Run::plain(padded.unwrap_or(code));
                run.code = true;
                Some((length, vec![run]))
            }
            '!' => image_at(rest).map(|image| {
                let label = image_label(&image.alt, &image.src);
                (image.length, vec![Run::plain(label)])
            }),
            '[' | '<' => link_at(rest, links, depth).or_else(|| footnote_at(rest, links, at == 0)),
            'h' if !text[..at].ends_with(char::is_alphanumeric) => {
                web_address(rest).map(|length| {
                    let mut run = Run::plain(&rest[..length]);
                    run.link = Some(rest[..length].to_owned());
                    (length, vec![run])
                })
            }
            '*' | '_' | '~' | '=' => {
                mark = mark_at(text, at);
                mark.map(|mark| (mark.count, vec![Run::default()]))
            }
            _ => None,
        };
        let Some((length, runs)) = found else {
            plain.push(c);
            at += c.len_utf8();
            continue;
        };
        flush(&mut plain, at, &mut pieces);
        pieces.extend(runs.into_iter().map(|run| Piece {
            run,
            mark,
            source: None,
        }));
        at += length;
    }
    flush(&mut plain, at, &mut pieces);
    apply_marks(&mut pieces);
    pieces
}

/* ── Blocks ── */

/// A note as the exports read it.
pub(crate) struct Note<'a> {
    /// The properties, when they are shown.
    yaml: Option<&'a str>,
    lines: Vec<Line<'a>>,
    definitions: Vec<Definition>,
    links: Links,
    pub(crate) blocks: Vec<Block>,
}

pub(crate) fn read_note(source: &str, include_frontmatter: bool) -> Note<'_> {
    let bounds = find_frontmatter_bounds(source).filter(|_| include_frontmatter);
    let yaml = bounds.map(|bounds| &source[bounds.yaml_start..bounds.yaml_end]);
    let properties = yaml.map(parse_yaml_properties).unwrap_or_default();
    let lines = read_lines(&source[body_start(source)..]);
    let definitions = definitions(&lines);
    let links = links_of(&lines, &definitions);
    let mut blocks = Vec::new();
    if !properties.is_empty() {
        blocks.push(Block {
            lines: 0..0,
            kind: BlockKind::Properties(properties),
        });
    }
    blocks.extend(read_blocks(&lines, 0, &links, false));
    Note {
        yaml: yaml.filter(|yaml| !yaml.trim().is_empty()),
        lines,
        definitions,
        links,
        blocks,
    }
}

/// Reads the blocks of some lines. `first` is where these start in the note; in a callout text keeps its lines.
fn read_blocks(lines: &[Line<'_>], first: usize, links: &Links, keeps_lines: bool) -> Vec<Block> {
    let mut blocks = Vec::new();
    let mut lists = Lists::default();
    let mut at = 0;
    while at < lines.len() {
        let line = &lines[at];
        let start = at;
        at += 1;
        let text = line.text.trim();
        if line.hidden || line.code.is_none() && link_definition(text).is_some() {
            continue;
        }
        if text.is_empty() {
            lists.in_text = false;
            continue;
        }
        let is_code = line.code.is_some() && !line.is_quote();

        if !is_horizontal_rule(text)
            && let Some(item) = lists.enter_item(&line.text)
        {
            let (mut marker, mut text) = match item.mark {
                b'.' | b')' => (Marker::Number(item.number), item.text),
                _ => (Marker::Bullet, item.text),
            };
            if let Some((checked, rest)) = task_of(text) {
                (marker, text) = (Marker::Task(checked), rest);
            }
            if is_code {
                text = "";
            } else {
                at = text_end(lines, at, &lists);
            }
            let text = joined(text, &lines[start + 1..at], keeps_lines);
            let item = ListItem {
                lines: first + start..first + at,
                depth: lists.levels.len(),
                marker,
                runs: inline_runs(&text, links),
            };
            push_item(&mut blocks, item);
            if is_code {
                at = code_end(lines, start);
                blocks.push(Block {
                    lines: first + start..first + at,
                    kind: read_code(&lines[start..at], first + start),
                });
                lists.in_text = false;
            }
            continue;
        }

        let (indent, _) = indent_of(&line.text);
        lists.leave(indent);
        let kind = if is_code {
            at = code_end(lines, start);
            read_code(&lines[start..at], first + start)
        } else if line.is_quote() {
            at = quote_end(lines, start);
            read_quote(&lines[start..at], first + start, links)
        } else if indent >= lists.column() + 4 {
            let column = lists.column() + 4;
            let is_blank = |line: &Line<'_>| line.text.trim().is_empty();
            at = (start..lines.len())
                .find(|at| !is_blank(&lines[*at]) && indent_of(&lines[*at].text).0 < column)
                .unwrap_or(lines.len());
            while is_blank(&lines[at - 1]) {
                at -= 1;
            }
            let code = lines[start..at].iter().enumerate();
            BlockKind::Code {
                language: String::new(),
                lines: code
                    .map(|(i, line)| (first + start + i, outdented(&line.text, column)))
                    .collect(),
            }
        } else if is_pagebreak_line(text) {
            BlockKind::PageBreak
        } else if let Some((level, text)) = parse_heading_line(text) {
            BlockKind::Heading {
                level,
                runs: inline_runs(text, links),
            }
        } else if is_horizontal_rule(text) {
            BlockKind::Rule
        } else if let Some(image) = whole_image(text) {
            BlockKind::Image {
                src: image.src,
                alt: image.alt,
                width: image.width,
            }
        } else if is_table_at(lines, start) {
            at = (start + 2..lines.len())
                .find(|at| !lines[*at].text.contains('|') || lines[*at].code.is_some())
                .unwrap_or(lines.len());
            read_table(&lines[start..at], first + start, links)
        } else {
            lists.in_text = true;
            at = text_end(lines, at, &lists);
            lists.in_text = false;
            let text = joined(line.text.trim_start(), &lines[start + 1..at], keeps_lines);
            let runs = inline_runs(&text, links);
            if !lists.levels.is_empty() {
                let item = ListItem {
                    lines: first + start..first + at,
                    depth: lists.levels.len(),
                    marker: Marker::None,
                    runs,
                };
                push_item(&mut blocks, item);
                continue;
            }
            BlockKind::Paragraph(runs)
        };
        blocks.push(Block {
            lines: first + start..first + at,
            kind,
        });
    }
    blocks
}

fn push_item(blocks: &mut Vec<Block>, item: ListItem) {
    if let Some(Block {
        lines,
        kind: BlockKind::List(items),
    }) = blocks.last_mut()
    {
        lines.end = item.lines.end;
        items.push(item);
    } else {
        blocks.push(Block {
            lines: item.lines.clone(),
            kind: BlockKind::List(vec![item]),
        });
    }
}

/// Where the text ends that a line before `start` began.
fn text_end(lines: &[Line<'_>], start: usize, lists: &Lists) -> usize {
    let is_other = |at: usize| {
        let line = &lines[at];
        let text = line.text.trim();
        text.is_empty()
            || line.code.is_some()
            || line.is_quote()
            || parse_heading_line(text).is_some()
            || is_horizontal_rule(text)
            || is_pagebreak_line(text)
            || whole_image(text).is_some()
            || is_table_at(lines, at)
            || definition_at(&line.text).is_some_and(|(name, _)| name.starts_with('^'))
            || lists.find_item(&line.text).is_some()
    };
    (start..lines.len())
        .find(|at| !lines[*at].hidden && is_other(*at))
        .unwrap_or(lines.len())
}

/// The lines of a text as one. A line keeps its end after a backslash or two blanks.
fn joined(text: &str, more: &[Line<'_>], keeps_lines: bool) -> String {
    let mut out = text.to_owned();
    for line in more.iter().filter(|line| !line.hidden) {
        let mut breaks = keeps_lines || out.ends_with("  ");
        out.truncate(out.trim_end().len());
        if let Some(rest) = out.strip_suffix('\\') {
            out.truncate(rest.len());
            breaks = true;
        }
        out.push(if breaks { '\n' } else { ' ' });
        out.push_str(line.text.trim_start());
    }
    out.truncate(out.trim_end().len());
    out
}

/// A line that is set in by some columns less.
fn outdented(line: &str, columns: usize) -> String {
    if columns == 0 {
        return line.to_owned();
    }
    let (indent, text) = indent_of(line);
    let kept = indent.saturating_sub(columns);
    " ".repeat(kept) + text
}

fn whole_image(text: &str) -> Option<ImageAt> {
    image_at(text).filter(|image| image.length == text.len())
}

fn read_code(lines: &[Line<'_>], first: usize) -> BlockKind {
    let (column, open) = after_marks(&lines[0].text);
    let info = Fence::open(open).map_or("", |(_, info)| info);
    let code = lines.iter().enumerate();
    BlockKind::Code {
        language: info.split_whitespace().next().unwrap_or("").to_owned(),
        lines: code
            .filter(|(_, line)| line.code == Some(CodeLine::Inside))
            .map(|(i, line)| (first + i, outdented(&line.text, column)))
            .collect(),
    }
}

/// Word opens no table with more columns.
pub(crate) const MOST_COLUMNS: usize = 63;

fn is_table_at(lines: &[Line<'_>], at: usize) -> bool {
    let head = &lines[at].text;
    let marks = lines
        .get(at + 1)
        .filter(|next| head.contains('|') && next.code.is_none() && is_table_separator(&next.text));
    marks.is_some_and(|marks| {
        let count = split_table_row(head).len();
        count == split_table_row(&marks.text).len() && count <= MOST_COLUMNS
    })
}

fn read_table(lines: &[Line<'_>], first: usize, links: &Links) -> BlockKind {
    let cells = |line: &str| -> Vec<Vec<Run>> {
        let cells = split_table_row(line);
        cells.iter().map(|cell| inline_runs(cell, links)).collect()
    };
    let head = cells(&lines[0].text);
    let marks = split_table_row(&lines[1].text);
    let align = |column: usize| {
        let mark = marks.get(column).map_or("", String::as_str);
        match (mark.starts_with(':'), mark.ends_with(':')) {
            (true, true) => Align::Center,
            (false, true) => Align::Right,
            _ => Align::Left,
        }
    };
    let aligns = (0..head.len()).map(align).collect();
    let rows = lines.iter().enumerate().skip(2);
    let rows = rows.filter(|(_, line)| !line.hidden).map(|(i, line)| {
        let mut cells = cells(&line.text);
        cells.resize(head.len(), Vec::new());
        TableRow {
            line: first + i,
            cells,
        }
    });
    BlockKind::Table {
        rows: rows.collect(),
        head,
        aligns,
    }
}

fn read_quote(lines: &[Line<'_>], first: usize, links: &Links) -> BlockKind {
    let inner: Vec<Line<'_>> = lines.iter().map(Line::in_quote).collect();
    let Some((kind, _, title)) = parse_callout_header(lines[0].text.trim_start()) else {
        return BlockKind::Quote(flat_items(read_blocks(&inner, first, links, false)));
    };
    BlockKind::Callout {
        tone: callout_tone(kind),
        title: if title.is_empty() {
            vec![Run::plain(callout_default_label(kind))]
        } else {
            inline_runs(title, links)
        },
        body: flat_items(read_blocks(&inner[1..], first + 1, links, true)),
    }
}

/// The blocks in a quote as lines of text, which keep their looks but not their frames.
fn flat_items(blocks: Vec<Block>) -> Vec<ListItem> {
    let bold = |mut runs: Vec<Run>| {
        runs.iter_mut().for_each(|run| run.bold = true);
        runs
    };
    let row = |cells: Vec<Vec<Run>>| cells.join(&Run::plain(" | "));
    let mut items: Vec<ListItem> = Vec::new();
    let mut end = blocks.first().map_or(0, |block| block.lines.start);
    for Block { lines, kind } in blocks {
        let text = |line: usize, runs| ListItem {
            lines: line..line + 1,
            depth: 0,
            marker: Marker::None,
            runs,
        };
        // An empty line between them stays one.
        if lines.start > end {
            items.push(text(end, Vec::new()));
        }
        end = lines.end;
        match kind {
            BlockKind::Properties(_) | BlockKind::Rule | BlockKind::PageBreak => {}
            BlockKind::Heading { runs, .. } => items.push(text(lines.start, bold(runs))),
            BlockKind::Paragraph(runs) => items.push(ListItem {
                lines: lines.clone(),
                ..text(lines.start, runs)
            }),
            BlockKind::Quote(body) | BlockKind::List(body) => items.extend(body),
            BlockKind::Callout { title, body, .. } => {
                items.push(text(lines.start, bold(title)));
                items.extend(body);
            }
            BlockKind::Code { lines, .. } => items.extend(lines.into_iter().map(|(line, code)| {
                let mut run = Run::plain(code);
                run.code = true;
                text(line, vec![run])
            })),
            BlockKind::Table { head, rows, .. } => {
                items.push(text(lines.start, bold(row(head))));
                items.extend(
                    rows.into_iter()
                        .map(|line| text(line.line, row(line.cells))),
                );
            }
            BlockKind::Image { src, alt, .. } => {
                items.push(text(lines.start, vec![Run::plain(image_label(&alt, &src))]));
            }
        }
    }
    items
}

/// What stands for an image that cannot be shown.
pub(crate) fn image_label(alt: &str, src: &str) -> String {
    format!("[Image: {}]", if alt.is_empty() { src } else { alt })
}

/* ── A4 pages ── */

/// Where a page starts: at a line of the note, and after some characters of the text there, not counting blanks.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Place {
    pub(crate) line: usize,
    pub(crate) chars: usize,
}

/// A paragraph, an item or a line of a quote as it is written.
struct TextAt<'a> {
    lines: Range<usize>,
    /// What stands before the text in its first line, and the marks of the quotes it is in.
    before: &'a str,
    quotes: String,
    text: String,
}

impl Note<'_> {
    /// The Markdown of each page, for Reading view to show the pages as the PDF has them.
    pub(crate) fn sheets(&self, starts: &[Place]) -> Vec<String> {
        let mut numbers = HashMap::new();
        for block in &self.blocks {
            if let BlockKind::List(items) = &block.kind {
                for item in items {
                    if let Marker::Number(number) = item.marker {
                        numbers.insert(item.lines.start, (item.depth, number));
                    }
                }
            }
        }
        let end = Place {
            line: self.lines.len(),
            chars: 0,
        };
        let named = by_name(&self.definitions);
        let mut last_cut = None;
        let pages = starts.iter().enumerate().map(|(i, start)| {
            let next = starts.get(i + 1).unwrap_or(&end);
            let mut sheet = self.sheet(*start, *next, &numbers, &mut last_cut);
            let missing =
                missing_definitions(&sheet, &(start.line..next.line), &self.lines, &named);
            sheet.push_str(&missing);
            match self.yaml {
                Some(yaml) if i == 0 => format!("---\n{yaml}\n---\n\n{sheet}"),
                _ => sheet,
            }
        });
        pages.collect()
    }

    /// The first block that a line is in.
    fn block_at(&self, line: usize) -> Option<&Block> {
        let at = self.blocks.partition_point(|block| block.lines.end <= line);
        self.blocks
            .get(at)
            .filter(|block| block.lines.contains(&line))
    }

    /// The text at a line and where it can be cut. The last one is kept: a long text goes over many pages.
    fn cut_at<'a, 'c>(&'a self, line: usize, last: &'c mut Option<CutText<'a>>) -> &'c CutText<'a> {
        let known = last.take().filter(|cut| cut.line == line);
        last.insert(known.unwrap_or_else(|| {
            let text = self.text_at(line);
            let places = cuts_in(&text.text, &self.links);
            CutText { line, text, places }
        }))
    }

    fn sheet<'a>(
        &'a self,
        start: Place,
        end: Place,
        numbers: &HashMap<usize, (usize, u32)>,
        last_cut: &mut Option<CutText<'a>>,
    ) -> String {
        let mut out: Vec<String> = Vec::new();
        let mut at = start.line;
        let mut column = self.lines.get(at).map_or(0, |line| indent_of(&line.text).0);
        let cut_by = |place: Place| {
            self.block_at(place.line)
                .filter(|block| block.lines.start < place.line || place.chars > 0)
        };

        // What the page before began goes on with the same head.
        if let Some(block) = cut_by(start) {
            let head = &self.lines[block.lines.start];
            match block.kind {
                BlockKind::Code { .. } if head.code.is_some() => {
                    let (fence_column, fence) = after_marks(&head.text);
                    column = fence_column;
                    out.push(fence.to_owned());
                }
                BlockKind::Callout { .. } => out.push(outdented(&head.text, column)),
                BlockKind::Table { .. } => {
                    let marks = &self.lines[block.lines.start + 1];
                    out.extend([head, marks].map(|line| outdented(&line.text, column)));
                }
                _ => {}
            }
        }
        if start.chars > 0 {
            let cut = self.cut_at(start.line, last_cut);
            let text = &cut.text;
            let from = cut.after(start.chars);
            let to = if end.line == start.line {
                cut.after(end.chars)
            } else {
                text.text.len()
            };
            out.push(text.quoted(text.text[from..to].trim()));
            at = text.lines.end;
            let goes_on = |line: &Line<'_>| !line.text.trim().is_empty();
            if text.quotes.is_empty() && self.lines.get(at).is_some_and(goes_on) {
                out.push(String::new());
            }
            column = self.lines.get(at).map_or(0, |line| indent_of(&line.text).0);
        }

        let mut numbered = HashSet::new();
        while at < end.line {
            let line = &self.lines[at];
            let text = line.text.trim();
            let number = numbers
                .get(&at)
                .filter(|(depth, _)| numbered.insert(*depth));
            at += 1;
            if line.hidden || line.code.is_none() && is_pagebreak_line(text) {
                continue;
            }
            if line.code.is_none() && !text.is_empty() && !line.text.starts_with([' ', '\t']) {
                column = 0;
            }
            let mut shown = outdented(&line.text, column);
            if let Some((_, number)) = number {
                let digits = shown.len() - shown.trim_start().len();
                let mark = digits
                    + shown[digits..]
                        .bytes()
                        .take_while(u8::is_ascii_digit)
                        .count();
                shown.replace_range(digits..mark, &number.to_string());
            }
            // At the top of a page `---` would start its properties.
            if out.is_empty() && line.code.is_none() && is_horizontal_rule(text) {
                "***".clone_into(&mut shown);
            }
            out.push(shown);
        }

        if end.chars > 0 && at <= end.line {
            let cut = self.cut_at(end.line, last_cut);
            let text = &cut.text;
            let shown = text.quoted(text.text[..cut.after(end.chars)].trim_end());
            let shown = format!("{}{}", text.before, &shown[text.quotes.len()..]);
            out.push(outdented(&shown, column));
        }
        if let Some(block) = cut_by(end)
            && let Some((fence, _)) =
                Fence::open(after_marks(&self.lines[block.lines.start].text).1)
        {
            out.push(String::from(fence.sign).repeat(fence.count));
        }
        out.join("\n").trim_matches('\n').to_owned()
    }

    fn text_at(&self, line: usize) -> TextAt<'_> {
        let lines = self.block_at(line).and_then(|block| match &block.kind {
            BlockKind::Paragraph(_) => Some(block.lines.clone()),
            BlockKind::Quote(items)
            | BlockKind::Callout { body: items, .. }
            | BlockKind::List(items) => {
                let at = items.partition_point(|item| item.lines.end <= line);
                let item = items.get(at).filter(|item| item.lines.contains(&line));
                item.map(|item| item.lines.clone())
            }
            _ => None,
        });
        let lines = lines.unwrap_or(line..line + 1);
        let first = &*self.lines[lines.start].text;
        let (quotes, unmarked) = unquoted(first, usize::MAX);
        let (_, mut text) = after_marks(unmarked);
        if let Some((_, rest)) = task_of(text).filter(|_| list_item(unmarked).is_some()) {
            text = rest;
        }
        let before = &first[..first.len() - text.len()];
        let mut all = text.to_owned();
        for line in self.lines[lines.start + 1..lines.end]
            .iter()
            .filter(|line| !line.hidden)
        {
            all.push('\n');
            all.push_str(unquoted(&line.text, usize::MAX).1.trim_start());
        }
        TextAt {
            lines,
            before,
            quotes: "> ".repeat(quotes),
            text: all,
        }
    }
}

impl TextAt<'_> {
    /// A part of the text with the marks of its quotes.
    fn quoted(&self, part: &str) -> String {
        let quotes = &self.quotes;
        format!("{quotes}{}", part.replace('\n', &format!("\n{quotes}")))
    }
}

/// The text at a line of a note, and where it can be cut.
struct CutText<'a> {
    line: usize,
    text: TextAt<'a>,
    /// The places, each after the characters that are shown before it, not counting blanks.
    places: Vec<(usize, usize)>,
}

impl CutText<'_> {
    /// Where the text goes on after at least so many characters.
    fn after(&self, chars: usize) -> usize {
        let at = self.places.partition_point(|(count, _)| *count < chars);
        let place = self.places.get(at);
        place.map_or(self.text.text.len(), |(_, byte)| *byte)
    }
}

/// Where a text can be cut without tearing a word, a look or a link, each with the characters shown before it.
fn cuts_in(text: &str, links: &Links) -> Vec<(usize, usize)> {
    let mut places = Vec::new();
    let mut count = 0;
    let mut before = ' ';
    for piece in read_inline(text, links, 0) {
        let source = piece
            .source
            .filter(|_| piece.run.looks_like(&Run::default()));
        for (at, c) in piece.run.text.char_indices() {
            let is_end = c.is_whitespace() || breaks_anywhere(c) || breaks_anywhere(before);
            if let Some(source) = source.filter(|_| is_end) {
                places.push((count, source + at));
            }
            count += usize::from(!c.is_whitespace());
            before = c;
        }
    }
    places
}

/* ── What the views ask for ── */

fn body_start(source: &str) -> usize {
    let without_properties = if source.starts_with('\u{FEFF}') { 3 } else { 0 };
    find_frontmatter_bounds(source).map_or(without_properties, |bounds| bounds.body_start)
}

fn raw_frontmatter_yaml_of(source: &str) -> Option<String> {
    find_frontmatter_bounds(source).map(|b| source[b.yaml_start..b.yaml_end].to_owned())
}

fn compute_document_stats_str(source: &str) -> NativeDocumentStats {
    if source.is_empty() {
        return NativeDocumentStats {
            words: 0,
            characters: 0,
            lines: 0,
            reading_minutes: 1,
        };
    }
    let body = &source[body_start(source)..];
    let mut words = 0u32;
    let mut in_word = false;
    let mut utf16_chars = 0u32;

    if body.is_ascii() {
        utf16_chars = body.len() as u32;
        for &b in body.as_bytes() {
            if b.is_ascii_whitespace() {
                in_word = false;
            } else if !in_word {
                in_word = true;
                words += 1;
            }
        }
    } else {
        for ch in body.chars() {
            utf16_chars += ch.len_utf16() as u32;
            if ch.is_whitespace() {
                in_word = false;
            } else if !in_word {
                in_word = true;
                words += 1;
            }
        }
    }

    let lines = (source.as_bytes().iter().filter(|&&b| b == b'\n').count() + 1) as u32;
    let reading_minutes = words.div_ceil(220).max(1);

    NativeDocumentStats {
        words,
        characters: utf16_chars,
        lines,
        reading_minutes,
    }
}

/// The note with the checkbox ticked or cleared that was pressed. `None` if it is not certain which one that is.
fn toggle_task_in(markdown: &str, press: &NativeTaskPress) -> Option<String> {
    let start = body_start(markdown);
    let lines = read_lines(&markdown[start..]);
    let at = start + pressed_box(&lines, press)?;
    let is_checked = markdown.as_bytes()[at] != b' ';
    let sign = if press.checked { 'x' } else { ' ' };
    (is_checked != press.checked)
        .then(|| format!("{}{sign}{}", &markdown[..at], &markdown[at + 1..]))
}

/// The byte of the checkbox that was pressed.
///
/// The view reads the note with a parser of its own, which does not always see the same checkboxes. So they are told by
/// their texts, and by their order only where the view has the same ones.
fn pressed_box(lines: &[Line<'_>], press: &NativeTaskPress) -> Option<usize> {
    let shown: Vec<String> = press.shown.iter().map(|text| letters_of(text)).collect();
    let index = press.index as usize;
    let wanted = shown.get(index)?;
    let definitions = definitions(lines);
    let links = links_of(lines, &definitions);
    let mut footnotes = definitions.iter().filter(|one| one.address.is_none());
    let end = press.end_line.map_or(lines.len(), |end| end as usize);
    let section = press.first_line as usize..end.min(lines.len());

    // Every line that looks like a checkbox with this text counts, also in code and HTML.
    let same = |text: &&String| *text == wanted;
    let count = shown.iter().filter(same).count();
    let nth = shown[..index].iter().filter(same).count();
    let look_alikes = |lines_in: Range<usize>| -> Vec<usize> {
        lines_in
            .filter_map(|line| seeming_box(lines, line, wanted, &links))
            .collect()
    };
    if !wanted.is_empty() {
        let found = look_alikes(section.clone());
        // Footnotes stand behind the text in a view, so the order can be another.
        if found.len() > count || count > 1 && footnotes.next().is_some() {
            return None;
        }
        if found.len() == count {
            return Some(found[nth]);
        }
    }

    let mut boxes = task_boxes(lines);
    boxes.retain(|one| section.contains(&one.lines.start));
    let own: Vec<String> = boxes.iter().map(|one| one.letters(lines, &links)).collect();
    let known: HashSet<&String> = own.iter().collect();
    let seen: HashSet<&String> = shown.iter().collect();
    let fits = |at: usize| {
        let (own, shown) = (&own[at], &shown[at]);
        // A formula or a tag shows less than is written.
        let written = lines[boxes[at].lines.clone()].iter();
        let mut written = written.flat_map(|line| line.text.chars());
        let is_read_otherwise = !seen.contains(own)
            && !known.contains(shown)
            && shown.chars().all(|c| written.any(|other| other == c));
        own == shown || is_read_otherwise
    };
    if own.len() == shown.len() && (0..own.len()).all(fits) {
        return Some(boxes[index].at);
    }
    // One in a footnote can be from elsewhere in the note.
    let found = look_alikes(0..lines.len());
    (found.len() == 1 && count == 1 && !wanted.is_empty()).then(|| found[0])
}

/// The byte of the sign if a line looks like a checkbox with a text, given as its letters.
fn seeming_box(lines: &[Line<'_>], at: usize, wanted: &str, links: &Links) -> Option<usize> {
    let line = &lines[at];
    let (_, quoted) = unquoted(&line.text, usize::MAX);
    let note = quoted.trim_start().strip_prefix("[^");
    let quoted = note
        .and_then(|note| note.split_once("]:"))
        .map_or(quoted, |(_, note)| note);
    let (_, text) = after_marks(quoted);
    let is_item = text.len() < quoted.trim_start().len();
    let (_, first) = task_of(text).filter(|_| is_item)?;
    let letters = |text: &str| -> String {
        let runs = inline_runs(text, links);
        runs.iter().map(|run| letters_of(&run.text)).collect()
    };
    if !wanted.starts_with(&letters(first)) {
        return None;
    }
    // The text goes on in the next lines, though not always as far as it seems.
    let mut whole = first.to_owned();
    let below = lines[at + 1..].iter();
    for line in below.take_while(|line| !line.text.trim().is_empty()) {
        if letters_of(&whole).len() >= wanted.len() * 2 + 100 {
            break;
        }
        whole.push(' ');
        whole.push_str(unquoted(&line.text, usize::MAX).1.trim_start());
    }
    letters(&whole)
        .starts_with(wanted)
        .then(|| line.source_byte(line.text.len() - text.len() + 1))
}

/// The heading a line is, if it starts at its very left as the outline wants it.
fn heading_at<'a>(line: &'a Line<'_>) -> Option<(u32, &'a str)> {
    let is_text = line.code.is_none() && !line.hidden && !line.in_comment;
    parse_heading_line(&line.text).filter(|_| is_text)
}

fn headings_of(markdown: &str) -> Vec<NativeHeading> {
    let (before, body) = markdown.split_at(body_start(markdown));
    let first = before.matches('\n').count() + 1;
    let lines = read_lines(body);
    let headings = lines.iter().enumerate().filter_map(|(at, line)| {
        let (level, text) = heading_at(line)?;
        Some(NativeHeading {
            level,
            text: text.to_owned(),
            line: (first + at) as u32,
        })
    });
    headings.collect()
}

/// Divides a note at headings into sections that Reading view can show one by one.
fn reading_chunks_of(source: &str, target_chunk_chars: u32) -> Vec<NativeReadingChunk> {
    let target = target_chunk_chars.max(200) as usize;
    let has_frontmatter = find_frontmatter_bounds(source).is_some();
    let body_start = body_start(source);
    let lines = read_lines(&source[body_start..]);
    let definitions = definitions(&lines);

    // The first line and byte of each section.
    let mut starts = vec![(0, 0)];
    let named = by_name(&definitions);
    for (at, line) in lines.iter().enumerate() {
        let start = body_start + line.start;
        let is_full = starts
            .last()
            .is_some_and(|(_, last)| start - last >= target);
        if is_full && heading_at(line).is_some() {
            starts.push((at, start));
        }
    }
    let ends = starts[1..]
        .iter()
        .copied()
        .map(|(line, byte)| (line, byte - 1));
    let ends = ends.chain([(lines.len(), source.len())]);
    let sections = starts.iter().zip(ends).enumerate();
    let chunks = sections.map(|(at, (&(first, start), (end, stop)))| {
        let mut markdown = source[start..stop].to_owned();
        // Behind code that never ends they would be code too.
        let is_open = matches!(lines[end - 1].code, Some(CodeLine::Open | CodeLine::Inside));
        if !is_open {
            let missing = missing_definitions(&markdown, &(first..end), &lines, &named);
            markdown.push_str(&missing);
        }
        NativeReadingChunk {
            key: format!("sec-{at}"),
            markdown,
            first_line: first as u32,
            end_line: end as u32,
            has_frontmatter: at == 0 && has_frontmatter,
        }
    });
    chunks.collect()
}

/// Writes lines with Obsidian's callouts and page breaks as the blocks that Reading view knows.
fn push_preview(lines: &[Line<'_>], out: &mut String) {
    let mut at = 0;
    while at < lines.len() {
        let start = at;
        let line = &lines[start];
        at += 1;
        if line.hidden {
            continue;
        }
        if line.code.is_some() && !line.is_quote() {
            at = code_end(lines, start);
        } else if line.is_quote() {
            at = quote_end(lines, start);
            if let Some((kind, fold, title)) = parse_callout_header(line.text.trim_start()) {
                let label = if title.is_empty() {
                    callout_default_label(kind)
                } else {
                    title.replace(['[', ']'], "")
                };
                let kind = kind.to_ascii_lowercase();
                let fold = fold.map_or(String::new(), |fold| format!(" fold={fold}"));
                out.push_str(&format!(":::callout[{label}]{{type={kind}{fold}}}\n"));
                let inner: Vec<Line<'_>> =
                    lines[start + 1..at].iter().map(Line::in_quote).collect();
                push_preview(&inner, out);
                out.push_str(":::\n");
                continue;
            }
        } else if is_pagebreak_line(line.text.trim()) {
            out.push_str(":::pagebreak\n:::\n");
            continue;
        }
        for line in lines[start..at].iter().filter(|line| !line.hidden) {
            out.push_str(&line.text);
            out.push('\n');
        }
    }
}

/// A note kept in Rust, with what the views ask for worked out once.
#[class]
pub struct MarkdownDoc {
    source: Arc<String>,
    format: NativeTextFormat,
    stats_cache: Option<NativeDocumentStats>,
    raw_yaml_cache: Option<Option<String>>,
    chunks_cache: Option<(u32, Vec<NativeReadingChunk>)>,
    /// The Markdown on each A4 page, and how these were laid out.
    sheets_cache: Option<(NativeExportOptions, Vec<String>)>,
    headings_cache: Option<Vec<NativeHeading>>,
}

impl MarkdownDoc {
    fn clear_caches(&mut self) {
        self.stats_cache = None;
        self.raw_yaml_cache = None;
        self.chunks_cache = None;
        self.sheets_cache = None;
        self.headings_cache = None;
    }

    fn ensure_chunks(&mut self, target_chunk_chars: u32) -> &[NativeReadingChunk] {
        let need_build = !matches!(self.chunks_cache, Some((t, _)) if t == target_chunk_chars);
        if need_build {
            let chunks = reading_chunks_of(&self.source, target_chunk_chars);
            self.chunks_cache = Some((target_chunk_chars, chunks));
        }
        &self.chunks_cache.as_ref().unwrap().1
    }
}

#[class]
impl MarkdownDoc {
    /// Creates a cached native Markdown document from raw UTF-8 text.
    pub fn new(source: String) -> Self {
        Self {
            source: Arc::new(source),
            format: NativeTextFormat::default(),
            stats_cache: None,
            raw_yaml_cache: None,
            chunks_cache: None,
            sheets_cache: None,
            headings_cache: None,
        }
    }

    /// Reads a Markdown/MDX file from disk and precomputes stats, frontmatter, and (if >12 KB) Reading chunks.
    pub fn from_file(file_path: String) -> Result<Self, String> {
        let (text, format) = read_text_file(&file_path)
            .map_err(|err| format!("Failed to read Markdown file `{file_path}`: {err}"))?;
        let mut doc = Self::new(if text.contains("\r\n") {
            text.replace("\r\n", "\n")
        } else {
            text
        });
        doc.format = format;
        doc.stats();
        doc.raw_frontmatter_yaml();
        if doc.source.len() > 12_000 {
            doc.ensure_chunks(3200);
        }
        Ok(doc)
    }

    /// Reads a Markdown/MDX file and precomputes initial caches on a background OS thread (0 ms UI stall).
    pub async fn from_file_async(file_path: String) -> Result<Self, String> {
        blocking(move || Self::from_file(file_path))
            .await
            .map_err(|err| format!("Background Markdown load failed: {err}"))?
    }

    /// How the file it was read from is stored (its encoding, byte order mark and line endings).
    pub fn format(&self) -> NativeTextFormat {
        self.format.clone()
    }

    /// UTF-8 byte length of the Markdown document.
    #[getter]
    pub fn len(&self) -> u32 {
        self.source.len() as u32
    }

    /// Whether the Markdown document is empty.
    #[getter]
    pub fn is_empty(&self) -> bool {
        self.source.is_empty()
    }

    /// Returns a copy of the full Markdown source string when editing in Live/Source mode.
    pub fn source(&self) -> String {
        (*self.source).clone()
    }

    /// Updates the owned source text if changed, invalidating cached derived views. Returns `true` if modified.
    pub fn set_source(&mut self, next: String) -> bool {
        if *self.source == next {
            return false;
        }
        self.source = Arc::new(next);
        self.clear_caches();
        true
    }

    /// Returns cached word/character/line/reading-time statistics (O(1) on cache hit).
    pub fn stats(&mut self) -> NativeDocumentStats {
        if let Some(ref cached) = self.stats_cache {
            return cached.clone();
        }
        let computed = compute_document_stats_str(&self.source);
        self.stats_cache = Some(computed.clone());
        computed
    }

    /// Returns cached raw YAML frontmatter slice or `null` (O(1) on cache hit).
    pub fn raw_frontmatter_yaml(&mut self) -> Option<String> {
        if let Some(ref cached) = self.raw_yaml_cache {
            return cached.clone();
        }
        let computed = raw_frontmatter_yaml_of(&self.source);
        self.raw_yaml_cache = Some(computed.clone());
        computed
    }

    /// Returns cached document heading outline (O(1) on cache hit).
    pub fn headings(&mut self) -> Vec<NativeHeading> {
        let source = &self.source;
        let headings = self
            .headings_cache
            .get_or_insert_with(|| headings_of(source));
        headings.clone()
    }

    /// Returns the count of virtualizable Reading View section chunks without marshaling strings to QuickJS.
    pub fn reading_chunk_count(&mut self, target_chunk_chars: u32) -> u32 {
        self.ensure_chunks(target_chunk_chars).len() as u32
    }

    /// Returns a single Reading View section chunk by index (used by virtualized `<List>`).
    pub fn reading_chunk_at(
        &mut self,
        target_chunk_chars: u32,
        index: u32,
    ) -> Option<NativeReadingChunk> {
        self.ensure_chunks(target_chunk_chars)
            .get(index as usize)
            .cloned()
    }

    /// Lays the note out on A4 pages as its PDF has them, and gives their number.
    pub fn lay_out_a4(&mut self, options: NativeExportOptions) -> u32 {
        let known = self.sheets_cache.take().filter(|(own, _)| *own == options);
        let sheets = known.map_or_else(
            || crate::export::sheets_of_note(&self.source, &options),
            |(_, sheets)| sheets,
        );
        let count = sheets.len() as u32;
        self.sheets_cache = Some((options, sheets));
        count
    }

    /// The Markdown of one of the pages that `layOutA4` made.
    pub fn a4_page_at(&self, index: u32) -> Option<String> {
        let (_, sheets) = self.sheets_cache.as_ref()?;
        sheets.get(index as usize).cloned()
    }

    /// Ticks or clears the checkbox that was pressed. False if nothing changed, as it is not certain which one that is.
    pub fn toggle_task(&mut self, press: NativeTaskPress) -> bool {
        if let Some(updated) = toggle_task_in(&self.source, &press) {
            self.source = Arc::new(updated);
            self.clear_caches();
            true
        } else {
            false
        }
    }

    /// Writes this Markdown document directly to disk on a background OS thread (lifts 8 MiB JS limit),
    /// stored as `format` says (UTF-8 with `\n` line endings when left out).
    pub async fn save_to_file_async(
        this: Instance<Self>,
        file_path: String,
        format: Option<NativeTextFormat>,
    ) -> Result<u64, String> {
        let src = this.with(|doc| Arc::clone(&doc.source));
        blocking(move || write_text_file(&file_path, &src, &format.unwrap_or_default()))
            .await
            .map_err(|err| format!("Background Markdown save failed: {err}"))?
    }

    /// Writes the note as a PDF, on a thread of its own.
    pub async fn export_pdf_to_file_async(
        this: Instance<Self>,
        out_path: String,
        options: NativeExportOptions,
    ) -> Result<NativePrintResult, String> {
        let source = this.with(|doc| Arc::clone(&doc.source));
        blocking(move || crate::export::export_note_pdf(&source, &options, &out_path))
            .await
            .map_err(|err| format!("Background Markdown PDF export failed: {err}"))?
    }

    /// Writes the note as a Word document, on a thread of its own. Gives the size of the file in bytes.
    pub async fn export_docx_to_file_async(
        this: Instance<Self>,
        out_path: String,
        options: NativeExportOptions,
    ) -> Result<u64, String> {
        let source = this.with(|doc| Arc::clone(&doc.source));
        blocking(move || crate::export::export_note_docx(&source, &options, &out_path))
            .await
            .map_err(|err| format!("Background Markdown DOCX export failed: {err}"))?
    }
}

/// Native Rust Markdown & Obsidian processing module.
#[module]
pub struct MarkdownNative;

#[module]
impl MarkdownNative {
    /// Computes words, UTF-16 character length, line count, and reading minutes in one pass.
    pub fn compute_document_stats(source: String) -> NativeDocumentStats {
        compute_document_stats_str(&source)
    }

    /// Extracts typed YAML frontmatter properties, raw YAML text, and body.
    pub fn extract_frontmatter(markdown: String) -> NativeExtractedFrontmatter {
        let raw_yaml = raw_frontmatter_yaml_of(&markdown);
        NativeExtractedFrontmatter {
            properties: raw_yaml
                .as_deref()
                .map(parse_yaml_properties)
                .unwrap_or_default(),
            raw_yaml,
            body: markdown[body_start(&markdown)..].to_owned(),
        }
    }

    /// Strips Obsidian `%%comments%%`, converts `> [!type]` callouts to `:::callout` blocks,
    /// and converts explicit page breaks to `:::pagebreak` blocks while preserving code fences.
    pub fn preprocess_obsidian_for_preview(markdown: String) -> String {
        if !["%%", "[!", "pagebreak", "PAGEBREAK"]
            .iter()
            .any(|sign| markdown.contains(sign))
        {
            return markdown;
        }
        let (properties, body) = markdown.split_at(body_start(&markdown));
        let mut out = String::with_capacity(markdown.len() + 128);
        out.push_str(properties);
        push_preview(&read_lines(body), &mut out);
        // Every line got an end, also the last.
        out.pop();
        out
    }

    /// The note with the checkbox ticked or cleared that was pressed, or `null` if it is not certain which one that is.
    pub fn toggle_task_in_markdown(markdown: String, press: NativeTaskPress) -> Option<String> {
        toggle_task_in(&markdown, &press)
    }

    /// YAML with more items in one of its lists, each given as it is to be written. Every line there was stays.
    /// `null` where the list is written in a way that has no place to add to.
    pub fn add_to_yaml_list(yaml: String, key: String, items: Vec<String>) -> Option<String> {
        add_to_yaml_list(&yaml, &key, &items)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn blocks(md: &str) -> Vec<BlockKind> {
        let note = read_note(md, true);
        note.blocks.into_iter().map(|block| block.kind).collect()
    }

    /// Text with its looks as letters: bold, italic, code, strike, highlight, and where it links to.
    fn looks(runs: &[Run]) -> String {
        let shown = runs.iter().map(|run| {
            let marks = [
                (run.bold, 'b'),
                (run.italic, 'i'),
                (run.code, 'c'),
                (run.strike, 's'),
                (run.highlight, 'h'),
            ];
            let marks: String = marks.iter().filter(|(on, _)| *on).map(|(_, c)| c).collect();
            let link = run
                .link
                .as_ref()
                .map(|link| format!(">{link}"))
                .unwrap_or_default();
            if marks.is_empty() && link.is_empty() {
                run.text.clone()
            } else {
                format!("{marks}({}{link})", run.text)
            }
        });
        shown.collect()
    }

    fn inline(text: &str) -> String {
        looks(&inline_runs(text, &Links::new()))
    }

    fn list(md: &str) -> Vec<(usize, Marker, String)> {
        let items = blocks(md).into_iter().filter_map(|block| match block {
            BlockKind::List(items) => Some(items),
            _ => None,
        });
        let items = items.flatten();
        items
            .map(|item| (item.depth, item.marker, looks(&item.runs)))
            .collect()
    }

    fn press(shown: &[&str], index: u32, checked: bool) -> NativeTaskPress {
        NativeTaskPress {
            shown: shown.iter().map(|text| (*text).to_owned()).collect(),
            index,
            checked,
            ..NativeTaskPress::default()
        }
    }

    /// Every line with a checkbox that a press can reach, in the order Reading view counts them.
    fn pressed(md: &str) -> Vec<String> {
        let start = body_start(md);
        let boxes = task_boxes(&read_lines(&md[start..]));
        let changed = boxes.iter().filter_map(|one| {
            let next = [true, false]
                .iter()
                .map(|on| {
                    let sign = if *on { "x" } else { " " };
                    let (before, after) = md.split_at(start + one.at);
                    format!("{before}{sign}{}", &after[1..])
                })
                .find(|next| next != md)?;
            let mut lines = md.lines().zip(next.lines());
            lines
                .find(|(old, new)| old != new)
                .map(|(_, new)| new.trim().to_owned())
        });
        changed.collect()
    }

    #[test]
    fn tables_are_read_however_their_separator_is_written() {
        let table = |md: &str| match blocks(md).remove(0) {
            BlockKind::Table { head, rows, aligns } => {
                let row = |cells: &[Vec<Run>]| -> Vec<String> {
                    cells.iter().map(|cell| looks(cell)).collect()
                };
                let rows: Vec<Vec<String>> = rows.iter().map(|line| row(&line.cells)).collect();
                Some((row(&head), aligns, rows))
            }
            _ => None,
        };
        for md in [
            "| a | b |\n| :-- | -: |\n| 1 | 2 |\n",
            "| a | b |\n|:-|-:|\n| 1 | 2 |\n",
            "| a | b\n| - | -:\n| 1 | 2\n",
            "a | b\n--- | ---:\n1 | 2\n",
        ] {
            let (head, aligns, rows) = table(md).unwrap();
            assert_eq!(head, ["a", "b"], "{md}");
            assert_eq!(aligns, [Align::Left, Align::Right], "{md}");
            assert_eq!(rows, [["1", "2"]], "{md}");
        }
        assert_eq!(table("| a |\n| - |\n| 1 |\n").unwrap().0, ["a"]);
        assert_eq!(table("a | b\n: | -\n"), None);

        // A table can stand right under a text.
        let under_text = blocks("Some text\n| a | b |\n|---|---|\n| **1** | %%no%%2 |\n");
        assert!(matches!(&under_text[0], BlockKind::Paragraph(runs) if looks(runs) == "Some text"));
        let BlockKind::Table { rows, .. } = &under_text[1] else {
            panic!("no table");
        };
        assert_eq!(looks(&rows[0].cells[0]), "b(1)");
        assert_eq!(looks(&rows[0].cells[1]), "2");
    }

    #[test]
    fn computes_stats_frontmatter_callouts_and_tasks() {
        let md = "---\ntitle: Stats\ntags: [one, two]\ncount: 42\nactive: true\n---\n# Title\nHello   world\nSecond line here\n> [!tip]+ Pro Tip\n> Keep it %%hidden%% fast\n\n- [ ] Task 0\n- [x] Task 1\n";
        let fm = MarkdownNative::extract_frontmatter(md.to_owned());
        assert_eq!(fm.properties.len(), 4);
        assert_eq!(fm.properties[0].str_val, "Stats");
        assert_eq!(fm.properties[1].list_val, vec!["one", "two"]);
        assert_eq!(fm.properties[2].num_val, 42.0);
        assert!(fm.properties[3].bool_val);

        let preview = MarkdownNative::preprocess_obsidian_for_preview(fm.body.clone());
        assert!(preview.contains(":::callout[Pro Tip]{type=tip fold=+}"));
        assert!(preview.contains("Keep it  fast"));
        assert!(!preview.contains("hidden"));

        let press = press(&["Task 0", "Task 1"], 0, true);
        let toggled = MarkdownNative::toggle_task_in_markdown(md.to_owned(), press);
        assert!(toggled.unwrap().contains("- [x] Task 0"));

        // The outline jumps to lines of the whole file.
        let headings = headings_of(md);
        assert_eq!(headings.len(), 1);
        assert_eq!((headings[0].line, headings[0].text.as_str()), (7, "Title"));
    }

    #[test]
    fn a_checkbox_press_changes_the_line_that_was_pressed() {
        let md = [
            "~~~",
            "- [ ] in code",
            "~~~",
            "````md",
            "```",
            "- [ ] in longer code",
            "````",
            "%%",
            "- [ ] in a comment",
            "%%",
            "> [!todo] A callout",
            "> - [ ] in a callout",
            "",
            "- [ ]",
            "zeroth",
            "",
            "- [ ]",
            "- no text",
            "# Head",
            "    - [ ] indented code",
            "",
            "1) [ ] first",
            "> - [ ] second",
            "",
            "- %%note%% [ ] third",
            "\t- [x] fourth",
            "",
            "\t- [ ] fifth",
            "* - [ ] sixth",
            "# Head",
            "Text",
            "2. [ ] still text",
        ]
        .join("\n");
        assert_eq!(
            pressed(&md),
            [
                "- [x]",
                "1) [x] first",
                "> - [x] second",
                "- %%note%% [x] third",
                "- [ ] fourth",
                "- [x] fifth",
                "* - [x] sixth"
            ]
        );
        let done = press(&["done"], 0, true);
        assert_eq!(toggle_task_in("---\na: 1\n---\n- [x] done", &done), None);
        assert_eq!(
            toggle_task_in(
                "---\n- [ ] a\n---\n- [ ] done",
                &press(&["a", "done"], 1, true)
            )
            .unwrap(),
            "---\n- [ ] a\n---\n- [x] done"
        );
    }

    #[test]
    fn a_checkbox_is_known_by_its_text_where_a_view_sees_others() {
        for (md, shown, index, ticked) in [
            // The view has a heading, a comment and a text where the note seems to have checkboxes.
            ("- [ ] a\n\t- \n- [ ] b", &["b"][..], 0, Some("- [x] b")),
            ("<!--\n- [ ] x\n-->\n\n- [ ] y", &["y"], 0, Some("- [x] y")),
            ("- [ ]\u{A0}a\n- [ ] b", &["b"], 0, Some("- [x] b")),
            // The text ends where HTML begins.
            ("- [ ] b\n<div>\n- [ ] b", &["b"], 0, None),
            ("- [ ] one\n<div>", &["one"], 0, Some("- [x] one")),
            // Which one of two that say the same is not certain.
            ("<!--\n- [ ] x\n-->\n\n- [ ] x", &["x"], 0, None),
            ("- [ ] x\n- [ ] x", &["x", "x"], 1, Some("- [x] x")),
            // One that the view has and the note does not.
            ("- [ ] a", &["b", "a"], 0, None),
            ("- [ ] a", &["b"], 0, None),
            (
                "- [ ] one **two** [[N|three]]\n  four",
                &["one two three four"],
                0,
                Some("- [x] one **two** [[N|three]]"),
            ),
            // Read differently, but in the same place.
            ("- [ ] $x$\n- [ ] b", &["", "b"], 0, Some("- [x] $x$")),
        ] {
            let next = toggle_task_in(md, &press(shown, index, true));
            let changed = next.as_deref().map(|next| {
                let mut lines = md.lines().zip(next.lines());
                lines.find(|(old, new)| old != new).unwrap().1
            });
            assert_eq!(changed, ticked, "{md}");
        }

        let md = "- [ ] a\n# S\n- [ ] a\n";
        let in_section = NativeTaskPress {
            first_line: 1,
            end_line: Some(3),
            ..press(&["a"], 0, true)
        };
        assert_eq!(
            toggle_task_in(md, &in_section).unwrap(),
            "- [ ] a\n# S\n- [x] a\n"
        );
    }

    #[test]
    fn a_fence_that_is_set_in_too_far_opens_no_code() {
        let texts = |md: &str| -> Vec<bool> {
            let lines = read_lines(md);
            lines.iter().map(|line| line.code.is_none()).collect()
        };
        assert_eq!(texts("    ```\ntext"), [true, true]);
        assert_eq!(texts("   ```\ncode"), [false, false]);
        assert_eq!(
            texts("- a\n\n  - b\n\n    ```\n    code"),
            [true, true, true, true, false, false]
        );
        assert_eq!(texts("- a\n\ntext\n\n    ```\ntext"), [true; 6]);
        assert_eq!(texts("> - a\n>   ```\n> code"), [true, false, false]);
    }

    #[test]
    fn hostile_notes_are_read_without_a_crash() {
        let deep = |count: usize| "> ".repeat(count) + "end";
        let links = "[a ".repeat(3_000) + "x" + &"](u)".repeat(3_000);
        for md in [
            deep(3_000),
            ">".repeat(20_000) + "end",
            links,
            "a* ".repeat(20_000),
            " ".repeat(70_000) + "end",
            format!("- a\n{}end", " ".repeat(70_000)),
            [
                "| a ".repeat(5_000),
                "|-|".to_owned(),
                "| b |\n".repeat(100),
            ]
            .join("\n"),
        ] {
            let note = read_note(&md, true);
            assert!(!note.blocks.is_empty());
            let preview = MarkdownNative::preprocess_obsidian_for_preview(md + " %%c%%");
            assert!(preview.contains("end") || preview.contains('a'));
        }
    }

    #[test]
    fn text_has_the_looks_that_its_marks_give_it() {
        for (text, shown) in [
            ("my_file_name and 2*3*4", "my_file_name and 2i(3)4"),
            (r"\*not\* \_this\_", "*not* _this_"),
            ("***both***", "bi(both)"),
            (
                "**bold with *more* in it**",
                "b(bold with )bi(more)b( in it)",
            ),
            ("**`code` and [a](b)**", "bc(code)b( and )b(a>b)"),
            ("~~gone~~ ==seen== a == b", "s(gone) h(seen) a == b"),
            ("``a ` b`` `open", "c(a ` b) `open"),
            (
                "[Foo](https://en.org/Foo_(bar))!",
                "(Foo>https://en.org/Foo_(bar))!",
            ),
            (r#"[a](<b c.md> "Title")"#, "(a>b c.md)"),
            (
                "[[Note|shown]] [[Note#Part]]",
                "(shown>Note) (Note#Part>Note#Part)",
            ),
            (
                "see https://a.org/b_c, ok",
                "see (https://a.org/b_c>https://a.org/b_c), ok",
            ),
            ("<https://a.org> <b>", "(https://a.org>https://a.org) <b>"),
            (
                "x ![alt|20](a.png) ![[b.png]]",
                "x [Image: alt] [Image: b.png]",
            ),
            ("a [^1] [b] [ ]", "a [^1] [b] [ ]"),
            ("**open", "**open"),
        ] {
            assert_eq!(inline(text), shown, "{text}");
        }
        let linked = blocks("A [text][Ref] and [ref].\n\n[ref]: https://a.org \"T\"\n");
        assert_eq!(linked.len(), 1);
        assert!(matches!(
            &linked[0],
            BlockKind::Paragraph(runs)
                if looks(runs) == "A (text>https://a.org) and (ref>https://a.org)."
        ));
    }

    #[test]
    fn lists_keep_their_levels_and_numbers() {
        use Marker::{Bullet, None as Text, Number, Task};
        let item = |depth, marker, text: &str| (depth, marker, text.to_owned());
        assert_eq!(
            list(
                "3. a\n\t- b\n\t\t- c\n\n1. d\n   goes on\n\n   more\n   ```\n   x\n   ```\n1. e\n"
            ),
            [
                item(1, Number(3), "a"),
                item(2, Bullet, "b"),
                item(3, Bullet, "c"),
                item(1, Number(4), "d goes on"),
                item(1, Text, "more"),
                item(1, Number(5), "e"),
            ]
        );
        assert_eq!(
            list("1) [x] a\n2) b\n- [ ] c **d**\n"),
            [
                item(1, Task(true), "a"),
                item(1, Number(2), "b"),
                item(1, Task(false), "c b(d)"),
            ]
        );
        // A year at the start of a line makes no list out of a text.
        assert_eq!(list("It was in\n1990. Then\n"), []);
    }

    #[test]
    fn comments_are_nowhere_in_the_exports() {
        let md = "- item %%no%%\n\n> quote %%no%%\n\n> [!note] Title\n> body %%no%%\n\n%% no\n\n- no\n```\n%%\n\nText %%no\nno%% end `%%code%%` 100%%\n\n```\n%%kept%%\n```\n";
        let all = format!("{:?}", blocks(md));
        assert!(!all.contains("no\"") && !all.contains("no "), "{all}");
        for kept in [
            "item",
            "quote",
            "body",
            "Text end ",
            "%%code%%",
            " 100%%",
            "%%kept%%",
        ] {
            assert!(all.contains(kept), "{kept}: {all}");
        }
    }

    #[test]
    fn code_keeps_what_only_looks_like_its_end() {
        let md = "````js run\n```\nx\n````\nafter ```not code```\n\n- ```\n  y\n  ```\n- z\n";
        let found = blocks(md);
        let BlockKind::Code { language, lines } = &found[0] else {
            panic!("{found:?}");
        };
        assert_eq!(language, "js");
        assert_eq!(lines, &[(1, "```".to_owned()), (2, "x".to_owned())]);
        assert!(
            matches!(&found[1], BlockKind::Paragraph(runs) if looks(runs) == "after c(not code)")
        );
        assert!(matches!(&found[3], BlockKind::Code { lines, .. } if lines[0].1 == "y"));
        assert!(matches!(&found[4], BlockKind::List(items) if looks(&items[0].runs) == "z"));
    }

    #[test]
    fn quotes_and_callouts_show_no_marks() {
        let md = "> # Head\n> - [ ] **do**\n> > inner\n\n> [!warning]- Mind *this*\n> a\n> b\n>\n> > [!tip]\n> > c\n";
        let found = blocks(md);
        let shown = |items: &[ListItem]| -> Vec<String> {
            items.iter().map(|item| looks(&item.runs)).collect()
        };
        assert!(
            matches!(&found[0], BlockKind::Quote(items) if shown(items) == ["b(Head)", "b(do)", "inner"])
        );
        let BlockKind::Callout { tone, title, body } = &found[1] else {
            panic!("{found:?}");
        };
        assert_eq!((*tone, looks(title).as_str()), ("warning", "Mind i(this)"));
        assert_eq!(shown(body), ["a\nb", "", "b(Tip)", "c"]);

        let preview = MarkdownNative::preprocess_obsidian_for_preview(md.to_owned());
        assert!(preview.contains(":::callout[Mind *this*]{type=warning fold=-}\na\nb\n\n:::callout[Tip]{type=tip}\nc\n:::\n:::"), "{preview}");
    }

    #[test]
    fn properties_are_read_as_obsidian_writes_them() {
        let yaml = "größe: 5\ndue date: 2026-01-02\n\"quoted: key\": x\ntags:\n- a\n- \"b, c\"\nplaces: [\"x, y\", 'it''s', z]\nid: 00123\nversion: 1.10\nbig: 12345678901234567890\nratio: -0.5\nurl: https://a.org/#b # why\nsaid: \"a \\\"b\\\"\\n\"\nempty:\n# note: no\nlast: true\n";
        let props = parse_yaml_properties(yaml);
        let shown: Vec<(&str, String)> = props
            .iter()
            .map(|prop| {
                let value = match prop.value_kind.as_str() {
                    "string" => format!("{:?}", prop.str_val),
                    "number" => prop.num_val.to_string(),
                    "boolean" => prop.bool_val.to_string(),
                    _ => format!("{:?}", prop.list_val),
                };
                (prop.key.as_str(), value)
            })
            .collect();
        let expected = [
            ("größe", "5"),
            ("due date", "\"2026-01-02\""),
            ("quoted: key", "\"x\""),
            ("tags", "[\"a\", \"b, c\"]"),
            ("places", "[\"x, y\", \"it's\", \"z\"]"),
            ("id", "\"00123\""),
            ("version", "\"1.10\""),
            ("big", "\"12345678901234567890\""),
            ("ratio", "-0.5"),
            ("url", "\"https://a.org/#b\""),
            ("said", "\"a \\\"b\\\"\\n\""),
            ("empty", "\"\""),
            ("last", "true"),
        ];
        assert_eq!(shown, expected.map(|(key, value)| (key, value.to_owned())));
    }

    #[test]
    fn properties_have_all_the_text_of_their_values() {
        let value = |yaml: &str| {
            let props = parse_yaml_properties(yaml);
            let prop = &props[0];
            let value = if prop.value_kind == "array" {
                format!("{:?}", prop.list_val)
            } else {
                prop.str_val.clone()
            };
            // Every line belongs to it, but for a last one that starts another property.
            let rest = usize::from(props.len() > 1);
            assert_eq!(prop.end as usize, yaml.lines().count() - rest, "{yaml}");
            (value, prop.is_whole)
        };
        for (yaml, shown, is_whole) in [
            ("tags:\n  # work\n  - a\n\n  - b", r#"["a", "b"]"#, true),
            (
                "tags: # mine\n- a\n# more\n- b\nx: 1",
                r#"["a", "b"]"#,
                true,
            ),
            ("tags: [\n  a, # one\n  b\n]\nx: 1", r#"["a", "b"]"#, false),
            (
                "by:\n  - name: Bob\n    role: x\n  - Al",
                r#"["name: Bob, role: x", "Al"]"#,
                false,
            ),
            ("by:\n  name: Bob\n  role: x", "name: Bob, role: x", false),
            (
                "text: |\n  one\n    two\n\n  # three",
                "one\n  two\n\n# three",
                false,
            ),
            ("text: one\n  two", "one two", false),
            ("color: #ff0000", "#ff0000", true),
        ] {
            assert_eq!(value(yaml), (shown.to_owned(), is_whole), "{yaml}");
        }
    }

    #[test]
    fn more_items_join_a_list_and_every_line_stays() {
        let add = |yaml: &str| add_to_yaml_list(yaml, "tags", &["new".to_owned()]);
        for (yaml, next) in [
            (
                "tags:\n  # work\n  - \"007\"\n\n  - b # why\nx: 1",
                "tags:\n  # work\n  - \"007\"\n\n  - b # why\n  - new\nx: 1",
            ),
            (
                "tags: # mine\n- name: Bob\n  role: x",
                "tags: # mine\n- name: Bob\n  role: x\n- new",
            ),
            ("tags: [a, \"]\"] # [x]", "tags: [a, \"]\", new] # [x]"),
            ("a: ü\ntags: []", "a: ü\ntags: [new]"),
            ("tags: [a,]", "tags: [a, new]"),
        ] {
            assert_eq!(add(yaml).as_deref(), Some(next));
        }
        assert_eq!(add("tags: [\n  a\n]"), None);
        assert_eq!(add("tags: one"), None);
    }

    #[test]
    fn a_text_between_two_rules_is_no_header() {
        let md = "---\nOne\n---\nTwo";
        assert_eq!(raw_frontmatter_yaml_of(md), None);
        assert_eq!(compute_document_stats_str(md).words, 4);
        assert_eq!(
            raw_frontmatter_yaml_of("---\n\n---\nTwo").as_deref(),
            Some("")
        );
    }

    #[test]
    fn reading_chunks_preserve_fences_and_task_offsets() {
        let big_md = [
            "---\ntitle: Chunk Test\n---",
            "# Section 1",
            "- [ ] Task 0",
            "```md\n# Fake heading in fence\n- [ ] Not a task\n```",
            &"x".repeat(400),
            "%%\n# Hidden heading\n%%",
            "## Section 2",
            "- [x] Task 1",
            "- [ ] Task 2",
        ]
        .join("\n");

        let chunks = reading_chunks_of(&big_md, 300);
        assert_eq!(chunks.len(), 2);
        assert!(chunks[0].has_frontmatter);
        assert_eq!((chunks[0].first_line, chunks[0].end_line), (0, 10));
        assert!(!chunks[1].has_frontmatter);
        assert_eq!((chunks[1].first_line, chunks[1].end_line), (10, 13));
        assert!(chunks[1].markdown.starts_with("## Section 2"));
    }

    #[test]
    fn a_section_has_the_footnotes_and_links_it_names() {
        let filler = "x".repeat(300);
        let md = format!(
            "# A\nOne[^1] and [this][home]\n{filler}\n# B\n{filler}\n# C\n[^1]: Note[^2]\n    more\n[^2]: Other\n[home]: https://a.org\n"
        );
        let chunks = reading_chunks_of(&md, 200);
        assert_eq!(chunks.len(), 3);
        let first = &chunks[0].markdown;
        for part in [
            "\n[^1]: Note[^2]\n    more\n",
            "\n[^2]: Other\n",
            "\n[home]: https://a.org\n",
        ] {
            assert!(first.contains(part), "{first}");
        }
        assert!(!chunks[1].markdown.contains("[^"));
        assert_eq!(chunks[2].markdown.matches("[^1]:").count(), 1);
    }

    #[test]
    fn a4_pages_start_where_the_pdf_starts_them() {
        let md = "---\na: 1\n---\nOne **two three** four\n\n1. a\n1. b\n   - c\n1. d\n\n```js\nx\ny\n```\n\n| h |\n|---|\n| 1 |\n| 2 |\n\n---\n\n![my pic](<a b.png>)\n";
        let note = read_note(md, true);
        let starts = [(0, 0), (0, 6), (4, 0), (9, 0), (15, 0), (17, 0)];
        let starts = starts.map(|(line, chars)| Place { line, chars });
        assert_eq!(
            note.sheets(&starts),
            [
                "---\na: 1\n---\n\nOne **two three**",
                "four\n\n1. a\n1. b",
                "- c\n3. d\n\n```js\nx\n```",
                "```js\ny\n```\n\n| h |\n|---|\n| 1 |",
                "| h |\n|---|\n| 2 |",
                "***\n\n![my pic](<a b.png>)",
            ]
        );
    }
}
