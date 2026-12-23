//! Single-pass UTF-8 Markdown & Obsidian engine for CommaHash.
//!
//! Replaces QuickJS per-character / regex scanning loops for frontmatter extraction,
//! reading statistics, Obsidian preview preprocessing, task checkbox toggling,
//! heading outlines, Reading View section chunking, block + inline AST parsing,
//! and A4 sheet pagination.

use std::fmt::Write as _;
use std::sync::Arc;

use nsh_core::prelude::*;

use crate::export::NativeAssetPair;
use crate::textio::{NativeTextFormat, read_text_file, write_text_file};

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
    /// URL-safe slug anchor.
    pub anchor: String,
    /// One-based body line number.
    pub line: u32,
}

/// Virtualizable top-level Markdown section chunk for Reading View `<List>`.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct NativeReadingChunk {
    /// Stable list item key (`sec-0`, `sec-1`, ...).
    pub key: String,
    /// Chunk Markdown source text.
    pub markdown: String,
    /// Global count of task checkboxes appearing before this chunk.
    pub task_offset: u32,
    /// Whether this chunk carries the document's YAML frontmatter block.
    pub has_frontmatter: bool,
}

/// Frontmatter property serialized across the Rust-to-JS boundary with explicit type tag.
#[derive(Debug, Clone, PartialEq, JsObject)]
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

/// Inline styled text run produced by [`parse_inline_runs`].
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct NativeInlineRun {
    /// Run display text.
    pub text: String,
    /// Bold emphasis (`**...**` or `__...__`).
    pub bold: bool,
    /// Italic emphasis (`*...*` or `_..._`).
    pub italic: bool,
    /// Inline code span (`` `...` ``).
    pub code: bool,
    /// Strikethrough (`~~...~~`).
    pub strike: bool,
    /// Obsidian highlight (`==...==`).
    pub highlight: bool,
    /// Optional hyperlink or wikilink target.
    pub link: Option<String>,
}

/// List item inside a `list` block.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct NativeListItem {
    /// Raw item text (without list marker or checkbox prefix).
    pub text: String,
    /// Parsed inline runs (empty if `parseInline` was `false`).
    pub runs: Vec<NativeInlineRun>,
    /// Task checkbox state (`Some(true)` checked, `Some(false)` unchecked, `None` plain list item).
    pub checked: Option<bool>,
    /// Nested indentation depth (`spaces / 2`).
    pub indent: u32,
}

