//! High-performance RFC 4180 CSV/TSV engine backed by a contiguous UTF-8 arena.
//!
//! Stores all cells of even 500,000+ row CSVs in a single flat string arena plus
//! compact `(offset, len)` spans behind copy-on-write `Arc<CsvData>`, so off-screen
//! rows never allocate QuickJS strings or arrays, and disk saves / PDF / DOCX exports
//! stream directly on background OS threads with zero arena cloning.
//!
//! v1.5.0 upgrades:
//! - Multi-core chunked parallel parsing (`std::thread::scope`) for >= 1.5 MB CSVs
//! - Zero-haystack ASCII case-insensitive streaming filter (0 bytes extra RAM, multi-core)
//! - Parallel numeric column parsing + O(N) 11-bit LSD radix sort with zero-diff pass skipping
//! - Direct-to-disk buffered Rust CSV writer (`saveToFileAsync`) lifting QuickJS's 8 MiB limit

use std::cmp::Ordering;
use std::sync::Arc;

use nsh_core::prelude::*;

use crate::textio::{NativeTextFormat, encode, is_utf8, read_text_file, write_file};

/// Column metadata inferred from CSV headers and sampled rows.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct NativeCsvColumnMeta {
    /// Stable column key (`c0`, `c1`, ...).
    pub key: String,
    /// Zero-based column index.
    pub index: u32,
    /// Display header title.
    pub title: String,
    /// Whether >= 80% of sampled non-empty values parse as numbers.
    pub is_numeric: bool,
    /// Suggested initial column width in points.
    pub suggested_width: u32,
}

/// Complete parsed CSV snapshot returned by stateless [`CsvNative::parse_csv`].
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct NativeCsvDocument {
    /// Detected or explicit delimiter (`","`, `"\t"`, or `";"`).
    pub delimiter: String,
    /// Normalized column headers.
    pub headers: Vec<String>,
    /// Normalized rows (all padded/truncated to `headers.len()`).
    pub rows: Vec<Vec<String>>,
    /// Column type and width metadata.
    pub columns: Vec<NativeCsvColumnMeta>,
}

/// Compact cell span inside [`CsvData::arena`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct CellSpan {
    pub(crate) start: u32,
    pub(crate) len: u32,
}

impl CellSpan {
    pub(crate) const EMPTY: Self = Self { start: 0, len: 0 };

    #[inline]
    pub(crate) fn as_str(self, arena: &str) -> &str {
        if self.len == 0 {
            return "";
        }
        let s = self.start as usize;
        let e = s + self.len as usize;
        &arena[s..e]
    }
}

/// Sentinel start offset indicating a row has unescaped/edited cells and must scan cell-by-cell.
const RAW_RANGE_INVALID: u32 = u32::MAX;

/// Copy-on-write immutable CSV data storage shared with background save & export threads via `Arc`.
#[derive(Clone)]
pub(crate) struct CsvData {
    pub(crate) arena: String,
    pub(crate) delimiter: u8,
    pub(crate) headers: Vec<String>,
    pub(crate) spans: Vec<CellSpan>,
    /// Per-row raw byte bounds `(start, end)` inside `arena`, or `(RAW_RANGE_INVALID, 0)`
    /// if the row contained unescaped `""`/`\r\n` sequences or was edited in-place.
    pub(crate) row_raw_ranges: Vec<(u32, u32)>,
    pub(crate) row_count: usize,
    pub(crate) col_count: usize,
    pub(crate) columns: Vec<NativeCsvColumnMeta>,
    pub(crate) is_ascii: bool,
    /// Raw byte bounds of the header record inside `arena`, while it still says what `headers` do.
    header_raw: Option<(u32, u32)>,
    /// Whether the last record ends with a line break.
    final_newline: bool,
    /// Lines the table does not show, because nothing is on them: see [`BlankLine`].
    blank_lines: Vec<BlankLine>,
}

/// A line with nothing on it: the row it stands above (the row count for those after the last row), and its
/// raw byte bounds inside `arena`. They are kept in the order of the file.
#[derive(Clone, Copy)]
struct BlankLine {
    above: usize,
    raw: (u32, u32),
}

impl CsvData {
    #[inline]
    pub(crate) fn cell_str(&self, row: usize, col: usize) -> &str {
        if row >= self.row_count || col >= self.col_count {
            return "";
        }
        self.spans[row * self.col_count + col].as_str(&self.arena)
    }

    #[inline]
    pub(crate) fn headers_slice(&self) -> &[String] {
        &self.headers
    }

    #[inline]
    pub(crate) fn columns_slice(&self) -> &[NativeCsvColumnMeta] {
        &self.columns
    }

    #[inline]
    pub(crate) fn row_count_usize(&self) -> usize {
        self.row_count
    }

    fn alloc_str(&mut self, value: &str) -> CellSpan {
        if value.is_empty() {
            return CellSpan::EMPTY;
        }
        if !value.is_ascii() {
            self.is_ascii = false;
        }
        let start = self.arena.len() as u32;
        self.arena.push_str(value);
        CellSpan {
            start,
            len: value.len() as u32,
        }
    }
}

#[inline]
fn worker_thread_count(max_workers: usize) -> usize {
    std::thread::available_parallelism()
        .map(std::num::NonZeroUsize::get)
        .unwrap_or(4)
        .clamp(1, max_workers)
}

/// A cell in quotes at the start of `text`, and what follows it. `None` for text that only starts with a quote.
fn quoted_clipboard_cell(text: &str) -> Option<(String, &str)> {
    let mut rest = text.strip_prefix('"')?;
    let mut cell = String::new();
    loop {
        let (inside, after) = rest.split_once('"')?;
        cell.push_str(inside);
        if let Some(more) = after.strip_prefix('"') {
            cell.push('"');
            rest = more;
        } else if after.is_empty() || after.starts_with(['\t', '\n']) || after.starts_with("\r\n") {
            return Some((cell.replace("\r\n", "\n"), after));
        } else {
            return None;
        }
    }
}

pub(crate) fn parse_clipboard_text(text: &str) -> Vec<Vec<String>> {
    let text = text.strip_suffix('\n').unwrap_or(text);
    let mut rest = text.strip_suffix('\r').unwrap_or(text);
    let mut rows = Vec::new();
    let mut row = Vec::new();
    loop {
        let (cell, after) = quoted_clipboard_cell(rest).unwrap_or_else(|| {
            let (cell, after) = rest.split_at(rest.find(['\t', '\n']).unwrap_or(rest.len()));
            (cell.strip_suffix('\r').unwrap_or(cell).to_owned(), after)
        });
        row.push(cell);
        if let Some(next) = after.strip_prefix('\t') {
            rest = next;
            continue;
        }
        rows.push(std::mem::take(&mut row));
        let Some((_, next)) = after.split_once('\n') else {
            return rows;
        };
        rest = next;
    }
}

/// Detects whether a CSV/TSV file uses comma, tab, or semicolon delimiter in O(1) time
/// by inspecting at most the first 5 non-empty lines outside quotes.
#[must_use]
pub fn detect_delimiter_byte(text: &str, file_path: Option<&str>) -> u8 {
    if let Some(p) = file_path
        && p.to_ascii_lowercase().ends_with(".tsv")
    {
        return b'\t';
    }

    let bytes = strip_utf8_bom(text).as_bytes();
    let len = bytes.len();
    let mut i = 0usize;
    let mut commas = 0u32;
    let mut tabs = 0u32;
    let mut semis = 0u32;
    let mut non_empty_lines = 0u32;

    while i < len && non_empty_lines < 5 {
        let mut line_end = i;
        while line_end < len && bytes[line_end] != b'\n' {
            line_end += 1;
        }
        let mut end = line_end;
        if end > i && bytes[end - 1] == b'\r' {
            end -= 1;
        }

        let mut p = i;
        while p < end && bytes[p] <= b' ' {
            p += 1;
        }
        if p < end {
            non_empty_lines += 1;
            let mut in_quotes = false;
            for &b in &bytes[i..end] {
                if b == b'"' {
                    in_quotes = !in_quotes;
                } else if !in_quotes {
                    match b {
                        b',' => commas += 1,
                        b'\t' => tabs += 1,
                        b';' => semis += 1,
                        _ => {}
                    }
                }
            }
        }
        i = if line_end < len { line_end + 1 } else { len };
    }

    if non_empty_lines == 0 {
        return b',';
    }
    if tabs > commas && tabs >= semis {
        b'\t'
    } else if semis > commas && semis > tabs {
        b';'
    } else {
        b','
    }
}

#[inline]
fn strip_utf8_bom(s: &str) -> &str {
    s.strip_prefix('\u{FEFF}').unwrap_or(s)
}

#[inline]
fn parse_explicit_delimiter(explicit: Option<&str>) -> Option<u8> {
    match explicit {
        Some("\t") => Some(b'\t'),
        Some(";") => Some(b';'),
        Some(",") => Some(b','),
        _ => None,
    }
}

#[inline]
fn delimiter_to_string(delim: u8) -> String {
    match delim {
        b'\t' => "\t".to_owned(),
        b';' => ";".to_owned(),
        _ => ",".to_owned(),
    }
}

/// Parses numeric, currency (`$`, `€`, `£`, `¥`), comma-grouped, percentage, or scientific
/// notation cells into finite `f64`. Matches `src/lib/csv.ts::parseNumericCell` semantics.
#[must_use]
pub fn parse_numeric_cell(raw: &str) -> Option<f64> {
    let bytes = raw.as_bytes();
    if bytes.is_empty() {
        return None;
    }

    // Ultra-fast path for plain ASCII numbers (90%+ of numeric CSV cells)
    let first = bytes[0];
    if (first.is_ascii_digit() || first == b'-' || first == b'+' || first == b'.')
        && let Ok(v) = raw.parse::<f64>()
        && v.is_finite()
    {
        return Some(v);
    }

    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }

    // Strip optional leading currency symbol or '+'
    let mut s = trimmed;
    if let Some(rest) = s
        .strip_prefix('$')
        .or_else(|| s.strip_prefix('+'))
        .or_else(|| s.strip_prefix('€'))
        .or_else(|| s.strip_prefix('£'))
        .or_else(|| s.strip_prefix('¥'))
    {
        s = rest.trim_start();
        if s.is_empty() {
            return None;
        }
    }

    // Strip optional trailing '%'
    if let Some(rest) = s.strip_suffix('%') {
        s = rest.trim_end();
        if s.is_empty() {
            return None;
        }
    }

    let sb = s.as_bytes();
    let mut neg = false;
    let mut idx = 0usize;
    if sb[0] == b'-' {
        neg = true;
        idx = 1;
    } else if sb[0] == b'+' {
        idx = 1;
    }
    if idx >= sb.len() {
        return None;
    }

    let mut int_part = 0f64;
    let mut frac_part = 0f64;
    let mut frac_div = 1f64;
    let mut saw_dot = false;
    let mut digits = 0u32;
    let mut needs_fallback = false;

    for &b in &sb[idx..] {
        if b.is_ascii_digit() {
            let d = f64::from(b - b'0');
            digits += 1;
            if !saw_dot {
                int_part = int_part * 10.0 + d;
            } else {
                frac_part = frac_part * 10.0 + d;
                frac_div *= 10.0;
            }
        } else if b == b'.' {
            if saw_dot {
                return None;
            }
            saw_dot = true;
        } else if b == b',' || b == b'%' || b <= b' ' {
            continue;
        } else if b == b'e' || b == b'E' {
            needs_fallback = true;
            break;
        } else {
            return None;
        }
    }

    if digits == 0 {
        return None;
    }
    if !needs_fallback {
        let out = if saw_dot {
            int_part + frac_part / frac_div
        } else {
            int_part
        };
        let signed = if neg { -out } else { out };
        return signed.is_finite().then_some(signed);
    }

    let mut cleaned = String::with_capacity(s.len());
    for ch in s.chars() {
        if ch != '%' && ch != ',' && !ch.is_whitespace() {
            cleaned.push(ch);
        }
    }
    if cleaned.is_empty() || cleaned == "-" || cleaned == "." {
        return None;
    }
    cleaned.parse::<f64>().ok().filter(|v| v.is_finite())
}

