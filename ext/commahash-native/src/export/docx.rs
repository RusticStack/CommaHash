//! Writes notes and tables as Word documents.

use std::fmt::Write as _;
use std::io::{Cursor, Write as _};

use zip::result::ZipResult;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

use super::{Images, Paper, is_external_link, prop_text};
use crate::csv::CsvData;
use crate::markdown::{Align, Block, BlockKind, ListItem, Marker, Note, Run, image_label};
use crate::word::media::Picture;
use crate::word::pdf::on_all;

/// The size of an A4 page in twentieths of a point.
const A4: (i64, i64) = (11906, 16838);

fn margin_twips(paper: Paper<'_>) -> i64 {
    (paper.margin() * 20.0).round() as i64
}

/// The width between the margins.
fn text_width(paper: Paper<'_>) -> i64 {
    A4.0 - margin_twips(paper) * 2
}

/// The color behind a callout, and the one of its title and edge.
fn callout_colors(tone: &str) -> (&'static str, &'static str) {
    match tone {
        "tip" => ("ECF8F6", "0D7A6F"),
        "success" => ("EDF8F0", "1A7F37"),
        "warning" => ("FDF6E7", "9A6700"),
        "danger" => ("FDF0F0", "C82829"),
        "example" => ("F5F0FC", "6E40C9"),
        "quote" => ("F3F5F8", "596273"),
        _ => ("EFF5FC", "1D63B8"),
    }
}

/* ── Text ── */

/// Writes text into XML, without the characters XML cannot hold.
fn push_escaped(out: &mut String, text: &str) {
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            '\t' | '\n' | '\r' => out.push(c),
            '\0'..='\u{1F}' | '\u{FFFE}' | '\u{FFFF}' => {}
            _ => out.push(c),
        }
    }
}

/// Writes the text of a run. A line break in it stays one.
fn push_text(out: &mut String, text: &str) {
    for (at, line) in text.split('\n').enumerate() {
        if at > 0 {
            out.push_str("<w:br/>");
        }
        out.push_str(r#"<w:t xml:space="preserve">"#);
        push_escaped(out, line);
        out.push_str("</w:t>");
    }
}

/// How text looks before its own marks.
#[derive(Clone, Copy, Default)]
struct Look {
    bold: bool,
    italic: bool,
    color: Option<&'static str>,
    /// In half points.
    size: Option<u32>,
}

/// The document while it is written.
struct Writer<'a> {
    out: String,
    paper: Paper<'a>,
    images: &'a Images,
    /// The addresses that text links to.
    links: Vec<String>,
}

/// The numbers of the relations: 1 to 3 are the styles, the header and the footer, then the pictures and links.
fn picture_id(at: usize) -> usize {
    at + 4
}