/// Flat export block DTO mapped directly to TypeScript's `ExportBlock` union.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct NativeExportBlock {
    /// Block kind: `"frontmatter"`, `"heading"`, `"paragraph"`, `"blockquote"`, `"callout"`,
    /// `"code"`, `"list"`, `"table"`, `"image"`, `"rule"`, or `"pagebreak"`.
    pub kind: String,
    /// Frontmatter properties (when `kind == "frontmatter"`).
    pub properties: Vec<NativeFrontmatterProp>,
    /// Heading level 1..=6 (when `kind == "heading"`).
    pub level: u32,
    /// Raw heading or paragraph text.
    pub raw: String,
    /// Inline runs (heading / paragraph).
    pub runs: Vec<NativeInlineRun>,
    /// Body lines (blockquote / callout).
    pub lines: Vec<String>,
    /// Lowercased Obsidian callout type (when `kind == "callout"`).
    pub callout_type: String,
    /// Callout display title.
    pub title: String,
    /// Code block language hint.
    pub language: String,
    /// Code block text body.
    pub code: String,
    /// Whether list is ordered.
    pub ordered: bool,
    /// List items (when `kind == "list"`).
    pub items: Vec<NativeListItem>,
    /// Table headers (when `kind == "table"`).
    pub headers: Vec<String>,
    /// Table data rows (when `kind == "table"`).
    pub rows: Vec<Vec<String>>,
    /// Table column alignments (`"left"`, `"center"`, `"right"`).
    pub alignments: Vec<String>,
    /// Image source path or URL.
    pub src: String,
    /// Image alt text.
    pub alt: String,
    /// Optional explicit image width in points.
    pub width: Option<u32>,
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
            return Some(FrontmatterBounds {
                yaml_start,
                yaml_end: yaml_end.max(yaml_start),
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

fn is_numeric_scalar(s: &str) -> bool {
    let b = s.as_bytes();
    if b.is_empty() {
        return false;
    }
    let mut i = usize::from(b[0] == b'-');
    if i >= b.len() || !b[i].is_ascii_digit() {
        return false;
    }
    while i < b.len() && b[i].is_ascii_digit() {
        i += 1;
    }
    if i == b.len() {
        return true;
    }
    if b[i] != b'.' {
        return false;
    }
    i += 1;
    if i >= b.len() || !b[i].is_ascii_digit() {
        return false;
    }
    while i < b.len() && b[i].is_ascii_digit() {
        i += 1;
    }
    i == b.len()
}

fn strip_yaml_quotes(s: &str) -> &str {
    let t = s.trim();
    if t.len() >= 2
        && ((t.starts_with('"') && t.ends_with('"')) || (t.starts_with('\'') && t.ends_with('\'')))
    {
        &t[1..t.len() - 1]
    } else {
        t
    }
}

fn make_scalar_prop(key: String, raw: &str) -> NativeFrontmatterProp {
    let trimmed = raw.trim();
    if trimmed == "true" {
        return NativeFrontmatterProp {
            key,
            value_kind: "boolean".to_owned(),
            str_val: String::new(),
            num_val: 0.0,
            bool_val: true,
            list_val: Vec::new(),
        };
    }
    if trimmed == "false" {
        return NativeFrontmatterProp {
            key,
            value_kind: "boolean".to_owned(),
            str_val: String::new(),
            num_val: 0.0,
            bool_val: false,
            list_val: Vec::new(),
        };
    }
    if is_numeric_scalar(trimmed)
        && let Ok(n) = trimmed.parse::<f64>()
    {
        return NativeFrontmatterProp {
            key,
            value_kind: "number".to_owned(),
            str_val: String::new(),
            num_val: n,
            bool_val: false,
            list_val: Vec::new(),
        };
    }
    NativeFrontmatterProp {
        key,
        value_kind: "string".to_owned(),
        str_val: strip_yaml_quotes(trimmed).to_owned(),
        num_val: 0.0,
        bool_val: false,
        list_val: Vec::new(),
    }
}

fn parse_yaml_properties_internal(yaml: &str) -> Vec<NativeFrontmatterProp> {
    let lines: Vec<&str> = yaml
        .split('\n')
        .map(|l| l.strip_suffix('\r').unwrap_or(l))
        .collect();
    let mut props = Vec::new();
    let mut i = 0usize;

    while i < lines.len() {
        let line = lines[i];
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            i += 1;
            continue;
        }
        let Some((raw_key, raw_rest)) = split_yaml_key_line(line) else {
            i += 1;
            continue;
        };
        let key = raw_key.to_owned();
        let rest = raw_rest.trim();

        if rest.starts_with('[') && rest.ends_with(']') {
            let inner = rest[1..rest.len() - 1].trim();
            let items: Vec<String> = if inner.is_empty() {
                Vec::new()
            } else {
                inner
                    .split(',')
                    .map(|item| strip_yaml_quotes(item).to_owned())
                    .collect()
            };
            props.push(NativeFrontmatterProp {
                key,
                value_kind: "array".to_owned(),
                str_val: String::new(),
                num_val: 0.0,
                bool_val: false,
                list_val: items,
            });
            i += 1;
        } else if rest.is_empty() {
            let mut items = Vec::new();
            let mut j = i + 1;
            while j < lines.len() {
                if let Some(item_text) = strip_yaml_list_item(lines[j]) {
                    items.push(strip_yaml_quotes(item_text).to_owned());
                    j += 1;
                } else {
                    break;
                }
            }
            if items.is_empty() {
                props.push(NativeFrontmatterProp {
                    key,
                    value_kind: "string".to_owned(),
                    str_val: String::new(),
                    num_val: 0.0,
                    bool_val: false,
                    list_val: Vec::new(),
                });
            } else {
                props.push(NativeFrontmatterProp {
                    key,
                    value_kind: "array".to_owned(),
                    str_val: String::new(),
                    num_val: 0.0,
                    bool_val: false,
                    list_val: items,
                });
            }
            i = j;
        } else {
            props.push(make_scalar_prop(key, rest));
            i += 1;
        }
    }
    props
}

fn split_yaml_key_line(line: &str) -> Option<(&str, &str)> {
    let bytes = line.as_bytes();
    let mut k_end = 0usize;
    while k_end < bytes.len() {
        let b = bytes[k_end];
        if b.is_ascii_alphanumeric() || b == b'_' || b == b'.' || b == b'-' {
            k_end += 1;
        } else {
            break;
        }
    }
    if k_end == 0 {
        return None;
    }
    let mut colon = k_end;
    while colon < bytes.len() && (bytes[colon] == b' ' || bytes[colon] == b'\t') {
        colon += 1;
    }
    if colon >= bytes.len() || bytes[colon] != b':' {
        return None;
    }
    Some((&line[..k_end], &line[colon + 1..]))
}

fn strip_yaml_list_item(line: &str) -> Option<&str> {
    let bytes = line.as_bytes();
    let mut p = 0usize;
    while p < bytes.len() && (bytes[p] == b' ' || bytes[p] == b'\t') {
        p += 1;
    }
    if p == 0 || p >= bytes.len() || bytes[p] != b'-' {
        return None;
    }
    p += 1;
    let dash_end = p;
    while p < bytes.len() && (bytes[p] == b' ' || bytes[p] == b'\t') {
        p += 1;
    }
    if p == dash_end {
        return None;
    }
    Some(&line[p..])
}

/* ── Shared Line & Obsidian Helpers ── */

#[inline]
fn split_lines(text: &str) -> Vec<&str> {
    text.split('\n')
        .map(|l| l.strip_suffix('\r').unwrap_or(l))
        .collect()
}

/// Checks if a line starts with optional whitespace followed by >=3 backticks or tildes.
/// Returns `Some((fence_byte, rest_after_fence_chars))`.
fn match_fence_start(line: &str) -> Option<(u8, &str)> {
    let trimmed = line.trim_start();
    let b = trimmed.as_bytes();
    if b.len() < 3 {
        return None;
    }
    let ch = b[0];
    if ch != b'`' && ch != b'~' {
        return None;
    }
    if b[1] != ch || b[2] != ch {
        return None;
    }
    let mut end = 3usize;
    while end < b.len() && b[end] == ch {
        end += 1;
    }
    Some((ch, &trimmed[end..]))
}

fn is_fence_close(line: &str, fence_byte: u8) -> bool {
    let trimmed = line.trim();
    trimmed.len() >= 3 && trimmed.as_bytes().iter().all(|&b| b == fence_byte)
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

/// Strips inline `%%...%%` Obsidian comments from a line (single pass, no allocation if absent).
fn strip_inline_comments(line: &str) -> std::borrow::Cow<'_, str> {
    if !line.contains("%%") {
        return std::borrow::Cow::Borrowed(line);
    }
    let bytes = line.as_bytes();
    let mut out = String::with_capacity(line.len());
    let mut i = 0usize;
    let mut seg_start = 0usize;
    while i + 1 < bytes.len() {
        if bytes[i] == b'%' && bytes[i + 1] == b'%' {
            // Find closing %% with no '%' inside (matches /%%[^%]*%%/g)
            let mut j = i + 2;
            while j < bytes.len() && bytes[j] != b'%' {
                j += 1;
            }
            if j + 1 < bytes.len() && bytes[j] == b'%' && bytes[j + 1] == b'%' {
                out.push_str(&line[seg_start..i]);
                i = j + 2;
                seg_start = i;
                continue;
            }
        }
        i += 1;
    }
    out.push_str(&line[seg_start..]);
    std::borrow::Cow::Owned(out)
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

#[inline]
fn strip_quote_prefix(line: &str) -> &str {
    let trimmed = line.trim_start();
    if let Some(rest) = trimmed.strip_prefix('>') {
        rest.strip_prefix(' ').unwrap_or(rest)
    } else {
        line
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

fn slugify_heading(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut prev_dash = false;
    for ch in text.chars() {
        for low in ch.to_lowercase() {
            if low.is_ascii_alphanumeric() || low == '_' {
                out.push(low);
                prev_dash = false;
            } else if low == '-' {
                out.push('-');
                prev_dash = false;
            } else if low.is_whitespace() && !out.is_empty() && !prev_dash {
                out.push('-');
                prev_dash = true;
            }
        }
    }
    if prev_dash {
        out.pop();
    }
    out
}

/// Matches task checkbox line `^(\s*(?:[-*+]|\d+\.)\s+\[)([ xX])(\]\s.*)$`.
/// Returns byte index of the checkbox character inside `line`.
fn find_task_checkbox_byte(line: &str) -> Option<usize> {
    let b = line.as_bytes();
    let mut p = 0usize;
    while p < b.len() && (b[p] == b' ' || b[p] == b'\t') {
        p += 1;
    }
    if p >= b.len() {
        return None;
    }
    if b[p] == b'-' || b[p] == b'*' || b[p] == b'+' {
        p += 1;
    } else if b[p].is_ascii_digit() {
        while p < b.len() && b[p].is_ascii_digit() {
            p += 1;
        }
        if p >= b.len() || b[p] != b'.' {
            return None;
        }
        p += 1;
    } else {
        return None;
    }
    let ws_start = p;
    while p < b.len() && (b[p] == b' ' || b[p] == b'\t') {
        p += 1;
    }
    if p == ws_start || p + 3 >= b.len() {
        return None;
    }
    if b[p] != b'[' {
        return None;
    }
    let state = b[p + 1];
    if state != b' ' && state != b'x' && state != b'X' {
        return None;
    }
    if b[p + 2] != b']' || !(b[p + 3] == b' ' || b[p + 3] == b'\t') {
        return None;
    }
    Some(p + 1)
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

fn parse_list_item_line(line: &str) -> Option<(u32, bool, &str)> {
    let b = line.as_bytes();
    let mut p = 0usize;
    while p < b.len() && (b[p] == b' ' || b[p] == b'\t') {
        p += 1;
    }
    let indent = (p / 2) as u32;
    if p >= b.len() {
        return None;
    }
    let ordered = if b[p] == b'-' || b[p] == b'*' || b[p] == b'+' {
        p += 1;
        false
    } else if b[p].is_ascii_digit() {
        while p < b.len() && b[p].is_ascii_digit() {
            p += 1;
        }
        if p >= b.len() || b[p] != b'.' {
            return None;
        }
        p += 1;
        true
    } else {
        return None;
    };
    let ws_start = p;
    while p < b.len() && (b[p] == b' ' || b[p] == b'\t') {
        p += 1;
    }
    if p == ws_start {
        return None;
    }
    Some((indent, ordered, &line[p..]))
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

/// Parses standalone image syntax `![alt](src)` or `![[target|width]]`.
fn parse_standalone_image(trimmed: &str) -> Option<(String, String, Option<u32>)> {
    if let Some(rest) = trimmed.strip_prefix("![[")
        && let Some(inner) = rest.strip_suffix("]]")
        && !inner.contains(']')
    {
        let (target, opt) = match inner.find('|') {
            Some(p) => (inner[..p].trim(), Some(inner[p + 1..].trim())),
            None => (inner.trim(), None),
        };
        if !target.is_empty() && is_image_ext(target) {
            let width = opt.and_then(parse_leading_width);
            return Some((target.to_owned(), target.to_owned(), width));
        }
    }

    if let Some(rest) = trimmed.strip_prefix("![")
        && let Some(mid) = rest.find("](")
        && trimmed.ends_with(')')
    {
        let alt_raw = &rest[..mid];
        if !alt_raw.contains(']') {
            let inside_parens = &rest[mid + 2..rest.len() - 1];
            let src = inside_parens.split_whitespace().next().unwrap_or("");
            if !src.is_empty() && !src.contains(')') {
                let (alt, width) = match alt_raw.find('|') {
                    Some(p) => (alt_raw[..p].trim(), parse_leading_width(&alt_raw[p + 1..])),
                    None => (alt_raw.trim(), None),
                };
                return Some((alt.to_owned(), src.to_owned(), width));
            }
        }
    }
    None
}

fn plain_run(text: String) -> NativeInlineRun {
    NativeInlineRun {
        text,
        bold: false,
        italic: false,
        code: false,
        strike: false,
        highlight: false,
        link: None,
    }
}

/// Single-pass inline Markdown/Obsidian run parser (bold, italic, code, strike, highlight, links, wikilinks).
#[must_use]
pub fn parse_inline_runs_internal(input: &str) -> Vec<NativeInlineRun> {
    let bytes = input.as_bytes();
    let has_sigil = bytes
        .iter()
        .any(|&b| matches!(b, b'*' | b'_' | b'=' | b'~' | b'`' | b'['));
    if !has_sigil {
        return vec![plain_run(input.to_owned())];
    }

    let mut runs = Vec::new();
    let mut i = 0usize;
    let mut plain_start = 0usize;
    let len = bytes.len();

    while i < len {
        let b = bytes[i];
        let matched: Option<(usize, NativeInlineRun)> = match b {
            b'*' if i + 1 < len && bytes[i + 1] == b'*' => {
                input[i + 2..].find("**").filter(|&off| off > 0).map(|off| {
                    let mut r = plain_run(input[i + 2..i + 2 + off].to_owned());
                    r.bold = true;
                    (i + 2 + off + 2, r)
                })
            }
            b'_' if i + 1 < len && bytes[i + 1] == b'_' => {
                input[i + 2..].find("__").filter(|&off| off > 0).map(|off| {
                    let mut r = plain_run(input[i + 2..i + 2 + off].to_owned());
                    r.bold = true;
                    (i + 2 + off + 2, r)
                })
            }
            b'=' if i + 1 < len && bytes[i + 1] == b'=' => {
                input[i + 2..].find("==").filter(|&off| off > 0).map(|off| {
                    let mut r = plain_run(input[i + 2..i + 2 + off].to_owned());
                    r.highlight = true;
                    (i + 2 + off + 2, r)
                })
            }
            b'~' if i + 1 < len && bytes[i + 1] == b'~' => {
                input[i + 2..].find("~~").filter(|&off| off > 0).map(|off| {
                    let mut r = plain_run(input[i + 2..i + 2 + off].to_owned());
                    r.strike = true;
                    (i + 2 + off + 2, r)
                })
            }
            b'`' => input[i + 1..].find('`').filter(|&off| off > 0).map(|off| {
                let mut r = plain_run(input[i + 1..i + 1 + off].to_owned());
                r.code = true;
                (i + 1 + off + 1, r)
            }),
            b'[' if i + 1 < len && bytes[i + 1] == b'[' => {
                input[i + 2..].find("]]").filter(|&off| off > 0).map(|off| {
                    let inner = &input[i + 2..i + 2 + off];
                    let (label, target) = match inner.find('|') {
                        Some(p) => {
                            let tgt = inner[..p].trim();
                            let lbl = inner[p + 1..].trim();
                            (if lbl.is_empty() { tgt } else { lbl }, tgt)
                        }
                        None => {
                            let t = inner.trim();
                            (t, t)
                        }
                    };
                    let mut r = plain_run(label.to_owned());
                    r.link = Some(target.to_owned());
                    (i + 2 + off + 2, r)
                })
            }
            b'[' => input[i + 1..].find("](").and_then(|mid| {
                if mid == 0 || input[i + 1..i + 1 + mid].contains(']') {
                    return None;
                }
                let url_start = i + 1 + mid + 2;
                let url_end = input[url_start..].find(')')?;
                if url_end == 0 {
                    return None;
                }
                let label = &input[i + 1..i + 1 + mid];
                let url = &input[url_start..url_start + url_end];
                let mut r = plain_run(label.to_owned());
                r.link = Some(url.to_owned());
                Some((url_start + url_end + 1, r))
            }),
            b'*' => input[i + 1..].find('*').and_then(|off| {
                if off > 0 && !input[i + 1..i + 1 + off].contains('\n') {
                    let mut r = plain_run(input[i + 1..i + 1 + off].to_owned());
                    r.italic = true;
                    Some((i + 1 + off + 1, r))
                } else {
                    None
                }
            }),
            b'_' => input[i + 1..].find('_').and_then(|off| {
                if off > 0 && !input[i + 1..i + 1 + off].contains('\n') {
                    let mut r = plain_run(input[i + 1..i + 1 + off].to_owned());
                    r.italic = true;
                    Some((i + 1 + off + 1, r))
                } else {
                    None
                }
            }),
            _ => None,
        };

        if let Some((next_i, run)) = matched {
            if i > plain_start {
                runs.push(plain_run(input[plain_start..i].to_owned()));
            }
            runs.push(run);
            i = next_i;
            plain_start = next_i;
        } else {
            // Advance by one UTF-8 character boundary
            let ch_len = input[i..].chars().next().map_or(1, char::len_utf8);
            i += ch_len;
        }
    }

    if plain_start < len {
        runs.push(plain_run(input[plain_start..].to_owned()));
    }
    if runs.is_empty() {
        runs.push(plain_run(input.to_owned()));
    }
    runs
}

fn empty_block(kind: &str) -> NativeExportBlock {
    NativeExportBlock {
        kind: kind.to_owned(),
        properties: Vec::new(),
        level: 0,
        raw: String::new(),
        runs: Vec::new(),
        lines: Vec::new(),
        callout_type: String::new(),
        title: String::new(),
        language: String::new(),
        code: String::new(),
        ordered: false,
        items: Vec::new(),
        headers: Vec::new(),
        rows: Vec::new(),
        alignments: Vec::new(),
        src: String::new(),
        alt: String::new(),
        width: None,
    }
}

pub(crate) fn callout_tone(raw_type: &str) -> &'static str {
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

pub(crate) fn parse_markdown_blocks_internal(
    source: &str,
    include_frontmatter: bool,
    parse_inline: bool,
) -> (Option<String>, Vec<NativeExportBlock>) {
    let bounds = find_frontmatter_bounds(source);
    let (raw_yaml, properties, body) = if let Some(ref b) = bounds {
        let yaml = &source[b.yaml_start..b.yaml_end];
        let props = if include_frontmatter {
            parse_yaml_properties_internal(yaml)
        } else {
            Vec::new()
        };
        (Some(yaml.to_owned()), props, &source[b.body_start..])
    } else {
        (
            None,
            Vec::new(),
            source.strip_prefix('\u{FEFF}').unwrap_or(source),
        )
    };

    let mut blocks = Vec::new();
    if include_frontmatter && !properties.is_empty() {
        let mut blk = empty_block("frontmatter");
        blk.properties = properties;
        blocks.push(blk);
    }

    let lines = split_lines(body);
    let line_count = lines.len();
    let mut i = 0usize;
    let mut in_comment = false;

    while i < line_count {
        let raw_line = lines[i];

        if in_comment {
            if raw_line.contains("%%") {
                in_comment = false;
            }
            i += 1;
            continue;
        }

        if raw_line.contains("%%") && raw_line.trim() == "%%" {
            in_comment = true;
            i += 1;
            continue;
        }

        let cleaned = strip_inline_comments(raw_line);
        let line: &str = &cleaned;
        let trimmed = line.trim();
        if trimmed.is_empty() {
            i += 1;
            continue;
        }

        let c0 = trimmed.as_bytes()[0];

        if matches!(c0, b'-' | b'<' | b'\\') && is_pagebreak_line(trimmed) {
            blocks.push(empty_block("pagebreak"));
            i += 1;
            continue;
        }

        if matches!(c0, b'`' | b'~')
            && let Some((fence_byte, rest)) = match_fence_start(trimmed)
        {
            let language = rest.split_whitespace().next().unwrap_or("").to_owned();
            let mut code_lines = Vec::new();
            i += 1;
            while i < line_count && !is_fence_close(lines[i], fence_byte) {
                code_lines.push(lines[i]);
                i += 1;
            }
            i += 1;
            let mut blk = empty_block("code");
            blk.language = language;
            blk.code = code_lines.join("\n");
            blocks.push(blk);
            continue;
        }

        if c0 == b'#'
            && let Some((level, text)) = parse_heading_line(trimmed)
        {
            let mut blk = empty_block("heading");
            blk.level = level;
            blk.raw = text.to_owned();
            if parse_inline {
                blk.runs = parse_inline_runs_internal(text);
            }
            blocks.push(blk);
            i += 1;
            continue;
        }

        if matches!(c0, b'-' | b'*' | b'_') && trimmed.len() >= 3 && is_horizontal_rule(trimmed) {
            blocks.push(empty_block("rule"));
            i += 1;
            continue;
        }

        if c0 == b'!'
            && let Some((alt, src, width)) = parse_standalone_image(trimmed)
        {
            let mut blk = empty_block("image");
            blk.alt = alt;
            blk.src = src;
            blk.width = width;
            blocks.push(blk);
            i += 1;
            continue;
        }

        if c0 == b'>' {
            if let Some((raw_type, _fold, custom_title)) = parse_callout_header(trimmed) {
                let title = if custom_title.is_empty() {
                    callout_default_label(raw_type)
                } else {
                    custom_title.to_owned()
                };
                let mut callout_lines = Vec::new();
                i += 1;
                while i < line_count && lines[i].trim_start().starts_with('>') {
                    callout_lines.push(strip_quote_prefix(lines[i]).to_owned());
                    i += 1;
                }
                let mut blk = empty_block("callout");
                blk.callout_type = raw_type.to_ascii_lowercase();
                blk.title = title;
                blk.lines = callout_lines;
                blocks.push(blk);
                continue;
            }

            let mut quote_lines = Vec::new();
            while i < line_count && lines[i].trim_start().starts_with('>') {
                quote_lines.push(strip_quote_prefix(lines[i]).to_owned());
                i += 1;
            }
            let mut blk = empty_block("blockquote");
            blk.lines = quote_lines;
            blocks.push(blk);
            continue;
        }

        if trimmed.contains('|') && i + 1 < line_count && is_table_separator(lines[i + 1]) {
            let headers = split_table_row(line);
            let align_cells = split_table_row(lines[i + 1]);
            let col_count = headers.len();
            let mut alignments = Vec::with_capacity(col_count);
            for c in 0..col_count {
                let cell = align_cells.get(c).map_or("---", String::as_str);
                if cell.starts_with(':') && cell.ends_with(':') {
                    alignments.push("center".to_owned());
                } else if cell.ends_with(':') {
                    alignments.push("right".to_owned());
                } else {
                    alignments.push("left".to_owned());
                }
            }
            let mut rows = Vec::new();
            i += 2;
            while i < line_count {
                let row_line = lines[i];
                if !row_line.contains('|') || row_line.trim().is_empty() {
                    break;
                }
                let mut r = split_table_row(row_line);
                r.resize(col_count, String::new());
                rows.push(r);
                i += 1;
            }
            let mut blk = empty_block("table");
            blk.headers = headers;
            blk.rows = rows;
            blk.alignments = alignments;
            blocks.push(blk);
            continue;
        }

        if (matches!(c0, b'-' | b'*' | b'+') || c0.is_ascii_digit())
            && let Some((_, ordered, _)) = parse_list_item_line(line)
        {
            let mut items = Vec::new();
            while i < line_count {
                let Some((indent, _, rest)) = parse_list_item_line(lines[i]) else {
                    break;
                };
                let (checked, item_text) = if let Some(stripped) = rest.strip_prefix("[ ] ") {
                    (Some(false), stripped)
                } else if let Some(stripped) = rest
                    .strip_prefix("[x] ")
                    .or_else(|| rest.strip_prefix("[X] "))
                {
                    (Some(true), stripped)
                } else {
                    (None, rest)
                };
                let runs = if parse_inline {
                    parse_inline_runs_internal(item_text)
                } else {
                    Vec::new()
                };
                items.push(NativeListItem {
                    text: item_text.to_owned(),
                    runs,
                    checked,
                    indent,
                });
                i += 1;
            }
            let mut blk = empty_block("list");
            blk.ordered = ordered;
            blk.items = items;
            blocks.push(blk);
            continue;
        }

        // Accumulate consecutive plain paragraph lines
        let mut para = String::from(trimmed);
        i += 1;
        while i < line_count {
            let next_clean = strip_inline_comments(lines[i]);
            let next = next_clean.trim();
            if next.is_empty() {
                break;
            }
            let nc = next.as_bytes()[0];
            let starts_block = nc == b'#'
                || nc == b'>'
                || (matches!(nc, b'`' | b'~') && match_fence_start(next).is_some())
                || (matches!(nc, b'-' | b'*' | b'_')
                    && next.len() >= 3
                    && is_horizontal_rule(next))
                || ((matches!(nc, b'-' | b'*' | b'+') || nc.is_ascii_digit())
                    && parse_list_item_line(next).is_some())
                || (nc == b'!' && next.as_bytes().get(1) == Some(&b'['))
                || (matches!(nc, b'-' | b'<' | b'\\') && is_pagebreak_line(next));
            if starts_block {
                break;
            }
            para.push(' ');
            para.push_str(next);
            i += 1;
        }

        let mut blk = empty_block("paragraph");
        if parse_inline {
            blk.runs = parse_inline_runs_internal(&para);
        }
        blk.raw = para;
        blocks.push(blk);
    }

    (raw_yaml, blocks)
}

/* ── Internal Borrowed `&str` Engines (Shared by `MarkdownNative` & Cached `MarkdownDoc`) ── */

fn compute_document_stats_str(source: &str) -> NativeDocumentStats {
    if source.is_empty() {
        return NativeDocumentStats {
            words: 0,
            characters: 0,
            lines: 0,
            reading_minutes: 1,
        };
    }
    let bounds = find_frontmatter_bounds(source);
    let body_start = if let Some(ref b) = bounds {
        b.body_start
    } else if source.starts_with('\u{FEFF}') {
        3
    } else {
        0
    };
    let body = &source[body_start..];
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

fn extract_raw_frontmatter_yaml_str(markdown: &str) -> Option<String> {
    find_frontmatter_bounds(markdown).map(|b| markdown[b.yaml_start..b.yaml_end].to_owned())
}

fn toggle_task_in_markdown_str(markdown: &str, target_index: u32, checked: bool) -> Option<String> {
    let lines = split_lines(markdown);
    let mut in_fence = false;
    let mut count = 0u32;

    for (idx, line) in lines.iter().enumerate() {
        if match_fence_start(line).is_some() {
            in_fence = !in_fence;
            continue;
        }
        if in_fence {
            continue;
        }
        if let Some(box_byte) = find_task_checkbox_byte(line) {
            if count == target_index {
                let mut out = String::with_capacity(markdown.len());
                for (i, l) in lines.iter().enumerate() {
                    if i > 0 {
                        out.push('\n');
                    }
                    if i == idx {
                        out.push_str(&l[..box_byte]);
                        out.push(if checked { 'x' } else { ' ' });
                        out.push_str(&l[box_byte + 1..]);
                    } else {
                        out.push_str(l);
                    }
                }
                return Some(out);
            }
            count += 1;
        }
    }
    None
}

fn extract_headings_str(markdown: &str) -> Vec<NativeHeading> {
    let body = if let Some(b) = find_frontmatter_bounds(markdown) {
        &markdown[b.body_start..]
    } else {
        markdown.strip_prefix('\u{FEFF}').unwrap_or(markdown)
    };

    let mut headings = Vec::new();
    let mut in_fence = false;
    for (idx, raw) in body.split('\n').enumerate() {
        let line = raw.strip_suffix('\r').unwrap_or(raw);
        if match_fence_start(line).is_some() {
            in_fence = !in_fence;
            continue;
        }
        if !in_fence
            && line.starts_with('#')
            && let Some((level, text)) = parse_heading_line(line)
        {
            headings.push(NativeHeading {
                level,
                text: text.to_owned(),
                anchor: slugify_heading(text),
                line: (idx + 1) as u32,
            });
        }
    }
    headings
}

fn split_markdown_into_reading_chunks_str(
    source: &str,
    target_chunk_chars: u32,
) -> Vec<NativeReadingChunk> {
    let bounds = find_frontmatter_bounds(source);
    let body_start = bounds.as_ref().map_or(0, |b| b.body_start);
    let lines = split_lines(source);
    let target = target_chunk_chars.max(200) as usize;

    let mut body_start_line = 0usize;
    if body_start > 0 {
        let mut byte_acc = 0usize;
        for (idx, raw) in source.split('\n').enumerate() {
            byte_acc += raw.len() + 1;
            if byte_acc >= body_start {
                body_start_line = idx + 1;
                break;
            }
        }
    }

    let mut chunks = Vec::new();
    let mut chunk_buf = String::with_capacity(target + 256);
    let mut chunk_has_lines = false;
    let mut chunk_task_offset = 0u32;
    let mut global_tasks = 0u32;
    let mut in_fence = false;
    let mut fence_byte = 0u8;

    let flush = |chunks: &mut Vec<NativeReadingChunk>,
                 buf: &mut String,
                 has_lines: &mut bool,
                 task_off: &mut u32,
                 global_t: u32,
                 has_fm: bool| {
        if !*has_lines {
            return;
        }
        let idx = chunks.len();
        chunks.push(NativeReadingChunk {
            key: format!("sec-{idx}"),
            markdown: std::mem::take(buf),
            task_offset: *task_off,
            has_frontmatter: idx == 0 && has_fm,
        });
        *has_lines = false;
        *task_off = global_t;
    };

    for (i, line) in lines.iter().enumerate() {
        if i < body_start_line {
            if chunk_has_lines {
                chunk_buf.push('\n');
            }
            chunk_buf.push_str(line);
            chunk_has_lines = true;
            continue;
        }

        if let Some((mb, _)) = match_fence_start(line) {
            if !in_fence {
                in_fence = true;
                fence_byte = mb;
            } else if mb == fence_byte {
                in_fence = false;
                fence_byte = 0;
            }
        }

        if !in_fence
            && chunk_buf.len() >= target
            && line.starts_with('#')
            && parse_heading_line(line).is_some()
        {
            flush(
                &mut chunks,
                &mut chunk_buf,
                &mut chunk_has_lines,
                &mut chunk_task_offset,
                global_tasks,
                bounds.is_some(),
            );
        }

        if !in_fence && find_task_checkbox_byte(line).is_some() {
            global_tasks += 1;
        }

        if chunk_has_lines {
            chunk_buf.push('\n');
        }
        chunk_buf.push_str(line);
        chunk_has_lines = true;
    }

    flush(
        &mut chunks,
        &mut chunk_buf,
        &mut chunk_has_lines,
        &mut chunk_task_offset,
        global_tasks,
        bounds.is_some(),
    );

    if chunks.is_empty() {
        chunks.push(NativeReadingChunk {
            key: "sec-0".to_owned(),
            markdown: source.to_owned(),
            task_offset: 0,
            has_frontmatter: bounds.is_some(),
        });
    }
    chunks
}

fn paginate_markdown_for_a4_str(
    source: &str,
    margin_mm: f64,
    include_frontmatter: bool,
) -> Vec<String> {
    let (raw_yaml, blocks) = parse_markdown_blocks_internal(source, include_frontmatter, false);
    if blocks.is_empty() {
        return vec![source.to_owned()];
    }

    let margin_pt = (margin_mm / 25.4) * 72.0;
    let usable_height = (841.89 - margin_pt * 2.0 - 48.0).max(420.0);

    let mut pages: Vec<Vec<usize>> = vec![Vec::new()];
    let mut current_height = 0.0f64;

    for (bi, blk) in blocks.iter().enumerate() {
        if blk.kind == "pagebreak" {
            if !pages.last().unwrap().is_empty() {
                pages.push(Vec::new());
                current_height = 0.0;
            }
            continue;
        }

        let h = match blk.kind.as_str() {
            "frontmatter" => 36.0 + blk.properties.len() as f64 * 20.0,
            "heading" => match blk.level {
                1 => 46.0,
                2 => 36.0,
                _ => 28.0,
            },
            "paragraph" => ((blk.raw.chars().count() as f64 / 76.0).ceil().max(1.0)) * 18.0 + 12.0,
            "blockquote" => (blk.lines.len().max(1) as f64) * 18.0 + 18.0,
            "callout" => 34.0 + (blk.lines.len().max(1) as f64) * 18.0 + 16.0,
            "code" => {
                let nl = blk.code.as_bytes().iter().filter(|&&b| b == b'\n').count() + 1;
                26.0 + nl as f64 * 15.0 + 16.0
            }
            "list" => blk.items.len() as f64 * 22.0 + 12.0,
            "table" => 34.0 + blk.rows.len() as f64 * 26.0 + 16.0,
            "image" => {
                let est = blk.width.map_or(220.0, |w| (f64::from(w) * 0.62).round());
                est.min(320.0) + 20.0
            }
            _ => 22.0,
        };

        if current_height > 0.0 && current_height + h > usable_height {
            pages.push(vec![bi]);
            current_height = h;
        } else {
            pages.last_mut().unwrap().push(bi);
            current_height += h;
        }
    }

    let mut result = Vec::with_capacity(pages.len());
    for (idx, page_indices) in pages.into_iter().enumerate() {
        if page_indices.is_empty() {
            continue;
        }
        let mut md = String::with_capacity(1024);
        let mut first = true;
        for bi in page_indices {
            let b = &blocks[bi];
            let mut part = String::new();
            match b.kind.as_str() {
                "frontmatter" => {
                    if idx == 0
                        && let Some(ref yaml) = raw_yaml
                    {
                        let _ = write!(part, "---\n{yaml}\n---");
                    }
                }
                "heading" => {
                    for _ in 0..b.level {
                        part.push('#');
                    }
                    part.push(' ');
                    part.push_str(&b.raw);
                }
                "paragraph" => part.push_str(&b.raw),
                "blockquote" => {
                    for (li, l) in b.lines.iter().enumerate() {
                        if li > 0 {
                            part.push('\n');
                        }
                        part.push_str("> ");
                        part.push_str(l);
                    }
                }
                "callout" => {
                    let _ = write!(part, "> [!{}] {}", b.callout_type, b.title);
                    for l in &b.lines {
                        part.push_str("\n> ");
                        part.push_str(l);
                    }
                }
                "code" => {
                    let _ = write!(part, "```{}\n{}\n```", b.language, b.code);
                }
                "list" => {
                    for (k, item) in b.items.iter().enumerate() {
                        if k > 0 {
                            part.push('\n');
                        }
                        for _ in 0..item.indent {
                            part.push_str("  ");
                        }
                        if b.ordered {
                            let _ = write!(part, "{}. ", k + 1);
                        } else {
                            part.push_str("- ");
                        }
                        if let Some(checked) = item.checked {
                            part.push_str(if checked { "[x] " } else { "[ ] " });
                        }
                        part.push_str(&item.text);
                    }
                }
                "table" => {
                    part.push_str("| ");
                    part.push_str(&b.headers.join(" | "));
                    part.push_str(" |\n| ");
                    for (c, align) in b.alignments.iter().enumerate() {
                        if c > 0 {
                            part.push_str(" | ");
                        }
                        part.push_str(match align.as_str() {
                            "center" => ":---:",
                            "right" => "---:",
                            _ => "---",
                        });
                    }
                    part.push_str(" |");
                    for r in &b.rows {
                        part.push_str("\n| ");
                        part.push_str(&r.join(" | "));
                        part.push_str(" |");
                    }
                }
                "image" => {
                    if let Some(w) = b.width {
                        let _ = write!(part, "![{}|{}]({})", b.alt, w, b.src);
                    } else {
                        let _ = write!(part, "![{}]({})", b.alt, b.src);
                    }
                }
                "rule" => part.push_str("---"),
                _ => {}
            }
            if !part.is_empty() {
                if !first {
                    md.push_str("\n\n");
                }
                first = false;
                md.push_str(&part);
            }
        }
        if !md.is_empty() {
            result.push(md);
        }
    }

    if result.is_empty() {
        vec![source.to_owned()]
    } else {
        result
    }
}

/// Native Rust arena-backed Markdown/MDX document owning UTF-8 source once with cached derived views.
///
/// Eliminates repeated multi-MB JS-to-Rust string marshaling across stats, frontmatter,
/// virtualized Reading View section chunks, A4 pagination, disk saving, and PDF/DOCX exports.
#[class]
pub struct MarkdownDoc {
    source: Arc<String>,
    format: NativeTextFormat,
    stats_cache: Option<NativeDocumentStats>,
    raw_yaml_cache: Option<Option<String>>,
    chunks_cache: Option<(u32, Vec<NativeReadingChunk>)>,
    a4_cache: Option<(i64, bool, Vec<String>)>,
    headings_cache: Option<Vec<NativeHeading>>,
}

impl MarkdownDoc {
    fn clear_caches(&mut self) {
        self.stats_cache = None;
        self.raw_yaml_cache = None;
        self.chunks_cache = None;
        self.a4_cache = None;
        self.headings_cache = None;
    }

    fn ensure_chunks(&mut self, target_chunk_chars: u32) -> &[NativeReadingChunk] {
        let need_build = !matches!(self.chunks_cache, Some((t, _)) if t == target_chunk_chars);
        if need_build {
            let chunks = split_markdown_into_reading_chunks_str(&self.source, target_chunk_chars);
            self.chunks_cache = Some((target_chunk_chars, chunks));
        }
        &self.chunks_cache.as_ref().unwrap().1
    }

    fn ensure_a4(&mut self, margin_mm: f64, include_frontmatter: bool) -> &[String] {
        let key_mm = (margin_mm * 100.0).round() as i64;
        let need_build = !matches!(
            self.a4_cache,
            Some((m, fm, _)) if m == key_mm && fm == include_frontmatter
        );
        if need_build {
            let pages = paginate_markdown_for_a4_str(&self.source, margin_mm, include_frontmatter);
            self.a4_cache = Some((key_mm, include_frontmatter, pages));
        }
        &self.a4_cache.as_ref().unwrap().2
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
            a4_cache: None,
            headings_cache: None,
        }
    }

    /// Reads a Markdown/MDX file from disk and precomputes stats, frontmatter, and (if >12 KB) Reading chunks.
    pub fn from_file(file_path: String) -> Result<Self, String> {
        let (text, format) = read_text_file(&file_path)
            .map_err(|err| format!("Failed to read Markdown file `{file_path}`: {err}"))?;
        let source = if text.contains("\r\n") {
            text.replace("\r\n", "\n")
        } else {
            text
        };
        let stats = compute_document_stats_str(&source);
        let raw_yaml = extract_raw_frontmatter_yaml_str(&source);
        let chunks = if source.len() > 12_000 {
            Some((3200, split_markdown_into_reading_chunks_str(&source, 3200)))
        } else {
            None
        };
        Ok(Self {
            source: Arc::new(source),
            format,
            stats_cache: Some(stats),
            raw_yaml_cache: Some(raw_yaml),
            chunks_cache: chunks,
            a4_cache: None,
            headings_cache: None,
        })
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
        let computed = extract_raw_frontmatter_yaml_str(&self.source);
        self.raw_yaml_cache = Some(computed.clone());
        computed
    }

    /// Returns cached document heading outline (O(1) on cache hit).
    pub fn headings(&mut self) -> Vec<NativeHeading> {
        if let Some(ref cached) = self.headings_cache {
            return cached.clone();
        }
        let computed = extract_headings_str(&self.source);
        self.headings_cache = Some(computed.clone());
        computed
    }

    /// Returns all cached Reading View section chunks.
    pub fn reading_chunks(&mut self, target_chunk_chars: u32) -> Vec<NativeReadingChunk> {
        self.ensure_chunks(target_chunk_chars).to_vec()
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

    /// Returns all cached A4 page Markdown sheets.
    pub fn a4_pages(&mut self, margin_mm: f64, include_frontmatter: bool) -> Vec<String> {
        self.ensure_a4(margin_mm, include_frontmatter).to_vec()
    }

    /// Returns the cached A4 page count without marshaling every page string into QuickJS.
    pub fn a4_page_count(&mut self, margin_mm: f64, include_frontmatter: bool) -> u32 {
        self.ensure_a4(margin_mm, include_frontmatter).len() as u32
    }

    /// Returns a single A4 page Markdown string by index (used by virtualized `<List>`).
    pub fn a4_page_at(
        &mut self,
        margin_mm: f64,
        include_frontmatter: bool,
        index: u32,
    ) -> Option<String> {
        self.ensure_a4(margin_mm, include_frontmatter)
            .get(index as usize)
            .cloned()
    }

    /// Toggles the N-th task checkbox in-place in Rust, invalidates caches, and returns whether it changed.
    pub fn toggle_task(&mut self, target_index: u32, checked: bool) -> bool {
        if let Some(updated) = toggle_task_in_markdown_str(&self.source, target_index, checked) {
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

    /// Generates and writes a complete A4 PDF 1.4 directly from Rust's owned Markdown source on a background OS thread.
    #[allow(clippy::too_many_arguments)]
    pub async fn export_pdf_to_file_async(
        this: Instance<Self>,
        out_path: String,
        title: String,
        doc_path: Option<String>,
        vault_root: Option<String>,
        vault_assets: Vec<NativeAssetPair>,
        margin_mm: f64,
        show_header: bool,
        show_footer: bool,
        include_frontmatter: bool,
    ) -> Result<u64, String> {
        let src = this.with(|doc| Arc::clone(&doc.source));
        blocking(move || {
            let bytes = crate::export::build_markdown_pdf_bytes(
                &src,
                &title,
                doc_path.as_deref(),
                vault_root.as_deref(),
                &vault_assets,
                margin_mm,
                show_header,
                show_footer,
                include_frontmatter,
            );
            crate::export::write_bytes_to_file(&out_path, &bytes)
        })
        .await
        .map_err(|err| format!("Background Markdown PDF export failed: {err}"))?
    }

    /// Generates and writes a complete OOXML `.docx` directly from Rust's owned Markdown source on a background OS thread.
    #[allow(clippy::too_many_arguments)]
    pub async fn export_docx_to_file_async(
        this: Instance<Self>,
        out_path: String,
        title: String,
        doc_path: Option<String>,
        vault_root: Option<String>,
        vault_assets: Vec<NativeAssetPair>,
        margin_mm: f64,
        show_header: bool,
        show_footer: bool,
        include_frontmatter: bool,
    ) -> Result<u64, String> {
        let src = this.with(|doc| Arc::clone(&doc.source));
        blocking(move || {
            let bytes = crate::export::build_markdown_docx_bytes(
                &src,
                &title,
                doc_path.as_deref(),
                vault_root.as_deref(),
                &vault_assets,
                margin_mm,
                show_header,
                show_footer,
                include_frontmatter,
            );
            crate::export::write_bytes_to_file(&out_path, &bytes)
        })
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

    /// Returns only the raw YAML frontmatter header (or `null`) in O(header) time.
    pub fn extract_raw_frontmatter_yaml(markdown: String) -> Option<String> {
        extract_raw_frontmatter_yaml_str(&markdown)
    }

    /// Extracts typed YAML frontmatter properties, raw YAML text, and body.
    pub fn extract_frontmatter(markdown: String) -> NativeExtractedFrontmatter {
        if let Some(b) = find_frontmatter_bounds(&markdown) {
            let raw_yaml = markdown[b.yaml_start..b.yaml_end].to_owned();
            let properties = parse_yaml_properties_internal(&raw_yaml);
            let body = markdown[b.body_start..].to_owned();
            NativeExtractedFrontmatter {
                properties,
                raw_yaml: Some(raw_yaml),
                body,
            }
        } else {
            let body = markdown
                .strip_prefix('\u{FEFF}')
                .unwrap_or(&markdown)
                .to_owned();
            NativeExtractedFrontmatter {
                properties: Vec::new(),
                raw_yaml: None,
                body,
            }
        }
    }

    /// Strips Obsidian `%%comments%%`, converts `> [!type]` callouts to `:::callout` blocks,
    /// and converts explicit page breaks to `:::pagebreak` blocks while preserving code fences.
    pub fn preprocess_obsidian_for_preview(markdown: String) -> String {
        if !markdown.contains("%%")
            && !markdown.contains("[!")
            && !markdown.contains("pagebreak")
            && !markdown.contains("PAGEBREAK")
        {
            return markdown;
        }

        let lines = split_lines(&markdown);
        let line_count = lines.len();
        let mut out = String::with_capacity(markdown.len() + 128);
        let mut first_out = true;
        let mut in_fence = false;
        let mut fence_byte = 0u8;
        let mut in_comment = false;
        let mut i = 0usize;

        let push_line = |buf: &mut String, first: &mut bool, s: &str| {
            if !*first {
                buf.push('\n');
            }
            *first = false;
            buf.push_str(s);
        };

        while i < line_count {
            let line = lines[i];
            let trimmed = line.trim_start();
            let ch = trimmed.as_bytes().first().copied().unwrap_or(0);

            if matches!(ch, b'`' | b'~')
                && !in_comment
                && let Some((mb, _)) = match_fence_start(line)
            {
                if !in_fence {
                    in_fence = true;
                    fence_byte = mb;
                } else if mb == fence_byte {
                    in_fence = false;
                    fence_byte = 0;
                }
                push_line(&mut out, &mut first_out, line);
                i += 1;
                continue;
            }

            if in_fence {
                push_line(&mut out, &mut first_out, line);
                i += 1;
                continue;
            }

            if in_comment {
                if line.contains("%%") {
                    in_comment = false;
                }
                i += 1;
                continue;
            }
            if ch == b'%' && trimmed.trim_end() == "%%" {
                in_comment = true;
                i += 1;
                continue;
            }

            let cleaned_cow = strip_inline_comments(line);
            let cleaned: &str = &cleaned_cow;

            if matches!(ch, b'-' | b'<' | b'\\') && is_pagebreak_line(cleaned.trim()) {
                push_line(&mut out, &mut first_out, ":::pagebreak");
                push_line(&mut out, &mut first_out, ":::");
                i += 1;
                continue;
            }

            if line.starts_with('>')
                && cleaned.contains("[!")
                && let Some((raw_type, fold, custom_title)) = parse_callout_header(cleaned)
            {
                let label = if custom_title.is_empty() {
                    callout_default_label(raw_type)
                } else {
                    custom_title.to_owned()
                };
                let title: String = label.chars().filter(|&c| c != '[' && c != ']').collect();
                let raw_lower = raw_type.to_ascii_lowercase();
                let header = if let Some(f) = fold {
                    format!(":::callout[{title}]{{type={raw_lower} fold={f}}}")
                } else {
                    format!(":::callout[{title}]{{type={raw_lower}}}")
                };
                push_line(&mut out, &mut first_out, &header);
                i += 1;
                while i < line_count && lines[i].starts_with('>') {
                    let body_line = lines[i]
                        .strip_prefix("> ")
                        .or_else(|| lines[i].strip_prefix('>'))
                        .unwrap_or(lines[i]);
                    let b_clean = strip_inline_comments(body_line);
                    push_line(&mut out, &mut first_out, &b_clean);
                    i += 1;
                }
                push_line(&mut out, &mut first_out, ":::");
                continue;
            }

            push_line(&mut out, &mut first_out, cleaned);
            i += 1;
        }

        out
    }

    /// Toggles the `target_index`-th Markdown task checkbox outside fenced code blocks.
    pub fn toggle_task_in_markdown(markdown: String, target_index: u32, checked: bool) -> String {
        toggle_task_in_markdown_str(&markdown, target_index, checked).unwrap_or(markdown)
    }

    /// Extracts all Markdown headings outside fenced code blocks with line numbers and anchors.
    pub fn extract_headings(markdown: String) -> Vec<NativeHeading> {
        extract_headings_str(&markdown)
    }

    /// Splits large Markdown documents into virtualizable Reading View section chunks while
    /// preserving exact global task-checkbox offsets and fenced code block boundaries.
    pub fn split_markdown_into_reading_chunks(
        source: String,
        target_chunk_chars: u32,
    ) -> Vec<NativeReadingChunk> {
        split_markdown_into_reading_chunks_str(&source, target_chunk_chars)
    }

    /// Parses Markdown + Obsidian conventions into structured blocks for PDF/DOCX export.
    pub fn parse_markdown_blocks(
        source: String,
        include_frontmatter: bool,
        parse_inline: bool,
    ) -> Vec<NativeExportBlock> {
        parse_markdown_blocks_internal(&source, include_frontmatter, parse_inline).1
    }

    /// Paginates Markdown into realistic A4 page Markdown sheets respecting explicit breaks.
    pub fn paginate_markdown_for_a4(
        source: String,
        margin_mm: f64,
        include_frontmatter: bool,
    ) -> Vec<String> {
        paginate_markdown_for_a4_str(&source, margin_mm, include_frontmatter)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tables_are_read_however_their_separator_is_written() {
        let table = |md: &str| {
            let (_, blocks) = parse_markdown_blocks_internal(md, false, true);
            let block = blocks.into_iter().next().unwrap();
            (block.kind, block.headers, block.alignments, block.rows)
        };
        for md in [
            "| a | b |\n| :-- | -: |\n| 1 | 2 |\n",
            "| a | b |\n|:-|-:|\n| 1 | 2 |\n",
            "| a | b\n| - | -:\n| 1 | 2\n",
            "a | b\n--- | ---:\n1 | 2\n",
        ] {
            let (kind, headers, alignments, rows) = table(md);
            assert_eq!(kind, "table", "{md}");
            assert_eq!(headers, ["a", "b"], "{md}");
            assert_eq!(alignments, ["left", "right"], "{md}");
            assert_eq!(rows, [["1", "2"]], "{md}");
        }
        assert_eq!(table("| a |\n| - |\n| 1 |\n").1, ["a"]);
        assert_ne!(table("a | b\n: | -\n").0, "table");
    }

    #[test]
    fn computes_stats_frontmatter_callouts_and_tasks() {
        let md = "---\ntitle: Stats\ntags: [one, two]\ncount: 42\nactive: true\n---\n# Title\nHello   world\nSecond line here\n> [!tip]+ Pro Tip\n> Keep it %%hidden%% fast\n- [ ] Task 0\n- [x] Task 1\n";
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

        let toggled = MarkdownNative::toggle_task_in_markdown(md.to_owned(), 0, true);
        assert!(toggled.contains("- [x] Task 0"));

        let headings = MarkdownNative::extract_headings(md.to_owned());
        assert_eq!(headings.len(), 1);
        assert_eq!(headings[0].anchor, "title");
    }

    #[test]
    fn reading_chunks_preserve_fences_and_task_offsets() {
        let big_md = [
            "---\ntitle: Chunk Test\n---",
            "# Section 1",
            "- [ ] Task 0",
            "```md\n# Fake heading in fence\n- [ ] Not a task\n```",
            &"x".repeat(400),
            "## Section 2",
            "- [x] Task 1",
            "- [ ] Task 2",
        ]
        .join("\n");

        let chunks = MarkdownNative::split_markdown_into_reading_chunks(big_md, 300);
        assert_eq!(chunks.len(), 2);
        assert!(chunks[0].has_frontmatter);
        assert_eq!(chunks[0].task_offset, 0);
        assert!(!chunks[1].has_frontmatter);
        assert_eq!(chunks[1].task_offset, 1);
    }
}