/// Natural case-insensitive comparison matching `Intl.Collator({ numeric: true, sensitivity: "base" })`
/// on ASCII text and embedded integers, with clean UTF-8 lowercase fallback.
#[must_use]
pub fn cmp_natural_ci(a: &str, b: &str) -> Ordering {
    let ab = a.as_bytes();
    let bb = b.as_bytes();
    let mut ia = 0usize;
    let mut ib = 0usize;

    while ia < ab.len() && ib < bb.len() {
        let ca = ab[ia];
        let cb = bb[ib];

        if ca.is_ascii_digit() && cb.is_ascii_digit() {
            let start_a = ia;
            while ia < ab.len() && ab[ia].is_ascii_digit() {
                ia += 1;
            }
            let start_b = ib;
            while ib < bb.len() && bb[ib].is_ascii_digit() {
                ib += 1;
            }
            let mut za = start_a;
            while za + 1 < ia && ab[za] == b'0' {
                za += 1;
            }
            let mut zb = start_b;
            while zb + 1 < ib && bb[zb] == b'0' {
                zb += 1;
            }
            let len_a = ia - za;
            let len_b = ib - zb;
            let ord = len_a
                .cmp(&len_b)
                .then_with(|| ab[za..ia].cmp(&bb[zb..ib]))
                .then_with(|| (ia - start_a).cmp(&(ib - start_b)));
            if ord != Ordering::Equal {
                return ord;
            }
            continue;
        }

        if ca < 0x80 && cb < 0x80 {
            let la = ca.to_ascii_lowercase();
            let lb = cb.to_ascii_lowercase();
            if la != lb {
                return la.cmp(&lb);
            }
            ia += 1;
            ib += 1;
        } else {
            let ch_a = a[ia..].chars().next().unwrap();
            let ch_b = b[ib..].chars().next().unwrap();
            let ord = ch_a.to_lowercase().cmp(ch_b.to_lowercase());
            if ord != Ordering::Equal {
                return ord;
            }
            ia += ch_a.len_utf8();
            ib += ch_b.len_utf8();
        }
    }

    ab.len().cmp(&bb.len())
}

/// Escapes and appends a single CSV cell to `out` according to RFC 4180.
#[inline]
pub fn push_escaped_csv_cell(out: &mut String, cell: &str, delim: u8) {
    let needs_quote = cell
        .as_bytes()
        .iter()
        .any(|&b| b == delim || b == b'"' || b == b'\n' || b == b'\r');
    if !needs_quote {
        out.push_str(cell);
        return;
    }
    out.push('"');
    for ch in cell.chars() {
        if ch == '"' {
            out.push_str("\"\"");
        } else {
            out.push(ch);
        }
    }
    out.push('"');
}

#[inline]
fn write_escaped_csv_cell_io<W: std::io::Write>(
    w: &mut W,
    cell: &str,
    delim: u8,
) -> std::io::Result<u64> {
    let bytes = cell.as_bytes();
    let needs_quote = bytes
        .iter()
        .any(|&b| b == delim || b == b'"' || b == b'\n' || b == b'\r');
    if !needs_quote {
        w.write_all(bytes)?;
        return Ok(bytes.len() as u64);
    }
    w.write_all(b"\"")?;
    let mut written = 2u64;
    let mut seg_start = 0usize;
    for (i, &b) in bytes.iter().enumerate() {
        if b == b'"' {
            if seg_start < i {
                w.write_all(&bytes[seg_start..i])?;
                written += (i - seg_start) as u64;
            }
            w.write_all(b"\"\"")?;
            written += 2;
            seg_start = i + 1;
        }
    }
    if seg_start < bytes.len() {
        w.write_all(&bytes[seg_start..])?;
        written += (bytes.len() - seg_start) as u64;
    }
    w.write_all(b"\"")?;
    Ok(written)
}

/// Writes a [`CsvData`] arena as RFC 4180 CSV/TSV. A record nobody edited keeps its own text, so saving
/// one changed cell does not requote the rest of the file.
fn write_csv<W: std::io::Write>(data: &CsvData, w: &mut W, newline: &str) -> std::io::Result<()> {
    let delimiter = [data.delimiter];
    let raw = |(start, end): (u32, u32)| &data.arena.as_bytes()[start as usize..end as usize];

    if let Some(range) = data.header_raw {
        w.write_all(raw(range))?;
    } else {
        for (c, header) in data.headers.iter().enumerate() {
            if c > 0 {
                w.write_all(&delimiter)?;
            }
            write_escaped_csv_cell_io(w, header, data.delimiter)?;
        }
    }

    let mut blank_lines = data.blank_lines.iter().peekable();
    for r in 0..=data.row_count {
        while let Some(line) = blank_lines.next_if(|line| line.above <= r) {
            w.write_all(newline.as_bytes())?;
            w.write_all(raw(line.raw))?;
        }
        if r == data.row_count {
            break;
        }
        w.write_all(newline.as_bytes())?;
        let range = data.row_raw_ranges[r];
        if range.0 != RAW_RANGE_INVALID {
            w.write_all(raw(range))?;
            continue;
        }
        let base = r * data.col_count;
        for c in 0..data.col_count {
            if c > 0 {
                w.write_all(&delimiter)?;
            }
            let cell = data.spans[base + c].as_str(&data.arena);
            // An empty cell alone in its record would read as a blank line.
            if cell.is_empty() && data.col_count == 1 {
                w.write_all(b"\"\"")?;
            }
            write_escaped_csv_cell_io(w, cell, data.delimiter)?;
        }
    }
    if data.final_newline {
        w.write_all(newline.as_bytes())?;
    }
    Ok(())
}

/// Streams a [`CsvData`] arena directly to disk, stored as `format` says. Returns the byte count.
pub(crate) fn write_csv_data_to_file(
    data: &CsvData,
    file_path: &str,
    format: &NativeTextFormat,
) -> Result<u64, String> {
    let newline = if format.crlf { "\r\n" } else { "\n" };
    if is_utf8(format) {
        write_file(file_path, |w| {
            if format.bom {
                std::io::Write::write_all(w, "\u{FEFF}".as_bytes())?;
            }
            write_csv(data, w, newline)
        })?;
    } else {
        let bytes = encode(&csv_text(data, newline)?, format);
        write_file(file_path, |w| std::io::Write::write_all(w, &bytes))?;
    }
    std::fs::metadata(file_path)
        .map(|m| m.len())
        .map_err(|e| format!("Could not read `{file_path}` back: {e}"))
}

fn csv_text(data: &CsvData, newline: &str) -> Result<String, String> {
    let mut out = Vec::with_capacity(data.arena.len() + data.row_count * data.col_count + 64);
    write_csv(data, &mut out, newline).map_err(|e| e.to_string())?;
    String::from_utf8(out).map_err(|e| e.to_string())
}

/* ── Single-Pass & Multi-Core Parallel RFC 4180 Arena Parser ── */

struct ParsedArena {
    arena: String,
    delimiter: u8,
    headers: Vec<String>,
    spans: Vec<CellSpan>,
    row_raw_ranges: Vec<(u32, u32)>,
    row_count: usize,
    col_count: usize,
    is_ascii: bool,
    header_raw: Option<(u32, u32)>,
    blank_lines: Vec<BlankLine>,
}

/// Output produced by scanning a contiguous byte slice `[start..end)` of `arena`.
struct ChunkParseOut {
    spans: Vec<CellSpan>,
    record_starts: Vec<usize>,
    row_raw_ranges: Vec<(u32, u32)>,
    unescaped: String,
    /// `(span_idx_in_chunk, offset_in_local_unescaped, len)` for cells needing arena append fixup.
    unescaped_fixups: Vec<(usize, u32, u32)>,
    max_cols: usize,
    ended_in_open_quote: bool,
    is_ascii: bool,
}

/// Scans `text[slice_start..slice_end]` into record spans and per-row raw byte bounds.
/// All non-unescaped `CellSpan::start` values are absolute byte offsets inside `text`.
fn parse_chunk(
    text: &str,
    slice_start: usize,
    slice_end: usize,
    delimiter: u8,
    is_final_chunk: bool,
    bom_offset: usize,
) -> ChunkParseOut {
    let bytes = text.as_bytes();
    let chunk_len = slice_end - slice_start;
    let mut unescaped = String::new();
    let mut unescaped_fixups: Vec<(usize, u32, u32)> = Vec::new();
    let mut spans: Vec<CellSpan> = Vec::with_capacity((chunk_len / 12).max(16));
    let mut record_starts: Vec<usize> = Vec::with_capacity((chunk_len / 64).max(8));
    let mut row_raw_ranges: Vec<(u32, u32)> = Vec::with_capacity((chunk_len / 64).max(8));
    let mut max_cols = 1usize;
    let mut ended_in_open_quote = false;
    let mut pos = slice_start;

    while pos <= slice_end {
        if pos == slice_end {
            if is_final_chunk && slice_end > bom_offset && bytes[slice_end - 1] == b'\n' {
                record_starts.push(spans.len());
                spans.push(CellSpan::EMPTY);
                row_raw_ranges.push((slice_end as u32, slice_end as u32));
            }
            break;
        }

        let rec_start = spans.len();
        let raw_row_start = pos;
        let mut row_had_unescape = false;
        record_starts.push(rec_start);

        loop {
            if pos >= slice_end {
                spans.push(CellSpan::EMPTY);
                break;
            }
            if bytes[pos] == b'"' {
                pos += 1;
                let inner_start = pos;
                let mut seg_start = pos;
                let mut needs_unescape = false;
                let mut u_local_start = 0u32;
                let mut closed = false;
                let mut inner_end = pos;

                while pos < slice_end {
                    let b = bytes[pos];
                    if b == b'"' {
                        if pos + 1 < slice_end && bytes[pos + 1] == b'"' {
                            if !needs_unescape {
                                needs_unescape = true;
                                u_local_start = unescaped.len() as u32;
                            }
                            if seg_start < pos {
                                unescaped.push_str(&text[seg_start..pos]);
                            }
                            unescaped.push('"');
                            pos += 2;
                            seg_start = pos;
                        } else {
                            if needs_unescape && seg_start < pos {
                                unescaped.push_str(&text[seg_start..pos]);
                            }
                            inner_end = pos;
                            pos += 1;
                            closed = true;
                            break;
                        }
                    } else if b == b'\r' && pos + 1 < slice_end && bytes[pos + 1] == b'\n' {
                        if !needs_unescape {
                            needs_unescape = true;
                            u_local_start = unescaped.len() as u32;
                        }
                        if seg_start < pos {
                            unescaped.push_str(&text[seg_start..pos]);
                        }
                        unescaped.push('\n');
                        pos += 2;
                        seg_start = pos;
                    } else {
                        pos += 1;
                    }
                }

                if !closed {
                    ended_in_open_quote = true;
                    inner_end = slice_end;
                    if needs_unescape && seg_start < slice_end {
                        unescaped.push_str(&text[seg_start..slice_end]);
                    }
                }

                // Consume any trailing unquoted characters before delimiter/newline
                let extra_start = pos;
                while pos < slice_end
                    && bytes[pos] != delimiter
                    && bytes[pos] != b'\n'
                    && bytes[pos] != b'\r'
                {
                    pos += 1;
                }

                if extra_start < pos {
                    if !needs_unescape {
                        needs_unescape = true;
                        u_local_start = unescaped.len() as u32;
                        unescaped.push_str(&text[inner_start..inner_end]);
                    }
                    unescaped.push_str(&text[extra_start..pos]);
                }

                if needs_unescape {
                    row_had_unescape = true;
                    let cell_len = (unescaped.len() as u32) - u_local_start;
                    let span_idx = spans.len();
                    spans.push(CellSpan::EMPTY);
                    unescaped_fixups.push((span_idx, u_local_start, cell_len));
                } else if inner_start == inner_end {
                    spans.push(CellSpan::EMPTY);
                } else {
                    spans.push(CellSpan {
                        start: inner_start as u32,
                        len: (inner_end - inner_start) as u32,
                    });
                }
            } else {
                let start = pos;
                let rel_end = bytes[pos..slice_end]
                    .iter()
                    .position(|&b| b == delimiter || b == b'\n' || b == b'\r')
                    .unwrap_or(slice_end - pos);
                pos += rel_end;
                if rel_end == 0 {
                    spans.push(CellSpan::EMPTY);
                } else {
                    spans.push(CellSpan {
                        start: start as u32,
                        len: rel_end as u32,
                    });
                }
            }

            if pos < slice_end && bytes[pos] == delimiter {
                pos += 1;
                continue;
            }
            let raw_row_end = pos;
            if pos < slice_end && bytes[pos] == b'\r' {
                pos += 1;
                if pos < slice_end && bytes[pos] == b'\n' {
                    pos += 1;
                }
            } else if pos < slice_end && bytes[pos] == b'\n' {
                pos += 1;
            }
            if row_had_unescape {
                row_raw_ranges.push((RAW_RANGE_INVALID, 0));
            } else {
                row_raw_ranges.push((raw_row_start as u32, raw_row_end as u32));
            }
            break;
        }

        if row_raw_ranges.len() < record_starts.len() {
            if row_had_unescape {
                row_raw_ranges.push((RAW_RANGE_INVALID, 0));
            } else {
                row_raw_ranges.push((raw_row_start as u32, pos as u32));
            }
        }

        let rec_cols = spans.len() - rec_start;
        if rec_cols > max_cols {
            max_cols = rec_cols;
        }
    }

    let is_ascii = bytes[slice_start..slice_end].is_ascii();
    ChunkParseOut {
        spans,
        record_starts,
        row_raw_ranges,
        unescaped,
        unescaped_fixups,
        max_cols,
        ended_in_open_quote,
        is_ascii,
    }
}

