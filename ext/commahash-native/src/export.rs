//! Native Rust OOXML (`.docx`), PDF 1.4 page-stream, and PNG decoder engines.
//!
//! Operates directly on [`CsvSheet`]'s flat UTF-8 arena and Rust's single-pass Markdown AST
//! without marshaling thousands of block or cell objects across the QuickJS boundary.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::io::{Read as _, Write as _};
use std::path::{Path, PathBuf};

use flate2::read::ZlibDecoder;
use flate2::write::{DeflateEncoder, ZlibEncoder};
use flate2::{Compression, Crc};
use nsh_core::prelude::*;

use crate::csv::CsvData;
use crate::markdown::{
    NativeExportBlock, NativeFrontmatterProp, NativeInlineRun, callout_tone,
    parse_markdown_blocks_internal,
};
use crate::textio::write_file;

#[inline]
fn export_workers(max_workers: usize) -> usize {
    std::thread::available_parallelism()
        .map(std::num::NonZeroUsize::get)
        .unwrap_or(4)
        .clamp(1, max_workers)
}

/// Vault asset lookup pair mapping lowercase asset filename/relative path to absolute disk path.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct NativeAssetPair {
    /// Lowercase asset key (basename or relative path).
    pub key: String,
    /// Absolute file path on disk.
    pub path: String,
}

/// Writes `bytes` to `out_path`, creating parent directories as needed. Returns byte count.
pub(crate) fn write_bytes_to_file(out_path: &str, bytes: &[u8]) -> Result<u64, String> {
    write_file(out_path, |w| w.write_all(bytes))?;
    Ok(bytes.len() as u64)
}

const A4_WIDTH: f64 = 595.28;
const A4_HEIGHT: f64 = 841.89;

const TBL_BORDERS_XML: &str = r#"<w:tblBorders><w:top w:val="single" w:sz="4" w:space="0" w:color="D4D9E2"/><w:bottom w:val="single" w:sz="4" w:space="0" w:color="D4D9E2"/><w:left w:val="single" w:sz="4" w:space="0" w:color="D4D9E2"/><w:right w:val="single" w:sz="4" w:space="0" w:color="D4D9E2"/><w:insideH w:val="single" w:sz="4" w:space="0" w:color="E2E5EC"/><w:insideV w:val="single" w:sz="4" w:space="0" w:color="E2E5EC"/></w:tblBorders>"#;

/* ── Export JsObject DTOs ── */

/// Standalone image reference discovered inside Markdown source before export.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct NativeImageRef {
    /// Image path or URI as written in Markdown/Obsidian.
    pub src: String,
    /// Image alt text.
    pub alt: String,
    /// Optional explicit width hint in points.
    pub width: Option<u32>,
}

/// Pre-loaded raster image metadata passed from TSX into native DOCX XML rendering.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct NativeDocxImageInput {
    /// Matching image `src` key from [`NativeImageRef`].
    pub src: String,
    /// Relationship ID (`rId4`, ...).
    pub r_id: String,
    /// Media file name inside `word/media/`.
    pub file_name: String,
    /// Unique drawing picture ID.
    pub pic_id: u32,
    /// Intrinsic pixel width.
    pub img_width: u32,
    /// Intrinsic pixel height.
    pub img_height: u32,
}

/// External hyperlink relationship collected during native Markdown DOCX rendering.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct NativeDocxHyperlink {
    /// Relationship ID (`rId...`).
    pub r_id: String,
    /// External hyperlink URL.
    pub url: String,
}

/// Result of native Markdown DOCX `word/document.xml` generation.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct NativeDocxXmlOutput {
    /// Complete UTF-8 `word/document.xml` document string.
    pub document_xml: String,
    /// External hyperlink relationships referenced in `document_xml`.
    pub hyperlinks: Vec<NativeDocxHyperlink>,
}

/// Pre-loaded raster image metadata passed from TSX into native PDF stream rendering.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct NativePdfImageInput {
    /// Matching image `src` key from [`NativeImageRef`].
    pub src: String,
    /// PDF XObject resource name (`Im1`, ...).
    pub xobj_name: String,
    /// Intrinsic pixel width.
    pub img_width: u32,
    /// Intrinsic pixel height.
    pub img_height: u32,
}

/// Native PNG preparation result for PDF XObject embedding.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct NativePreparedPng {
    /// `"passthrough"` (zero-copy Predictor 15 IDAT) or `"decoded"` (unfiltered RGB + optional alpha).
    pub mode: String,
    /// Image pixel width.
    pub width: u32,
    /// Image pixel height.
    pub height: u32,
    /// Color channel count (`1` or `3` for passthrough, `3` for decoded).
    pub colors: u32,
    /// Raw concatenated IDAT stream (populated when `mode == "passthrough"`).
    pub idat: Vec<u8>,
    /// Unfiltered interleaved RGB bytes (populated when `mode == "decoded"`).
    pub rgb: Vec<u8>,
    /// Optional unfiltered grayscale alpha mask bytes (when `mode == "decoded"` with alpha).
    pub alpha: Option<Vec<u8>>,
}

/* ── Shared Helpers ── */

#[inline]
fn mm_to_twips(mm: f64) -> i64 {
    ((mm / 25.4) * 1440.0).round() as i64
}

#[inline]
fn push_xml_escaped(out: &mut String, text: &str) {
    let bytes = text.as_bytes();
    let mut seg_start = 0usize;
    for (i, &b) in bytes.iter().enumerate() {
        let repl = match b {
            b'&' => "&amp;",
            b'<' => "&lt;",
            b'>' => "&gt;",
            b'"' => "&quot;",
            b'\'' => "&apos;",
            _ => continue,
        };
        if seg_start < i {
            out.push_str(&text[seg_start..i]);
        }
        out.push_str(repl);
        seg_start = i + 1;
    }
    if seg_start < bytes.len() {
        out.push_str(&text[seg_start..]);
    }
}

/// Compares bytes: the text may hold a character of several bytes where the prefix would end.
fn has_prefix_ignore_case(text: &str, prefix: &str) -> bool {
    text.as_bytes()
        .get(..prefix.len())
        .is_some_and(|start| start.eq_ignore_ascii_case(prefix.as_bytes()))
}

fn is_external_link(url: &str) -> bool {
    ["http:", "https:", "mailto:"]
        .iter()
        .any(|scheme| has_prefix_ignore_case(url, scheme))
}

fn format_prop_value(prop: &NativeFrontmatterProp) -> String {
    match prop.value_kind.as_str() {
        "boolean" => prop.bool_val.to_string(),
        "number" => prop.num_val.to_string(),
        "array" => prop.list_val.join(", "),
        _ => prop.str_val.clone(),
    }
}

fn callout_docx_palette(tone: &str) -> (&'static str, &'static str, &'static str) {
    match tone {
        "tip" => ("ECF8F6", "0D7A6F", "0D7A6F"),
        "success" => ("EDF8F0", "1A7F37", "1A7F37"),
        "warning" => ("FDF6E7", "9A6700", "9A6700"),
        "danger" => ("FDF0F0", "C82829", "C82829"),
        "example" => ("F5F0FC", "6E40C9", "6E40C9"),
        "quote" => ("F3F5F8", "596273", "596273"),
        _ => ("EFF5FC", "1D63B8", "1D63B8"),
    }
}