impl Writer<'_> {
    fn run(&mut self, text: &str, run: &Run, look: Look) {
        let mut marks = String::new();
        if run.code {
            marks.push_str(r#"<w:rFonts w:ascii="Consolas" w:hAnsi="Consolas"/>"#);
        }
        if run.bold || look.bold {
            marks.push_str("<w:b/>");
        }
        if run.italic || look.italic {
            marks.push_str("<w:i/>");
        }
        if run.strike {
            marks.push_str("<w:strike/>");
        }
        if let Some(color) = run.link.as_ref().map(|_| "1D4ED8").or(look.color) {
            let _ = write!(marks, r#"<w:color w:val="{color}"/>"#);
        }
        if let Some(size) = look.size.or_else(|| run.code.then_some(19)) {
            let _ = write!(marks, r#"<w:sz w:val="{size}"/>"#);
        }
        let address = run.link.as_ref().filter(|link| is_external_link(link));
        if address.is_some() {
            marks.push_str(r#"<w:u w:val="single"/>"#);
        }
        if run.highlight || run.code {
            let fill = if run.highlight { "FEF08A" } else { "F1F5F9" };
            let _ = write!(
                marks,
                r#"<w:shd w:val="clear" w:color="auto" w:fill="{fill}"/>"#
            );
        }
        if let Some(address) = address {
            let id = picture_id(self.images.pictures.len() + self.links.len());
            self.links.push(address.clone());
            let _ = write!(self.out, r#"<w:hyperlink r:id="rId{id}">"#);
        }
        self.out.push_str("<w:r>");
        if !marks.is_empty() {
            let _ = write!(self.out, "<w:rPr>{marks}</w:rPr>");
        }
        push_text(&mut self.out, text);
        self.out.push_str("</w:r>");
        if address.is_some() {
            self.out.push_str("</w:hyperlink>");
        }
    }

    fn runs(&mut self, runs: &[Run], look: Look) {
        for run in runs {
            self.run(&run.text, run, look);
        }
    }

    fn plain(&mut self, text: &str, look: Look) {
        self.run(text, &Run::default(), look);
    }

    fn paragraph(&mut self, properties: &str, content: impl FnOnce(&mut Self)) {
        let _ = write!(self.out, "<w:p><w:pPr>{properties}</w:pPr>");
        content(self);
        self.out.push_str("</w:p>\n");
    }

    /// The lines of a quote or a callout, one under the other in the same frame.
    fn items(&mut self, items: &[ListItem], look: Look) {
        for (at, item) in items.iter().enumerate() {
            if at > 0 {
                self.out.push_str("<w:r><w:br/></w:r>");
            }
            let mark = mark_of(item);
            if item.depth > 0 {
                let indent = "    ".repeat(item.depth - 1);
                self.plain(&format!("{indent}{mark}"), look);
            }
            self.runs(&item.runs, look);
        }
    }

    fn table(&mut self, head: &[Vec<Run>], rows: &[&[Vec<Run>]], aligns: &[Align]) {
        let aligns = aligns.iter().map(|align| match align {
            Align::Left => "left",
            Align::Center => "center",
            Align::Right => "right",
        });
        let columns = Columns::even(self.paper, &aligns.collect::<Vec<_>>());
        columns.open(&mut self.out);
        for (at, row) in std::iter::once(&head).chain(rows).enumerate() {
            let is_head = at == 0;
            let look = Look {
                bold: is_head,
                size: Some(19),
                ..Look::default()
            };
            self.out.push_str(row_start(is_head));
            for (open, cell) in columns.cells(is_head).iter().zip(*row) {
                self.out.push_str(open);
                self.runs(cell, look);
                self.out.push_str("</w:p></w:tc>");
            }
            self.out.push_str("</w:tr>");
        }
        self.out.push_str(TABLE_END);
    }

    fn block(&mut self, block: &Block) {
        const PLAIN: Look = Look {
            bold: false,
            italic: false,
            color: None,
            size: None,
        };
        match &block.kind {
            BlockKind::Properties(props) => {
                let cell = |text: &str| {
                    vec![Run {
                        text: text.to_owned(),
                        ..Run::default()
                    }]
                };
                let rows = props
                    .iter()
                    .map(|prop| [cell(&prop.key), cell(&prop_text(prop))]);
                let rows: Vec<[Vec<Run>; 2]> = rows.collect();
                let rows: Vec<&[Vec<Run>]> = rows.iter().map(<[_; 2]>::as_slice).collect();
                self.table(&[cell("Property"), cell("Value")], &rows, &[Align::Left; 2]);
            }
            BlockKind::Heading { level, runs } => {
                let style = format!(r#"<w:pStyle w:val="Heading{level}"/>"#);
                self.paragraph(&style, |w| w.runs(runs, PLAIN));
            }
            BlockKind::Paragraph(runs) => {
                let space =
                    r#"<w:spacing w:before="0" w:after="140" w:line="276" w:lineRule="auto"/>"#;
                self.paragraph(space, |w| w.runs(runs, PLAIN));
            }
            BlockKind::Quote(items) => {
                let frame = r#"<w:pBdr><w:left w:val="single" w:sz="18" w:space="12" w:color="1D4ED8"/></w:pBdr><w:shd w:val="clear" w:color="auto" w:fill="F8F9FB"/><w:spacing w:before="80" w:after="140"/><w:ind w:left="360"/>"#;
                let look = Look {
                    italic: true,
                    color: Some("596273"),
                    ..PLAIN
                };
                self.paragraph(frame, |w| w.items(items, look));
            }
            BlockKind::Callout { tone, title, body } => {
                let (fill, accent) = callout_colors(tone);
                let frame = format!(
                    r#"<w:pBdr><w:top w:val="single" w:sz="4" w:space="6" w:color="E2E5EC"/><w:left w:val="single" w:sz="24" w:space="12" w:color="{accent}"/><w:bottom w:val="single" w:sz="4" w:space="6" w:color="E2E5EC"/><w:right w:val="single" w:sz="4" w:space="8" w:color="E2E5EC"/></w:pBdr><w:shd w:val="clear" w:color="auto" w:fill="{fill}"/><w:spacing w:before="100" w:after="140"/><w:ind w:left="200" w:right="120"/>"#
                );
                let look = Look {
                    bold: true,
                    color: Some(accent),
                    ..PLAIN
                };
                self.paragraph(&frame, |w| {
                    w.runs(title, look);
                    if !body.is_empty() {
                        w.out.push_str("<w:r><w:br/></w:r>");
                        w.items(body, PLAIN);
                    }
                });
            }
            BlockKind::Code { lines, .. } => {
                let frame = r#"<w:pBdr><w:top w:val="single" w:sz="4" w:space="6" w:color="E2E5EC"/><w:left w:val="single" w:sz="4" w:space="8" w:color="E2E5EC"/><w:bottom w:val="single" w:sz="4" w:space="6" w:color="E2E5EC"/><w:right w:val="single" w:sz="4" w:space="8" w:color="E2E5EC"/></w:pBdr><w:shd w:val="clear" w:color="auto" w:fill="F6F8FA"/><w:spacing w:before="80" w:after="140" w:line="240" w:lineRule="auto"/>"#;
                self.paragraph(frame, |w| {
                    w.out.push_str(r#"<w:r><w:rPr><w:rFonts w:ascii="Consolas" w:hAnsi="Consolas"/><w:color w:val="16191F"/><w:sz w:val="18"/></w:rPr>"#);
                    for (at, (_, line)) in lines.iter().enumerate() {
                        if at > 0 {
                            w.out.push_str("<w:br/>");
                        }
                        push_text(&mut w.out, line);
                    }
                    w.out.push_str("</w:r>");
                });
            }
            BlockKind::List(items) => {
                for item in items {
                    let left = 360 + item.depth.saturating_sub(1) * 320;
                    let mark = mark_of(item);
                    let hanging = if mark.is_empty() {
                        ""
                    } else {
                        r#" w:hanging="240""#
                    };
                    let place = format!(
                        r#"<w:spacing w:before="0" w:after="80"/><w:ind w:left="{left}"{hanging}/>"#
                    );
                    self.paragraph(&place, |w| {
                        if !mark.is_empty() {
                            w.plain(&mark, PLAIN);
                        }
                        w.runs(&item.runs, PLAIN);
                    });
                }
            }
            BlockKind::Table { head, rows, aligns } => {
                let rows: Vec<&[Vec<Run>]> = rows.iter().map(|row| row.cells.as_slice()).collect();
                self.table(head, &rows, aligns);
            }
            BlockKind::Image { src, alt, width } => self.image(src, alt, *width),
            BlockKind::Rule => {
                let line = r#"<w:pBdr><w:bottom w:val="single" w:sz="6" w:space="1" w:color="D4D9E2"/></w:pBdr><w:spacing w:before="80" w:after="160"/>"#;
                self.paragraph(line, |_| {});
            }
            BlockKind::PageBreak => {}
        }
    }

    fn image(&mut self, src: &str, alt: &str, width: Option<u32>) {
        let images = self.images;
        let Some(&at) = images.by_src.get(src) else {
            let look = Look {
                italic: true,
                color: Some("596273"),
                ..Look::default()
            };
            return self.paragraph("", |w| w.plain(&image_label(alt, src), look));
        };
        let picture = &images.pictures[at];
        let (across, down) = (f64::from(picture.width), f64::from(picture.height));
        let most = text_width(self.paper) as f64 / 20.0;
        // A little less than the page is high, for the space around it.
        let most_down = (A4.1 - margin_twips(self.paper) * 2) as f64 / 20.0 - 20.0;
        let wide = width.map_or(across * 0.75, f64::from);
        let wide = wide.min(most).min(most_down * across / down);
        let units = |points: f64| (points * 12700.0).round() as i64;
        let (cx, cy) = (units(wide), units(wide * down / across));
        let file = file_name(at, picture);
        let name = if alt.is_empty() { &file } else { alt };
        let (id, relation) = (at + 1, picture_id(at));
        self.paragraph(r#"<w:spacing w:before="80" w:after="120"/>"#, |w| {
            let _ = write!(
                w.out,
                r#"<w:r><w:drawing><wp:inline distT="0" distB="0" distL="0" distR="0" xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing"><wp:extent cx="{cx}" cy="{cy}"/><wp:docPr id="{id}" name=""#
            );
            push_escaped(&mut w.out, name);
            let _ = write!(
                w.out,
                r#""/><a:graphic xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/picture"><pic:pic xmlns:pic="http://schemas.openxmlformats.org/drawingml/2006/picture"><pic:nvPicPr><pic:cNvPr id="{id}" name="{file}"/><pic:cNvPicPr/></pic:nvPicPr><pic:blipFill><a:blip r:embed="rId{relation}"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill><pic:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="{cx}" cy="{cy}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></pic:spPr></pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing></w:r>"#
            );
        });
    }
}

/// What stands before an item, with the blank after it.
fn mark_of(item: &ListItem) -> String {
    match item.marker {
        Marker::Bullet => "• ".to_owned(),
        Marker::Number(number) => format!("{number}. "),
        Marker::Task(true) => "☑ ".to_owned(),
        Marker::Task(false) => "☐ ".to_owned(),
        Marker::None => String::new(),
    }
}

fn file_name(at: usize, picture: &Picture) -> String {
    format!("image{}.{}", at + 1, picture.kind.extension())
}

/* ── Tables ── */

const TABLE_END: &str =
    r#"</w:tbl><w:p><w:pPr><w:spacing w:before="0" w:after="120"/></w:pPr></w:p>"#;

fn row_start(is_head: bool) -> &'static str {
    if is_head {
        "<w:tr><w:trPr><w:tblHeader/></w:trPr>"
    } else {
        "<w:tr>"
    }
}

/// The columns of a table.
struct Columns {
    widths: Vec<i64>,
    table_width: i64,
    /// What the cells of the head and of the other rows start with.
    head: Vec<String>,
    body: Vec<String>,
}

impl Columns {
    /// Columns that are all as wide as each other.
    fn even(paper: Paper<'_>, aligns: &[&str]) -> Self {
        let width = text_width(paper) / aligns.len().max(1) as i64;
        Self::new(paper, aligns, vec![width.max(800); aligns.len()])
    }

    fn new(paper: Paper<'_>, aligns: &[&str], widths: Vec<i64>) -> Self {
        let cell = |(align, width): (&&str, &i64), shade: &str| {
            format!(
                r#"<w:tc><w:tcPr><w:tcW w:w="{width}" w:type="dxa"/>{shade}<w:tcMar><w:top w:w="90" w:type="dxa"/><w:left w:w="120" w:type="dxa"/><w:bottom w:w="90" w:type="dxa"/><w:right w:w="120" w:type="dxa"/></w:tcMar></w:tcPr><w:p><w:pPr><w:spacing w:before="0" w:after="0"/><w:jc w:val="{align}"/></w:pPr>"#
            )
        };
        let shade = r#"<w:shd w:val="clear" w:color="auto" w:fill="F4F6F9"/>"#;
        let cells = |shade: &str| {
            let columns = aligns.iter().zip(&widths);
            columns.map(|column| cell(column, shade)).collect()
        };
        Self {
            table_width: text_width(paper),
            head: cells(shade),
            body: cells(""),
            widths,
        }
    }

    fn cells(&self, is_head: bool) -> &[String] {
        if is_head { &self.head } else { &self.body }
    }

    fn open(&self, out: &mut String) {
        let _ = write!(
            out,
            r#"<w:tbl><w:tblPr><w:tblW w:w="{}" w:type="dxa"/><w:tblBorders><w:top w:val="single" w:sz="4" w:space="0" w:color="D4D9E2"/><w:left w:val="single" w:sz="4" w:space="0" w:color="D4D9E2"/><w:bottom w:val="single" w:sz="4" w:space="0" w:color="D4D9E2"/><w:right w:val="single" w:sz="4" w:space="0" w:color="D4D9E2"/><w:insideH w:val="single" w:sz="4" w:space="0" w:color="E2E5EC"/><w:insideV w:val="single" w:sz="4" w:space="0" w:color="E2E5EC"/></w:tblBorders></w:tblPr><w:tblGrid>"#,
            self.table_width
        );
        for width in &self.widths {
            let _ = write!(out, r#"<w:gridCol w:w="{width}"/>"#);
        }
        out.push_str("</w:tblGrid>");
    }
}

/* ── The parts of the file ── */

fn open_document() -> String {
    r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
<w:body>
"#
    .to_owned()
}

fn close_document(out: &mut String, paper: Paper<'_>) {
    out.push_str("<w:sectPr>");
    if paper.header {
        out.push_str(r#"<w:headerReference w:type="default" r:id="rId2"/>"#);
    }
    if paper.footer {
        out.push_str(r#"<w:footerReference w:type="default" r:id="rId3"/>"#);
    }
    let margin = margin_twips(paper);
    let _ = write!(
        out,
        r#"<w:pgSz w:w="{}" w:h="{}"/><w:pgMar w:top="{margin}" w:right="{margin}" w:bottom="{margin}" w:left="{margin}" w:header="708" w:footer="708" w:gutter="0"/></w:sectPr></w:body></w:document>"#,
        A4.0, A4.1
    );
}

pub(super) fn write_note(note: &Note<'_>, paper: Paper<'_>, images: &Images) -> ZipResult<Vec<u8>> {
    let mut writer = Writer {
        out: open_document(),
        paper,
        images,
        links: Vec::new(),
    };
    let mut breaks = false;
    for (at, block) in note.blocks.iter().enumerate() {
        if block.kind == BlockKind::PageBreak {
            // One with nothing before or after it makes no empty page.
            breaks = at > 0;
            continue;
        }
        if std::mem::take(&mut breaks) {
            writer
                .out
                .push_str(r#"<w:p><w:r><w:br w:type="page"/></w:r></w:p>"#);
        }
        writer.block(block);
    }
    close_document(&mut writer.out, paper);
    archive(paper, &writer.out, &writer.links, &images.pictures)
}

/// How many rows of a table are written at a time.
const ROWS_AT_ONCE: usize = 512;

pub(crate) fn write_csv(data: &CsvData, paper: Paper<'_>) -> ZipResult<Vec<u8>> {
    let is_number = data.columns_slice().iter().map(|column| column.is_numeric);
    let aligns = is_number.map(|is_number| if is_number { "right" } else { "left" });
    let (_, widths) = super::pdf::table_columns(data, paper);
    let widths = widths.iter().map(|width| (width * 20.0) as i64).collect();
    let columns = Columns::new(paper, &aligns.collect::<Vec<_>>(), widths);
    let cell = |out: &mut String, open: &str, bold: &str, text: &str| {
        let _ = write!(out, r#"{open}<w:r><w:rPr>{bold}<w:sz w:val="19"/></w:rPr>"#);
        push_text(out, text);
        out.push_str("</w:r></w:p></w:tc>");
    };

    let mut out = open_document();
    out.push_str(r#"<w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:r>"#);
    push_text(&mut out, paper.title);
    out.push_str("</w:r></w:p>");
    columns.open(&mut out);
    out.push_str(row_start(true));
    for (open, title) in columns.cells(true).iter().zip(data.headers_slice()) {
        cell(&mut out, open, "<w:b/>", title);
    }
    out.push_str("</w:tr>");
    let count = data.row_count_usize();
    let starts: Vec<usize> = (0..count).step_by(ROWS_AT_ONCE).collect();
    let parts = on_all(&starts, |_, start| {
        let mut out = String::new();
        for row in *start..(start + ROWS_AT_ONCE).min(count) {
            out.push_str(row_start(false));
            for (column, open) in columns.cells(false).iter().enumerate() {
                cell(&mut out, open, "", data.cell_str(row, column));
            }
            out.push_str("</w:tr>");
        }
        out
    });
    out.extend(parts);
    out.push_str(TABLE_END);
    close_document(&mut out, paper);
    archive(paper, &out, &[], &[])
}

const STYLES: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:styles xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:docDefaults>
    <w:rPrDefault>
      <w:rPr>
        <w:rFonts w:ascii="Segoe UI" w:hAnsi="Segoe UI" w:cs="Segoe UI"/>
        <w:color w:val="16191F"/>
        <w:sz w:val="21"/>
      </w:rPr>
    </w:rPrDefault>
  </w:docDefaults>
  <w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/></w:style>
  <w:style w:type="paragraph" w:styleId="Heading1"><w:name w:val="heading 1"/><w:pPr><w:keepNext/><w:spacing w:before="240" w:after="120"/></w:pPr><w:rPr><w:b/><w:color w:val="16191F"/><w:sz w:val="36"/></w:rPr></w:style>
  <w:style w:type="paragraph" w:styleId="Heading2"><w:name w:val="heading 2"/><w:pPr><w:keepNext/><w:spacing w:before="220" w:after="100"/></w:pPr><w:rPr><w:b/><w:color w:val="16191F"/><w:sz w:val="28"/></w:rPr></w:style>
  <w:style w:type="paragraph" w:styleId="Heading3"><w:name w:val="heading 3"/><w:pPr><w:keepNext/><w:spacing w:before="180" w:after="80"/></w:pPr><w:rPr><w:b/><w:color w:val="1D4ED8"/><w:sz w:val="24"/></w:rPr></w:style>
  <w:style w:type="paragraph" w:styleId="Heading4"><w:name w:val="heading 4"/><w:pPr><w:spacing w:before="140" w:after="60"/></w:pPr><w:rPr><w:b/><w:color w:val="16191F"/><w:sz w:val="22"/></w:rPr></w:style>
  <w:style w:type="paragraph" w:styleId="Heading5"><w:name w:val="heading 5"/><w:rPr><w:b/><w:sz w:val="21"/></w:rPr></w:style>
  <w:style w:type="paragraph" w:styleId="Heading6"><w:name w:val="heading 6"/><w:rPr><w:b/><w:color w:val="596273"/><w:sz w:val="20"/></w:rPr></w:style>
</w:styles>"#;

const FOOTER: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:ftr xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:p><w:pPr><w:pBdr><w:top w:val="single" w:sz="4" w:space="4" w:color="E2E5EC"/></w:pBdr><w:jc w:val="right"/></w:pPr><w:r><w:rPr><w:color w:val="596273"/><w:sz w:val="17"/></w:rPr><w:t xml:space="preserve">CommaHash · Page </w:t></w:r><w:r><w:rPr><w:color w:val="596273"/><w:sz w:val="17"/></w:rPr><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve"> PAGE </w:instrText></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r><w:r><w:rPr><w:color w:val="596273"/><w:sz w:val="17"/></w:rPr><w:t xml:space="preserve"> of </w:t></w:r><w:r><w:rPr><w:color w:val="596273"/><w:sz w:val="17"/></w:rPr><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve"> NUMPAGES </w:instrText></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r></w:p>
</w:ftr>"#;

const ROOT_RELATIONS: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/>
</Relationships>"#;

const RELATIONS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const CONTENT: &str = "application/vnd.openxmlformats-officedocument.wordprocessingml";

/// Puts the file together: the document, the parts it names, and how they belong together.
fn archive(
    paper: Paper<'_>,
    document: &str,
    links: &[String],
    pictures: &[Picture],
) -> ZipResult<Vec<u8>> {
    let mut header = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:hdr xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:p><w:pPr><w:pBdr><w:bottom w:val="single" w:sz="4" w:space="4" w:color="E2E5EC"/></w:pBdr><w:jc w:val="left"/></w:pPr><w:r><w:rPr><w:color w:val="596273"/><w:sz w:val="17"/></w:rPr>"#
        .to_owned();
    push_text(&mut header, paper.title);
    header.push_str("</w:r></w:p>\n</w:hdr>");

    // Each part with its relation's number and its kind.
    let mut parts = vec![(1, "styles", "styles.xml", STYLES)];
    if paper.header {
        parts.push((2, "header", "header1.xml", &header));
    }
    if paper.footer {
        parts.push((3, "footer", "footer1.xml", FOOTER));
    }
    let mut relations = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">"#
        .to_owned();
    let mut types = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
<Default Extension="xml" ContentType="application/xml"/>
<Override PartName="/word/document.xml" ContentType="{CONTENT}.document.main+xml"/>"#
    );
    for (id, kind, name, _) in &parts {
        let _ = write!(
            relations,
            r#"<Relationship Id="rId{id}" Type="{RELATIONS}/{kind}" Target="{name}"/>"#
        );
        let _ = write!(
            types,
            r#"<Override PartName="/word/{name}" ContentType="{CONTENT}.{kind}+xml"/>"#
        );
    }
    for (at, picture) in pictures.iter().enumerate() {
        let (id, file) = (picture_id(at), file_name(at, picture));
        let _ = write!(
            relations,
            r#"<Relationship Id="rId{id}" Type="{RELATIONS}/image" Target="media/{file}"/>"#
        );
        let _ = write!(
            types,
            r#"<Override PartName="/word/media/{file}" ContentType="{}"/>"#,
            picture.kind.mime()
        );
    }
    for (at, link) in links.iter().enumerate() {
        let id = picture_id(pictures.len() + at);
        let _ = write!(
            relations,
            r#"<Relationship Id="rId{id}" Type="{RELATIONS}/hyperlink" TargetMode="External" Target=""#
        );
        push_escaped(&mut relations, link);
        relations.push_str("\"/>");
    }
    relations.push_str("</Relationships>");
    types.push_str("</Types>");

    let packed = SimpleFileOptions::default().compression_level(Some(1));
    let stored = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    let mut add = |name: &str, data: &[u8], options| {
        zip.start_file(name, options)?;
        zip.write_all(data)?;
        ZipResult::Ok(())
    };
    add("[Content_Types].xml", types.as_bytes(), packed)?;
    add("_rels/.rels", ROOT_RELATIONS.as_bytes(), packed)?;
    add("word/document.xml", document.as_bytes(), packed)?;
    add("word/_rels/document.xml.rels", relations.as_bytes(), packed)?;
    for (_, _, name, text) in parts {
        add(&format!("word/{name}"), text.as_bytes(), packed)?;
    }
    for (at, picture) in pictures.iter().enumerate() {
        let name = format!("word/media/{}", file_name(at, picture));
        add(&name, &picture.bytes, stored)?;
    }
    Ok(zip.finish()?.into_inner())
}