/// `text_len` is the length of the file's text, which the unescaped cells follow in `arena`.
fn finalize_parsed_arena(
    mut arena: String,
    text_len: usize,
    delimiter: u8,
    records: ChunkParseOut,
) -> ParsedArena {
    let ChunkParseOut {
        spans: mut raw_spans,
        mut record_starts,
        mut row_raw_ranges,
        max_cols,
        is_ascii,
        ..
    } = records;

    // The lines after the last record have nothing on them. What follows the final line break is not a line.
    let mut blank_lines: Vec<BlankLine> = Vec::new();
    let mut lines_after: Vec<(u32, u32)> = Vec::new();
    while record_starts.len() > 1 {
        let raw = *row_raw_ranges.last().unwrap();
        if raw.0 != raw.1 {
            break;
        }
        raw_spans.truncate(record_starts.pop().unwrap());
        row_raw_ranges.pop();
        if (raw.0 as usize) < text_len {
            lines_after.push(raw);
        }
    }

    let total_records = record_starts.len();
    if total_records == 0 {
        return ParsedArena {
            arena: String::new(),
            delimiter,
            headers: vec!["Column 1".to_owned()],
            spans: Vec::new(),
            row_raw_ranges: Vec::new(),
            row_count: 0,
            col_count: 1,
            is_ascii: true,
            header_raw: None,
            blank_lines,
        };
    }

    // Extract headers from record 0
    let header_raw = row_raw_ranges
        .first()
        .copied()
        .filter(|range| range.0 != RAW_RANGE_INVALID);
    let hdr_start = record_starts[0];
    let hdr_end = if total_records > 1 {
        record_starts[1]
    } else {
        raw_spans.len()
    };
    let mut headers = Vec::with_capacity(max_cols);
    for c in 0..max_cols {
        let title = if hdr_start + c < hdr_end {
            raw_spans[hdr_start + c].as_str(&arena).trim()
        } else {
            ""
        };
        if title.is_empty() {
            headers.push(format!("Column {}", c + 1));
        } else {
            headers.push(title.to_owned());
        }
    }

    let data_records = total_records - 1;
    let mut uniform = true;
    for r in 1..total_records {
        let s = record_starts[r];
        let e = if r + 1 < total_records {
            record_starts[r + 1]
        } else {
            raw_spans.len()
        };
        if e - s != max_cols {
            uniform = false;
            break;
        }
    }

    let (spans, final_ranges, row_count) = if uniform && data_records > 0 {
        let first_data = record_starts[1];
        let keep = raw_spans.len() - first_data;
        raw_spans.copy_within(first_data.., 0);
        raw_spans.truncate(keep);
        row_raw_ranges.copy_within(1..total_records, 0);
        row_raw_ranges.truncate(data_records);
        (raw_spans, row_raw_ranges, data_records)
    } else {
        let mut flat = Vec::with_capacity(data_records * max_cols);
        let mut ranges = Vec::with_capacity(data_records);
        let mut rows_kept = 0usize;
        for r in 1..total_records {
            let s = record_starts[r];
            let e = if r + 1 < total_records {
                record_starts[r + 1]
            } else {
                raw_spans.len()
            };
            let r_len = e - s;
            let raw = row_raw_ranges[r];
            if r_len == 1
                && max_cols > 1
                && raw.0 != RAW_RANGE_INVALID
                && raw_spans[s].as_str(&arena).trim().is_empty()
            {
                blank_lines.push(BlankLine {
                    above: rows_kept,
                    raw,
                });
                continue;
            }
            let copy_len = r_len.min(max_cols);
            flat.extend_from_slice(&raw_spans[s..s + copy_len]);
            for _ in copy_len..max_cols {
                flat.push(CellSpan::EMPTY);
            }
            ranges.push(raw);
            rows_kept += 1;
        }
        (flat, ranges, rows_kept)
    };

    blank_lines.extend(lines_after.into_iter().rev().map(|raw| BlankLine {
        above: row_count,
        raw,
    }));

    if arena.is_empty() {
        arena.shrink_to_fit();
    }

    ParsedArena {
        arena,
        delimiter,
        headers,
        spans,
        row_raw_ranges: final_ranges,
        row_count,
        col_count: max_cols,
        is_ascii,
        header_raw,
        blank_lines,
    }
}

fn parse_into_arena_sequential(mut arena: String, bom_offset: usize, delimiter: u8) -> ParsedArena {
    let text_len = arena.len();
    let mut chunk = parse_chunk(&arena, bom_offset, arena.len(), delimiter, true, bom_offset);
    if !chunk.unescaped.is_empty() {
        let base_len = arena.len() as u32;
        arena.push_str(&chunk.unescaped);
        for (span_idx, local_off, len) in std::mem::take(&mut chunk.unescaped_fixups) {
            chunk.spans[span_idx] = CellSpan {
                start: base_len + local_off,
                len,
            };
        }
    }
    finalize_parsed_arena(arena, text_len, delimiter, chunk)
}

fn parse_into_arena_parallel(mut arena: String, bom_offset: usize, delimiter: u8) -> ParsedArena {
    let workers = worker_thread_count(8);
    let len = arena.len();
    if workers <= 1 || len - bom_offset < 1_500_000 {
        return parse_into_arena_sequential(arena, bom_offset, delimiter);
    }

    // Build newline-aligned split boundaries `[cuts[0], cuts[1], ..., cuts[k]]`.
    let bytes = arena.as_bytes();
    let mut cuts = Vec::with_capacity(workers + 1);
    cuts.push(bom_offset);
    let usable = len - bom_offset;
    for t in 1..workers {
        let approx = bom_offset + (usable * t) / workers;
        let prev = *cuts.last().unwrap();
        if approx <= prev {
            continue;
        }
        if let Some(rel_nl) = bytes[approx..].iter().position(|&b| b == b'\n') {
            let cut = approx + rel_nl + 1;
            if cut > prev && cut < len {
                cuts.push(cut);
            }
        }
    }
    cuts.push(len);

    let chunk_count = cuts.len() - 1;
    if chunk_count <= 1 {
        return parse_into_arena_sequential(arena, bom_offset, delimiter);
    }

    let text: &str = &arena;
    let chunks: Vec<ChunkParseOut> = std::thread::scope(|s| {
        let mut handles = Vec::with_capacity(chunk_count);
        for i in 0..chunk_count {
            let c_start = cuts[i];
            let c_end = cuts[i + 1];
            let is_final = i + 1 == chunk_count;
            handles.push(
                s.spawn(move || parse_chunk(text, c_start, c_end, delimiter, is_final, bom_offset)),
            );
        }
        handles
            .into_iter()
            .map(|h| h.join().expect("CSV chunk worker panicked"))
            .collect()
    });

    // By induction from `cuts[0] = bom_offset`: if every non-final chunk ended outside quotes,
    // every single chunk boundary was a true RFC 4180 record start. Otherwise fall back cleanly.
    if chunks[..chunk_count - 1]
        .iter()
        .any(|c| c.ended_in_open_quote)
    {
        return parse_into_arena_sequential(arena, bom_offset, delimiter);
    }

    let total_spans: usize = chunks.iter().map(|c| c.spans.len()).sum();
    let total_records: usize = chunks.iter().map(|c| c.record_starts.len()).sum();
    let mut all_spans = Vec::with_capacity(total_spans);
    let mut all_rec_starts = Vec::with_capacity(total_records);
    let mut all_raw_ranges = Vec::with_capacity(total_records);
    let mut max_cols = 1usize;
    let mut is_ascii = true;

    for mut chunk in chunks {
        if chunk.max_cols > max_cols {
            max_cols = chunk.max_cols;
        }
        is_ascii &= chunk.is_ascii;

        if !chunk.unescaped.is_empty() {
            let base_len = arena.len() as u32;
            arena.push_str(&chunk.unescaped);
            for (span_idx, local_off, len) in chunk.unescaped_fixups {
                chunk.spans[span_idx] = CellSpan {
                    start: base_len + local_off,
                    len,
                };
            }
        }

        let span_base = all_spans.len();
        for rs in chunk.record_starts {
            all_rec_starts.push(span_base + rs);
        }
        all_spans.extend(chunk.spans);
        all_raw_ranges.extend(chunk.row_raw_ranges);
    }

    let records = ChunkParseOut {
        spans: all_spans,
        record_starts: all_rec_starts,
        row_raw_ranges: all_raw_ranges,
        unescaped: String::new(),
        unescaped_fixups: Vec::new(),
        max_cols,
        ended_in_open_quote: false,
        is_ascii,
    };
    finalize_parsed_arena(arena, len, delimiter, records)
}

