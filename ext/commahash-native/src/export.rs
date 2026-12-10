//! Native Rust OOXML (`.docx`) and PDF 1.4 page-stream generators for large CSV sheets.
//!
//! Reads directly from [`CsvSheet`]'s flat UTF-8 arena with zero intermediate cell allocations,
//! matching the exact visual styling, margins, borders, headers, and footers of the TSX exporters.

use std::fmt::Write as _;

use crate::csv::CsvSheet;

const A4_WIDTH: f64 = 595.28;
const A4_HEIGHT: f64 = 841.89;

const TBL_BORDERS_XML: &str = r#"<w:tblBorders><w:top w:val="single" w:sz="4" w:space="0" w:color="D4D9E2"/><w:bottom w:val="single" w:sz="4" w:space="0" w:color="D4D9E2"/><w:left w:val="single" w:sz="4" w:space="0" w:color="D4D9E2"/><w:right w:val="single" w:sz="4" w:space="0" w:color="D4D9E2"/><w:insideH w:val="single" w:sz="4" w:space="0" w:color="E2E5EC"/><w:insideV w:val="single" w:sz="4" w:space="0" w:color="E2E5EC"/></w:tblBorders>"#;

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

/// Renders a complete OOXML `word/document.xml` for `sheet` in a single pre-sized buffer.
#[must_use]
pub fn render_csv_docx_document_xml(
    sheet: &CsvSheet,
    title: &str,
    margin_mm: f64,
    show_header: bool,
    show_footer: bool,
) -> String {
    let headers = sheet.headers_slice();
    let cols = sheet.columns_slice();
    let col_count = headers.len().max(1);
    let row_count = sheet.row_count_usize();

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

    for r in 0..row_count {
        out.push_str("<w:tr>");
        for (c, cell_open) in body_cell_open.iter().enumerate() {
            out.push_str(cell_open);
            let cell = sheet.cell_str(r, c);
            if !cell.is_empty() {
                push_xml_escaped(&mut out, cell);
            }
            out.push_str(cell_close);
        }
        out.push_str("</w:tr>");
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

/* ── Native PDF 1.4 Page-Stream Renderer for CSV Sheets ── */

fn helv_width_unit(byte: u8) -> f64 {
    match byte {
        b'i' | b'l' | b'I' | b'1' | b'.' | b',' | b':' | b';' | b'!' | b'|' | b'\'' | b'`'
        | b' ' => 0.28,
        b'f' | b'j' | b'r' | b't' | b'(' | b')' | b'-' | b'[' | b']' => 0.35,
        b'm' | b'w' | b'M' | b'W' | b'@' | b'#' | b'%' | b'&' => 0.82,
        b'A'..=b'Z' => 0.66,
        _ => 0.54,
    }
}

fn measure_helv_width(text: &str, bold: bool, size: f64) -> f64 {
    if text.is_empty() {
        return 0.0;
    }
    let scale = if bold { size * 1.05 } else { size };
    let mut units = 0.0f64;
    for ch in text.chars() {
        let u = if ch.is_ascii() {
            helv_width_unit(ch as u8)
        } else {
            0.54
        };
        units += u;
    }
    units * scale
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
            '\u{2018}' | '\u{2019}' => out.push('\''),
            '\u{201C}' | '\u{201D}' => out.push('"'),
            '\u{2014}' => out.push_str(" -- "),
            '\u{2013}' => out.push('-'),
            '\u{2026}' => out.push_str("..."),
            '\u{2022}' => out.push('*'),
            '\u{00B7}' => out.push_str(" | "),
            '\u{2611}' => out.push_str("[x]"),
            '\u{2610}' => out.push_str("[ ]"),
            '\u{2713}' => out.push('v'),
            '\u{00A0}'..='\u{00FF}' => out.push(ch),
            _ => out.push('?'),
        }
    }
}