fn push_docx_runs(
    out: &mut String,
    runs: &[NativeInlineRun],
    rel_counter: &mut u32,
    hyperlinks: &mut Vec<NativeDocxHyperlink>,
) {
    if runs.len() == 1 {
        let run = &runs[0];
        if !run.bold
            && !run.italic
            && !run.strike
            && !run.highlight
            && !run.code
            && run.link.is_none()
        {
            out.push_str(r#"<w:r><w:t xml:space="preserve">"#);
            push_xml_escaped(out, &run.text);
            out.push_str("</w:t></w:r>");
            return;
        }
    }

    for run in runs {
        let mut pr = String::new();
        if run.bold {
            pr.push_str("<w:b/>");
        }
        if run.italic {
            pr.push_str("<w:i/>");
        }
        if run.strike {
            pr.push_str("<w:strike/>");
        }
        if run.highlight {
            pr.push_str(r#"<w:shd w:val="clear" w:color="auto" w:fill="FEF08A"/>"#);
        }
        if run.code {
            pr.push_str(
                r#"<w:rFonts w:ascii="Consolas" w:hAnsi="Consolas"/><w:sz w:val="19"/><w:shd w:val="clear" w:color="auto" w:fill="F1F5F9"/>"#,
            );
        }
        if let Some(ref link) = run.link
            && is_external_link(link)
        {
            pr.push_str(r#"<w:color w:val="1D4ED8"/><w:u w:val="single"/>"#);
            *rel_counter += 1;
            let r_id = format!("rId{}", *rel_counter);
            hyperlinks.push(NativeDocxHyperlink {
                r_id: r_id.clone(),
                url: link.clone(),
            });
            let _ = write!(
                out,
                r#"<w:hyperlink r:id="{r_id}"><w:r><w:rPr>{pr}</w:rPr><w:t xml:space="preserve">"#
            );
            push_xml_escaped(out, &run.text);
            out.push_str("</w:t></w:r></w:hyperlink>");
            continue;
        }
        if run.link.is_some() {
            pr.push_str(r#"<w:color w:val="1D4ED8"/>"#);
        }
        if pr.is_empty() {
            out.push_str(r#"<w:r><w:t xml:space="preserve">"#);
        } else {
            let _ = write!(out, r#"<w:r><w:rPr>{pr}</w:rPr><w:t xml:space="preserve">"#);
        }
        push_xml_escaped(out, &run.text);
        out.push_str("</w:t></w:r>");
    }
}

fn push_docx_table(
    out: &mut String,
    headers: &[String],
    rows: &[Vec<String>],
    alignments: &[String],
    margin_mm: f64,
) {
    let col_count = headers.len().max(1);
    let usable_twips = 11906 - mm_to_twips(margin_mm) * 2;
    let col_width = (usable_twips / col_count as i64).max(800);
    let tc_pad = r#"<w:tcMar><w:top w:w="90" w:type="dxa"/><w:bottom w:w="90" w:type="dxa"/><w:left w:w="120" w:type="dxa"/><w:right w:w="120" w:type="dxa"/></w:tcMar>"#;
    let cell_close = "</w:t></w:r></w:p></w:tc>";

    let mut hdr_open = Vec::with_capacity(col_count);
    let mut body_open = Vec::with_capacity(col_count);
    for c in 0..col_count {
        let jc = match alignments.get(c).map(String::as_str) {
            Some("right") => "right",
            Some("center") => "center",
            _ => "left",
        };
        hdr_open.push(format!(
            r#"<w:tc><w:tcPr><w:tcW w:w="{col_width}" w:type="dxa"/><w:shd w:val="clear" w:color="auto" w:fill="F4F6F9"/>{tc_pad}</w:tcPr><w:p><w:pPr><w:jc w:val="{jc}"/><w:spacing w:before="0" w:after="0"/></w:pPr><w:r><w:rPr><w:b/><w:sz w:val="19"/></w:rPr><w:t xml:space="preserve">"#
        ));
        body_open.push(format!(
            r#"<w:tc><w:tcPr><w:tcW w:w="{col_width}" w:type="dxa"/>{tc_pad}</w:tcPr><w:p><w:pPr><w:jc w:val="{jc}"/><w:spacing w:before="0" w:after="0"/></w:pPr><w:r><w:rPr><w:sz w:val="19"/></w:rPr><w:t xml:space="preserve">"#
        ));
    }

    let _ = write!(
        out,
        r#"<w:tbl><w:tblPr><w:tblW w:w="{usable_twips}" w:type="dxa"/>{TBL_BORDERS_XML}</w:tblPr><w:tr><w:trPr><w:tblHeader/></w:trPr>"#
    );
    for (c, open) in hdr_open.iter().enumerate() {
        out.push_str(open);
        if let Some(h) = headers.get(c) {
            push_xml_escaped(out, h);
        }
        out.push_str(cell_close);
    }
    out.push_str("</w:tr>");

    for row in rows {
        out.push_str("<w:tr>");
        for (c, open) in body_open.iter().enumerate() {
            out.push_str(open);
            if let Some(cell) = row.get(c)
                && !cell.is_empty()
            {
                push_xml_escaped(out, cell);
            }
            out.push_str(cell_close);
        }
        out.push_str("</w:tr>");
    }
    out.push_str(r#"</w:tbl><w:p><w:pPr><w:spacing w:before="0" w:after="120"/></w:pPr></w:p>"#);
}

/// Renders a complete OOXML `word/document.xml` for `data` in a single pre-sized buffer
/// (parallelized across CPU cores for sheets with >= 2,000 rows).
#[must_use]
pub fn render_csv_docx_document_xml(
    data: &CsvData,
    title: &str,
    margin_mm: f64,
    show_header: bool,
    show_footer: bool,
) -> String {
    let headers = data.headers_slice();
    let cols = data.columns_slice();
    let col_count = headers.len().max(1);
    let row_count = data.row_count_usize();

    let margin_twips = mm_to_twips(margin_mm);
    let usable_twips = 11906 - margin_twips * 2;
    let col_width = (usable_twips / col_count as i64).max(800);

    let mut hdr_cell_open = Vec::with_capacity(col_count);
    let mut body_cell_open = Vec::with_capacity(col_count);
    let tc_pad = r#"<w:tcMar><w:top w:w="90" w:type="dxa"/><w:bottom w:w="90" w:type="dxa"/><w:left w:w="120" w:type="dxa"/><w:right w:w="120" w:type="dxa"/></w:tcMar>"#;

    for c in 0..col_count {
        let jc = if cols.get(c).is_some_and(|m| m.is_numeric) {
            "right"
        } else {
            "left"
        };
        hdr_cell_open.push(format!(
            r#"<w:tc><w:tcPr><w:tcW w:w="{col_width}" w:type="dxa"/><w:shd w:val="clear" w:color="auto" w:fill="F4F6F9"/>{tc_pad}</w:tcPr><w:p><w:pPr><w:jc w:val="{jc}"/><w:spacing w:before="0" w:after="0"/></w:pPr><w:r><w:rPr><w:b/><w:sz w:val="19"/></w:rPr><w:t xml:space="preserve">"#,
        ));
        body_cell_open.push(format!(
            r#"<w:tc><w:tcPr><w:tcW w:w="{col_width}" w:type="dxa"/>{tc_pad}</w:tcPr><w:p><w:pPr><w:jc w:val="{jc}"/><w:spacing w:before="0" w:after="0"/></w:pPr><w:r><w:rPr><w:sz w:val="19"/></w:rPr><w:t xml:space="preserve">"#,
        ));
    }

    let approx_cap = 2048 + row_count.saturating_mul(col_count).saturating_mul(240);
    let mut out = String::with_capacity(approx_cap.min(64 * 1024 * 1024));

    out.push_str(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
  <w:body>
    <w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:r><w:t xml:space="preserve">"#,
    );
    push_xml_escaped(&mut out, title);
    out.push_str("</w:t></w:r></w:p>\n    ");

    let _ = write!(
        out,
        r#"<w:tbl><w:tblPr><w:tblW w:w="{usable_twips}" w:type="dxa"/>{TBL_BORDERS_XML}</w:tblPr><w:tr><w:trPr><w:tblHeader/></w:trPr>"#
    );
    let cell_close = "</w:t></w:r></w:p></w:tc>";
    for (c, cell_open) in hdr_cell_open.iter().enumerate() {
        out.push_str(cell_open);
        if let Some(h) = headers.get(c) {
            push_xml_escaped(&mut out, h);
        }
        out.push_str(cell_close);
    }
    out.push_str("</w:tr>");

    let workers = export_workers(8);
    if row_count >= 2_000 && workers > 1 {
        let chunk_rows = row_count.div_ceil(workers);
        let body_open_ref: &[String] = &body_cell_open;
        let parts: Vec<String> = std::thread::scope(|s| {
            let mut handles = Vec::with_capacity(workers);
            let mut start = 0usize;
            while start < row_count {
                let end = (start + chunk_rows).min(row_count);
                handles.push(s.spawn(move || {
                    let mut buf = String::with_capacity(
                        (end - start).saturating_mul(col_count).saturating_mul(240),
                    );
                    for r in start..end {
                        buf.push_str("<w:tr>");
                        for (c, cell_open) in body_open_ref.iter().enumerate() {
                            buf.push_str(cell_open);
                            let cell = data.cell_str(r, c);
                            if !cell.is_empty() {
                                push_xml_escaped(&mut buf, cell);
                            }
                            buf.push_str(cell_close);
                        }
                        buf.push_str("</w:tr>");
                    }
                    buf
                }));
                start = end;
            }
            handles
                .into_iter()
                .map(|h| h.join().expect("DOCX row worker panicked"))
                .collect()
        });
        for part in parts {
            out.push_str(&part);
        }
    } else {
        for r in 0..row_count {
            out.push_str("<w:tr>");
            for (c, cell_open) in body_cell_open.iter().enumerate() {
                out.push_str(cell_open);
                let cell = data.cell_str(r, c);
                if !cell.is_empty() {
                    push_xml_escaped(&mut out, cell);
                }
                out.push_str(cell_close);
            }
            out.push_str("</w:tr>");
        }
    }

    out.push_str(r#"</w:tbl><w:p><w:pPr><w:spacing w:before="0" w:after="120"/></w:pPr></w:p>"#);
    out.push_str("\n    <w:sectPr>\n      ");
    if show_header {
        out.push_str(r#"<w:headerReference w:type="default" r:id="rId2"/>"#);
    }
    out.push_str("\n      ");
    if show_footer {
        out.push_str(r#"<w:footerReference w:type="default" r:id="rId3"/>"#);
    }
    let _ = write!(
        out,
        "\n      <w:pgSz w:w=\"11906\" w:h=\"16838\"/>\n      <w:pgMar w:top=\"{margin_twips}\" w:right=\"{margin_twips}\" w:bottom=\"{margin_twips}\" w:left=\"{margin_twips}\" w:header=\"708\" w:footer=\"708\" w:gutter=\"0\"/>\n    </w:sectPr>\n  </w:body>\n</w:document>"
    );

    out
}

/* ── Native PDF 1.4 Typography & Layout Engine ── */

#[derive(Clone, Copy)]
enum PdfFont {
    F1, // Helvetica
    F2, // Helvetica-Bold
    F3, // Helvetica-Oblique
    F4, // Courier
    F5, // Courier-Bold
}

impl PdfFont {
    fn tag(self) -> &'static str {
        match self {
            Self::F1 => "F1",
            Self::F2 => "F2",
            Self::F3 => "F3",
            Self::F4 => "F4",
            Self::F5 => "F5",
        }
    }
}

#[derive(Clone, Copy)]
struct PdfColor(&'static str, &'static str);

const C_INK: PdfColor = PdfColor("0.09 0.1 0.12 rg", "0.09 0.1 0.12 RG");
const C_MUTED: PdfColor = PdfColor("0.35 0.38 0.45 rg", "0.35 0.38 0.45 RG");
const C_BORDER: PdfColor = PdfColor("0.86 0.88 0.91 rg", "0.86 0.88 0.91 RG");
const C_CARD: PdfColor = PdfColor("0.96 0.97 0.98 rg", "0.96 0.97 0.98 RG");
const C_CODE_BG: PdfColor = PdfColor("0.96 0.97 0.98 rg", "0.96 0.97 0.98 RG");
const C_PRIMARY: PdfColor = PdfColor("0.11 0.31 0.85 rg", "0.11 0.31 0.85 RG");

fn callout_pdf_colors(tone: &str) -> (PdfColor, PdfColor) {
    match tone {
        "tip" => (
            PdfColor("0.05 0.48 0.44 rg", "0.05 0.48 0.44 RG"),
            PdfColor("0.93 0.97 0.96 rg", "0.93 0.97 0.96 RG"),
        ),
        "success" => (
            PdfColor("0.1 0.5 0.22 rg", "0.1 0.5 0.22 RG"),
            PdfColor("0.93 0.97 0.94 rg", "0.93 0.97 0.94 RG"),
        ),
        "warning" => (
            PdfColor("0.6 0.4 0 rg", "0.6 0.4 0 RG"),
            PdfColor("0.99 0.96 0.91 rg", "0.99 0.96 0.91 RG"),
        ),
        "danger" => (
            PdfColor("0.78 0.16 0.16 rg", "0.78 0.16 0.16 RG"),
            PdfColor("0.99 0.94 0.94 rg", "0.99 0.94 0.94 RG"),
        ),
        "example" => (
            PdfColor("0.43 0.25 0.79 rg", "0.43 0.25 0.79 RG"),
            PdfColor("0.96 0.94 0.99 rg", "0.96 0.94 0.99 RG"),
        ),
        "quote" => (
            PdfColor("0.35 0.38 0.45 rg", "0.35 0.38 0.45 RG"),
            PdfColor("0.95 0.96 0.97 rg", "0.95 0.96 0.97 RG"),
        ),
        _ => (
            PdfColor("0.11 0.39 0.72 rg", "0.11 0.39 0.72 RG"),
            PdfColor("0.94 0.96 0.99 rg", "0.94 0.96 0.99 RG"),
        ),
    }
}

fn measure_width(text: &str, font: PdfFont, size: f64) -> f64 {
    if matches!(font, PdfFont::F4 | PdfFont::F5) {
        return text.chars().count() as f64 * size * 0.6;
    }
    crate::workbook::helvetica_width(text, matches!(font, PdfFont::F2), size)
}

fn wrap_text(text: &str, max_width: f64, font: PdfFont, size: f64) -> Vec<String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return vec![String::new()];
    }
    if measure_width(trimmed, font, size) <= max_width {
        return vec![trimmed.to_owned()];
    }
    let space_w = measure_width(" ", font, size);
    let mut lines = Vec::new();
    let mut cur = String::new();
    let mut cur_w = 0.0f64;

    for word in trimmed.split_whitespace() {
        let ww = measure_width(word, font, size);
        if cur.is_empty() {
            cur.push_str(word);
            cur_w = ww;
        } else if cur_w + space_w + ww <= max_width {
            cur.push(' ');
            cur.push_str(word);
            cur_w += space_w + ww;
        } else {
            lines.push(std::mem::take(&mut cur));
            cur.push_str(word);
            cur_w = ww;
        }
    }
    if !cur.is_empty() {
        lines.push(cur);
    }
    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
}

#[inline]
fn fmt_num(n: f64) -> String {
    let rounded = (n * 100.0).round() as i64;
    if rounded % 100 == 0 {
        (rounded / 100).to_string()
    } else {
        format!("{:.2}", rounded as f64 / 100.0)
    }
}

#[inline]
fn push_fmt_num(out: &mut String, n: f64) {
    let rounded = (n * 100.0).round() as i64;
    if rounded % 100 == 0 {
        let _ = write!(out, "{}", rounded / 100);
    } else {
        let _ = write!(out, "{:.2}", rounded as f64 / 100.0);
    }
}

fn push_pdf_text(out: &mut String, input: &str) {
    let bytes = input.as_bytes();
    let fast_ascii = bytes
        .iter()
        .all(|&b| (32..=126).contains(&b) && b != b'(' && b != b')' && b != b'\\');
    if fast_ascii {
        out.push_str(input);
        return;
    }
    for ch in input.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '(' => out.push_str("\\("),
            ')' => out.push_str("\\)"),
            ' '..='~' => out.push(ch),
            '\t' | '\u{2009}' | '\u{202F}' => out.push(' '),
            '\u{2611}' => out.push_str("[x]"),
            '\u{2610}' => out.push_str("[ ]"),
            '\u{2713}' => out.push('v'),
            '\u{2190}' => out.push_str("<-"),
            '\u{2192}' => out.push_str("->"),
            '\u{2212}' => out.push('-'),
            '\u{2264}' => out.push_str("<="),
            '\u{2265}' => out.push_str(">="),
            _ => match crate::textio::windows_1252_code(ch) {
                Some(code) => {
                    let _ = write!(out, "\\{code:03o}");
                }
                None => out.push('?'),
            },
        }
    }
}

fn clip_to_chars(s: &str, max_chars: usize) -> std::borrow::Cow<'_, str> {
    if s.len() <= max_chars {
        return std::borrow::Cow::Borrowed(s);
    }
    if s.chars().count() <= max_chars {
        return std::borrow::Cow::Borrowed(s);
    }
    let keep = max_chars.saturating_sub(1);
    let mut clipped: String = s.chars().take(keep).collect();
    clipped.push_str("...");
    std::borrow::Cow::Owned(clipped)
}

fn stamp_headers_and_footers(
    pages: &mut [String],
    title: &str,
    margin_pt: f64,
    show_header: bool,
    show_footer: bool,
) {
    let total_pages = pages.len();
    let margin_str = fmt_num(margin_pt);
    let header_y = A4_HEIGHT - margin_pt - 8.0;
    let header_stream = if show_header {
        let mut s = String::with_capacity(256);
        let _ = write!(
            s,
            "BT\n/F1 8.5 Tf\n{}\n1 0 0 1 {margin_str} {} Tm\n(",
            C_MUTED.0,
            fmt_num(header_y)
        );
        push_pdf_text(&mut s, title);
        let _ = write!(
            s,
            ") Tj\nET\nq\n0.5 w\n{}\n{margin_str} {} m {} {} l S\nQ\n",
            C_BORDER.1,
            fmt_num(header_y - 6.0),
            fmt_num(A4_WIDTH - margin_pt),
            fmt_num(header_y - 6.0)
        );
        Some(s)
    } else {
        None
    };

    let footer_y = margin_pt + 4.0;
    let footer_y_str = fmt_num(footer_y);
    let footer_prefix = if show_footer {
        Some(format!(
            "q\n0.5 w\n{}\n{margin_str} {} m {} {} l S\nQ\nBT\n/F1 8.5 Tf\n{}\n1 0 0 1 {margin_str} {footer_y_str} Tm\n(CommaHash) Tj\n",
            C_BORDER.1,
            fmt_num(footer_y + 13.0),
            fmt_num(A4_WIDTH - margin_pt),
            fmt_num(footer_y + 13.0),
            C_MUTED.0
        ))
    } else {
        None
    };

    for (p, stream) in pages.iter_mut().enumerate() {
        if let Some(ref h) = header_stream {
            stream.push_str(h);
        }
        if let Some(ref fp) = footer_prefix {
            let label = format!("Page {} of {total_pages}", p + 1);
            let lw = measure_width(&label, PdfFont::F1, 8.5);
            stream.push_str(fp);
            let _ = write!(
                stream,
                "1 0 0 1 {} {footer_y_str} Tm\n({label}) Tj\nET\n",
                fmt_num(A4_WIDTH - margin_pt - lw)
            );
        }
    }
}

/// Renders PDF 1.4 A4 content streams for a CSV sheet directly from [`CsvData`]'s arena.
#[must_use]
pub fn render_csv_pdf_page_streams(
    data: &CsvData,
    title: &str,
    margin_mm: f64,
    show_header: bool,
    show_footer: bool,
) -> Vec<String> {
    let margin_pt = (margin_mm / 25.4) * 72.0;
    let content_width = A4_WIDTH - margin_pt * 2.0;
    let top_y = A4_HEIGHT - margin_pt - if show_header { 26.0 } else { 4.0 };
    let bottom_y = margin_pt + if show_footer { 28.0 } else { 8.0 };

    let headers = data.headers_slice();
    let cols = data.columns_slice();
    let col_count = headers.len().max(1);
    let row_count = data.row_count_usize();

    let col_w = content_width / col_count as f64;
    let header_h = 22.0f64;
    let row_h = 19.0f64;
    let cell_pad_x = 5.0f64;
    let font_size = if col_count > 7 { 7.5 } else { 8.5 };
    let font_size_str = fmt_num(font_size);
    let max_chars = (((col_w - cell_pad_x * 2.0) / (font_size * 0.56)).floor() as usize).max(4);
    let margin_str = fmt_num(margin_pt);
    let width_str = fmt_num(content_width);

    let col_x: Vec<f64> = (0..col_count)
        .map(|c| margin_pt + c as f64 * col_w)
        .collect();
    let col_x_str: Vec<String> = col_x.iter().map(|&x| fmt_num(x)).collect();
    let col_right: Vec<bool> = (0..col_count)
        .map(|c| cols.get(c).is_some_and(|m| m.is_numeric))
        .collect();

    let mut pages: Vec<String> = Vec::with_capacity((row_count / 36).max(1) + 1);
    let mut page = String::with_capacity(8192);
    let mut cursor_y = top_y;

    let title_size = 20.0f64;
    let title_leading = title_size * 1.35;
    cursor_y -= 10.0;
    page.push_str("BT\n/F2 20 Tf\n0.09 0.1 0.12 rg\n1 0 0 1 ");
    page.push_str(&margin_str);
    page.push(' ');
    push_fmt_num(&mut page, cursor_y - title_size);
    page.push_str(" Tm\n(");
    push_pdf_text(&mut page, title);
    page.push_str(") Tj\nET\n");
    cursor_y -= title_leading;

    page.push_str("q\n0.7 w\n0.86 0.88 0.91 RG\n");
    page.push_str(&margin_str);
    page.push(' ');
    push_fmt_num(&mut page, cursor_y - 2.0);
    page.push_str(" m ");
    push_fmt_num(&mut page, margin_pt + content_width);
    page.push(' ');
    push_fmt_num(&mut page, cursor_y - 2.0);
    page.push_str(" l S\nQ\n");
    cursor_y -= 8.0;

    let draw_header_row = |buf: &mut String, cur_y: &mut f64| {
        let y_top = *cur_y;
        let y_bot = y_top - header_h;
        let y_top_str = fmt_num(y_top);
        let y_bot_str = fmt_num(y_bot);
        let y_text_str = fmt_num(y_top - 14.5);

        let _ = write!(
            buf,
            "q\n0.96 0.97 0.98 rg\n0.5 w\n0.86 0.88 0.91 RG\n{margin_str} {y_bot_str} {width_str} 22 re B\n"
        );
        for x_str in col_x_str.iter().skip(1) {
            let _ = write!(buf, "{x_str} {y_top_str} m {x_str} {y_bot_str} l ");
        }
        if col_count > 1 {
            buf.push_str("S\n");
        }
        let _ = write!(buf, "Q\nBT\n/F2 {font_size_str} Tf\n0.09 0.1 0.12 rg\n");

        for c in 0..col_count {
            let label = headers.get(c).map_or("", String::as_str);
            let clipped = clip_to_chars(label, max_chars);
            let tx = if col_right[c] {
                let tw = measure_width(&clipped, PdfFont::F2, font_size);
                (col_x[c] + col_w - cell_pad_x - tw).max(col_x[c] + cell_pad_x)
            } else {
                col_x[c] + cell_pad_x
            };
            buf.push_str("1 0 0 1 ");
            push_fmt_num(buf, tx);
            buf.push(' ');
            buf.push_str(&y_text_str);
            buf.push_str(" Tm (");
            push_pdf_text(buf, &clipped);
            buf.push_str(") Tj\n");
        }
        buf.push_str("ET\n");
        *cur_y -= header_h;
    };

    if cursor_y - (header_h + row_h) < bottom_y {
        pages.push(std::mem::take(&mut page));
        page.reserve(8192);
        cursor_y = top_y;
    }
    draw_header_row(&mut page, &mut cursor_y);

    for r_idx in 0..row_count {
        if cursor_y - row_h < bottom_y {
            pages.push(std::mem::take(&mut page));
            page.reserve(8192);
            cursor_y = top_y;
            draw_header_row(&mut page, &mut cursor_y);
        }

        let y_top = cursor_y;
        let y_bot = y_top - row_h;
        let y_top_str = fmt_num(y_top);
        let y_bot_str = fmt_num(y_bot);
        let y_text_str = fmt_num(y_top - 13.0);

        if r_idx % 2 == 1 {
            let _ = write!(
                page,
                "q\n0.96 0.97 0.98 rg\n0.4 w\n0.86 0.88 0.91 RG\n{margin_str} {y_bot_str} {width_str} 19 re B\n"
            );
        } else {
            let _ = write!(
                page,
                "q\n0.4 w\n0.86 0.88 0.91 RG\n{margin_str} {y_bot_str} {width_str} 19 re S\n"
            );
        }
        for x_str in col_x_str.iter().skip(1) {
            let _ = write!(page, "{x_str} {y_top_str} m {x_str} {y_bot_str} l ");
        }
        if col_count > 1 {
            page.push_str("S\n");
        }
        let _ = write!(page, "Q\nBT\n/F1 {font_size_str} Tf\n0.09 0.1 0.12 rg\n");

        for c in 0..col_count {
            let val = data.cell_str(r_idx, c);
            if val.is_empty() {
                continue;
            }
            let clipped = clip_to_chars(val, max_chars);
            let tx = if col_right[c] {
                let tw = measure_width(&clipped, PdfFont::F1, font_size);
                (col_x[c] + col_w - cell_pad_x - tw).max(col_x[c] + cell_pad_x)
            } else {
                col_x[c] + cell_pad_x
            };
            page.push_str("1 0 0 1 ");
            push_fmt_num(&mut page, tx);
            page.push(' ');
            page.push_str(&y_text_str);
            page.push_str(" Tm (");
            push_pdf_text(&mut page, &clipped);
            page.push_str(") Tj\n");
        }
        page.push_str("ET\n");
        cursor_y -= row_h;
    }

    pages.push(page);
    stamp_headers_and_footers(&mut pages, title, margin_pt, show_header, show_footer);
    pages
}

/* ── Native Markdown PDF Page-Stream Builder ── */

struct PdfPageCursor {
    pages: Vec<String>,
    active: String,
    margin_pt: f64,
    content_width: f64,
    top_y: f64,
    bottom_y: f64,
    cursor_y: f64,
}

impl PdfPageCursor {
    fn new(margin_mm: f64, show_header: bool, show_footer: bool) -> Self {
        let margin_pt = (margin_mm / 25.4) * 72.0;
        let content_width = A4_WIDTH - margin_pt * 2.0;
        let top_y = A4_HEIGHT - margin_pt - if show_header { 24.0 } else { 0.0 };
        let bottom_y = margin_pt + if show_footer { 24.0 } else { 0.0 };
        Self {
            pages: Vec::with_capacity(8),
            active: String::with_capacity(4096),
            margin_pt,
            content_width,
            top_y,
            bottom_y,
            cursor_y: top_y,
        }
    }

    fn start_new_page(&mut self) {
        self.pages.push(std::mem::take(&mut self.active));
        self.active.reserve(4096);
        self.cursor_y = self.top_y;
    }

    fn ensure_space(&mut self, needed: f64) {
        if self.cursor_y - needed < self.bottom_y && !self.active.is_empty() {
            self.start_new_page();
        }
    }

    fn draw_rect(
        &mut self,
        x: f64,
        y_bot: f64,
        w: f64,
        h: f64,
        fill: Option<PdfColor>,
        stroke: Option<(PdfColor, f64)>,
    ) {
        self.active.push_str("q\n");
        if let Some(f) = fill {
            self.active.push_str(f.0);
            self.active.push('\n');
        }
        if let Some((s, line_w)) = stroke {
            push_fmt_num(&mut self.active, line_w);
            self.active.push_str(" w\n");
            self.active.push_str(s.1);
            self.active.push('\n');
        }
        push_fmt_num(&mut self.active, x);
        self.active.push(' ');
        push_fmt_num(&mut self.active, y_bot);
        self.active.push(' ');
        push_fmt_num(&mut self.active, w);
        self.active.push(' ');
        push_fmt_num(&mut self.active, h);
        let op = match (fill.is_some(), stroke.is_some()) {
            (true, true) => "B",
            (true, false) => "f",
            _ => "S",
        };
        let _ = writeln!(self.active, " re\n{op}\nQ");
    }

    fn draw_line(&mut self, x1: f64, y1: f64, x2: f64, y2: f64, stroke: PdfColor, width: f64) {
        let _ = write!(
            self.active,
            "q\n{} w\n{}\n{} {} m {} {} l S\nQ\n",
            fmt_num(width),
            stroke.1,
            fmt_num(x1),
            fmt_num(y1),
            fmt_num(x2),
            fmt_num(y2)
        );
    }

    fn draw_text_line(
        &mut self,
        text: &str,
        x: f64,
        y_base: f64,
        font: PdfFont,
        size: f64,
        color: PdfColor,
    ) {
        let _ = write!(
            self.active,
            "BT\n/{} {} Tf\n{}\n1 0 0 1 {} {} Tm\n(",
            font.tag(),
            fmt_num(size),
            color.0,
            fmt_num(x),
            fmt_num(y_base)
        );
        push_pdf_text(&mut self.active, text);
        self.active.push_str(") Tj\nET\n");
    }

    fn render_table(&mut self, headers: &[String], rows: &[Vec<String>], alignments: &[String]) {
        let col_count = headers.len().max(1);
        let col_w = self.content_width / col_count as f64;
        let header_h = 22.0f64;
        let row_h = 19.0f64;
        let cell_pad_x = 5.0f64;
        let font_size = if col_count > 7 { 7.5 } else { 8.5 };
        let font_size_str = fmt_num(font_size);
        let max_chars = (((col_w - cell_pad_x * 2.0) / (font_size * 0.56)).floor() as usize).max(4);
        let margin_str = fmt_num(self.margin_pt);
        let width_str = fmt_num(self.content_width);
        let col_x: Vec<f64> = (0..col_count)
            .map(|c| self.margin_pt + c as f64 * col_w)
            .collect();
        let col_x_str: Vec<String> = col_x.iter().map(|&x| fmt_num(x)).collect();
        let col_align: Vec<u8> = (0..col_count)
            .map(|c| match alignments.get(c).map(String::as_str) {
                Some("right") => 2,
                Some("center") => 1,
                _ => 0,
            })
            .collect();

        let draw_header = |cur: &mut Self| {
            let y_top = cur.cursor_y;
            let y_bot = y_top - header_h;
            let y_top_str = fmt_num(y_top);
            let y_bot_str = fmt_num(y_bot);
            let y_text_str = fmt_num(y_top - 14.5);
            let _ = write!(
                cur.active,
                "q\n{}\n0.5 w\n{}\n{margin_str} {y_bot_str} {width_str} 22 re B\n",
                C_CARD.0, C_BORDER.1
            );
            for x_str in col_x_str.iter().skip(1) {
                let _ = write!(cur.active, "{x_str} {y_top_str} m {x_str} {y_bot_str} l ");
            }
            if col_count > 1 {
                cur.active.push_str("S\n");
            }
            let _ = write!(cur.active, "Q\nBT\n/F2 {font_size_str} Tf\n{}\n", C_INK.0);
            for c in 0..col_count {
                let label = headers.get(c).map_or("", String::as_str);
                let clipped = clip_to_chars(label, max_chars);
                let tx = match col_align[c] {
                    2 => {
                        let tw = measure_width(&clipped, PdfFont::F2, font_size);
                        (col_x[c] + col_w - cell_pad_x - tw).max(col_x[c] + cell_pad_x)
                    }
                    1 => {
                        let tw = measure_width(&clipped, PdfFont::F2, font_size);
                        (col_x[c] + (col_w - tw) / 2.0).max(col_x[c] + cell_pad_x)
                    }
                    _ => col_x[c] + cell_pad_x,
                };
                cur.active.push_str("1 0 0 1 ");
                push_fmt_num(&mut cur.active, tx);
                cur.active.push(' ');
                cur.active.push_str(&y_text_str);
                cur.active.push_str(" Tm (");
                push_pdf_text(&mut cur.active, &clipped);
                cur.active.push_str(") Tj\n");
            }
            cur.active.push_str("ET\n");
            cur.cursor_y -= header_h;
        };

        self.ensure_space(header_h + row_h);
        draw_header(self);

        for (r_idx, row) in rows.iter().enumerate() {
            if self.cursor_y - row_h < self.bottom_y {
                self.start_new_page();
                draw_header(self);
            }
            let y_top = self.cursor_y;
            let y_bot = y_top - row_h;
            let y_top_str = fmt_num(y_top);
            let y_bot_str = fmt_num(y_bot);
            let y_text_str = fmt_num(y_top - 13.0);
            if r_idx % 2 == 1 {
                let _ = write!(
                    self.active,
                    "q\n{}\n0.4 w\n{}\n{margin_str} {y_bot_str} {width_str} 19 re B\n",
                    C_CARD.0, C_BORDER.1
                );
            } else {
                let _ = write!(
                    self.active,
                    "q\n0.4 w\n{}\n{margin_str} {y_bot_str} {width_str} 19 re S\n",
                    C_BORDER.1
                );
            }
            for x_str in col_x_str.iter().skip(1) {
                let _ = write!(self.active, "{x_str} {y_top_str} m {x_str} {y_bot_str} l ");
            }
            if col_count > 1 {
                self.active.push_str("S\n");
            }
            let _ = write!(self.active, "Q\nBT\n/F1 {font_size_str} Tf\n{}\n", C_INK.0);
            for c in 0..col_count {
                let val = row.get(c).map_or("", String::as_str);
                if val.is_empty() {
                    continue;
                }
                let clipped = clip_to_chars(val, max_chars);
                let tx = match col_align[c] {
                    2 => {
                        let tw = measure_width(&clipped, PdfFont::F1, font_size);
                        (col_x[c] + col_w - cell_pad_x - tw).max(col_x[c] + cell_pad_x)
                    }
                    1 => {
                        let tw = measure_width(&clipped, PdfFont::F1, font_size);
                        (col_x[c] + (col_w - tw) / 2.0).max(col_x[c] + cell_pad_x)
                    }
                    _ => col_x[c] + cell_pad_x,
                };
                self.active.push_str("1 0 0 1 ");
                push_fmt_num(&mut self.active, tx);
                self.active.push(' ');
                self.active.push_str(&y_text_str);
                self.active.push_str(" Tm (");
                push_pdf_text(&mut self.active, &clipped);
                self.active.push_str(") Tj\n");
            }
            self.active.push_str("ET\n");
            self.cursor_y -= row_h;
        }
        self.cursor_y -= 10.0;
    }

    fn finish(mut self, title: &str, show_header: bool, show_footer: bool) -> Vec<String> {
        self.pages.push(self.active);
        stamp_headers_and_footers(
            &mut self.pages,
            title,
            self.margin_pt,
            show_header,
            show_footer,
        );
        self.pages
    }
}

fn concat_runs_text(runs: &[NativeInlineRun]) -> String {
    if runs.len() == 1 {
        return runs[0].text.clone();
    }
    let total: usize = runs.iter().map(|r| r.text.len()).sum();
    let mut s = String::with_capacity(total);
    for r in runs {
        s.push_str(&r.text);
    }
    s
}

/* ── Native Rust PNG Chunks & Unfilter/Decoder (flate2) ── */

#[inline]
fn read_u32_be(buf: &[u8], off: usize) -> u32 {
    u32::from_be_bytes([buf[off], buf[off + 1], buf[off + 2], buf[off + 3]])
}

#[inline]
fn paeth(a: u8, b: u8, c: u8) -> u8 {
    let ai = i32::from(a);
    let bi = i32::from(b);
    let ci = i32::from(c);
    let p = ai + bi - ci;
    let pa = (p - ai).abs();
    let pb = (p - bi).abs();
    let pc = (p - ci).abs();
    if pa <= pb && pa <= pc {
        a
    } else if pb <= pc {
        b
    } else {
        c
    }
}

/// Prepares raw PNG bytes for PDF embedding: zero-copy Predictor 15 passthrough for
/// 8-bit RGB/Grayscale PNGs, or native Rust zlib inflate + unfiltering for RGBA/Gray+Alpha/Palette.
#[must_use]
pub fn prepare_png_for_pdf_internal(png: &[u8]) -> Option<NativePreparedPng> {
    if png.len() < 33 || &png[0..8] != b"\x89PNG\r\n\x1a\n" {
        return None;
    }
    let width = read_u32_be(png, 16) as usize;
    let height = read_u32_be(png, 20) as usize;
    let bit_depth = png[24];
    let color_type = png[25];
    let interlace = png[28];
    if bit_depth != 8 || interlace != 0 || width == 0 || height == 0 {
        return None;
    }

    let mut idat = Vec::new();
    let mut palette: Option<&[u8]> = None;
    let mut offset = 8usize;
    while offset + 12 <= png.len() {
        let chunk_len = read_u32_be(png, offset) as usize;
        let chunk_type = &png[offset + 4..offset + 8];
        let data_start = offset + 8;
        let data_end = data_start.saturating_add(chunk_len);
        if data_end > png.len() {
            break;
        }
        if chunk_type == b"IDAT" {
            idat.extend_from_slice(&png[data_start..data_end]);
        } else if chunk_type == b"PLTE" {
            palette = Some(&png[data_start..data_end]);
        } else if chunk_type == b"IEND" {
            break;
        }
        offset = data_end + 4;
    }
    if idat.is_empty() {
        return None;
    }

    // Zero-copy Predictor 15 passthrough for opaque 8-bit RGB (2) or Grayscale (0)
    if color_type == 2 || color_type == 0 {
        return Some(NativePreparedPng {
            mode: "passthrough".to_owned(),
            width: width as u32,
            height: height as u32,
            colors: if color_type == 2 { 3 } else { 1 },
            idat,
            rgb: Vec::new(),
            alpha: None,
        });
    }

    let bpp: usize = match color_type {
        6 => 4, // RGBA
        4 => 2, // Gray + Alpha
        3 => 1, // Palette
        _ => return None,
    };
    let stride = width * bpp;
    let expected = height * (stride + 1);
    let mut inflated = Vec::with_capacity(expected);
    ZlibDecoder::new(idat.as_slice())
        .read_to_end(&mut inflated)
        .ok()?;
    if inflated.len() < expected {
        return None;
    }

    let mut prev_row = vec![0u8; stride];
    let mut cur_row = vec![0u8; stride];
    let mut rgb = vec![0u8; width * height * 3];
    let mut alpha = if color_type == 6 || color_type == 4 {
        Some(vec![0u8; width * height])
    } else {
        None
    };

    for y in 0..height {
        let row_off = y * (stride + 1);
        let filter = inflated[row_off];
        let src = &inflated[row_off + 1..row_off + 1 + stride];

        match filter {
            0 => cur_row.copy_from_slice(src),
            1 => {
                cur_row[..bpp].copy_from_slice(&src[..bpp]);
                for x in bpp..stride {
                    cur_row[x] = src[x].wrapping_add(cur_row[x - bpp]);
                }
            }
            2 => {
                for ((dst, &s), &p) in cur_row.iter_mut().zip(src).zip(&prev_row) {
                    *dst = s.wrapping_add(p);
                }
            }
            3 => {
                for x in 0..bpp {
                    cur_row[x] = src[x].wrapping_add(prev_row[x] >> 1);
                }
                for x in bpp..stride {
                    let avg = ((u16::from(cur_row[x - bpp]) + u16::from(prev_row[x])) >> 1) as u8;
                    cur_row[x] = src[x].wrapping_add(avg);
                }
            }
            4 => {
                for x in 0..bpp {
                    cur_row[x] = src[x].wrapping_add(prev_row[x]);
                }
                for x in bpp..stride {
                    let left = cur_row[x - bpp];
                    let up = prev_row[x];
                    let up_left = prev_row[x - bpp];
                    cur_row[x] = src[x].wrapping_add(paeth(left, up, up_left));
                }
            }
            _ => return None,
        }

        let px_row = y * width;
        match color_type {
            6 => {
                let rgb_row = &mut rgb[px_row * 3..(px_row + width) * 3];
                let a_row = &mut alpha.as_mut().unwrap()[px_row..px_row + width];
                for ((px, rgb_dst), a_dst) in cur_row
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .zip(rgb_row.as_chunks_mut::<3>().0.iter_mut())
                    .zip(a_row.iter_mut())
                {
                    *rgb_dst = [px[0], px[1], px[2]];
                    *a_dst = px[3];
                }
            }
            4 => {
                let rgb_row = &mut rgb[px_row * 3..(px_row + width) * 3];
                let a_row = &mut alpha.as_mut().unwrap()[px_row..px_row + width];
                for ((px, rgb_dst), a_dst) in cur_row
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .zip(rgb_row.as_chunks_mut::<3>().0.iter_mut())
                    .zip(a_row.iter_mut())
                {
                    let g = px[0];
                    *rgb_dst = [g, g, g];
                    *a_dst = px[1];
                }
            }
            3 => {
                let pal = palette?;
                for (x, &entry) in cur_row.iter().enumerate().take(width) {
                    let idx = usize::from(entry) * 3;
                    let d = (px_row + x) * 3;
                    if idx + 2 < pal.len() {
                        rgb[d] = pal[idx];
                        rgb[d + 1] = pal[idx + 1];
                        rgb[d + 2] = pal[idx + 2];
                    }
                }
            }
            _ => {}
        }

        std::mem::swap(&mut prev_row, &mut cur_row);
    }

    Some(NativePreparedPng {
        mode: "decoded".to_owned(),
        width: width as u32,
        height: height as u32,
        colors: 3,
        idat: Vec::new(),
        rgb,
        alpha,
    })
}

/// Renders pre-parsed Markdown blocks into complete OOXML `word/document.xml`.
fn render_markdown_docx_xml_from_blocks(
    blocks: &[NativeExportBlock],
    source_len_hint: usize,
    margin_mm: f64,
    show_header: bool,
    show_footer: bool,
    images: &[NativeDocxImageInput],
    initial_rel_counter: u32,
) -> NativeDocxXmlOutput {
    let img_map: HashMap<&str, &NativeDocxImageInput> =
        images.iter().map(|img| (img.src.as_str(), img)).collect();

    let mut hyperlinks = Vec::new();
    let mut rel_counter = initial_rel_counter;
    let mut out = String::with_capacity((source_len_hint * 3).max(4096));

    out.push_str(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
  <w:body>
"#,
    );

    for block in blocks {
        out.push_str("    ");
        render_md_block_docx(
            &mut out,
            block,
            margin_mm,
            &img_map,
            &mut rel_counter,
            &mut hyperlinks,
        );
        out.push('\n');
    }

    let margin_twips = mm_to_twips(margin_mm);
    out.push_str("    <w:sectPr>\n      ");
    if show_header {
        out.push_str(r#"<w:headerReference w:type="default" r:id="rId2"/>"#);
    }
    out.push_str("\n      ");
    if show_footer {
        out.push_str(r#"<w:footerReference w:type="default" r:id="rId3"/>"#);
    }
    let _ = write!(
        out,
        "\n      <w:pgSz w:w=\"11906\" w:h=\"16838\"/>\n      <w:pgMar w:top=\"{margin_twips}\" w:right=\"{margin_twips}\" w:bottom=\"{margin_twips}\" w:left=\"{margin_twips}\" w:header=\"708\" w:footer=\"708\" w:gutter=\"0\"/>\n    </w:sectPr>\n  </w:body>\n</w:document>"
    );

    NativeDocxXmlOutput {
        document_xml: out,
        hyperlinks,
    }
}

/// Renders Markdown blocks into complete OOXML `word/document.xml` natively in Rust.
pub fn render_markdown_docx_xml_internal(
    source: &str,
    margin_mm: f64,
    show_header: bool,
    show_footer: bool,
    include_frontmatter: bool,
    images: &[NativeDocxImageInput],
    initial_rel_counter: u32,
) -> NativeDocxXmlOutput {
    let (_, blocks) = parse_markdown_blocks_internal(source, include_frontmatter, true);
    render_markdown_docx_xml_from_blocks(
        &blocks,
        source.len(),
        margin_mm,
        show_header,
        show_footer,
        images,
        initial_rel_counter,
    )
}

fn render_md_block_docx(
    out: &mut String,
    block: &NativeExportBlock,
    margin_mm: f64,
    img_map: &HashMap<&str, &NativeDocxImageInput>,
    rel_counter: &mut u32,
    hyperlinks: &mut Vec<NativeDocxHyperlink>,
) {
    match block.kind.as_str() {
        "frontmatter" => {
            let headers = vec!["Property".to_owned(), "Value".to_owned()];
            let rows: Vec<Vec<String>> = block
                .properties
                .iter()
                .map(|p| vec![p.key.clone(), format_prop_value(p)])
                .collect();
            let aligns = vec!["left".to_owned(), "left".to_owned()];
            push_docx_table(out, &headers, &rows, &aligns, margin_mm);
        }
        "heading" => {
            let level = block.level.clamp(1, 6);
            let _ = write!(
                out,
                r#"<w:p><w:pPr><w:pStyle w:val="Heading{level}"/></w:pPr>"#
            );
            push_docx_runs(out, &block.runs, rel_counter, hyperlinks);
            out.push_str("</w:p>");
        }
        "paragraph" => {
            out.push_str(
                r#"<w:p><w:pPr><w:spacing w:before="0" w:after="140" w:line="276" w:lineRule="auto"/></w:pPr>"#,
            );
            push_docx_runs(out, &block.runs, rel_counter, hyperlinks);
            out.push_str("</w:p>");
        }
        "blockquote" => {
            let text = block.lines.join(" ");
            out.push_str(
                r#"<w:p><w:pPr><w:pBdr><w:left w:val="single" w:sz="18" w:space="12" w:color="1D4ED8"/></w:pBdr><w:shd w:val="clear" w:color="auto" w:fill="F8F9FB"/><w:ind w:left="360"/><w:spacing w:before="80" w:after="140"/></w:pPr><w:r><w:rPr><w:i/><w:color w:val="596273"/></w:rPr><w:t xml:space="preserve">"#,
            );
            push_xml_escaped(out, &text);
            out.push_str("</w:t></w:r></w:p>");
        }
        "callout" => {
            let tone = callout_tone(&block.callout_type);
            let (fill, border, title_col) = callout_docx_palette(tone);
            let body_text = block.lines.join("\n");
            let _ = write!(
                out,
                r#"<w:p><w:pPr><w:pBdr><w:left w:val="single" w:sz="24" w:space="12" w:color="{border}"/><w:top w:val="single" w:sz="4" w:space="6" w:color="E2E5EC"/><w:right w:val="single" w:sz="4" w:space="8" w:color="E2E5EC"/><w:bottom w:val="single" w:sz="4" w:space="6" w:color="E2E5EC"/></w:pBdr><w:shd w:val="clear" w:color="auto" w:fill="{fill}"/><w:ind w:left="200" w:right="120"/><w:spacing w:before="100" w:after="140"/></w:pPr><w:r><w:rPr><w:b/><w:color w:val="{title_col}"/></w:rPr><w:t xml:space="preserve">"#
            );
            push_xml_escaped(out, &block.title);
            out.push_str(r#"</w:t></w:r><w:r><w:br/></w:r><w:r><w:t xml:space="preserve">"#);
            push_xml_escaped(out, &body_text);
            out.push_str("</w:t></w:r></w:p>");
        }
        "code" => {
            out.push_str(
                r#"<w:p><w:pPr><w:pBdr><w:top w:val="single" w:sz="4" w:space="6" w:color="E2E5EC"/><w:bottom w:val="single" w:sz="4" w:space="6" w:color="E2E5EC"/><w:left w:val="single" w:sz="4" w:space="8" w:color="E2E5EC"/><w:right w:val="single" w:sz="4" w:space="8" w:color="E2E5EC"/></w:pBdr><w:shd w:val="clear" w:color="auto" w:fill="F6F8FA"/><w:spacing w:before="80" w:after="140" w:line="240" w:lineRule="auto"/></w:pPr>"#,
            );
            for (idx, line) in block.code.split('\n').enumerate() {
                out.push_str(
                    r#"<w:r><w:rPr><w:rFonts w:ascii="Consolas" w:hAnsi="Consolas"/><w:sz w:val="18"/><w:color w:val="16191F"/></w:rPr>"#,
                );
                if idx > 0 {
                    out.push_str("<w:br/>");
                }
                out.push_str(r#"<w:t xml:space="preserve">"#);
                push_xml_escaped(out, line);
                out.push_str("</w:t></w:r>");
            }
            out.push_str("</w:p>");
        }
        "list" => {
            for (idx, item) in block.items.iter().enumerate() {
                let indent = 360 + item.indent * 320;
                let _ = write!(
                    out,
                    r#"<w:p><w:pPr><w:ind w:left="{indent}" w:hanging="240"/><w:spacing w:before="0" w:after="80"/></w:pPr><w:r><w:t xml:space="preserve">"#
                );
                match item.checked {
                    Some(true) => out.push_str("☑ "),
                    Some(false) => out.push_str("☐ "),
                    None if block.ordered => {
                        let _ = write!(out, "{}. ", idx + 1);
                    }
                    None => out.push_str("• "),
                }
                out.push_str("</w:t></w:r>");
                push_docx_runs(out, &item.runs, rel_counter, hyperlinks);
                out.push_str("</w:p>");
            }
        }
        "table" => {
            push_docx_table(
                out,
                &block.headers,
                &block.rows,
                &block.alignments,
                margin_mm,
            );
        }
        "image" => {
            if let Some(img) = img_map.get(block.src.as_str()) {
                let max_pt = 440.0f64;
                let iw = f64::from(img.img_width.max(1));
                let ih = f64::from(img.img_height.max(1));
                let target_pt = block
                    .width
                    .map_or_else(|| (iw * 0.75).min(max_pt), f64::from)
                    .min(max_pt);
                let scale = target_pt / iw;
                let cx = (target_pt * 12700.0).round() as i64;
                let cy = (ih * scale * 12700.0).round() as i64;
                let name_label = if block.alt.is_empty() {
                    img.file_name.as_str()
                } else {
                    block.alt.as_str()
                };
                out.push_str(
                    r#"<w:p><w:pPr><w:spacing w:before="80" w:after="120"/></w:pPr><w:r><w:drawing><wp:inline distT="0" distB="0" distL="0" distR="0" xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing"><wp:extent cx=""#,
                );
                let _ = write!(
                    out,
                    r#"{cx}" cy="{cy}"/><wp:docPr id="{}" name=""#,
                    img.pic_id
                );
                push_xml_escaped(out, name_label);
                let _ = write!(
                    out,
                    r#""/><a:graphic xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/picture"><pic:pic xmlns:pic="http://schemas.openxmlformats.org/drawingml/2006/picture"><pic:nvPicPr><pic:cNvPr id="{}" name=""#,
                    img.pic_id
                );
                push_xml_escaped(out, &img.file_name);
                let _ = write!(
                    out,
                    r#""/><pic:cNvPicPr/></pic:nvPicPr><pic:blipFill><a:blip r:embed="{}"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill><pic:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="{cx}" cy="{cy}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></pic:spPr></pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing></w:r></w:p>"#,
                    img.r_id
                );
            } else {
                let fallback = if block.alt.is_empty() {
                    block.src.as_str()
                } else {
                    block.alt.as_str()
                };
                out.push_str(
                    r#"<w:p><w:r><w:rPr><w:i/><w:color w:val="596273"/></w:rPr><w:t>[Image: "#,
                );
                push_xml_escaped(out, fallback);
                out.push_str("]</w:t></w:r></w:p>");
            }
        }
        "rule" => {
            out.push_str(
                r#"<w:p><w:pPr><w:pBdr><w:bottom w:val="single" w:sz="6" w:space="1" w:color="D4D9E2"/></w:pBdr><w:spacing w:before="80" w:after="160"/></w:pPr></w:p>"#,
            );
        }
        "pagebreak" => {
            out.push_str(r#"<w:p><w:r><w:br w:type="page"/></w:r></w:p>"#);
        }
        _ => {}
    }
}

/// Renders pre-parsed Markdown blocks into PDF 1.4 A4 page content streams.
fn render_markdown_pdf_streams_from_blocks(
    blocks: &[NativeExportBlock],
    title: &str,
    margin_mm: f64,
    show_header: bool,
    show_footer: bool,
    images: &[NativePdfImageInput],
) -> Vec<String> {
    let img_map: HashMap<&str, &NativePdfImageInput> =
        images.iter().map(|img| (img.src.as_str(), img)).collect();
    let mut cur = PdfPageCursor::new(margin_mm, show_header, show_footer);

    for block in blocks {
        match block.kind.as_str() {
            "frontmatter" => {
                let headers = vec!["Property".to_owned(), "Value".to_owned()];
                let rows: Vec<Vec<String>> = block
                    .properties
                    .iter()
                    .map(|p| vec![p.key.clone(), format_prop_value(p)])
                    .collect();
                let aligns = vec!["left".to_owned(), "left".to_owned()];
                cur.render_table(&headers, &rows, &aligns);
            }
            "heading" => {
                const SIZES: [f64; 6] = [20.0, 15.5, 13.0, 11.5, 10.5, 10.0];
                let idx = (block.level.saturating_sub(1) as usize).min(5);
                let size = SIZES[idx];
                let leading = size * 1.35;
                let text = concat_runs_text(&block.runs);
                let lines = wrap_text(&text, cur.content_width, PdfFont::F2, size);
                let space_before = if block.level == 1 { 10.0 } else { 8.0 };
                cur.ensure_space(space_before + lines.len() as f64 * leading + 8.0);
                cur.cursor_y -= space_before;
                let color = if block.level == 3 { C_PRIMARY } else { C_INK };
                for line in &lines {
                    cur.draw_text_line(
                        line,
                        cur.margin_pt,
                        cur.cursor_y - size,
                        PdfFont::F2,
                        size,
                        color,
                    );
                    cur.cursor_y -= leading;
                }
                if block.level == 1 {
                    cur.draw_line(
                        cur.margin_pt,
                        cur.cursor_y - 2.0,
                        cur.margin_pt + cur.content_width,
                        cur.cursor_y - 2.0,
                        C_BORDER,
                        0.7,
                    );
                    cur.cursor_y -= 8.0;
                } else {
                    cur.cursor_y -= 4.0;
                }
            }
            "paragraph" => {
                let size = 10.5;
                let leading = 15.5;
                let plain = concat_runs_text(&block.runs);
                let all_bold = block
                    .runs
                    .iter()
                    .all(|r| r.bold || r.text.trim().is_empty());
                let all_italic = block
                    .runs
                    .iter()
                    .all(|r| r.italic || r.text.trim().is_empty());
                let font = if all_bold {
                    PdfFont::F2
                } else if all_italic {
                    PdfFont::F3
                } else {
                    PdfFont::F1
                };
                let lines = wrap_text(&plain, cur.content_width, font, size);
                for line in &lines {
                    cur.ensure_space(leading);
                    cur.draw_text_line(line, cur.margin_pt, cur.cursor_y - size, font, size, C_INK);
                    cur.cursor_y -= leading;
                }
                cur.cursor_y -= 7.0;
            }
            "blockquote" => {
                let size = 10.0;
                let leading = 14.5;
                let joined = block.lines.join(" ");
                let lines = wrap_text(&joined, cur.content_width - 22.0, PdfFont::F3, size);
                let box_h = lines.len() as f64 * leading + 12.0;
                cur.ensure_space(box_h + 8.0);
                cur.draw_rect(
                    cur.margin_pt,
                    cur.cursor_y - box_h,
                    cur.content_width,
                    box_h,
                    Some(C_CARD),
                    None,
                );
                cur.draw_rect(
                    cur.margin_pt,
                    cur.cursor_y - box_h,
                    3.0,
                    box_h,
                    Some(C_PRIMARY),
                    None,
                );
                let mut y = cur.cursor_y - 6.0;
                for line in &lines {
                    cur.draw_text_line(
                        line,
                        cur.margin_pt + 12.0,
                        y - size,
                        PdfFont::F3,
                        size,
                        C_MUTED,
                    );
                    y -= leading;
                }
                cur.cursor_y -= box_h + 8.0;
            }
            "callout" => {
                let (accent, soft) = callout_pdf_colors(callout_tone(&block.callout_type));
                let size = 9.8;
                let leading = 14.0;
                let mut wrapped = Vec::new();
                for l in &block.lines {
                    wrapped.extend(wrap_text(l, cur.content_width - 24.0, PdfFont::F1, size));
                }
                let box_h = 22.0 + wrapped.len().max(1) as f64 * leading + 10.0;
                cur.ensure_space(box_h + 10.0);
                cur.draw_rect(
                    cur.margin_pt,
                    cur.cursor_y - box_h,
                    cur.content_width,
                    box_h,
                    Some(soft),
                    Some((C_BORDER, 0.5)),
                );
                cur.draw_rect(
                    cur.margin_pt,
                    cur.cursor_y - box_h,
                    3.5,
                    box_h,
                    Some(accent),
                    None,
                );
                cur.draw_text_line(
                    &block.title,
                    cur.margin_pt + 12.0,
                    cur.cursor_y - 15.0,
                    PdfFont::F2,
                    10.0,
                    accent,
                );
                let mut y = cur.cursor_y - 24.0;
                for line in &wrapped {
                    cur.draw_text_line(
                        line,
                        cur.margin_pt + 12.0,
                        y - size,
                        PdfFont::F1,
                        size,
                        C_INK,
                    );
                    y -= leading;
                }
                cur.cursor_y -= box_h + 10.0;
            }
            "code" => {
                let size = 8.6;
                let leading = 12.2;
                let max_chars =
                    (((cur.content_width - 20.0) / (size * 0.6)).floor() as usize).max(30);
                let mut wrapped: Vec<String> = Vec::new();
                for raw_line in block.code.split('\n') {
                    let chars: Vec<char> = raw_line.chars().collect();
                    if chars.len() <= max_chars {
                        wrapped.push(raw_line.to_owned());
                    } else {
                        for chunk in chars.chunks(max_chars) {
                            wrapped.push(chunk.iter().collect());
                        }
                    }
                }
                let header_h = if block.language.is_empty() { 4.0 } else { 14.0 };
                let box_h = header_h + wrapped.len() as f64 * leading + 10.0;
                cur.ensure_space((box_h + 8.0).min(cur.top_y - cur.bottom_y));
                cur.draw_rect(
                    cur.margin_pt,
                    cur.cursor_y - box_h,
                    cur.content_width,
                    box_h,
                    Some(C_CODE_BG),
                    Some((C_BORDER, 0.5)),
                );
                if !block.language.is_empty() {
                    cur.draw_text_line(
                        &block.language,
                        cur.margin_pt + 10.0,
                        cur.cursor_y - 11.0,
                        PdfFont::F5,
                        7.5,
                        C_MUTED,
                    );
                }
                let mut y = cur.cursor_y - header_h - 4.0;
                for line in &wrapped {
                    if y - leading < cur.bottom_y {
                        cur.start_new_page();
                        y = cur.cursor_y - 8.0;
                    }
                    cur.draw_text_line(
                        line,
                        cur.margin_pt + 10.0,
                        y - size,
                        PdfFont::F4,
                        size,
                        C_INK,
                    );
                    y -= leading;
                }
                cur.cursor_y = y - 10.0;
            }
            "list" => {
                let size = 10.2;
                let leading = 15.0;
                for (idx, item) in block.items.iter().enumerate() {
                    let indent = 14.0 + f64::from(item.indent) * 14.0;
                    let marker = match item.checked {
                        Some(true) => "[x] ".to_owned(),
                        Some(false) => "[ ] ".to_owned(),
                        None if block.ordered => format!("{}. ", idx + 1),
                        None => "\u{2022} ".to_owned(),
                    };
                    let text = concat_runs_text(&item.runs);
                    let lines =
                        wrap_text(&text, cur.content_width - indent - 18.0, PdfFont::F1, size);
                    for (l_idx, line) in lines.iter().enumerate() {
                        cur.ensure_space(leading);
                        if l_idx == 0 {
                            cur.draw_text_line(
                                &marker,
                                cur.margin_pt + indent - 10.0,
                                cur.cursor_y - size,
                                PdfFont::F2,
                                size,
                                C_MUTED,
                            );
                        }
                        cur.draw_text_line(
                            line,
                            cur.margin_pt + indent + 10.0,
                            cur.cursor_y - size,
                            PdfFont::F1,
                            size,
                            C_INK,
                        );
                        cur.cursor_y -= leading;
                    }
                    cur.cursor_y -= 2.0;
                }
                cur.cursor_y -= 6.0;
            }
            "table" => {
                cur.render_table(&block.headers, &block.rows, &block.alignments);
            }
            "image" => {
                if let Some(img) = img_map.get(block.src.as_str()) {
                    let iw = f64::from(img.img_width.max(1));
                    let ih = f64::from(img.img_height.max(1));
                    let draw_w = block
                        .width
                        .map_or_else(|| (iw * 0.72).min(cur.content_width), f64::from)
                        .min(cur.content_width);
                    let draw_h = ((ih / iw) * draw_w).min(360.0);
                    cur.ensure_space(draw_h + 18.0);
                    let y_bot = cur.cursor_y - draw_h;
                    let _ = write!(
                        cur.active,
                        "q\n{} 0 0 {} {} {} cm\n/{} Do\nQ\n",
                        fmt_num(draw_w),
                        fmt_num(draw_h),
                        fmt_num(cur.margin_pt),
                        fmt_num(y_bot),
                        img.xobj_name
                    );
                    cur.cursor_y -= draw_h + 10.0;
                    if !block.alt.is_empty() {
                        cur.draw_text_line(
                            &block.alt,
                            cur.margin_pt,
                            cur.cursor_y - 8.0,
                            PdfFont::F3,
                            8.5,
                            C_MUTED,
                        );
                        cur.cursor_y -= 14.0;
                    }
                } else {
                    let label = format!(
                        "[Image: {}]",
                        if block.alt.is_empty() {
                            block.src.as_str()
                        } else {
                            block.alt.as_str()
                        }
                    );
                    cur.ensure_space(18.0);
                    cur.draw_text_line(
                        &label,
                        cur.margin_pt,
                        cur.cursor_y - 10.0,
                        PdfFont::F3,
                        9.5,
                        C_MUTED,
                    );
                    cur.cursor_y -= 18.0;
                }
            }
            "rule" => {
                cur.ensure_space(16.0);
                cur.draw_line(
                    cur.margin_pt,
                    cur.cursor_y - 7.0,
                    cur.margin_pt + cur.content_width,
                    cur.cursor_y - 7.0,
                    C_BORDER,
                    0.7,
                );
                cur.cursor_y -= 16.0;
            }
            "pagebreak" if !cur.active.is_empty() => {
                cur.start_new_page();
            }
            _ => {}
        }
    }

    cur.finish(title, show_header, show_footer)
}

/// Renders Markdown into PDF 1.4 A4 page content streams completely in Rust.
#[must_use]
pub fn render_markdown_pdf_streams_internal(
    source: &str,
    title: &str,
    margin_mm: f64,
    show_header: bool,
    show_footer: bool,
    include_frontmatter: bool,
    images: &[NativePdfImageInput],
) -> Vec<String> {
    let (_, blocks) = parse_markdown_blocks_internal(source, include_frontmatter, true);
    render_markdown_pdf_streams_from_blocks(
        &blocks,
        title,
        margin_mm,
        show_header,
        show_footer,
        images,
    )
}

/* ── Native Rust Image Loader, ZIP/DOCX Binary Writer & Parallel PDF 1.4 Writer ── */

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum RasterFormat {
    Png,
    Jpeg,
}

pub(crate) struct LoadedRaster {
    format: RasterFormat,
    pub(crate) bytes: Vec<u8>,
    pub(crate) width: u32,
    pub(crate) height: u32,
    ext: &'static str,
}

struct DocxMediaItem {
    r_id: String,
    file_name: String,
    bytes: Vec<u8>,
}

struct PdfImageItem {
    name: String,
    image: LoadedRaster,
}

pub(crate) fn decode_base64(input: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity((input.len() * 3) / 4);
    let mut buf = 0u32;
    let mut bits = 0u32;
    for &b in input.as_bytes() {
        let val = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' => break,
            b' ' | b'\n' | b'\r' | b'\t' => continue,
            _ => return None,
        };
        buf = (buf << 6) | u32::from(val);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((buf >> bits) & 0xff) as u8);
        }
    }
    Some(out)
}

fn percent_decode_path(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(hi), Some(lo)) = (hex_nibble(bytes[i + 1]), hex_nibble(bytes[i + 2]))
        {
            out.push((hi << 4) | lo);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[inline]
fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

pub(crate) fn file_uri_to_local_path(uri: &str) -> PathBuf {
    let stripped = uri
        .strip_prefix("file:///")
        .or_else(|| uri.strip_prefix("file://"))
        .or_else(|| uri.strip_prefix("file:"))
        .unwrap_or(uri);
    let decoded = percent_decode_path(stripped);
    // A host names a network share: `file://server/share/a.png`.
    if cfg!(windows) && uri.starts_with("file://") && !uri.starts_with("file:///") {
        return PathBuf::from(format!(r"\\{}", decoded.replace('/', "\\")));
    }
    // Windows drive form `C:/...` vs POSIX `/Users/...`
    let b = decoded.as_bytes();
    if b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':' {
        PathBuf::from(decoded)
    } else if uri.starts_with("file:///") {
        PathBuf::from(format!("/{decoded}"))
    } else {
        PathBuf::from(decoded)
    }
}

pub(crate) fn inspect_raster_bytes(bytes: Vec<u8>) -> Option<LoadedRaster> {
    if bytes.len() < 24 {
        return None;
    }
    if bytes[0] == 0x89 && bytes[1] == 0x50 && bytes[2] == 0x4e && bytes[3] == 0x47 {
        let width = read_u32_be(&bytes, 16);
        let height = read_u32_be(&bytes, 20);
        if width > 0 && height > 0 {
            return Some(LoadedRaster {
                format: RasterFormat::Png,
                bytes,
                width,
                height,
                ext: "png",
            });
        }
    }
    if bytes[0] == 0xff && bytes[1] == 0xd8 {
        let mut i = 2usize;
        while i + 9 < bytes.len() {
            if bytes[i] != 0xff {
                i += 1;
                continue;
            }
            let marker = bytes[i + 1];
            if marker == 0xd9 || marker == 0xda {
                break;
            }
            let seg_len = u16::from_be_bytes([bytes[i + 2], bytes[i + 3]]) as usize;
            if matches!(marker, 0xc0..=0xc3) {
                let height = u32::from(u16::from_be_bytes([bytes[i + 5], bytes[i + 6]]));
                let width = u32::from(u16::from_be_bytes([bytes[i + 7], bytes[i + 8]]));
                if width > 0 && height > 0 {
                    return Some(LoadedRaster {
                        format: RasterFormat::Jpeg,
                        bytes,
                        width,
                        height,
                        ext: "jpg",
                    });
                }
            }
            i += 2 + seg_len.max(2);
        }
    }
    None
}

fn load_raster_image_rust(
    src: &str,
    doc_path: Option<&str>,
    vault_root: Option<&str>,
    vault_assets: &HashMap<String, String>,
) -> Option<LoadedRaster> {
    let trimmed = src.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.starts_with("data:image/") {
        let comma = trimmed.find(',')?;
        let meta = &trimmed[..comma];
        if !meta.contains(";base64") {
            return None;
        }
        let bytes = decode_base64(&trimmed[comma + 1..])?;
        return inspect_raster_bytes(bytes);
    }
    if has_prefix_ignore_case(trimmed, "http:") || has_prefix_ignore_case(trimmed, "https:") {
        return None;
    }
    let path = if has_prefix_ignore_case(trimmed, "file:") {
        file_uri_to_local_path(trimmed)
    } else {
        resolve_image_path(trimmed, doc_path, vault_root, vault_assets)?
    };
    inspect_raster_bytes(std::fs::read(path).ok()?)
}

/// The file an image of the note names: from the note's folder first, then anywhere in the vault by its path
/// or bare name (Obsidian's `![[image.png]]`).
fn resolve_image_path(
    src: &str,
    doc_path: Option<&str>,
    vault_root: Option<&str>,
    vault_assets: &HashMap<String, String>,
) -> Option<PathBuf> {
    let decoded = percent_decode_path(src);
    let target = Path::new(&decoded);
    let beside_note = doc_path
        .and_then(|doc| Path::new(doc).parent())
        .map(|folder| folder.join(target))
        .filter(|path| path.is_file());
    if beside_note.is_some() {
        return beside_note;
    }
    let key = decoded.replace('\\', "/").to_lowercase();
    let key = key.trim_start_matches("./").trim_start_matches('/');
    let name = key.rsplit('/').next().unwrap_or(key);
    if let Some(asset) = vault_assets.get(key).or_else(|| vault_assets.get(name)) {
        return Some(PathBuf::from(asset));
    }
    vault_root.map(|root| Path::new(root).join(target))
}

/* ── Native Rust ZIP Archive Writer (flate2 DeflateEncoder + IEEE CRC-32) ── */

struct ZipEntry<'a> {
    name: &'a str,
    data: &'a [u8],
    precompressed: bool,
}

fn build_zip_archive_bytes(entries: &[ZipEntry<'_>]) -> Vec<u8> {
    let mut local_body = Vec::with_capacity(
        entries
            .iter()
            .map(|e| (e.data.len() / 4).max(128))
            .sum::<usize>()
            + 512,
    );
    let mut central_dir = Vec::with_capacity(entries.len() * 80);

    for entry in entries {
        let name_owned = if entry.name.contains('\\') {
            std::borrow::Cow::Owned(entry.name.replace('\\', "/"))
        } else {
            std::borrow::Cow::Borrowed(entry.name)
        };
        let name_bytes = name_owned.as_bytes();
        let raw_bytes = entry.data;
        let raw_len = raw_bytes.len() as u32;

        let mut crc_hasher = Crc::new();
        crc_hasher.update(raw_bytes);
        let crc = crc_hasher.sum();

        let (method, compressed_buf): (u16, Option<Vec<u8>>) =
            if raw_bytes.is_empty() || entry.precompressed {
                (0, None)
            } else {
                let mut enc = DeflateEncoder::new(
                    Vec::with_capacity((raw_bytes.len() / 3).max(64)),
                    Compression::fast(),
                );
                if enc.write_all(raw_bytes).is_ok()
                    && let Ok(deflated) = enc.finish()
                    && deflated.len() < raw_bytes.len()
                {
                    (8, Some(deflated))
                } else {
                    (0, None)
                }
            };

        let payload: &[u8] = compressed_buf.as_deref().unwrap_or(raw_bytes);
        let comp_len = payload.len() as u32;
        let local_offset = local_body.len() as u32;
        let name_len = name_bytes.len() as u16;

        // Local file header (30 bytes + name)
        local_body.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        local_body.extend_from_slice(&20u16.to_le_bytes());
        local_body.extend_from_slice(&0x0800u16.to_le_bytes()); // UTF-8 flag
        local_body.extend_from_slice(&method.to_le_bytes());
        local_body.extend_from_slice(&0u32.to_le_bytes()); // mod time/date
        local_body.extend_from_slice(&crc.to_le_bytes());
        local_body.extend_from_slice(&comp_len.to_le_bytes());
        local_body.extend_from_slice(&raw_len.to_le_bytes());
        local_body.extend_from_slice(&name_len.to_le_bytes());
        local_body.extend_from_slice(&0u16.to_le_bytes()); // extra len
        local_body.extend_from_slice(name_bytes);
        local_body.extend_from_slice(payload);

        // Central directory header (46 bytes + name)
        central_dir.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        central_dir.extend_from_slice(&20u16.to_le_bytes()); // version made by
        central_dir.extend_from_slice(&20u16.to_le_bytes()); // version needed
        central_dir.extend_from_slice(&0x0800u16.to_le_bytes());
        central_dir.extend_from_slice(&method.to_le_bytes());
        central_dir.extend_from_slice(&0u32.to_le_bytes()); // mod time/date
        central_dir.extend_from_slice(&crc.to_le_bytes());
        central_dir.extend_from_slice(&comp_len.to_le_bytes());
        central_dir.extend_from_slice(&raw_len.to_le_bytes());
        central_dir.extend_from_slice(&name_len.to_le_bytes());
        central_dir.extend_from_slice(&0u16.to_le_bytes()); // extra len
        central_dir.extend_from_slice(&0u16.to_le_bytes()); // comment len
        central_dir.extend_from_slice(&0u16.to_le_bytes()); // disk number
        central_dir.extend_from_slice(&0u16.to_le_bytes()); // internal attrs
        central_dir.extend_from_slice(&0u32.to_le_bytes()); // external attrs
        central_dir.extend_from_slice(&local_offset.to_le_bytes());
        central_dir.extend_from_slice(name_bytes);
    }

    let central_offset = local_body.len() as u32;
    let central_size = central_dir.len() as u32;
    let count = entries.len() as u16;

    local_body.extend_from_slice(&central_dir);
    // End of central directory (22 bytes)
    local_body.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    local_body.extend_from_slice(&0u16.to_le_bytes());
    local_body.extend_from_slice(&0u16.to_le_bytes());
    local_body.extend_from_slice(&count.to_le_bytes());
    local_body.extend_from_slice(&count.to_le_bytes());
    local_body.extend_from_slice(&central_size.to_le_bytes());
    local_body.extend_from_slice(&central_offset.to_le_bytes());
    local_body.extend_from_slice(&0u16.to_le_bytes());
    local_body
}

const DOCX_STYLES_XML: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:styles xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:docDefaults>
    <w:rPrDefault>
      <w:rPr>
        <w:rFonts w:ascii="Segoe UI" w:hAnsi="Segoe UI" w:cs="Segoe UI"/>
        <w:sz w:val="21"/>
        <w:color w:val="16191F"/>
      </w:rPr>
    </w:rPrDefault>
  </w:docDefaults>
  <w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/></w:style>
  <w:style w:type="paragraph" w:styleId="Heading1"><w:name w:val="heading 1"/><w:pPr><w:spacing w:before="240" w:after="120"/><w:keepNext/></w:pPr><w:rPr><w:b/><w:sz w:val="36"/><w:color w:val="16191F"/></w:rPr></w:style>
  <w:style w:type="paragraph" w:styleId="Heading2"><w:name w:val="heading 2"/><w:pPr><w:spacing w:before="220" w:after="100"/><w:keepNext/></w:pPr><w:rPr><w:b/><w:sz w:val="28"/><w:color w:val="16191F"/></w:rPr></w:style>
  <w:style w:type="paragraph" w:styleId="Heading3"><w:name w:val="heading 3"/><w:pPr><w:spacing w:before="180" w:after="80"/><w:keepNext/></w:pPr><w:rPr><w:b/><w:sz w:val="24"/><w:color w:val="1D4ED8"/></w:rPr></w:style>
  <w:style w:type="paragraph" w:styleId="Heading4"><w:name w:val="heading 4"/><w:pPr><w:spacing w:before="140" w:after="60"/></w:pPr><w:rPr><w:b/><w:sz w:val="22"/><w:color w:val="16191F"/></w:rPr></w:style>
  <w:style w:type="paragraph" w:styleId="Heading5"><w:name w:val="heading 5"/><w:rPr><w:b/><w:sz w:val="21"/></w:rPr></w:style>
  <w:style w:type="paragraph" w:styleId="Heading6"><w:name w:val="heading 6"/><w:rPr><w:b/><w:sz w:val="20"/><w:color w:val="596273"/></w:rPr></w:style>
</w:styles>"#;

const DOCX_FOOTER_XML: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:ftr xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:p><w:pPr><w:jc w:val="right"/><w:pBdr><w:top w:val="single" w:sz="4" w:space="4" w:color="E2E5EC"/></w:pBdr></w:pPr><w:r><w:rPr><w:sz w:val="17"/><w:color w:val="596273"/></w:rPr><w:t xml:space="preserve">CommaHash · Page </w:t></w:r><w:r><w:rPr><w:sz w:val="17"/><w:color w:val="596273"/></w:rPr><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve"> PAGE </w:instrText></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r><w:r><w:rPr><w:sz w:val="17"/><w:color w:val="596273"/></w:rPr><w:t xml:space="preserve"> of </w:t></w:r><w:r><w:rPr><w:sz w:val="17"/><w:color w:val="596273"/></w:rPr><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve"> NUMPAGES </w:instrText></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r></w:p>
</w:ftr>"#;

const DOCX_ROOT_RELS_XML: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/>
</Relationships>"#;

fn build_docx_archive_bytes(
    title: &str,
    document_xml: &str,
    hyperlinks: &[NativeDocxHyperlink],
    media_files: &[DocxMediaItem],
    show_header: bool,
    show_footer: bool,
) -> Vec<u8> {
    let mut header_xml = String::with_capacity(280 + title.len());
    if show_header {
        header_xml.push_str(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:hdr xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:p><w:pPr><w:jc w:val="left"/><w:pBdr><w:bottom w:val="single" w:sz="4" w:space="4" w:color="E2E5EC"/></w:pBdr></w:pPr><w:r><w:rPr><w:sz w:val="17"/><w:color w:val="596273"/></w:rPr><w:t>"#,
        );
        push_xml_escaped(&mut header_xml, title);
        header_xml.push_str("</w:t></w:r></w:p>\n</w:hdr>");
    }

    let mut doc_rels = String::with_capacity(512 + (hyperlinks.len() + media_files.len()) * 140);
    doc_rels.push_str(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/>"#,
    );
    if show_header {
        doc_rels.push_str(
            r#"
  <Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/header" Target="header1.xml"/>"#,
        );
    }
    if show_footer {
        doc_rels.push_str(
            r#"
  <Relationship Id="rId3" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/footer" Target="footer1.xml"/>"#,
        );
    }
    for link in hyperlinks {
        let _ = write!(
            doc_rels,
            "\n  <Relationship Id=\"{}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink\" Target=\"",
            link.r_id
        );
        push_xml_escaped(&mut doc_rels, &link.url);
        doc_rels.push_str("\" TargetMode=\"External\"/>");
    }
    for media in media_files {
        let _ = write!(
            doc_rels,
            "\n  <Relationship Id=\"{}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/image\" Target=\"media/{}\"/>",
            media.r_id, media.file_name
        );
    }
    doc_rels.push_str("\n</Relationships>");

    let mut content_types = String::with_capacity(768);
    content_types.push_str(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Default Extension="png" ContentType="image/png"/>
  <Default Extension="jpg" ContentType="image/jpeg"/>
  <Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/>
  <Override PartName="/word/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml"/>"#,
    );
    if show_header {
        content_types.push_str(
            r#"
  <Override PartName="/word/header1.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.header+xml"/>"#,
        );
    }
    if show_footer {
        content_types.push_str(
            r#"
  <Override PartName="/word/footer1.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.footer+xml"/>"#,
        );
    }
    content_types.push_str("\n</Types>");

    let media_names: Vec<String> = media_files
        .iter()
        .map(|m| format!("word/media/{}", m.file_name))
        .collect();

    let mut entries = Vec::with_capacity(7 + media_files.len());
    entries.push(ZipEntry {
        name: "[Content_Types].xml",
        data: content_types.as_bytes(),
        precompressed: false,
    });
    entries.push(ZipEntry {
        name: "_rels/.rels",
        data: DOCX_ROOT_RELS_XML.as_bytes(),
        precompressed: false,
    });
    entries.push(ZipEntry {
        name: "word/document.xml",
        data: document_xml.as_bytes(),
        precompressed: false,
    });
    entries.push(ZipEntry {
        name: "word/styles.xml",
        data: DOCX_STYLES_XML.as_bytes(),
        precompressed: false,
    });
    entries.push(ZipEntry {
        name: "word/_rels/document.xml.rels",
        data: doc_rels.as_bytes(),
        precompressed: false,
    });
    if show_header {
        entries.push(ZipEntry {
            name: "word/header1.xml",
            data: header_xml.as_bytes(),
            precompressed: false,
        });
    }
    if show_footer {
        entries.push(ZipEntry {
            name: "word/footer1.xml",
            data: DOCX_FOOTER_XML.as_bytes(),
            precompressed: false,
        });
    }
    for (media, zip_name) in media_files.iter().zip(media_names.iter()) {
        entries.push(ZipEntry {
            name: zip_name.as_str(),
            data: &media.bytes,
            precompressed: true, // PNG/JPEG already compressed — store directly with exact CRC-32
        });
    }

    build_zip_archive_bytes(&entries)
}

/// Builds a complete binary OOXML `.docx` archive for a [`CsvData`] sheet natively in Rust.
#[must_use]
pub(crate) fn build_csv_docx_bytes(
    data: &CsvData,
    title: &str,
    margin_mm: f64,
    show_header: bool,
    show_footer: bool,
) -> Vec<u8> {
    let document_xml =
        render_csv_docx_document_xml(data, title, margin_mm, show_header, show_footer);
    build_docx_archive_bytes(title, &document_xml, &[], &[], show_header, show_footer)
}

/// Builds a complete binary OOXML `.docx` archive for Markdown natively in Rust, resolving local images
/// in a single AST pass.
#[must_use]
#[allow(clippy::too_many_arguments)]
pub(crate) fn build_markdown_docx_bytes(
    source: &str,
    title: &str,
    doc_path: Option<&str>,
    vault_root: Option<&str>,
    vault_assets: &[NativeAssetPair],
    margin_mm: f64,
    show_header: bool,
    show_footer: bool,
    include_frontmatter: bool,
) -> Vec<u8> {
    let (_, blocks) = parse_markdown_blocks_internal(source, include_frontmatter, true);
    let asset_map: HashMap<String, String> = vault_assets
        .iter()
        .map(|a| (a.key.to_lowercase(), a.path.clone()))
        .collect();

    let mut rel_counter = 3u32;
    let mut seen_src = std::collections::HashSet::new();
    let mut media_files = Vec::new();
    let mut native_images = Vec::new();

    for blk in &blocks {
        if blk.kind != "image" || !seen_src.insert(blk.src.clone()) {
            continue;
        }
        if let Some(img) = load_raster_image_rust(&blk.src, doc_path, vault_root, &asset_map) {
            rel_counter += 1;
            let r_id = format!("rId{rel_counter}");
            let pic_id = (media_files.len() + 1) as u32;
            let file_name = format!("image{pic_id}.{}", img.ext);
            native_images.push(NativeDocxImageInput {
                src: blk.src.clone(),
                r_id: r_id.clone(),
                file_name: file_name.clone(),
                pic_id,
                img_width: img.width,
                img_height: img.height,
            });
            media_files.push(DocxMediaItem {
                r_id,
                file_name,
                bytes: img.bytes,
            });
        }
    }

    let rendered = render_markdown_docx_xml_from_blocks(
        &blocks,
        source.len(),
        margin_mm,
        show_header,
        show_footer,
        &native_images,
        rel_counter,
    );

    build_docx_archive_bytes(
        title,
        &rendered.document_xml,
        &rendered.hyperlinks,
        &media_files,
        show_header,
        show_footer,
    )
}

/* ── Native Rust Parallel PDF 1.4 Binary Writer ── */

pub(crate) fn zlib_compress_fast(raw: &[u8]) -> Vec<u8> {
    let mut enc = ZlibEncoder::new(
        Vec::with_capacity((raw.len() / 3).max(64)),
        Compression::fast(),
    );
    let _ = enc.write_all(raw);
    enc.finish().unwrap_or_default()
}

fn build_pdf_from_compressed_pages(
    compressed_pages: Vec<Vec<u8>>,
    images: &[PdfImageItem],
) -> Vec<u8> {
    build_sized_pdf(compressed_pages, images, (A4_WIDTH, A4_HEIGHT))
}

/// Assembles pages of any size, given in points. Their streams can use the fonts F1 to F5.
pub(crate) fn pdf_from_streams(streams: &[String], page: (f64, f64)) -> Vec<u8> {
    let compressed = streams.iter().map(|s| zlib_compress_fast(s.as_bytes()));
    build_sized_pdf(compressed.collect(), &[], page)
}

fn build_sized_pdf(
    compressed_pages: Vec<Vec<u8>>,
    images: &[PdfImageItem],
    page: (f64, f64),
) -> Vec<u8> {
    let total_pages = compressed_pages.len();
    let mut objects: Vec<Vec<u8>> = Vec::with_capacity(8 + images.len() * 2 + total_pages * 2);

    // Reserve 1 = Catalog, 2 = Pages
    objects.push(Vec::new());
    objects.push(Vec::new());

    let f1 = {
        objects.push(
            b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>"
                .to_vec(),
        );
        objects.len()
    };
    let f2 = {
        objects.push(
            b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Bold /Encoding /WinAnsiEncoding >>"
                .to_vec(),
        );
        objects.len()
    };
    let f3 = {
        objects.push(
            b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Oblique /Encoding /WinAnsiEncoding >>"
                .to_vec(),
        );
        objects.len()
    };
    let f4 = {
        objects.push(
            b"<< /Type /Font /Subtype /Type1 /BaseFont /Courier /Encoding /WinAnsiEncoding >>"
                .to_vec(),
        );
        objects.len()
    };
    let f5 = {
        objects.push(
            b"<< /Type /Font /Subtype /Type1 /BaseFont /Courier-Bold /Encoding /WinAnsiEncoding >>"
                .to_vec(),
        );
        objects.len()
    };

    let make_stream_obj = |objects: &mut Vec<Vec<u8>>, dict_entries: &str, raw: &[u8]| -> usize {
        let head = format!("<< {dict_entries} /Length {} >>\nstream\n", raw.len());
        let mut combined = Vec::with_capacity(head.len() + raw.len() + 10);
        combined.extend_from_slice(head.as_bytes());
        combined.extend_from_slice(raw);
        combined.extend_from_slice(b"\nendstream");
        objects.push(combined);
        objects.len()
    };

    let mut xobj_entries = Vec::with_capacity(images.len());
    for res in images {
        match res.image.format {
            RasterFormat::Jpeg => {
                let dict = format!(
                    "/Type /XObject /Subtype /Image /Width {} /Height {} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /DCTDecode",
                    res.image.width, res.image.height
                );
                let obj_id = make_stream_obj(&mut objects, &dict, &res.image.bytes);
                xobj_entries.push(format!("/{} {obj_id} 0 R", res.name));
            }
            RasterFormat::Png => {
                if let Some(prepared) = prepare_png_for_pdf_internal(&res.image.bytes) {
                    if prepared.mode == "passthrough" {
                        let cs = if prepared.colors == 3 {
                            "/DeviceRGB"
                        } else {
                            "/DeviceGray"
                        };
                        let dict = format!(
                            "/Type /XObject /Subtype /Image /Width {} /Height {} /ColorSpace {cs} /BitsPerComponent 8 /Filter /FlateDecode /DecodeParms << /Predictor 15 /Colors {} /BitsPerComponent 8 /Columns {} >>",
                            prepared.width, prepared.height, prepared.colors, prepared.width
                        );
                        let obj_id = make_stream_obj(&mut objects, &dict, &prepared.idat);
                        xobj_entries.push(format!("/{} {obj_id} 0 R", res.name));
                    } else {
                        let smask_ref = if let Some(ref alpha) = prepared.alpha {
                            let z_alpha = zlib_compress_fast(alpha);
                            let dict = format!(
                                "/Type /XObject /Subtype /Image /Width {} /Height {} /ColorSpace /DeviceGray /BitsPerComponent 8 /Filter /FlateDecode",
                                prepared.width, prepared.height
                            );
                            let smask_id = make_stream_obj(&mut objects, &dict, &z_alpha);
                            format!(" /SMask {smask_id} 0 R")
                        } else {
                            String::new()
                        };
                        let z_rgb = zlib_compress_fast(&prepared.rgb);
                        let dict = format!(
                            "/Type /XObject /Subtype /Image /Width {} /Height {} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /FlateDecode{smask_ref}",
                            prepared.width, prepared.height
                        );
                        let obj_id = make_stream_obj(&mut objects, &dict, &z_rgb);
                        xobj_entries.push(format!("/{} {obj_id} 0 R", res.name));
                    }
                }
            }
        }
    }

    let xobj_dict = if xobj_entries.is_empty() {
        String::new()
    } else {
        format!(" /XObject << {} >>", xobj_entries.join(" "))
    };
    let resources_dict = format!(
        "<< /Font << /F1 {f1} 0 R /F2 {f2} 0 R /F3 {f3} 0 R /F4 {f4} 0 R /F5 {f5} 0 R >>{xobj_dict} >>"
    );
    let media_box = format!("[0 0 {} {}]", fmt_num(page.0), fmt_num(page.1));

    let mut page_obj_ids = Vec::with_capacity(total_pages);
    for stream_bytes in compressed_pages {
        let content_id = make_stream_obj(&mut objects, "/Filter /FlateDecode", &stream_bytes);
        let page_dict = format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox {media_box} /Resources {resources_dict} /Contents {content_id} 0 R >>"
        );
        objects.push(page_dict.into_bytes());
        page_obj_ids.push(objects.len());
    }

    objects[0] = b"<< /Type /Catalog /Pages 2 0 R >>".to_vec();
    let mut kids = String::with_capacity(page_obj_ids.len() * 10);
    for (i, id) in page_obj_ids.iter().enumerate() {
        if i > 0 {
            kids.push(' ');
        }
        let _ = write!(kids, "{id} 0 R");
    }
    objects[1] = format!(
        "<< /Type /Pages /Kids [{kids}] /Count {} >>",
        page_obj_ids.len()
    )
    .into_bytes();

    // Serialize PDF with byte-accurate 10-digit xref table
    let header: &[u8] = b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n";
    let obj_count = objects.len();
    let body_est: usize = objects.iter().map(|o| o.len() + 24).sum();
    let mut out = Vec::with_capacity(header.len() + body_est + obj_count * 22 + 128);
    out.extend_from_slice(header);

    let mut offsets = Vec::with_capacity(obj_count);
    for (i, obj) in objects.iter().enumerate() {
        offsets.push(out.len());
        let _ = writeln!(out, "{} 0 obj", i + 1);
        out.extend_from_slice(obj);
        out.extend_from_slice(b"\nendobj\n");
    }

    let xref_offset = out.len();
    let _ = write!(out, "xref\n0 {}\n0000000000 65535 f \n", obj_count + 1);
    for off in offsets {
        let _ = writeln!(out, "{off:010} 00000 n ");
    }
    let _ = write!(
        out,
        "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref_offset}\n%%EOF\n",
        obj_count + 1
    );
    out
}

/// Compresses PDF page streams (in parallel across CPU cores when >= 12 pages) and assembles PDF 1.4.
fn compress_and_build_pdf(page_streams: Vec<String>, images: &[PdfImageItem]) -> Vec<u8> {
    let workers = export_workers(8);
    let compressed_pages: Vec<Vec<u8>> = if page_streams.len() >= 12 && workers > 1 {
        let chunk_len = page_streams.len().div_ceil(workers);
        let streams_ref: &[String] = &page_streams;
        let parts: Vec<Vec<Vec<u8>>> = std::thread::scope(|s| {
            let mut handles = Vec::with_capacity(workers);
            for chunk in streams_ref.chunks(chunk_len) {
                handles.push(s.spawn(move || {
                    chunk
                        .iter()
                        .map(|p| zlib_compress_fast(p.as_bytes()))
                        .collect()
                }));
            }
            handles
                .into_iter()
                .map(|h| h.join().expect("PDF compress worker panicked"))
                .collect()
        });
        let mut flat = Vec::with_capacity(page_streams.len());
        for part in parts {
            flat.extend(part);
        }
        flat
    } else {
        page_streams
            .iter()
            .map(|p| zlib_compress_fast(p.as_bytes()))
            .collect()
    };

    build_pdf_from_compressed_pages(compressed_pages, images)
}

/// Fused parallel CSV PDF 1.4 builder: calculates exact O(1) page row ranges, then formats and
/// zlib-compresses pages in parallel across CPU cores with a tiny reusable per-thread scratch buffer.
#[must_use]
pub(crate) fn build_csv_pdf_bytes(
    data: &CsvData,
    title: &str,
    margin_mm: f64,
    show_header: bool,
    show_footer: bool,
) -> Vec<u8> {
    let row_count = data.row_count_usize();
    let workers = export_workers(8);
    if row_count < 1_000 || workers <= 1 {
        let streams = render_csv_pdf_page_streams(data, title, margin_mm, show_header, show_footer);
        return compress_and_build_pdf(streams, &[]);
    }

    let margin_pt = (margin_mm / 25.4) * 72.0;
    let content_width = A4_WIDTH - margin_pt * 2.0;
    let top_y = A4_HEIGHT - margin_pt - if show_header { 26.0 } else { 4.0 };
    let bottom_y = margin_pt + if show_footer { 28.0 } else { 8.0 };

    let headers = data.headers_slice();
    let cols = data.columns_slice();
    let col_count = headers.len().max(1);
    let col_w = content_width / col_count as f64;
    let header_h = 22.0f64;
    let row_h = 19.0f64;
    let cell_pad_x = 5.0f64;
    let font_size = if col_count > 7 { 7.5 } else { 8.5 };
    let font_size_str = fmt_num(font_size);
    let max_chars = (((col_w - cell_pad_x * 2.0) / (font_size * 0.56)).floor() as usize).max(4);
    let margin_str = fmt_num(margin_pt);
    let width_str = fmt_num(content_width);

    let col_x: Vec<f64> = (0..col_count)
        .map(|c| margin_pt + c as f64 * col_w)
        .collect();
    let col_x_str: Vec<String> = col_x.iter().map(|&x| fmt_num(x)).collect();
    let col_right: Vec<bool> = (0..col_count)
        .map(|c| cols.get(c).is_some_and(|m| m.is_numeric))
        .collect();

    // Pre-compute deterministic row capacities for page 0 (with title) vs subsequent pages
    let title_y_after = top_y - 10.0 - (20.0 * 1.35) - 8.0;
    let page0_start_y = title_y_after - header_h;
    let first_page_rows = (((page0_start_y - bottom_y) / row_h).floor() as usize).max(1);
    let other_page_rows = (((top_y - header_h - bottom_y) / row_h).floor() as usize).max(1);

    let remaining_after_p0 = row_count.saturating_sub(first_page_rows);
    let total_pages = 1 + remaining_after_p0.div_ceil(other_page_rows);

    let header_y = A4_HEIGHT - margin_pt - 8.0;
    let running_header_str = if show_header {
        let mut s = String::with_capacity(256);
        let _ = write!(
            s,
            "BT\n/F1 8.5 Tf\n{}\n1 0 0 1 {margin_str} {} Tm\n(",
            C_MUTED.0,
            fmt_num(header_y)
        );
        push_pdf_text(&mut s, title);
        let _ = write!(
            s,
            ") Tj\nET\nq\n0.5 w\n{}\n{margin_str} {} m {} {} l S\nQ\n",
            C_BORDER.1,
            fmt_num(header_y - 6.0),
            fmt_num(A4_WIDTH - margin_pt),
            fmt_num(header_y - 6.0)
        );
        Some(s)
    } else {
        None
    };

    let footer_y = margin_pt + 4.0;
    let footer_y_str = fmt_num(footer_y);
    let footer_prefix_str = if show_footer {
        Some(format!(
            "q\n0.5 w\n{}\n{margin_str} {} m {} {} l S\nQ\nBT\n/F1 8.5 Tf\n{}\n1 0 0 1 {margin_str} {footer_y_str} Tm\n(CommaHash) Tj\n",
            C_BORDER.1,
            fmt_num(footer_y + 13.0),
            fmt_num(A4_WIDTH - margin_pt),
            fmt_num(footer_y + 13.0),
            C_MUTED.0
        ))
    } else {
        None
    };

    // Pre-format the shared table header block for pages 1..N (always at `top_y`)
    let build_table_header = |y_top: f64| -> String {
        let mut buf = String::with_capacity(1024);
        let y_bot = y_top - header_h;
        let y_top_str = fmt_num(y_top);
        let y_bot_str = fmt_num(y_bot);
        let y_text_str = fmt_num(y_top - 14.5);
        let _ = write!(
            buf,
            "q\n0.96 0.97 0.98 rg\n0.5 w\n0.86 0.88 0.91 RG\n{margin_str} {y_bot_str} {width_str} 22 re B\n"
        );
        for x_str in col_x_str.iter().skip(1) {
            let _ = write!(buf, "{x_str} {y_top_str} m {x_str} {y_bot_str} l ");
        }
        if col_count > 1 {
            buf.push_str("S\n");
        }
        let _ = write!(buf, "Q\nBT\n/F2 {font_size_str} Tf\n0.09 0.1 0.12 rg\n");
        for c in 0..col_count {
            let label = headers.get(c).map_or("", String::as_str);
            let clipped = clip_to_chars(label, max_chars);
            let tx = if col_right[c] {
                let tw = measure_width(&clipped, PdfFont::F2, font_size);
                (col_x[c] + col_w - cell_pad_x - tw).max(col_x[c] + cell_pad_x)
            } else {
                col_x[c] + cell_pad_x
            };
            buf.push_str("1 0 0 1 ");
            push_fmt_num(&mut buf, tx);
            buf.push(' ');
            buf.push_str(&y_text_str);
            buf.push_str(" Tm (");
            push_pdf_text(&mut buf, &clipped);
            buf.push_str(") Tj\n");
        }
        buf.push_str("ET\n");
        buf
    };

    let page0_title_and_header = {
        let mut buf = String::with_capacity(1536);
        let title_size = 20.0f64;
        let cy = top_y - 10.0;
        buf.push_str("BT\n/F2 20 Tf\n0.09 0.1 0.12 rg\n1 0 0 1 ");
        buf.push_str(&margin_str);
        buf.push(' ');
        push_fmt_num(&mut buf, cy - title_size);
        buf.push_str(" Tm\n(");
        push_pdf_text(&mut buf, title);
        buf.push_str(") Tj\nET\n");
        let rule_y = cy - title_size * 1.35;
        buf.push_str("q\n0.7 w\n0.86 0.88 0.91 RG\n");
        buf.push_str(&margin_str);
        buf.push(' ');
        push_fmt_num(&mut buf, rule_y - 2.0);
        buf.push_str(" m ");
        push_fmt_num(&mut buf, margin_pt + content_width);
        buf.push(' ');
        push_fmt_num(&mut buf, rule_y - 2.0);
        buf.push_str(" l S\nQ\n");
        buf.push_str(&build_table_header(title_y_after));
        buf
    };
    let other_page_header = build_table_header(top_y);

    let chunk_pages = total_pages.div_ceil(workers);
    let col_x_ref: &[f64] = &col_x;
    let col_x_str_ref: &[String] = &col_x_str;
    let col_right_ref: &[bool] = &col_right;
    let margin_str_ref: &str = &margin_str;
    let width_str_ref: &str = &width_str;
    let font_size_str_ref: &str = &font_size_str;
    let p0_hdr_ref: &str = &page0_title_and_header;
    let other_hdr_ref: &str = &other_page_header;
    let run_hdr_ref: Option<&str> = running_header_str.as_deref();
    let ftr_pre_ref: Option<&str> = footer_prefix_str.as_deref();
    let ftr_y_ref: &str = &footer_y_str;

    let parts: Vec<Vec<Vec<u8>>> = std::thread::scope(|s| {
        let mut handles = Vec::with_capacity(workers);
        let mut p_start = 0usize;
        while p_start < total_pages {
            let p_end = (p_start + chunk_pages).min(total_pages);
            handles.push(s.spawn(move || {
                let mut compressed = Vec::with_capacity(p_end - p_start);
                let mut page_buf = String::with_capacity(16 * 1024);
                for p in p_start..p_end {
                    page_buf.clear();
                    let (r_start, r_end, mut cursor_y) = if p == 0 {
                        page_buf.push_str(p0_hdr_ref);
                        (0usize, first_page_rows.min(row_count), page0_start_y)
                    } else {
                        page_buf.push_str(other_hdr_ref);
                        let rs = first_page_rows + (p - 1) * other_page_rows;
                        (rs, (rs + other_page_rows).min(row_count), top_y - header_h)
                    };

                    for r_idx in r_start..r_end {
                        let y_top = cursor_y;
                        let y_bot = y_top - row_h;
                        let y_top_str = fmt_num(y_top);
                        let y_bot_str = fmt_num(y_bot);
                        let y_text_str = fmt_num(y_top - 13.0);

                        if r_idx % 2 == 1 {
                            let _ = write!(
                                page_buf,
                                "q\n0.96 0.97 0.98 rg\n0.4 w\n0.86 0.88 0.91 RG\n{margin_str_ref} {y_bot_str} {width_str_ref} 19 re B\n"
                            );
                        } else {
                            let _ = write!(
                                page_buf,
                                "q\n0.4 w\n0.86 0.88 0.91 RG\n{margin_str_ref} {y_bot_str} {width_str_ref} 19 re S\n"
                            );
                        }
                        for x_str in col_x_str_ref.iter().skip(1) {
                            let _ = write!(page_buf, "{x_str} {y_top_str} m {x_str} {y_bot_str} l ");
                        }
                        if col_count > 1 {
                            page_buf.push_str("S\n");
                        }
                        let _ = write!(
                            page_buf,
                            "Q\nBT\n/F1 {font_size_str_ref} Tf\n0.09 0.1 0.12 rg\n"
                        );

                        for c in 0..col_count {
                            let val = data.cell_str(r_idx, c);
                            if val.is_empty() {
                                continue;
                            }
                            let clipped = clip_to_chars(val, max_chars);
                            let tx = if col_right_ref[c] {
                                let tw = measure_width(&clipped, PdfFont::F1, font_size);
                                (col_x_ref[c] + col_w - cell_pad_x - tw)
                                    .max(col_x_ref[c] + cell_pad_x)
                            } else {
                                col_x_ref[c] + cell_pad_x
                            };
                            page_buf.push_str("1 0 0 1 ");
                            push_fmt_num(&mut page_buf, tx);
                            page_buf.push(' ');
                            page_buf.push_str(&y_text_str);
                            page_buf.push_str(" Tm (");
                            push_pdf_text(&mut page_buf, &clipped);
                            page_buf.push_str(") Tj\n");
                        }
                        page_buf.push_str("ET\n");
                        cursor_y -= row_h;
                    }

                    if let Some(h) = run_hdr_ref {
                        page_buf.push_str(h);
                    }
                    if let Some(fp) = ftr_pre_ref {
                        let label = format!("Page {} of {total_pages}", p + 1);
                        let lw = measure_width(&label, PdfFont::F1, 8.5);
                        page_buf.push_str(fp);
                        let _ = write!(
                            page_buf,
                            "1 0 0 1 {} {ftr_y_ref} Tm\n({label}) Tj\nET\n",
                            fmt_num(A4_WIDTH - margin_pt - lw)
                        );
                    }

                    compressed.push(zlib_compress_fast(page_buf.as_bytes()));
                }
                compressed
            }));
            p_start = p_end;
        }
        handles
            .into_iter()
            .map(|h| h.join().expect("CSV PDF worker panicked"))
            .collect()
    });

    let mut compressed_pages = Vec::with_capacity(total_pages);
    for part in parts {
        compressed_pages.extend(part);
    }
    build_pdf_from_compressed_pages(compressed_pages, &[])
}

/// Builds a complete binary PDF 1.4 document for Markdown natively in Rust, resolving images in
/// a single AST pass and compressing pages in parallel across CPU cores.
#[must_use]
#[allow(clippy::too_many_arguments)]
pub(crate) fn build_markdown_pdf_bytes(
    source: &str,
    title: &str,
    doc_path: Option<&str>,
    vault_root: Option<&str>,
    vault_assets: &[NativeAssetPair],
    margin_mm: f64,
    show_header: bool,
    show_footer: bool,
    include_frontmatter: bool,
) -> Vec<u8> {
    let (_, blocks) = parse_markdown_blocks_internal(source, include_frontmatter, true);
    let asset_map: HashMap<String, String> = vault_assets
        .iter()
        .map(|a| (a.key.to_lowercase(), a.path.clone()))
        .collect();

    let mut seen_src = std::collections::HashSet::new();
    let mut pdf_images = Vec::new();
    let mut native_images = Vec::new();

    for blk in &blocks {
        if blk.kind != "image" || !seen_src.insert(blk.src.clone()) {
            continue;
        }
        if let Some(img) = load_raster_image_rust(&blk.src, doc_path, vault_root, &asset_map) {
            let xobj_name = format!("Im{}", pdf_images.len() + 1);
            native_images.push(NativePdfImageInput {
                src: blk.src.clone(),
                xobj_name: xobj_name.clone(),
                img_width: img.width,
                img_height: img.height,
            });
            pdf_images.push(PdfImageItem {
                name: xobj_name,
                image: img,
            });
        }
    }

    let page_streams = render_markdown_pdf_streams_from_blocks(
        &blocks,
        title,
        margin_mm,
        show_header,
        show_footer,
        &native_images,
    );

    compress_and_build_pdf(page_streams, &pdf_images)
}

/// Native Rust document export module (complete binary DOCX/PDF writers + PNG decoding).
#[module]
pub struct ExportNative;

#[module]
impl ExportNative {
    /// Extracts standalone image references from Markdown without marshaling the full block AST.
    pub fn extract_markdown_image_refs(
        source: String,
        include_frontmatter: bool,
    ) -> Vec<NativeImageRef> {
        let (_, blocks) = parse_markdown_blocks_internal(&source, include_frontmatter, false);
        blocks
            .into_iter()
            .filter(|b| b.kind == "image")
            .map(|b| NativeImageRef {
                src: b.src,
                alt: b.alt,
                width: b.width,
            })
            .collect()
    }

    /// Parses Markdown and builds complete OOXML `word/document.xml` + hyperlink rels natively in Rust.
    pub fn render_markdown_docx_xml(
        source: String,
        margin_mm: f64,
        show_header: bool,
        show_footer: bool,
        include_frontmatter: bool,
        images: Vec<NativeDocxImageInput>,
        initial_rel_counter: u32,
    ) -> NativeDocxXmlOutput {
        render_markdown_docx_xml_internal(
            &source,
            margin_mm,
            show_header,
            show_footer,
            include_frontmatter,
            &images,
            initial_rel_counter,
        )
    }

    /// Parses Markdown and renders PDF 1.4 A4 page content streams natively in Rust.
    pub fn render_markdown_pdf_streams(
        source: String,
        title: String,
        margin_mm: f64,
        show_header: bool,
        show_footer: bool,
        include_frontmatter: bool,
        images: Vec<NativePdfImageInput>,
    ) -> Vec<String> {
        render_markdown_pdf_streams_internal(
            &source,
            &title,
            margin_mm,
            show_header,
            show_footer,
            include_frontmatter,
            &images,
        )
    }

    /// Prepares raw PNG bytes for PDF embedding (Predictor 15 passthrough or native Rust inflate + unfilter).
    pub fn prepare_png_for_pdf(png_bytes: Vec<u8>) -> Option<NativePreparedPng> {
        prepare_png_for_pdf_internal(&png_bytes)
    }

    /// Builds a complete binary PDF 1.4 document (`Uint8Array`) for Markdown natively in Rust.
    #[allow(clippy::too_many_arguments)]
    pub fn export_markdown_pdf_bytes(
        source: String,
        title: String,
        doc_path: Option<String>,
        vault_root: Option<String>,
        vault_assets: Vec<NativeAssetPair>,
        margin_mm: f64,
        show_header: bool,
        show_footer: bool,
        include_frontmatter: bool,
    ) -> Vec<u8> {
        build_markdown_pdf_bytes(
            &source,
            &title,
            doc_path.as_deref(),
            vault_root.as_deref(),
            &vault_assets,
            margin_mm,
            show_header,
            show_footer,
            include_frontmatter,
        )
    }

    /// Builds a complete binary OOXML `.docx` archive (`Uint8Array`) for Markdown natively in Rust.
    #[allow(clippy::too_many_arguments)]
    pub fn export_markdown_docx_bytes(
        source: String,
        title: String,
        doc_path: Option<String>,
        vault_root: Option<String>,
        vault_assets: Vec<NativeAssetPair>,
        margin_mm: f64,
        show_header: bool,
        show_footer: bool,
        include_frontmatter: bool,
    ) -> Vec<u8> {
        build_markdown_docx_bytes(
            &source,
            &title,
            doc_path.as_deref(),
            vault_root.as_deref(),
            &vault_assets,
            margin_mm,
            show_header,
            show_footer,
            include_frontmatter,
        )
    }

    /// Generates and writes a complete A4 PDF 1.4 file for Markdown directly to disk on a background OS thread.
    #[allow(clippy::too_many_arguments)]
    pub async fn export_markdown_pdf_to_file_async(
        out_path: String,
        source: String,
        title: String,
        doc_path: Option<String>,
        vault_root: Option<String>,
        vault_assets: Vec<NativeAssetPair>,
        margin_mm: f64,
        show_header: bool,
        show_footer: bool,
        include_frontmatter: bool,
    ) -> Result<u64, String> {
        blocking(move || {
            let bytes = build_markdown_pdf_bytes(
                &source,
                &title,
                doc_path.as_deref(),
                vault_root.as_deref(),
                &vault_assets,
                margin_mm,
                show_header,
                show_footer,
                include_frontmatter,
            );
            write_bytes_to_file(&out_path, &bytes)
        })
        .await
        .map_err(|err| format!("Background Markdown PDF export failed: {err}"))?
    }

    /// Generates and writes a complete OOXML `.docx` file for Markdown directly to disk on a background OS thread.
    #[allow(clippy::too_many_arguments)]
    pub async fn export_markdown_docx_to_file_async(
        out_path: String,
        source: String,
        title: String,
        doc_path: Option<String>,
        vault_root: Option<String>,
        vault_assets: Vec<NativeAssetPair>,
        margin_mm: f64,
        show_header: bool,
        show_footer: bool,
        include_frontmatter: bool,
    ) -> Result<u64, String> {
        blocking(move || {
            let bytes = build_markdown_docx_bytes(
                &source,
                &title,
                doc_path.as_deref(),
                vault_root.as_deref(),
                &vault_assets,
                margin_mm,
                show_header,
                show_footer,
                include_frontmatter,
            );
            write_bytes_to_file(&out_path, &bytes)
        })
        .await
        .map_err(|err| format!("Background Markdown DOCX export failed: {err}"))?
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::csv::CsvSheet;

    #[test]
    fn renders_valid_csv_docx_xml_and_pdf_streams() {
        let sheet = CsvSheet::new(
            "Name,Amount\n\"A & B\",1200\n\"C < D\",-45.5\n".to_owned(),
            None,
            None,
        );
        let xml = render_csv_docx_document_xml(sheet.data_ref(), "Metrics", 25.0, true, true);
        assert!(xml.contains("<w:tbl>"));
        assert!(xml.contains("A &amp; B"));
        assert!(xml.contains("C &lt; D"));

        let streams = render_csv_pdf_page_streams(sheet.data_ref(), "Metrics", 25.0, true, true);
        assert_eq!(streams.len(), 1);
        assert!(streams[0].contains("(Metrics) Tj"));
        assert!(streams[0].contains("(Page 1 of 1) Tj"));

        let pdf_bytes = build_csv_pdf_bytes(sheet.data_ref(), "Metrics", 25.0, true, true);
        assert!(pdf_bytes.starts_with(b"%PDF-1.4"));
        assert!(pdf_bytes.ends_with(b"%%EOF\n"));

        let docx_bytes = build_csv_docx_bytes(sheet.data_ref(), "Metrics", 25.0, true, true);
        assert_eq!(&docx_bytes[0..4], b"PK\x03\x04");
    }

    #[test]
    fn letters_with_accents_are_written_in_the_encoding_of_the_fonts() {
        let mut out = String::new();
        push_pdf_text(&mut out, "Educação – 5 € (já) → “ok”… 漢");
        assert_eq!(
            out,
            r"Educa\347\343o \226 5 \200 \(j\341\) -> \223ok\224\205 ?"
        );
    }

    #[test]
    fn parallel_csv_pdf_and_docx_produce_valid_binary_outputs() {
        let mut raw = String::from("ID,Region,ARR\n");
        for i in 0..2_500usize {
            raw.push_str(&format!("{i},Europe,${}.00\n", i * 10 + 100));
        }
        let sheet = CsvSheet::new(raw, None, None);
        let pdf = build_csv_pdf_bytes(sheet.data_ref(), "Large.csv", 25.0, true, true);
        assert!(pdf.starts_with(b"%PDF-1.4"));
        assert!(pdf.ends_with(b"%%EOF\n"));
        assert!(pdf.len() > 20_000);

        let docx = build_csv_docx_bytes(sheet.data_ref(), "Large.csv", 25.0, true, true);
        assert_eq!(&docx[0..4], b"PK\x03\x04");
        assert!(docx.len() > 10_000);
    }

    #[test]
    fn renders_markdown_docx_xml_and_pdf_streams_with_links_and_images() {
        let md = "---\ntitle: Welcome\n---\n# Hello **World**\nVisit [Docs](https://example.com) now.\n\n![Arch](arch.png)\n\n| A | B |\n|---|---|\n| 1 | 2 |\n";
        let refs = ExportNative::extract_markdown_image_refs(md.to_owned(), true);
        assert_eq!(refs.len(), 1);
        assert_eq!(refs[0].src, "arch.png");

        let docx = render_markdown_docx_xml_internal(
            md,
            25.0,
            true,
            true,
            true,
            &[NativeDocxImageInput {
                src: "arch.png".to_owned(),
                r_id: "rId4".to_owned(),
                file_name: "image1.png".to_owned(),
                pic_id: 1,
                img_width: 800,
                img_height: 400,
            }],
            4,
        );
        assert!(docx.document_xml.contains("<w:drawing>"));
        assert!(docx.document_xml.contains("<w:tbl>"));
        assert_eq!(docx.hyperlinks.len(), 1);
        assert_eq!(docx.hyperlinks[0].url, "https://example.com");

        let pdf = render_markdown_pdf_streams_internal(
            md,
            "Welcome",
            25.0,
            true,
            true,
            true,
            &[NativePdfImageInput {
                src: "arch.png".to_owned(),
                xobj_name: "Im1".to_owned(),
                img_width: 800,
                img_height: 400,
            }],
        );
        assert_eq!(pdf.len(), 1);
        assert!(pdf[0].contains("/Im1 Do"));
        assert!(pdf[0].contains("(Page 1 of 1) Tj"));
    }

    #[test]
    fn image_and_link_targets_in_any_script() {
        assert!(is_external_link("HTTPS://example.com"));
        assert!(!is_external_link("日本語.md"));

        let dir = std::env::temp_dir().join(format!("commahash-images-{}", std::process::id()));
        let notes = dir.join("notes");
        std::fs::create_dir_all(&notes).unwrap();
        let mut png = vec![0u8; 24];
        png[..4].copy_from_slice(&[0x89, 0x50, 0x4e, 0x47]);
        png[19] = 7;
        png[23] = 5;
        for name in ["日本.png", "my pic (1).png"] {
            std::fs::write(notes.join(name), &png).unwrap();
        }
        // The same name elsewhere in the vault: the one beside the note wins.
        let other = dir.join("日本.png");
        png[19] = 9;
        std::fs::write(&other, &png).unwrap();

        let doc = notes.join("Note.md").to_string_lossy().into_owned();
        let assets = HashMap::from([
            ("日本.png".to_owned(), other.to_string_lossy().into_owned()),
            ("élan.png".to_owned(), other.to_string_lossy().into_owned()),
        ]);
        let width =
            |src: &str| load_raster_image_rust(src, Some(&doc), None, &assets).map(|img| img.width);
        assert_eq!(width("日本.png"), Some(7));
        assert_eq!(width("my%20pic%20%281%29.png"), Some(7));
        assert_eq!(width("Élan.png"), Some(9));
        assert_eq!(width("missing.png"), None);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