fn parse_into_arena(
    arena: String,
    explicit_delim: Option<u8>,
    file_path: Option<&str>,
) -> ParsedArena {
    let bom_offset = if arena.starts_with('\u{FEFF}') { 3 } else { 0 };
    let delimiter =
        explicit_delim.unwrap_or_else(|| detect_delimiter_byte(&arena[bom_offset..], file_path));

    if arena[bom_offset..].bytes().all(|b| b <= b' ') {
        return ParsedArena {
            arena: String::new(),
            delimiter,
            headers: vec!["Column 1".to_owned()],
            spans: Vec::new(),
            row_raw_ranges: Vec::new(),
            row_count: 0,
            col_count: 1,
            is_ascii: true,
            header_raw: None,
            blank_lines: Vec::new(),
        };
    }

    if arena.len() - bom_offset >= 1_500_000 {
        parse_into_arena_parallel(arena, bom_offset, delimiter)
    } else {
        parse_into_arena_sequential(arena, bom_offset, delimiter)
    }
}

fn analyze_arena_columns(
    arena: &str,
    headers: &[String],
    spans: &[CellSpan],
    row_count: usize,
    col_count: usize,
) -> Vec<NativeCsvColumnMeta> {
    let sample_count = row_count.min(200);
    let mut metas = Vec::with_capacity(col_count);

    for (index, title) in headers.iter().enumerate() {
        let mut non_empty = 0u32;
        let mut numeric_hits = 0u32;
        let mut max_len = title.chars().count();

        for r in 0..sample_count {
            let raw = spans[r * col_count + index].as_str(arena);
            if raw.is_empty() {
                continue;
            }
            let val = raw.trim();
            let char_len = val.chars().count();
            if char_len > max_len {
                max_len = char_len;
            }
            if !val.is_empty() {
                non_empty += 1;
                if parse_numeric_cell(val).is_some() {
                    numeric_hits += 1;
                }
            }
        }

        let is_numeric = non_empty > 0 && (f64::from(numeric_hits) / f64::from(non_empty)) >= 0.8;
        let width_raw = (max_len as f64 * 8.4 + 54.0).round() as u32;
        let suggested_width = width_raw.clamp(108, 300);

        metas.push(NativeCsvColumnMeta {
            key: format!("c{index}"),
            index: index as u32,
            title: title.clone(),
            is_numeric,
            suggested_width,
        });
    }

    metas
}

/* ── Zero-Haystack ASCII Case-Insensitive Streaming Substring Search ── */

/// Zero-allocation case-insensitive ASCII substring search (`needle_lower` must be lowercase ASCII).
/// Uses `(b | 0x20) == first_lo` for ASCII letters so LLVM auto-vectorizes the scan with AVX2/NEON.
#[inline]
fn contains_ascii_ci(haystack: &[u8], needle_lower: &[u8]) -> bool {
    let nlen = needle_lower.len();
    if nlen == 0 {
        return true;
    }
    if nlen > haystack.len() {
        return false;
    }
    let first_lo = needle_lower[0];
    let first_hi = first_lo.to_ascii_uppercase();
    if nlen == 1 {
        return if first_lo == first_hi {
            haystack.contains(&first_lo)
        } else {
            haystack.iter().any(|&b| (b | 0x20) == first_lo)
        };
    }

    let last_off = nlen - 1;
    let last_lo = needle_lower[last_off];
    let last_hi = last_lo.to_ascii_uppercase();
    let mid_needle = &needle_lower[1..last_off];
    let limit = haystack.len() - last_off;
    let mut i = 0usize;

    if first_lo == first_hi {
        while let Some(rel) = haystack[i..limit].iter().position(|&b| b == first_lo) {
            let pos = i + rel;
            let lb = haystack[pos + last_off];
            if (lb == last_lo || lb == last_hi)
                && haystack[pos + 1..pos + last_off].eq_ignore_ascii_case(mid_needle)
            {
                return true;
            }
            i = pos + 1;
        }
    } else {
        while let Some(rel) = haystack[i..limit]
            .iter()
            .position(|&b| (b | 0x20) == first_lo)
        {
            let pos = i + rel;
            let lb = haystack[pos + last_off];
            if (lb == last_lo || lb == last_hi)
                && haystack[pos + 1..pos + last_off].eq_ignore_ascii_case(mid_needle)
            {
                return true;
            }
            i = pos + 1;
        }
    }
    false
}

#[inline]
fn row_matches_query(
    data: &CsvData,
    row: usize,
    needle_lower: &[u8],
    norm_q: &str,
    needle_is_ascii: bool,
    raw_line_eligible: bool,
) -> bool {
    if raw_line_eligible {
        let (s, e) = data.row_raw_ranges[row];
        if s != RAW_RANGE_INVALID {
            return contains_ascii_ci(&data.arena.as_bytes()[s as usize..e as usize], needle_lower);
        }
    }

    let base = row * data.col_count;
    for c in 0..data.col_count {
        let cell = data.spans[base + c].as_str(&data.arena);
        if cell.is_empty() {
            continue;
        }
        if needle_is_ascii && cell.is_ascii() {
            if contains_ascii_ci(cell.as_bytes(), needle_lower) {
                return true;
            }
        } else if cell.to_lowercase().contains(norm_q) {
            return true;
        }
    }
    false
}

/* ── O(N) 11-Bit LSD Radix Sort for IEEE-754 f64 Columns ── */

#[inline]
fn f64_to_sortable_u64(v: f64, asc: bool) -> u64 {
    let bits = v.to_bits();
    let asc_key = if (bits >> 63) != 0 {
        !bits
    } else {
        bits ^ (1u64 << 63)
    };
    if asc { asc_key } else { !asc_key }
}

/// Stable O(N) 11-bit LSD radix sort on finite IEEE-754 `f64` values with empty-cell partitioning
/// and automatic skipping of unchanged 11-bit digit slices.
fn radix_sort_numeric_rows(
    view_rows: &mut Vec<u32>,
    values: &[f64],
    is_empty: &[bool],
    sort_asc: bool,
) {
    let n = view_rows.len();
    let mut pairs: Vec<(u64, u32)> = Vec::with_capacity(n);
    let mut empties: Vec<u32> = Vec::new();
    let mut diff = 0u64;
    let mut first_key = 0u64;
    let mut has_first = false;

    for &r in view_rows.iter() {
        let idx = r as usize;
        if is_empty[idx] {
            empties.push(r);
        } else {
            let key = f64_to_sortable_u64(values[idx], sort_asc);
            if !has_first {
                first_key = key;
                has_first = true;
            } else {
                diff |= key ^ first_key;
            }
            pairs.push((key, r));
        }
    }

    let m = pairs.len();
    if m > 1 && diff != 0 {
        const RADIX_BITS: u32 = 11;
        const BUCKETS: usize = 1 << RADIX_BITS;
        const MASK: u64 = (BUCKETS as u64) - 1;

        let mut scratch: Vec<(u64, u32)> = vec![(0, 0); m];
        let mut counts = [0usize; BUCKETS];

        for shift in [0u32, 11, 22, 33, 44, 55] {
            if ((diff >> shift) & MASK) == 0 {
                continue;
            }
            counts.fill(0);
            for &(key, _) in &pairs {
                let bucket = ((key >> shift) & MASK) as usize;
                counts[bucket] += 1;
            }
            let mut acc = 0usize;
            for c in &mut counts {
                let cnt = *c;
                *c = acc;
                acc += cnt;
            }
            for &entry in &pairs {
                let bucket = ((entry.0 >> shift) & MASK) as usize;
                let dst = counts[bucket];
                scratch[dst] = entry;
                counts[bucket] = dst + 1;
            }
            std::mem::swap(&mut pairs, &mut scratch);
        }
    }

    view_rows.clear();
    for (_, r) in pairs {
        view_rows.push(r);
    }
    view_rows.extend_from_slice(&empties);
}

/// Cached parsed numeric column values (avoids re-parsing currency/percent strings across re-sorts).
#[derive(Debug)]
struct CachedNumericColumn {
    values: Vec<f64>,
    is_empty: Vec<bool>,
    any_non_numeric: bool,
}

/// Native Rust CSV/TSV document engine owning parsed data in a contiguous UTF-8 arena.
///
/// Designed for zero-copy windowed rendering (`windowRows`) so 50,000+ row sheets never
/// materialize off-screen rows in QuickJS, while filtering, sorting, mutations, disk saves,
/// and PDF/DOCX exports run natively in Rust.
#[class]
pub struct CsvSheet {
    data: Arc<CsvData>,
    format: NativeTextFormat,
    numeric_cache: Vec<Option<CachedNumericColumn>>,
    cached_query: String,
    cached_filter_rows: Vec<u32>,
    cached_sort_col: i32,
    cached_sort_asc: bool,
    view_rows: Vec<u32>,
    view_valid: bool,
}

impl CsvSheet {
    #[cfg(test)]
    pub(crate) fn data_ref(&self) -> &CsvData {
        &self.data
    }

    #[inline]
    pub(crate) fn cell_str(&self, row: usize, col: usize) -> &str {
        self.data.cell_str(row, col)
    }

    fn invalidate_caches(&mut self) {
        self.numeric_cache.clear();
        self.numeric_cache.resize_with(self.data.col_count, || None);
        self.cached_query.clear();
        self.cached_filter_rows.clear();
        self.view_valid = false;
    }

    /// Every record of the file is written anew, and the columns are looked at again.
    fn columns_changed(&mut self) {
        let data = Arc::make_mut(&mut self.data);
        data.header_raw = None;
        data.row_raw_ranges.fill((RAW_RANGE_INVALID, 0));
        data.columns = analyze_arena_columns(
            &data.arena,
            &data.headers,
            &data.spans,
            data.row_count,
            data.col_count,
        );
        self.invalidate_caches();
    }

    fn ensure_numeric_col(&mut self, col_idx: usize) {
        let col_count = self.data.col_count;
        let row_count = self.data.row_count;
        if self.numeric_cache.len() != col_count {
            self.numeric_cache.resize_with(col_count, || None);
        }
        if self.numeric_cache[col_idx].is_some() {
            return;
        }

        let mut values = vec![f64::NAN; row_count];
        let mut is_empty = vec![false; row_count];

        let workers = worker_thread_count(8);
        let any_non_numeric = if row_count >= 16_384 && workers > 1 {
            let chunk_rows = row_count.div_ceil(workers);
            let arena: &str = &self.data.arena;
            let spans: &[CellSpan] = &self.data.spans;

            std::thread::scope(|s| {
                let mut handles = Vec::with_capacity(workers);
                let mut val_chunks = values.chunks_mut(chunk_rows);
                let mut emp_chunks = is_empty.chunks_mut(chunk_rows);
                let mut start_row = 0usize;

                while let (Some(vc), Some(ec)) = (val_chunks.next(), emp_chunks.next()) {
                    let base_row = start_row;
                    start_row += vc.len();
                    handles.push(s.spawn(move || {
                        let mut local_non_num = false;
                        for (i, (v_slot, e_slot)) in vc.iter_mut().zip(ec.iter_mut()).enumerate() {
                            let r = base_row + i;
                            let raw = spans[r * col_count + col_idx].as_str(arena);
                            if raw.is_empty() {
                                *e_slot = true;
                            } else if let Some(val) = parse_numeric_cell(raw) {
                                *v_slot = if val == 0.0 { 0.0 } else { val };
                            } else if raw.trim().is_empty() {
                                *e_slot = true;
                            } else {
                                local_non_num = true;
                            }
                        }
                        local_non_num
                    }));
                }

                handles
                    .into_iter()
                    .any(|h| h.join().expect("numeric col worker panicked"))
            })
        } else {
            let mut local_non_num = false;
            let arena: &str = &self.data.arena;
            let spans: &[CellSpan] = &self.data.spans;
            for r in 0..row_count {
                let raw = spans[r * col_count + col_idx].as_str(arena);
                if raw.is_empty() {
                    is_empty[r] = true;
                } else if let Some(val) = parse_numeric_cell(raw) {
                    values[r] = if val == 0.0 { 0.0 } else { val };
                } else if raw.trim().is_empty() {
                    is_empty[r] = true;
                } else {
                    local_non_num = true;
                }
            }
            local_non_num
        };

        self.numeric_cache[col_idx] = Some(CachedNumericColumn {
            values,
            is_empty,
            any_non_numeric,
        });
    }

