//! High-performance RFC 4180 CSV/TSV engine backed by a contiguous UTF-8 arena.
//!
//! Stores all cells of even 100,000+ row CSVs in a single flat string arena plus
//! compact `(offset, len)` spans, so off-screen rows never allocate QuickJS strings
//! or arrays. Filtering, numeric/natural sorting, mutations, serialization, and
//! PDF/DOCX export all operate directly on borrowed `&str` slices in Rust.

use std::cmp::Ordering;

use nsh_core::prelude::*;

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

/// Compact cell span inside [`CsvSheet::arena`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct CellSpan {
    start: u32,
    len: u32,
}

impl CellSpan {
    const EMPTY: Self = Self { start: 0, len: 0 };

    #[inline]
    fn as_str(self, arena: &str) -> &str {
        if self.len == 0 {
            return "";
        }
        let s = self.start as usize;
        let e = s + self.len as usize;
        &arena[s..e]
    }
}

/// Detects whether a CSV/TSV file uses comma, tab, or semicolon delimiter in O(1) time
/// by inspecting at most the first 5 non-empty lines outside quotes.
#[must_use]
pub fn detect_delimiter_byte(text: &str, file_path: Option<&str>) -> u8 {
    if let Some(p) = file_path
        && p.len() >= 4
        && p[p.len() - 4..].eq_ignore_ascii_case(".tsv")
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
            // Strip leading zeros for numeric magnitude comparison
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

/// Parses an RFC 4180 CSV/TSV stream into a flat UTF-8 arena + record spans.
struct ParsedArena {
    arena: String,
    delimiter: u8,
    headers: Vec<String>,
    spans: Vec<CellSpan>,
    row_count: usize,
    col_count: usize,
}

fn parse_into_arena(
    mut arena: String,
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
            row_count: 0,
            col_count: 1,
        };
    }

    // Zero-copy arena parsing: unquoted cells and simple quoted cells borrow slices directly
    // from `arena` without copying; only cells needing `""` -> `"` or `\r\n` -> `\n` unescaping
    // are accumulated in `unescaped` and appended once after scanning finishes.
    let base_len = arena.len() as u32;
    let mut unescaped = String::new();
    let mut raw_spans: Vec<CellSpan> = Vec::with_capacity((arena.len() / 12).max(16));
    let mut record_starts: Vec<usize> = Vec::with_capacity((arena.len() / 64).max(8));
    let mut max_cols = 1usize;

    {
        let text: &str = &arena;
        let bytes = text.as_bytes();
        let len = bytes.len();
        let mut pos = bom_offset;

        while pos <= len {
            if pos == len {
                if len > bom_offset && bytes[len - 1] == b'\n' {
                    record_starts.push(raw_spans.len());
                    raw_spans.push(CellSpan::EMPTY);
                }
                break;
            }

            let rec_start = raw_spans.len();
            record_starts.push(rec_start);

            loop {
                if pos >= len {
                    raw_spans.push(CellSpan::EMPTY);
                    break;
                }
                if bytes[pos] == b'"' {
                    pos += 1;
                    let inner_start = pos;
                    let mut seg_start = pos;
                    let mut needs_unescape = false;
                    let mut u_cell_start = 0u32;
                    let mut closed = false;
                    let mut inner_end = pos;

                    while pos < len {
                        let b = bytes[pos];
                        if b == b'"' {
                            if pos + 1 < len && bytes[pos + 1] == b'"' {
                                if !needs_unescape {
                                    needs_unescape = true;
                                    u_cell_start = base_len + unescaped.len() as u32;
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
                        } else if b == b'\r' && pos + 1 < len && bytes[pos + 1] == b'\n' {
                            if !needs_unescape {
                                needs_unescape = true;
                                u_cell_start = base_len + unescaped.len() as u32;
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
                        inner_end = len;
                        if needs_unescape && seg_start < len {
                            unescaped.push_str(&text[seg_start..len]);
                        }
                    }

                    // Consume any trailing unquoted characters before delimiter/newline
                    let extra_start = pos;
                    while pos < len
                        && bytes[pos] != delimiter
                        && bytes[pos] != b'\n'
                        && bytes[pos] != b'\r'
                    {
                        pos += 1;
                    }

                    if extra_start < pos {
                        if !needs_unescape {
                            needs_unescape = true;
                            u_cell_start = base_len + unescaped.len() as u32;
                            unescaped.push_str(&text[inner_start..inner_end]);
                        }
                        unescaped.push_str(&text[extra_start..pos]);
                    }

                    if needs_unescape {
                        let cell_len = (base_len + unescaped.len() as u32) - u_cell_start;
                        raw_spans.push(CellSpan {
                            start: u_cell_start,
                            len: cell_len,
                        });
                    } else if inner_start == inner_end {
                        raw_spans.push(CellSpan::EMPTY);
                    } else {
                        raw_spans.push(CellSpan {
                            start: inner_start as u32,
                            len: (inner_end - inner_start) as u32,
                        });
                    }
                } else {
                    let start = pos;
                    let rel_end = bytes[pos..]
                        .iter()
                        .position(|&b| b == delimiter || b == b'\n' || b == b'\r')
                        .unwrap_or(len - pos);
                    pos += rel_end;
                    if rel_end == 0 {
                        raw_spans.push(CellSpan::EMPTY);
                    } else {
                        raw_spans.push(CellSpan {
                            start: start as u32,
                            len: rel_end as u32,
                        });
                    }
                }

                if pos < len && bytes[pos] == delimiter {
                    pos += 1;
                    continue;
                }
                if pos < len && bytes[pos] == b'\r' {
                    pos += 1;
                    if pos < len && bytes[pos] == b'\n' {
                        pos += 1;
                    }
                } else if pos < len && bytes[pos] == b'\n' {
                    pos += 1;
                }
                break;
            }

            let rec_cols = raw_spans.len() - rec_start;
            if rec_cols > max_cols {
                max_cols = rec_cols;
            }
        }
    }

    if !unescaped.is_empty() {
        arena.push_str(&unescaped);
    }

    // Pop trailing empty records (`[""]`)
    while record_starts.len() > 1 {
        let last_start = *record_starts.last().unwrap();
        let last_len = raw_spans.len() - last_start;
        if last_len == 1 && raw_spans[last_start].len == 0 {
            record_starts.pop();
            raw_spans.truncate(last_start);
        } else {
            break;
        }
    }

    let total_records = record_starts.len();
    if total_records == 0 {
        return ParsedArena {
            arena: String::new(),
            delimiter,
            headers: vec!["Column 1".to_owned()],
            spans: Vec::new(),
            row_count: 0,
            col_count: 1,
        };
    }

    // Extract headers from record 0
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

    // Check fast path: every data row already has exact width `max_cols`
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

    let (spans, row_count) = if uniform && data_records > 0 {
        let first_data = record_starts[1];
        let keep = raw_spans.len() - first_data;
        raw_spans.copy_within(first_data.., 0);
        raw_spans.truncate(keep);
        (raw_spans, data_records)
    } else {
        let mut flat = Vec::with_capacity(data_records * max_cols);
        let mut rows_kept = 0usize;
        for r in 1..total_records {
            let s = record_starts[r];
            let e = if r + 1 < total_records {
                record_starts[r + 1]
            } else {
                raw_spans.len()
            };
            let r_len = e - s;
            if r_len == 1 && max_cols > 1 && raw_spans[s].as_str(&arena).trim().is_empty() {
                continue;
            }
            let copy_len = r_len.min(max_cols);
            flat.extend_from_slice(&raw_spans[s..s + copy_len]);
            for _ in copy_len..max_cols {
                flat.push(CellSpan::EMPTY);
            }
            rows_kept += 1;
        }
        (flat, rows_kept)
    };

    ParsedArena {
        arena,
        delimiter,
        headers,
        spans,
        row_count,
        col_count: max_cols,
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

/// Lazily constructed contiguous lowercase search haystack for fast substring filtering.
#[derive(Debug, Default)]
struct SearchHaystack {
    bytes: Vec<u8>,
    row_offsets: Vec<u32>,
}

impl SearchHaystack {
    fn build(arena: &str, spans: &[CellSpan], row_count: usize, col_count: usize) -> Self {
        let mut bytes = Vec::with_capacity(arena.len().saturating_add(row_count * col_count));
        let mut row_offsets = Vec::with_capacity(row_count + 1);
        row_offsets.push(0);

        if arena.is_ascii() {
            // Fast vectorized ASCII path: bulk copy cell slices, then single-pass lowercase!
            for r in 0..row_count {
                let base = r * col_count;
                for c in 0..col_count {
                    if c > 0 {
                        bytes.push(0);
                    }
                    bytes.extend_from_slice(spans[base + c].as_str(arena).as_bytes());
                }
                row_offsets.push(bytes.len() as u32);
            }
            bytes.make_ascii_lowercase();
        } else {
            for r in 0..row_count {
                let base = r * col_count;
                for c in 0..col_count {
                    if c > 0 {
                        bytes.push(0);
                    }
                    let cell = spans[base + c].as_str(arena);
                    if cell.is_ascii() {
                        let start = bytes.len();
                        bytes.extend_from_slice(cell.as_bytes());
                        bytes[start..].make_ascii_lowercase();
                    } else {
                        for ch in cell.chars() {
                            for low in ch.to_lowercase() {
                                let mut buf = [0u8; 4];
                                bytes.extend_from_slice(low.encode_utf8(&mut buf).as_bytes());
                            }
                        }
                    }
                }
                row_offsets.push(bytes.len() as u32);
            }
        }

        Self { bytes, row_offsets }
    }

    #[inline]
    fn row_contains(&self, row: usize, needle: &[u8]) -> bool {
        let s = self.row_offsets[row] as usize;
        let e = self.row_offsets[row + 1] as usize;
        contains_bytes(&self.bytes[s..e], needle)
    }
}

/// Fast byte substring search using iterator `.position()` so LLVM auto-vectorizes first-byte scans.
#[inline]
fn contains_bytes(haystack: &[u8], needle: &[u8]) -> bool {
    let nlen = needle.len();
    if nlen == 0 {
        return true;
    }
    if nlen > haystack.len() {
        return false;
    }
    let first = needle[0];
    if nlen == 1 {
        return haystack.contains(&first);
    }
    let last_offset = nlen - 1;
    let last_byte = needle[last_offset];
    let limit = haystack.len() - last_offset;
    let mut i = 0usize;
    while let Some(rel) = haystack[i..limit].iter().position(|&b| b == first) {
        let pos = i + rel;
        if haystack[pos + last_offset] == last_byte
            && haystack[pos + 1..pos + last_offset] == needle[1..last_offset]
        {
            return true;
        }
        i = pos + 1;
    }
    false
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
/// materialize off-screen rows in QuickJS, while filtering, sorting, mutations, serialization,
/// and PDF/DOCX exports run natively in Rust.
#[class]
pub struct CsvSheet {
    arena: String,
    delimiter: u8,
    headers: Vec<String>,
    spans: Vec<CellSpan>,
    row_count: usize,
    col_count: usize,
    columns: Vec<NativeCsvColumnMeta>,
    haystack: Option<SearchHaystack>,
    numeric_cache: Vec<Option<CachedNumericColumn>>,
    cached_query: String,
    cached_filter_rows: Vec<u32>,
    cached_sort_col: i32,
    cached_sort_asc: bool,
    view_rows: Vec<u32>,
    view_valid: bool,
}

impl CsvSheet {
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
        let start = self.arena.len() as u32;
        self.arena.push_str(value);
        CellSpan {
            start,
            len: value.len() as u32,
        }
    }

    fn invalidate_caches(&mut self) {
        self.haystack = None;
        self.numeric_cache.clear();
        self.numeric_cache.resize_with(self.col_count, || None);
        self.cached_query.clear();
        self.cached_filter_rows.clear();
        self.view_valid = false;
    }

    fn ensure_numeric_col(&mut self, col_idx: usize) {
        if self.numeric_cache.len() != self.col_count {
            self.numeric_cache.resize_with(self.col_count, || None);
        }
        if self.numeric_cache[col_idx].is_some() {
            return;
        }
        let mut values = vec![f64::NAN; self.row_count];
        let mut is_empty = vec![false; self.row_count];
        let mut any_non_numeric = false;
        for r in 0..self.row_count {
            let raw = self.spans[r * self.col_count + col_idx].as_str(&self.arena);
            if raw.is_empty() {
                is_empty[r] = true;
            } else if let Some(val) = parse_numeric_cell(raw) {
                values[r] = if val == 0.0 { 0.0 } else { val };
            } else if raw.trim().is_empty() {
                is_empty[r] = true;
            } else {
                any_non_numeric = true;
            }
        }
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

        // Step 1: Compute filtered indices (with incremental prefix narrowing while typing)
        if norm_q.is_empty() {
            // Reclaim search haystack memory immediately when filter clears
            self.haystack = None;
            self.cached_query.clear();
            self.cached_filter_rows.clear();
            self.view_rows.clear();
            self.view_rows.reserve(self.row_count);
            for r in 0..self.row_count {
                self.view_rows.push(r as u32);
            }
        } else {
            if self.haystack.is_none() {
                self.haystack = Some(SearchHaystack::build(
                    &self.arena,
                    &self.spans,
                    self.row_count,
                    self.col_count,
                ));
            }
            let haystack = self.haystack.as_ref().unwrap();
            let needle = norm_q.as_bytes();

            if !self.cached_query.is_empty() && norm_q.starts_with(&self.cached_query) {
                let mut narrowed = Vec::with_capacity(self.cached_filter_rows.len());
                for &idx in &self.cached_filter_rows {
                    if haystack.row_contains(idx as usize, needle) {
                        narrowed.push(idx);
                    }
                }
                self.cached_filter_rows = narrowed;
            } else {
                let mut matched = Vec::with_capacity(self.row_count / 4);
                for r in 0..self.row_count {
                    if haystack.row_contains(r, needle) {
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
        if sort_col >= 0 && (sort_col as usize) < self.col_count && self.view_rows.len() > 1 {
            let col_idx = sort_col as usize;
            let is_numeric = self.columns[col_idx].is_numeric;

            if is_numeric {
                self.ensure_numeric_col(col_idx);
                let cache = self.numeric_cache[col_idx].as_ref().unwrap();
                let num_keys = &cache.values;
                let is_empty = &cache.is_empty;
                let any_non_numeric = cache.any_non_numeric;
                let arena = &self.arena;
                let spans = &self.spans;
                let col_count = self.col_count;

                if !any_non_numeric {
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
                let arena = &self.arena;
                let spans = &self.spans;
                let col_count = self.col_count;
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
        Self {
            arena: parsed.arena,
            delimiter: parsed.delimiter,
            headers: parsed.headers,
            spans: parsed.spans,
            row_count: parsed.row_count,
            col_count,
            columns,
            haystack: None,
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
        let raw_text = std::fs::read_to_string(&file_path)
            .map_err(|err| format!("Failed to read CSV file `{file_path}`: {err}"))?;
        Ok(Self::new(raw_text, None, Some(file_path)))
    }

    /// Reads and parses a CSV/TSV file asynchronously on a background OS thread (0 ms UI stall on large CSVs).
    pub async fn from_file_async(file_path: String) -> Result<Self, String> {
        blocking(move || Self::from_file(file_path))
            .await
            .map_err(|err| format!("Background CSV load failed: {err}"))?
    }

    /// Active delimiter string (`","`, `"\t"`, or `";"`).
    #[getter]
    pub fn delimiter(&self) -> String {
        delimiter_to_string(self.delimiter)
    }

    /// Total number of data rows (excluding the header row).
    #[getter]
    pub fn row_count(&self) -> u32 {
        self.row_count as u32
    }

    /// Total number of columns.
    #[getter]
    pub fn col_count(&self) -> u32 {
        self.col_count as u32
    }

    /// Returns a copy of the column header titles.
    pub fn headers(&self) -> Vec<String> {
        self.headers.clone()
    }

    /// Returns inferred column metadata (numeric flag, suggested width, key, title).
    pub fn columns(&self) -> Vec<NativeCsvColumnMeta> {
        self.columns.clone()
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
        } else if idx < self.row_count {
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
        if r >= self.row_count {
            return Vec::new();
        }
        (0..self.col_count)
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
            self.row_count
        };
        let s = (start as usize).min(total);
        let e = s.saturating_add(count as usize).min(total);
        let mut out = Vec::with_capacity(e - s);

        let custom_order = col_order.as_deref().filter(|o| o.len() == self.col_count);

        for pos in s..e {
            let src_row = if self.view_valid {
                self.view_rows[pos] as usize
            } else {
                pos
            };
            let mut row = Vec::with_capacity(self.col_count);
            if let Some(order) = custom_order {
                for &c in order {
                    row.push(self.cell_str(src_row, c as usize).to_owned());
                }
            } else {
                for c in 0..self.col_count {
                    row.push(self.cell_str(src_row, c).to_owned());
                }
            }
            out.push(row);
        }

        out
    }

    /// Returns a raw (unfiltered/unsorted) slice of source rows `[start, end)` for A4 Preview sheets.
    pub fn raw_rows_range(&self, start: u32, end: u32) -> Vec<Vec<String>> {
        let s = (start as usize).min(self.row_count);
        let e = (end as usize).min(self.row_count);
        if s >= e {
            return Vec::new();
        }
        let mut out = Vec::with_capacity(e - s);
        for r in s..e {
            let mut row = Vec::with_capacity(self.col_count);
            for c in 0..self.col_count {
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
        if r >= self.row_count || c >= self.col_count {
            return None;
        }
        let prev = self.cell_str(r, c);
        if prev == next_value {
            return None;
        }
        let prev_owned = prev.to_owned();
        let span = self.alloc_str(&next_value);
        self.spans[r * self.col_count + c] = span;
        self.invalidate_caches();
        Some(prev_owned)
    }

    /// Appends a new empty row and returns its zero-based row index.
    pub fn append_empty_row(&mut self) -> u32 {
        let idx = self.row_count as u32;
        self.spans
            .resize(self.spans.len() + self.col_count, CellSpan::EMPTY);
        self.row_count += 1;
        self.invalidate_caches();
        idx
    }

    /// Inserts a row at `index` (clamped to `row_count`), used for undo/redo restoration.
    pub fn insert_row(&mut self, index: u32, values: Vec<String>) {
        let idx = (index as usize).min(self.row_count);
        let mut row_spans = Vec::with_capacity(self.col_count);
        for c in 0..self.col_count {
            let s = values.get(c).map_or("", String::as_str);
            row_spans.push(self.alloc_str(s));
        }
        let insert_pos = idx * self.col_count;
        self.spans.splice(insert_pos..insert_pos, row_spans);
        self.row_count += 1;
        self.invalidate_caches();
    }

    /// Deletes a source row by index and returns its removed cells (or `null` if OOB).
    pub fn delete_row(&mut self, source_row: u32) -> Option<Vec<String>> {
        let r = source_row as usize;
        if r >= self.row_count {
            return None;
        }
        let removed = self.source_row(source_row);
        let start = r * self.col_count;
        self.spans.drain(start..start + self.col_count);
        self.row_count -= 1;
        self.invalidate_caches();
        Some(removed)
    }

    /// Appends a new column with the given title and empty cells, returning its column index.
    pub fn append_column(&mut self, title: String) -> u32 {
        let new_col_count = self.col_count + 1;
        let mut next_spans = Vec::with_capacity(self.row_count * new_col_count);
        for r in 0..self.row_count {
            let base = r * self.col_count;
            next_spans.extend_from_slice(&self.spans[base..base + self.col_count]);
            next_spans.push(CellSpan::EMPTY);
        }
        self.spans = next_spans;
        self.headers.push(title);
        self.col_count = new_col_count;
        self.columns = analyze_arena_columns(
            &self.arena,
            &self.headers,
            &self.spans,
            self.row_count,
            self.col_count,
        );
        self.invalidate_caches();
        (self.col_count - 1) as u32
    }

    /// Truncates the last column (used when undoing [`Self::append_column`]).
    pub fn pop_column(&mut self) -> bool {
        if self.col_count <= 1 {
            return false;
        }
        let new_col_count = self.col_count - 1;
        let mut next_spans = Vec::with_capacity(self.row_count * new_col_count);
        for r in 0..self.row_count {
            let base = r * self.col_count;
            next_spans.extend_from_slice(&self.spans[base..base + new_col_count]);
        }
        self.spans = next_spans;
        self.headers.pop();
        self.col_count = new_col_count;
        self.columns.pop();
        self.invalidate_caches();
        true
    }

    /// Serializes the entire sheet back to RFC 4180 CSV/TSV text in a single native pass.
    pub fn serialize(&self) -> String {
        let delim_char = self.delimiter as char;
        let mut out =
            String::with_capacity(self.arena.len() + self.row_count * self.col_count + 64);

        for (c, hdr) in self.headers.iter().enumerate() {
            if c > 0 {
                out.push(delim_char);
            }
            push_escaped_csv_cell(&mut out, hdr, self.delimiter);
        }
        out.push('\n');

        for r in 0..self.row_count {
            let base = r * self.col_count;
            for c in 0..self.col_count {
                if c > 0 {
                    out.push(delim_char);
                }
                let cell = self.spans[base + c].as_str(&self.arena);
                push_escaped_csv_cell(&mut out, cell, self.delimiter);
            }
            out.push('\n');
        }

        out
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
            self,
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
            self,
            &title,
            margin_mm,
            show_header,
            show_footer,
        )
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
            let mut matched = Vec::new();
            for (r, cells) in rows.iter().enumerate() {
                let mut hit = false;
                for cell in cells {
                    if cell.is_ascii() {
                        let low: Vec<u8> = cell.bytes().map(|b| b.to_ascii_lowercase()).collect();
                        if contains_bytes(&low, needle) {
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
        let serialized = sheet.serialize();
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

        let col_idx = sheet.append_column("Notes".to_owned());
        assert_eq!(col_idx, 3);
        assert_eq!(sheet.col_count(), 4);
        assert!(sheet.pop_column());
        assert_eq!(sheet.col_count(), 3);
    }
}