fn clip_to_chars(s: &str, max_chars: usize) -> std::borrow::Cow<'_, str> {
    if s.len() <= max_chars {
        return std::borrow::Cow::Borrowed(s);
    }
    let count = s.chars().count();
    if count <= max_chars {
        return std::borrow::Cow::Borrowed(s);
    }
    let keep = max_chars.saturating_sub(1);
    let mut clipped: String = s.chars().take(keep).collect();
    clipped.push_str("...");
    std::borrow::Cow::Owned(clipped)
}

/// Renders PDF 1.4 A4 content streams for a CSV sheet directly from [`CsvSheet`]'s arena.
#[must_use]
pub fn render_csv_pdf_page_streams(
    sheet: &CsvSheet,
    title: &str,
    margin_mm: f64,
    show_header: bool,
    show_footer: bool,
) -> Vec<String> {
    let margin_pt = (margin_mm / 25.4) * 72.0;
    let content_width = A4_WIDTH - margin_pt * 2.0;
    let top_y = A4_HEIGHT - margin_pt - if show_header { 26.0 } else { 4.0 };
    let bottom_y = margin_pt + if show_footer { 28.0 } else { 8.0 };

    let headers = sheet.headers_slice();
    let cols = sheet.columns_slice();
    let col_count = headers.len().max(1);
    let row_count = sheet.row_count_usize();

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

    // Title heading (H1 matching pdfExporter.ts)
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
                let tw = measure_helv_width(&clipped, true, font_size);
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
            let val = sheet.cell_str(r_idx, c);
            if val.is_empty() {
                continue;
            }
            let clipped = clip_to_chars(val, max_chars);
            let tx = if col_right[c] {
                let tw = measure_helv_width(&clipped, false, font_size);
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

    // Stamp running header & footer across all pages
    let total_pages = pages.len();
    let header_y = A4_HEIGHT - margin_pt - 8.0;
    let header_stream = if show_header {
        let mut s = String::with_capacity(256);
        let _ = write!(
            s,
            "BT\n/F1 8.5 Tf\n0.35 0.38 0.45 rg\n1 0 0 1 {margin_str} {} Tm\n(",
            fmt_num(header_y)
        );
        push_pdf_text(&mut s, title);
        let _ = write!(
            s,
            ") Tj\nET\nq\n0.5 w\n0.86 0.88 0.91 RG\n{margin_str} {} m {} {} l S\nQ\n",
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
            "q\n0.5 w\n0.86 0.88 0.91 RG\n{margin_str} {} m {} {} l S\nQ\nBT\n/F1 8.5 Tf\n0.35 0.38 0.45 rg\n1 0 0 1 {margin_str} {footer_y_str} Tm\n(CommaHash) Tj\n",
            fmt_num(footer_y + 13.0),
            fmt_num(A4_WIDTH - margin_pt),
            fmt_num(footer_y + 13.0)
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
            let lw = measure_helv_width(&label, false, 8.5);
            stream.push_str(fp);
            let _ = write!(
                stream,
                "1 0 0 1 {} {footer_y_str} Tm\n({label}) Tj\nET\n",
                fmt_num(A4_WIDTH - margin_pt - lw)
            );
        }
    }

    pages
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_valid_csv_docx_xml_and_pdf_streams() {
        let sheet = CsvSheet::new(
            "Name,Amount\n\"A & B\",1200\n\"C < D\",-45.5\n".to_owned(),
            None,
            None,
        );
        let xml = render_csv_docx_document_xml(&sheet, "Metrics", 25.0, true, true);
        assert!(xml.contains("<w:tbl>"));
        assert!(xml.contains("A &amp; B"));
        assert!(xml.contains("C &lt; D"));

        let streams = render_csv_pdf_page_streams(&sheet, "Metrics", 25.0, true, true);
        assert_eq!(streams.len(), 1);
        assert!(streams[0].contains("(Metrics) Tj"));
        assert!(streams[0].contains("(Page 1 of 1) Tj"));
    }
}