    fn ensure_view(&mut self, query: &str, sort_col: i32, sort_asc: bool) {
        let norm_q = query.trim().to_lowercase();
        let can_reuse_view = self.view_valid
            && self.cached_query == norm_q
            && self.cached_sort_col == sort_col
            && self.cached_sort_asc == sort_asc;
        if can_reuse_view {
            return;
        }

        let row_count = self.data.row_count;
        let col_count = self.data.col_count;

        // Step 1: Zero-haystack streaming filter (parallelized across cores on >= 16k rows)
        if norm_q.is_empty() {
            self.cached_query.clear();
            self.cached_filter_rows.clear();
            self.view_rows.clear();
            self.view_rows.reserve(row_count);
            for r in 0..row_count {
                self.view_rows.push(r as u32);
            }
        } else {
            let needle = norm_q.as_bytes();
            let needle_is_ascii = norm_q.is_ascii();
            let raw_line_eligible = self.data.is_ascii
                && needle_is_ascii
                && !needle.contains(&self.data.delimiter)
                && !needle.contains(&b'"')
                && !needle.contains(&b'\n')
                && !needle.contains(&b'\r');
            let data_ref: &CsvData = &self.data;
            let norm_q_ref: &str = &norm_q;
            let workers = worker_thread_count(8);

            if !self.cached_query.is_empty() && norm_q.starts_with(&self.cached_query) {
                let prev = &self.cached_filter_rows;
                if prev.len() >= 16_384 && workers > 1 {
                    let chunk_len = prev.len().div_ceil(workers);
                    let parts: Vec<Vec<u32>> = std::thread::scope(|s| {
                        let mut handles = Vec::with_capacity(workers);
                        for chunk in prev.chunks(chunk_len) {
                            handles.push(s.spawn(move || {
                                let mut out = Vec::with_capacity(chunk.len() / 2);
                                for &idx in chunk {
                                    if row_matches_query(
                                        data_ref,
                                        idx as usize,
                                        needle,
                                        norm_q_ref,
                                        needle_is_ascii,
                                        raw_line_eligible,
                                    ) {
                                        out.push(idx);
                                    }
                                }
                                out
                            }));
                        }
                        handles
                            .into_iter()
                            .map(|h| h.join().expect("filter worker panicked"))
                            .collect()
                    });
                    let total: usize = parts.iter().map(Vec::len).sum();
                    let mut narrowed = Vec::with_capacity(total);
                    for p in parts {
                        narrowed.extend_from_slice(&p);
                    }
                    self.cached_filter_rows = narrowed;
                } else {
                    let mut narrowed = Vec::with_capacity(prev.len());
                    for &idx in prev {
                        if row_matches_query(
                            data_ref,
                            idx as usize,
                            needle,
                            norm_q_ref,
                            needle_is_ascii,
                            raw_line_eligible,
                        ) {
                            narrowed.push(idx);
                        }
                    }
                    self.cached_filter_rows = narrowed;
                }
            } else if row_count >= 16_384 && workers > 1 {
                let chunk_rows = row_count.div_ceil(workers);
                let parts: Vec<Vec<u32>> = std::thread::scope(|s| {
                    let mut handles = Vec::with_capacity(workers);
                    let mut start = 0usize;
                    while start < row_count {
                        let end = (start + chunk_rows).min(row_count);
                        handles.push(s.spawn(move || {
                            let mut out = Vec::with_capacity((end - start) / 4);
                            for r in start..end {
                                if row_matches_query(
                                    data_ref,
                                    r,
                                    needle,
                                    norm_q_ref,
                                    needle_is_ascii,
                                    raw_line_eligible,
                                ) {
                                    out.push(r as u32);
                                }
                            }
                            out
                        }));
                        start = end;
                    }
                    handles
                        .into_iter()
                        .map(|h| h.join().expect("filter worker panicked"))
                        .collect()
                });
                let total: usize = parts.iter().map(Vec::len).sum();
                let mut matched = Vec::with_capacity(total);
                for p in parts {
                    matched.extend_from_slice(&p);
                }
                self.cached_filter_rows = matched;
            } else {
                let mut matched = Vec::with_capacity(row_count / 4);
                for r in 0..row_count {
                    if row_matches_query(
                        data_ref,
                        r,
                        needle,
                        norm_q_ref,
                        needle_is_ascii,
                        raw_line_eligible,
                    ) {
                        matched.push(r as u32);
                    }
                }
                self.cached_filter_rows = matched;
            }

            self.cached_query = norm_q;
            self.view_rows.clear();
            self.view_rows.extend_from_slice(&self.cached_filter_rows);
        }

        // Step 2: Sort active view indices natively in Rust
        if sort_col >= 0 && (sort_col as usize) < col_count && self.view_rows.len() > 1 {
            let col_idx = sort_col as usize;
            let is_numeric = self.data.columns[col_idx].is_numeric;

            if is_numeric {
                self.ensure_numeric_col(col_idx);
                let cache = self.numeric_cache[col_idx].as_ref().unwrap();
                let num_keys = &cache.values;
                let is_empty = &cache.is_empty;
                let any_non_numeric = cache.any_non_numeric;

                if !any_non_numeric && self.view_rows.len() >= 256 {
                    radix_sort_numeric_rows(&mut self.view_rows, num_keys, is_empty, sort_asc);
                } else if !any_non_numeric {
                    self.view_rows.sort_unstable_by(|&ra, &rb| {
                        let ia = ra as usize;
                        let ib = rb as usize;
                        match (is_empty[ia], is_empty[ib]) {
                            (true, true) => ra.cmp(&rb),
                            (true, false) => Ordering::Greater,
                            (false, true) => Ordering::Less,
                            (false, false) => {
                                let ord = num_keys[ia].total_cmp(&num_keys[ib]);
                                let directed = if sort_asc { ord } else { ord.reverse() };
                                directed.then_with(|| ra.cmp(&rb))
                            }
                        }
                    });
                } else {
                    let arena = &self.data.arena;
                    let spans = &self.data.spans;
                    self.view_rows.sort_unstable_by(|&ra, &rb| {
                        let ia = ra as usize;
                        let ib = rb as usize;
                        match (is_empty[ia], is_empty[ib]) {
                            (true, true) => ra.cmp(&rb),
                            (true, false) => Ordering::Greater,
                            (false, true) => Ordering::Less,
                            (false, false) => {
                                let na = num_keys[ia];
                                let nb = num_keys[ib];
                                let ord = if !na.is_nan() && !nb.is_nan() {
                                    na.total_cmp(&nb)
                                } else {
                                    let sa = spans[ia * col_count + col_idx].as_str(arena).trim();
                                    let sb = spans[ib * col_count + col_idx].as_str(arena).trim();
                                    cmp_natural_ci(sa, sb)
                                };
                                let directed = if sort_asc { ord } else { ord.reverse() };
                                directed.then_with(|| ra.cmp(&rb))
                            }
                        }
                    });
                }
            } else {
                let arena = &self.data.arena;
                let spans = &self.data.spans;
                self.view_rows.sort_unstable_by(|&ra, &rb| {
                    let sa = spans[ra as usize * col_count + col_idx]
                        .as_str(arena)
                        .trim();
                    let sb = spans[rb as usize * col_count + col_idx]
                        .as_str(arena)
                        .trim();
                    match (sa.is_empty(), sb.is_empty()) {
                        (true, true) => ra.cmp(&rb),
                        (true, false) => Ordering::Greater,
                        (false, true) => Ordering::Less,
                        (false, false) => {
                            let ord = cmp_natural_ci(sa, sb);
                            let directed = if sort_asc { ord } else { ord.reverse() };
                            directed.then_with(|| ra.cmp(&rb))
                        }
                    }
                });
            }
        }

        self.cached_sort_col = sort_col;
        self.cached_sort_asc = sort_asc;
        self.view_valid = true;
    }
}

#[class]
impl CsvSheet {
    /// Parses raw CSV/TSV text into a native arena-backed sheet.
    pub fn new(
        raw_text: String,
        explicit_delimiter: Option<String>,
        file_path: Option<String>,
    ) -> Self {
        let final_newline = raw_text.is_empty() || raw_text.ends_with('\n');
        let parsed = parse_into_arena(
            raw_text,
            parse_explicit_delimiter(explicit_delimiter.as_deref()),
            file_path.as_deref(),
        );
        let col_count = parsed.col_count;
        let columns = analyze_arena_columns(
            &parsed.arena,
            &parsed.headers,
            &parsed.spans,
            parsed.row_count,
            col_count,
        );
        let mut numeric_cache = Vec::with_capacity(col_count);
        numeric_cache.resize_with(col_count, || None);
        let data = Arc::new(CsvData {
            arena: parsed.arena,
            delimiter: parsed.delimiter,
            headers: parsed.headers,
            spans: parsed.spans,
            row_raw_ranges: parsed.row_raw_ranges,
            row_count: parsed.row_count,
            col_count,
            columns,
            is_ascii: parsed.is_ascii,
            header_raw: parsed.header_raw,
            final_newline,
            blank_lines: parsed.blank_lines,
        });
        Self {
            data,
            format: NativeTextFormat::default(),
            numeric_cache,
            cached_query: String::new(),
            cached_filter_rows: Vec::new(),
            cached_sort_col: -1,
            cached_sort_asc: true,
            view_rows: Vec::new(),
            view_valid: false,
        }
    }

    /// Reads and parses a CSV/TSV file directly from disk in Rust without allocating the full file string in QuickJS.
    pub fn from_file(file_path: String) -> Result<Self, String> {
        let (raw_text, format) = read_text_file(&file_path)
            .map_err(|err| format!("Failed to read CSV file `{file_path}`: {err}"))?;
        let mut sheet = Self::new(raw_text, None, Some(file_path));
        sheet.format = format;
        Ok(sheet)
    }

    /// Reads and parses a CSV/TSV file asynchronously on a background OS thread (0 ms UI stall on large CSVs).
    pub async fn from_file_async(file_path: String) -> Result<Self, String> {
        blocking(move || Self::from_file(file_path))
            .await
            .map_err(|err| format!("Background CSV load failed: {err}"))?
    }

    /// How the file it was read from is stored (its encoding, byte order mark and line endings).
    pub fn format(&self) -> NativeTextFormat {
        self.format.clone()
    }

    /// Streams this sheet directly to disk as RFC 4180 CSV/TSV on a background OS thread, stored as
    /// `format` says (UTF-8 with `\n` line endings when left out).
    /// Zero QuickJS string allocation, 0 ms UI stall, and no 8 MiB file-size limit.
    pub async fn save_to_file_async(
        this: Instance<Self>,
        file_path: String,
        format: Option<NativeTextFormat>,
    ) -> Result<u64, String> {
        let data = this.with(|s| Arc::clone(&s.data));
        blocking(move || write_csv_data_to_file(&data, &file_path, &format.unwrap_or_default()))
            .await
            .map_err(|err| format!("Background CSV save failed: {err}"))?
    }

    /// Active delimiter string (`","`, `"\t"`, or `";"`).
    #[getter]
    pub fn delimiter(&self) -> String {
        delimiter_to_string(self.data.delimiter)
    }

    /// Total number of data rows (excluding the header row).
    #[getter]
    pub fn row_count(&self) -> u32 {
        self.data.row_count as u32
    }

    /// Total number of columns.
    #[getter]
    pub fn col_count(&self) -> u32 {
        self.data.col_count as u32
    }

    /// Returns a copy of the column header titles.
    pub fn headers(&self) -> Vec<String> {
        self.data.headers.clone()
    }

    /// Returns inferred column metadata (numeric flag, suggested width, key, title).
    pub fn columns(&self) -> Vec<NativeCsvColumnMeta> {
        self.data.columns.clone()
    }

    /// Applies the given filter query and sort column (`-1` for unsorted) and returns
    /// the total count of matched rows in the active view.
    pub fn query_view(&mut self, query: String, sort_col: i32, sort_asc: bool) -> u32 {
        self.ensure_view(&query, sort_col, sort_asc);
        self.view_rows.len() as u32
    }

    /// Returns the source row index for a row in the current filtered/sorted view, or `-1`.
    pub fn source_row_index(&self, view_row: u32) -> i32 {
        let idx = view_row as usize;
        if self.view_valid {
            self.view_rows.get(idx).map_or(-1, |&r| r as i32)
        } else if idx < self.data.row_count {
            idx as i32
        } else {
            -1
        }
    }

    /// Reads a single cell value by source row and source column indices.
    pub fn cell_value(&self, source_row: u32, source_col: u32) -> String {
        self.cell_str(source_row as usize, source_col as usize)
            .to_owned()
    }

    /// Returns a full source row as a string vector (used for undo snapshots).
    pub fn source_row(&self, source_row: u32) -> Vec<String> {
        let r = source_row as usize;
        if r >= self.data.row_count {
            return Vec::new();
        }
        (0..self.data.col_count)
            .map(|c| self.cell_str(r, c).to_owned())
            .collect()
    }

    /// Returns ONLY the requested visible window `[start, start + count)` from the active
    /// filtered/sorted view, optionally reordered by `col_order`.
    pub fn window_rows(
        &self,
        start: u32,
        count: u32,
        col_order: Option<Vec<u32>>,
    ) -> Vec<Vec<String>> {
        let total = if self.view_valid {
            self.view_rows.len()
        } else {
            self.data.row_count
        };
        let s = (start as usize).min(total);
        let e = s.saturating_add(count as usize).min(total);
        let mut out = Vec::with_capacity(e - s);

        let custom_order = col_order
            .as_deref()
            .filter(|o| o.len() == self.data.col_count);

        for pos in s..e {
            let src_row = if self.view_valid {
                self.view_rows[pos] as usize
            } else {
                pos
            };
            let mut row = Vec::with_capacity(self.data.col_count);
            if let Some(order) = custom_order {
                for &c in order {
                    row.push(self.cell_str(src_row, c as usize).to_owned());
                }
            } else {
                for c in 0..self.data.col_count {
                    row.push(self.cell_str(src_row, c).to_owned());
                }
            }
            out.push(row);
        }

        out
    }

    /// Rows `[start, end)` of the view and `columns` of them as spreadsheets put a selection on the
    /// clipboard: tabs between cells, line breaks between rows, quotes around cells that hold either.
    pub fn copy_text(&self, start: u32, end: u32, columns: Vec<u32>) -> String {
        let mut out = String::new();
        for pos in start..end {
            let Ok(row) = usize::try_from(self.source_row_index(pos)) else {
                break;
            };
            if pos > start {
                out.push('\n');
            }
            for (i, &col) in columns.iter().enumerate() {
                if i > 0 {
                    out.push('\t');
                }
                let cell = self.cell_str(row, col as usize);
                if cell.contains(['\t', '\n', '\r']) || cell.starts_with('"') {
                    out.push('"');
                    out.push_str(&cell.replace('"', "\"\""));
                    out.push('"');
                } else {
                    out.push_str(cell);
                }
            }
        }
        out
    }

    /// Returns a raw (unfiltered/unsorted) slice of source rows `[start, end)` for A4 Preview sheets.
    pub fn raw_rows_range(&self, start: u32, end: u32) -> Vec<Vec<String>> {
        let s = (start as usize).min(self.data.row_count);
        let e = (end as usize).min(self.data.row_count);
        if s >= e {
            return Vec::new();
        }
        let mut out = Vec::with_capacity(e - s);
        for r in s..e {
            let mut row = Vec::with_capacity(self.data.col_count);
            for c in 0..self.data.col_count {
                row.push(self.cell_str(r, c).to_owned());
            }
            out.push(row);
        }
        out
    }

    /// Updates a single cell in-place and returns the previous value (or `null` if unchanged/OOB).
    pub fn update_cell(
        &mut self,
        source_row: u32,
        source_col: u32,
        next_value: String,
    ) -> Option<String> {
        let r = source_row as usize;
        let c = source_col as usize;
        if r >= self.data.row_count || c >= self.data.col_count {
            return None;
        }
        let prev = self.cell_str(r, c);
        if prev == next_value {
            return None;
        }
        let prev_owned = prev.to_owned();
        let data = Arc::make_mut(&mut self.data);
        let span = data.alloc_str(&next_value);
        let col_count = data.col_count;
        data.spans[r * col_count + c] = span;
        data.row_raw_ranges[r] = (RAW_RANGE_INVALID, 0);
        self.invalidate_caches();
        Some(prev_owned)
    }

    /// Appends a new empty row and returns its zero-based row index.
    pub fn append_empty_row(&mut self) -> u32 {
        let data = Arc::make_mut(&mut self.data);
        let idx = data.row_count as u32;
        data.spans
            .resize(data.spans.len() + data.col_count, CellSpan::EMPTY);
        data.row_raw_ranges.push((RAW_RANGE_INVALID, 0));
        for line in &mut data.blank_lines {
            if line.above == data.row_count {
                line.above += 1;
            }
        }
        data.row_count += 1;
        self.invalidate_caches();
        idx
    }

    /// How many blank lines of the file stand right above a row. The table shows none of them.
    pub fn blank_lines_above(&self, source_row: u32) -> u32 {
        let lines = self.data.blank_lines.iter();
        lines
            .filter(|line| line.above == source_row as usize)
            .count() as u32
    }

    /// Inserts a row at `index` (clamped to `row_count`), used for undo/redo restoration. Of the blank lines
    /// there, the first `blank_above` stay above the row and the others go below it.
    pub fn insert_row(&mut self, index: u32, values: Vec<String>, blank_above: u32) {
        let data = Arc::make_mut(&mut self.data);
        let idx = (index as usize).min(data.row_count);
        let col_count = data.col_count;
        let mut row_spans = Vec::with_capacity(col_count);
        for c in 0..col_count {
            let s = values.get(c).map_or("", String::as_str);
            row_spans.push(data.alloc_str(s));
        }
        let insert_pos = idx * col_count;
        data.spans.splice(insert_pos..insert_pos, row_spans);
        data.row_raw_ranges.insert(idx, (RAW_RANGE_INVALID, 0));
        let mut staying = blank_above;
        for line in &mut data.blank_lines {
            if line.above == idx && staying > 0 {
                staying -= 1;
            } else if line.above >= idx {
                line.above += 1;
            }
        }
        data.row_count += 1;
        self.invalidate_caches();
    }

    /// Deletes a source row by index and returns its removed cells (or `null` if OOB).
    pub fn delete_row(&mut self, source_row: u32) -> Option<Vec<String>> {
        let r = source_row as usize;
        if r >= self.data.row_count {
            return None;
        }
        let removed = self.source_row(source_row);
        let data = Arc::make_mut(&mut self.data);
        let start = r * data.col_count;
        data.spans.drain(start..start + data.col_count);
        data.row_raw_ranges.remove(r);
        for line in &mut data.blank_lines {
            if line.above > r {
                line.above -= 1;
            }
        }
        data.row_count -= 1;
        self.invalidate_caches();
        Some(removed)
    }

    /// Inserts a column at `index` (clamped to `col_count`). Rows without a cell in `cells` get an empty one.
    pub fn insert_column(&mut self, index: u32, title: String, cells: Option<Vec<String>>) -> u32 {
        let data = Arc::make_mut(&mut self.data);
        let at = (index as usize).min(data.col_count);
        let cells = cells.unwrap_or_default();
        let mut next_spans = Vec::with_capacity(data.row_count * (data.col_count + 1));
        for r in 0..data.row_count {
            let base = r * data.col_count;
            next_spans.extend_from_slice(&data.spans[base..base + at]);
            let cell = cells.get(r).map_or(CellSpan::EMPTY, |cell| data.alloc_str(cell));
            next_spans.push(cell);
            next_spans.extend_from_slice(&data.spans[base + at..base + data.col_count]);
        }
        data.spans = next_spans;
        data.headers.insert(at, title);
        data.col_count += 1;
        self.columns_changed();
        at as u32
    }

    /// Deletes a column and gives back its cells, for undo. A table keeps its last column (`null`).
    pub fn delete_column(&mut self, index: u32) -> Option<Vec<String>> {
        let at = index as usize;
        if at >= self.data.col_count || self.data.col_count <= 1 {
            return None;
        }
        let removed = (0..self.data.row_count)
            .map(|r| self.cell_str(r, at).to_owned())
            .collect();
        let data = Arc::make_mut(&mut self.data);
        let col_count = data.col_count;
        let mut cell = 0;
        data.spans.retain(|_| {
            cell += 1;
            (cell - 1) % col_count != at
        });
        data.headers.remove(at);
        data.col_count -= 1;
        self.columns_changed();
        Some(removed)
    }

    /// Changes a column's title and gives back the one it had (`null` when it is the same).
    pub fn rename_column(&mut self, index: u32, title: String) -> Option<String> {
        let at = index as usize;
        if self.data.headers.get(at)? == &title {
            return None;
        }
        let data = Arc::make_mut(&mut self.data);
        let previous = std::mem::replace(&mut data.headers[at], title.clone());
        data.columns[at].title = title;
        data.header_raw = None;
        Some(previous)
    }

    /// Serializes the entire sheet back to RFC 4180 CSV/TSV text in a single native pass.
    pub fn serialize(&self) -> Result<String, String> {
        csv_text(&self.data, "\n")
    }

    /// Renders a complete OOXML `word/document.xml` string for this CSV sheet natively in Rust.
    pub fn render_docx_document_xml(
        &self,
        title: String,
        margin_mm: f64,
        show_header: bool,
        show_footer: bool,
    ) -> String {
        crate::export::render_csv_docx_document_xml(
            &self.data,
            &title,
            margin_mm,
            show_header,
            show_footer,
        )
    }

    /// Renders PDF 1.4 A4 page content streams for this CSV sheet natively in Rust.
    pub fn render_pdf_page_streams(
        &self,
        title: String,
        margin_mm: f64,
        show_header: bool,
        show_footer: bool,
    ) -> Vec<String> {
        crate::export::render_csv_pdf_page_streams(
            &self.data,
            &title,
            margin_mm,
            show_header,
            show_footer,
        )
    }

    /// Builds a complete binary PDF 1.4 document (`Uint8Array`) for this CSV sheet in Rust.
    pub fn export_pdf_bytes(
        &self,
        title: String,
        margin_mm: f64,
        show_header: bool,
        show_footer: bool,
    ) -> Vec<u8> {
        crate::export::build_csv_pdf_bytes(&self.data, &title, margin_mm, show_header, show_footer)
    }

    /// Builds a complete binary OOXML `.docx` archive (`Uint8Array`) for this CSV sheet in Rust.
    pub fn export_docx_bytes(
        &self,
        title: String,
        margin_mm: f64,
        show_header: bool,
        show_footer: bool,
    ) -> Vec<u8> {
        crate::export::build_csv_docx_bytes(&self.data, &title, margin_mm, show_header, show_footer)
    }

    /// Generates and writes a complete A4 PDF 1.4 file directly to disk on a background OS thread
    /// with parallel page compression and zero QuickJS heap allocation. Returns bytes written.
    pub async fn export_pdf_to_file_async(
        this: Instance<Self>,
        out_path: String,
        title: String,
        margin_mm: f64,
        show_header: bool,
        show_footer: bool,
    ) -> Result<u64, String> {
        let data = this.with(|s| Arc::clone(&s.data));
        blocking(move || {
            let bytes = crate::export::build_csv_pdf_bytes(
                &data,
                &title,
                margin_mm,
                show_header,
                show_footer,
            );
            crate::export::write_bytes_to_file(&out_path, &bytes)
        })
        .await
        .map_err(|err| format!("Background CSV PDF export failed: {err}"))?
    }

    /// Generates and writes a complete OOXML `.docx` file directly to disk on a background OS thread
    /// with native Rust DEFLATE/CRC-32 and zero QuickJS heap allocation. Returns bytes written.
    pub async fn export_docx_to_file_async(
        this: Instance<Self>,
        out_path: String,
        title: String,
        margin_mm: f64,
        show_header: bool,
        show_footer: bool,
    ) -> Result<u64, String> {
        let data = this.with(|s| Arc::clone(&s.data));
        blocking(move || {
            let bytes = crate::export::build_csv_docx_bytes(
                &data,
                &title,
                margin_mm,
                show_header,
                show_footer,
            );
            crate::export::write_bytes_to_file(&out_path, &bytes)
        })
        .await
        .map_err(|err| format!("Background CSV DOCX export failed: {err}"))?
    }
}

/// Stateless native CSV helpers for direct utility calls and backwards-compatible APIs.
#[module]
pub struct CsvNative;

#[module]
impl CsvNative {
    /// Detects delimiter (`","`, `"\t"`, or `";"`) in O(1) time.
    pub fn detect_delimiter(text: String, file_path: Option<String>) -> String {
        delimiter_to_string(detect_delimiter_byte(&text, file_path.as_deref()))
    }

    /// The cells of text copied from a spreadsheet or a table: tabs between cells, line breaks between
    /// rows. Text from elsewhere is one cell a line.
    pub fn parse_clipboard(text: String) -> Vec<Vec<String>> {
        parse_clipboard_text(&text)
    }

    /// Parses a numeric/currency/percentage CSV cell, or `null` if non-numeric.
    pub fn parse_numeric(value: String) -> Option<f64> {
        parse_numeric_cell(&value)
    }

    /// Parses CSV/TSV text into a plain [`NativeCsvDocument`] snapshot.
    pub fn parse_csv(
        raw_text: String,
        explicit_delimiter: Option<String>,
        file_path: Option<String>,
    ) -> NativeCsvDocument {
        let parsed = parse_into_arena(
            raw_text,
            parse_explicit_delimiter(explicit_delimiter.as_deref()),
            file_path.as_deref(),
        );
        let columns = analyze_arena_columns(
            &parsed.arena,
            &parsed.headers,
            &parsed.spans,
            parsed.row_count,
            parsed.col_count,
        );
        let mut rows = Vec::with_capacity(parsed.row_count);
        for r in 0..parsed.row_count {
            let base = r * parsed.col_count;
            let mut row = Vec::with_capacity(parsed.col_count);
            for c in 0..parsed.col_count {
                row.push(parsed.spans[base + c].as_str(&parsed.arena).to_owned());
            }
            rows.push(row);
        }
        NativeCsvDocument {
            delimiter: delimiter_to_string(parsed.delimiter),
            headers: parsed.headers,
            rows,
            columns,
        }
    }

    /// Serializes headers and rows into RFC 4180 CSV/TSV text.
    pub fn serialize_csv(
        headers: Vec<String>,
        rows: Vec<Vec<String>>,
        delimiter: Option<String>,
    ) -> String {
        let delim = parse_explicit_delimiter(delimiter.as_deref()).unwrap_or(b',');
        let delim_char = delim as char;
        let col_count = headers.len();
        let mut out = String::with_capacity(rows.len() * col_count * 10 + 64);

        for (c, hdr) in headers.iter().enumerate() {
            if c > 0 {
                out.push(delim_char);
            }
            push_escaped_csv_cell(&mut out, hdr, delim);
        }
        out.push('\n');

        for row in &rows {
            for c in 0..col_count {
                if c > 0 {
                    out.push(delim_char);
                }
                let val = row.get(c).map_or("", String::as_str);
                push_escaped_csv_cell(&mut out, val, delim);
            }
            out.push('\n');
        }
        out
    }

    /// Filters and sorts a plain row matrix in Rust, returning matching source row indices.
    pub fn filter_and_sort_indices(
        rows: Vec<Vec<String>>,
        query: String,
        sort_col: i32,
        sort_asc: bool,
        is_numeric_col: bool,
    ) -> Vec<u32> {
        let q = query.trim().to_lowercase();
        let mut indices: Vec<u32> = if q.is_empty() {
            (0..rows.len() as u32).collect()
        } else {
            let needle = q.as_bytes();
            let is_ascii_q = q.is_ascii();
            let mut matched = Vec::new();
            for (r, cells) in rows.iter().enumerate() {
                let mut hit = false;
                for cell in cells {
                    if is_ascii_q && cell.is_ascii() {
                        if contains_ascii_ci(cell.as_bytes(), needle) {
                            hit = true;
                            break;
                        }
                    } else if cell.to_lowercase().contains(&q) {
                        hit = true;
                        break;
                    }
                }
                if hit {
                    matched.push(r as u32);
                }
            }
            matched
        };

        if sort_col >= 0 && indices.len() > 1 {
            let col = sort_col as usize;
            if is_numeric_col {
                let m = indices.len();
                let mut num_keys = vec![f64::NAN; m];
                let mut is_empty = vec![false; m];
                for (pos, &r) in indices.iter().enumerate() {
                    let raw = rows[r as usize].get(col).map_or("", String::as_str);
                    if raw.is_empty() {
                        is_empty[pos] = true;
                    } else if let Some(val) = parse_numeric_cell(raw) {
                        num_keys[pos] = if val == 0.0 { 0.0 } else { val };
                    } else if raw.trim().is_empty() {
                        is_empty[pos] = true;
                    }
                }
                let mut order: Vec<u32> = (0..m as u32).collect();
                order.sort_unstable_by(|&a, &b| {
                    let ia = a as usize;
                    let ib = b as usize;
                    match (is_empty[ia], is_empty[ib]) {
                        (true, true) => indices[ia].cmp(&indices[ib]),
                        (true, false) => Ordering::Greater,
                        (false, true) => Ordering::Less,
                        (false, false) => {
                            let na = num_keys[ia];
                            let nb = num_keys[ib];
                            let ord = if !na.is_nan() && !nb.is_nan() {
                                na.total_cmp(&nb)
                            } else {
                                let sa = rows[indices[ia] as usize]
                                    .get(col)
                                    .map_or("", String::as_str)
                                    .trim();
                                let sb = rows[indices[ib] as usize]
                                    .get(col)
                                    .map_or("", String::as_str)
                                    .trim();
                                cmp_natural_ci(sa, sb)
                            };
                            let directed = if sort_asc { ord } else { ord.reverse() };
                            directed.then_with(|| indices[ia].cmp(&indices[ib]))
                        }
                    }
                });
                indices = order.into_iter().map(|i| indices[i as usize]).collect();
            } else {
                indices.sort_unstable_by(|&ra, &rb| {
                    let sa = rows[ra as usize].get(col).map_or("", String::as_str).trim();
                    let sb = rows[rb as usize].get(col).map_or("", String::as_str).trim();
                    match (sa.is_empty(), sb.is_empty()) {
                        (true, true) => ra.cmp(&rb),
                        (true, false) => Ordering::Greater,
                        (false, true) => Ordering::Less,
                        (false, false) => {
                            let ord = cmp_natural_ci(sa, sb);
                            let directed = if sort_asc { ord } else { ord.reverse() };
                            directed.then_with(|| ra.cmp(&rb))
                        }
                    }
                });
            }
        }

        indices
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_multiline_quotes_bom_and_numeric_cells() {
        let raw = "\u{FEFF}Name,Amount,Note\r\n\"Acme, Inc.\",\"$1,250.50\",\"Line 1\r\nLine \"\"2\"\" here\"\r\nBeta,-42.5%,Plain\r\n";
        let mut sheet = CsvSheet::new(raw.to_owned(), None, None);
        assert_eq!(sheet.delimiter(), ",");
        assert_eq!(sheet.headers(), vec!["Name", "Amount", "Note"]);
        assert_eq!(sheet.row_count(), 2);
        assert_eq!(sheet.cell_value(0, 0), "Acme, Inc.");
        assert_eq!(sheet.cell_value(0, 2), "Line 1\nLine \"2\" here");
        assert!(sheet.columns()[1].is_numeric);

        assert_eq!(parse_numeric_cell("$1,250.50"), Some(1250.5));
        assert_eq!(parse_numeric_cell("-42.5%"), Some(-42.5));
        assert_eq!(parse_numeric_cell("€3,400"), Some(3400.0));
        assert_eq!(parse_numeric_cell("1.5e3"), Some(1500.0));
        assert_eq!(parse_numeric_cell("not-a-num"), None);

        // Mutation + round-trip serialization
        assert_eq!(
            sheet.update_cell(1, 0, "Gamma, Ltd.".to_owned()),
            Some("Beta".to_owned())
        );
        let serialized = sheet.serialize().unwrap();
        let reparsed = CsvSheet::new(serialized, None, None);
        assert_eq!(reparsed.cell_value(1, 0), "Gamma, Ltd.");
        assert_eq!(reparsed.cell_value(0, 2), "Line 1\nLine \"2\" here");
    }

    #[test]
    fn sorts_numeric_extremes_negatives_ties_and_empties() {
        let raw = "Item,Val\nA,10.5\nB,-25.25\nC,\nD,10.5\nE,0\nF,1000000.123456\nG,1000000.123457\nH,-0\nI,-1e200\nJ,1e200\nK,\n";
        let mut sheet = CsvSheet::new(raw.to_owned(), None, None);

        assert_eq!(sheet.query_view(String::new(), 1, true), 11);
        let asc: Vec<String> = sheet
            .window_rows(0, 20, None)
            .into_iter()
            .map(|r| r[0].clone())
            .collect();
        assert_eq!(
            asc,
            vec!["I", "B", "E", "H", "A", "D", "F", "G", "J", "C", "K"]
        );

        assert_eq!(sheet.query_view(String::new(), 1, false), 11);
        let desc: Vec<String> = sheet
            .window_rows(0, 20, None)
            .into_iter()
            .map(|r| r[0].clone())
            .collect();
        assert_eq!(
            desc,
            vec!["J", "G", "F", "A", "D", "E", "H", "B", "I", "C", "K"]
        );
    }

    #[test]
    fn radix_sort_matches_comparison_sort_exactly_on_large_extremes() {
        let mut raw = String::from("ID,Val\n");
        let special = [
            "10.5",
            "-25.25",
            "",
            "10.5",
            "0",
            "1000000.123456",
            "1000000.123457",
            "-0",
            "-1e200",
            "1e200",
            "",
            "$42,100.75",
            "-99.9%",
        ];
        for i in 0..2_000usize {
            let v = if i < special.len() {
                special[i].to_owned()
            } else if i % 17 == 0 {
                String::new()
            } else {
                let sign = if i % 3 == 0 { -1.0 } else { 1.0 };
                let num = sign * (((i * 7919) % 5000) as f64 + (i % 7) as f64 * 0.125);
                format!("{num}")
            };
            raw.push_str(&format!("{i},{v}\n"));
        }

        let mut sheet = CsvSheet::new(raw, None, None);
        for asc in [true, false] {
            assert_eq!(sheet.query_view(String::new(), 1, asc), 2_000);
            let radix_order: Vec<u32> = sheet.view_rows.clone();

            // Verify against reference comparison sort
            let cache = sheet.numeric_cache[1].as_ref().unwrap();
            let mut expected: Vec<u32> = (0..2_000u32).collect();
            expected.sort_unstable_by(|&ra, &rb| {
                let ia = ra as usize;
                let ib = rb as usize;
                match (cache.is_empty[ia], cache.is_empty[ib]) {
                    (true, true) => ra.cmp(&rb),
                    (true, false) => Ordering::Greater,
                    (false, true) => Ordering::Less,
                    (false, false) => {
                        let ord = cache.values[ia].total_cmp(&cache.values[ib]);
                        let directed = if asc { ord } else { ord.reverse() };
                        directed.then_with(|| ra.cmp(&rb))
                    }
                }
            });
            assert_eq!(radix_order, expected, "radix sort mismatch (asc={asc})");
        }
    }

    #[test]
    fn parallel_parse_and_zero_haystack_filter_match_sequential_exactly() {
        // Build a > 1.6 MB CSV with quotes, escaped "", and CRLF to exercise parallel chunking.
        let mut raw = String::with_capacity(1_800_000);
        raw.push_str("ID,Region,Company,ARR,Notes\r\n");
        let regions = ["North America", "Europe", "APAC", "LATAM", "MEA"];
        for i in 0..22_000usize {
            let note = if i % 500 == 0 {
                format!("\"Quoted \"\"special\"\" note {i}\"")
            } else {
                format!(
                    "Standard summary note for customer account {i} in {}",
                    regions[i % 5]
                )
            };
            raw.push_str(&format!(
                "{},{},\"Acme {}, Ltd.\",${:.2},{}\r\n",
                i + 1,
                regions[i % 5],
                i + 1,
                ((i * 137) % 95_000 + 1200) as f64,
                note
            ));
        }
        assert!(raw.len() > 1_500_000);

        let par = parse_into_arena_parallel(raw.clone(), 0, b',');
        let seq = parse_into_arena_sequential(raw.clone(), 0, b',');
        assert_eq!(par.row_count, seq.row_count);
        assert_eq!(par.col_count, seq.col_count);
        assert_eq!(par.headers, seq.headers);
        for r in [0, 1, 499, 500, 10_999, 21_999] {
            for c in 0..par.col_count {
                assert_eq!(
                    par.spans[r * par.col_count + c].as_str(&par.arena),
                    seq.spans[r * seq.col_count + c].as_str(&seq.arena)
                );
            }
        }

        // Verify zero-haystack filter handles plain text, delimiter search, quote search, and edits
        let mut sheet = CsvSheet::new(raw, None, None);
        assert_eq!(sheet.query_view("europe".to_owned(), -1, true), 4_400);
        // Delimiter `,` exists inside `"Acme N, Ltd."` for every row, must NOT falsely match delimiter
        assert_eq!(sheet.query_view(", Ltd.".to_owned(), -1, true), 22_000);
        // Literal `"` exists ONLY inside the 44 rows with `""special""`!
        assert_eq!(sheet.query_view("\"special\"".to_owned(), -1, true), 44);
        // After editing a row, zero-haystack filter falls back cleanly for that edited row
        sheet.update_cell(0, 1, "Antarctica".to_owned());
        assert_eq!(sheet.query_view("antarctica".to_owned(), -1, true), 1);

        // Verify direct-to-disk write round-trip
        let tmp = std::env::temp_dir().join("commahash-csv-direct-write-test.csv");
        let tmp_str = tmp.to_string_lossy().into_owned();
        let written =
            write_csv_data_to_file(sheet.data_ref(), &tmp_str, &NativeTextFormat::default())
                .expect("write CSV");
        assert!(written > 1_000_000);
        let reloaded = CsvSheet::from_file(tmp_str).expect("reload CSV");
        assert_eq!(reloaded.row_count(), 22_000);
        assert_eq!(reloaded.cell_value(0, 1), "Antarctica");
        assert_eq!(reloaded.cell_value(500, 4), "Quoted \"special\" note 500");
        let _ = std::fs::remove_file(&tmp);

        // Verify multiline quoted cells spanning across chunk boundaries trigger exact fallback
        let mut multi = String::with_capacity(2_100_000);
        multi.push_str("ID,Body\n");
        for i in 0..24_000usize {
            multi.push_str(&format!(
                "{i},\"Line A for row {i}\nLine B continuation for row {i} with padding text\"\n"
            ));
        }
        assert!(multi.len() > 1_500_000);
        let par_m = parse_into_arena_parallel(multi.clone(), 0, b',');
        let seq_m = parse_into_arena_sequential(multi, 0, b',');
        assert_eq!(par_m.row_count, seq_m.row_count);
        assert_eq!(par_m.row_count, 24_000);
        for r in [0, 2_250, 12_000, 23_999] {
            assert_eq!(
                par_m.spans[r * 2 + 1].as_str(&par_m.arena),
                seq_m.spans[r * 2 + 1].as_str(&seq_m.arena)
            );
        }
    }

    #[test]
    fn saving_one_cell_leaves_the_rest_of_the_file_alone() {
        let dir = std::env::temp_dir().join(format!("commahash-csv-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("t.csv").to_string_lossy().into_owned();
        let raw = "\u{FEFF} Name ,\"Qty\",\r\n\"Ann\",1,x\r\nBob,2,y";
        std::fs::write(&path, raw).unwrap();

        let (text, format) = read_text_file(&path).unwrap();
        let mut sheet = CsvSheet::new(text, None, None);
        write_csv_data_to_file(sheet.data_ref(), &path, &format).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), raw);

        sheet.update_cell(1, 1, "3".to_owned());
        write_csv_data_to_file(sheet.data_ref(), &path, &format).unwrap();
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            raw.replace("Bob,2,y", "Bob,3,y")
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn blank_lines_stay_where_they_are() {
        let raw = "A,B,C\n\n1,2,3\n  \n4,5\n\n\n6,7,8\n\n\n";
        let mut sheet = CsvSheet::new(raw.to_owned(), None, None);
        assert_eq!(sheet.row_count(), 3);
        assert_eq!(sheet.serialize().unwrap(), raw);

        sheet.update_cell(2, 0, "x".to_owned());
        let edited = raw.replace("6,7,8", "x,7,8");
        assert_eq!(sheet.serialize().unwrap(), edited);

        // Deleting a row and taking that back.
        let above = sheet.blank_lines_above(1);
        assert_eq!(above, 1);
        let row = sheet.delete_row(1).unwrap();
        assert_eq!(
            sheet.serialize().unwrap(),
            "A,B,C\n\n1,2,3\n  \n\n\nx,7,8\n\n\n"
        );
        sheet.insert_row(1, row, above);
        assert_eq!(
            sheet.serialize().unwrap(),
            edited.replace("4,5\n", "4,5,\n")
        );

        // A new row goes under the last one, not under the lines after it.
        let added = sheet.append_empty_row();
        sheet.update_cell(added, 0, "new".to_owned());
        assert!(sheet.serialize().unwrap().ends_with("x,7,8\nnew,,\n\n\n"));
        sheet.delete_row(added);
        assert!(sheet.serialize().unwrap().ends_with("x,7,8\n\n\n"));

        for text in [
            "A,B\n",
            "A,B\n\n\n",
            "A,B\n1,2",
            "A,B\n1,2\n ",
            "A\n1\n\n2\n\n",
            "A\n1\n\"\"\n",
            "A,B\n\"\"\n1,2\n",
        ] {
            let sheet = CsvSheet::new(text.to_owned(), None, None);
            assert_eq!(sheet.serialize().unwrap(), text);
        }
    }

    #[test]
    fn copied_cells_paste_back_as_they_were() {
        let raw = "A,B,C\n1,\"two\nlines\",\"say \"\"hi\"\"\"\n4,\"tab\there\",\n";
        let mut sheet = CsvSheet::new(raw.to_owned(), None, None);
        let text = sheet.copy_text(0, 2, vec![0, 1, 2]);
        assert_eq!(text, "1\t\"two\nlines\"\tsay \"hi\"\n4\t\"tab\there\"\t");
        assert_eq!(
            parse_clipboard_text(&text),
            vec![
                vec!["1", "two\nlines", "say \"hi\""],
                vec!["4", "tab\there", ""]
            ]
        );

        // Excel ends rows with CRLF, the last one too.
        assert_eq!(
            parse_clipboard_text("a\tb\r\n\"c\nd\"\t\r\n"),
            vec![vec!["a", "b"], vec!["c\nd", ""]]
        );
        // Plain text is not taken apart at its commas and quotes.
        assert_eq!(
            parse_clipboard_text("\"Hi\", she said, and left"),
            vec![vec!["\"Hi\", she said, and left"]]
        );

        // The view's order, and only the rows it shows.
        assert_eq!(sheet.query_view("tab".to_owned(), -1, true), 1);
        assert_eq!(sheet.copy_text(0, 5, vec![2, 0]), "\t4");
    }

    #[test]
    fn incremental_filter_and_mutations() {
        let raw =
            "Region,Account,ARR\nEurope,Northwind,100\nAmericas,Contoso,200\nEurope,Fabrikam,50\n";
        let mut sheet = CsvSheet::new(raw.to_owned(), None, None);
        assert_eq!(sheet.query_view("eur".to_owned(), -1, true), 2);
        assert_eq!(sheet.query_view("europe".to_owned(), 2, true), 2);
        let rows = sheet.window_rows(0, 10, None);
        assert_eq!(rows[0][1], "Fabrikam");
        assert_eq!(rows[1][1], "Northwind");

        let new_idx = sheet.append_empty_row();
        assert_eq!(new_idx, 3);
        assert_eq!(sheet.row_count(), 4);
        assert!(sheet.delete_row(3).is_some());
        assert_eq!(sheet.row_count(), 3);

        assert_eq!(sheet.insert_column(9, "Notes".to_owned(), None), 3);
        assert_eq!(sheet.col_count(), 4);
        assert!(sheet.delete_column(3).is_some());
        assert_eq!(sheet.col_count(), 3);
    }

    #[test]
    fn columns_are_inserted_renamed_and_deleted_anywhere() {
        let raw = "A,B\n1,\"x,y\"\n\n2,z\n";
        let mut sheet = CsvSheet::new(raw.to_owned(), None, None);
        assert_eq!(sheet.insert_column(1, "New".to_owned(), Some(vec!["n".to_owned()])), 1);
        assert_eq!(sheet.serialize().unwrap(), "A,New,B\n1,n,\"x,y\"\n\n2,,z\n");
        assert_eq!(sheet.rename_column(1, "Newer".to_owned()).as_deref(), Some("New"));
        assert_eq!(sheet.rename_column(1, "Newer".to_owned()), None);
        assert_eq!(sheet.rename_column(7, "None".to_owned()), None);
        assert_eq!(sheet.query_view("n".to_owned(), -1, true), 1);
        assert_eq!(sheet.delete_column(0), Some(vec!["1".to_owned(), "2".to_owned()]));
        assert_eq!(sheet.serialize().unwrap(), "Newer,B\nn,\"x,y\"\n\n,z\n");
        assert_eq!(sheet.insert_column(0, "A".to_owned(), Some(vec!["1".to_owned(), "2".to_owned()])), 0);
        assert!(sheet.delete_column(1).is_some());
        assert_eq!(sheet.serialize().unwrap(), raw);
        assert!(sheet.delete_column(0).is_some());
        assert_eq!(sheet.delete_column(0), None);
    }
}
