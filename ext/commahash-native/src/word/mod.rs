//! Opens, edits and saves Word documents (`.docx`).
//!
//! The opened package is kept as it is. The editor gets the text as JSON in which every paragraph and table
//! carries the number of the original it came from (`src`). Saving copies what did not change byte for byte and
//! writes only the rest new, so whatever the editor cannot show stays in the file.

pub(crate) mod bidi;
mod blank;
pub(crate) mod fonts;
mod inline;
mod layout;
pub(crate) mod media;
mod model;
mod package;
mod page;
pub(crate) mod pdf;
mod read;
mod styles;
#[cfg(test)]
mod tests;
mod write;
mod xml;

use std::fs;
use std::sync::Arc;

use nsh_core::prelude::*;
use serde_json::Value;

use crate::export::write_bytes_to_file;
use inline::Seen;
use media::Pictures;
use model::{Align, from_json, plain_text, points, twips};
pub use page::NativeWordPage;
use read::Document;
use styles::{Line, ParaProps, RunProps, StyleKind};
use write::{Changes, Saver};

/// The largest file that is opened.
const MAX_FILE: u64 = 512 * 1024 * 1024;

/// How a style of a Word document looks, with everything it is based on added up. Lengths are in points.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct NativeWordStyle {
    /// The id paragraphs name it by (`styleId`); empty for text without a style.
    pub id: String,
    /// Its name for people (`heading 1`, `List Paragraph`).
    pub name: String,
    /// `"default"` for text without a style, `"paragraph"`, `"character"` or `"table"`. A table's says how
    /// text without a style is set in its cells.
    pub kind: String,
    /// 1 to 6 for a heading, else 0.
    pub heading_level: u32,
    /// Whether Word shows it in its gallery of styles.
    pub quick_style: bool,
    /// Font name.
    pub font_family: String,
    /// Font size in points.
    pub font_size_pt: f64,
    /// Text color as `#rrggbb`; `None` for the page's own.
    pub color: Option<String>,
    /// Whether text is bold.
    pub bold: bool,
    /// Whether text is italic.
    pub italic: bool,
    /// Whether text is underlined.
    pub underline: bool,
    /// `"left"`, `"center"`, `"right"` or `"justify"`.
    pub text_align: String,
    /// Space above a paragraph.
    pub space_before: f64,
    /// Space below a paragraph.
    pub space_after: f64,
    /// Whether paragraphs of this style that follow each other have no space between them.
    pub contextual_spacing: bool,
    /// Height of a line as a multiple of the font's own.
    pub line_height: f64,
    /// How far paragraphs are set in from the left.
    pub indent_left: f64,
    /// How much further the first line is set in; negative when it hangs out.
    pub indent_first: f64,
}

/// An opened Word document. It keeps the file it came from, so saving loses nothing the editor does not show.
#[class]
pub struct WordDocument {
    doc: Arc<Document>,
    pictures: Arc<Pictures>,
    /// The page the file has.
    page: NativeWordPage,
}

/// Everything needed to write the document, apart from the native object.
struct Job {
    doc: Arc<Document>,
    pictures: Arc<Pictures>,
    page: NativeWordPage,
}

impl Job {
    /// The document with the editor's text in it.
    fn docx(&self, json: &str) -> Result<Vec<u8>, String> {
        let blocks = from_json(json)?;
        let width = twips(self.page.width_pt - self.page.margin_left - self.page.margin_right);
        let mut saver = Saver::new(&self.doc, &self.pictures, width);
        let main = saver.body(&blocks)?;
        let mut changes = Changes::default();
        let main = saver.page(&self.page, main, &mut changes)?;
        if let Some(main) = main {
            changes.set(&self.doc.main.name, write::bind(&main)?);
        }
        let parts = saver.parts(changes)?;
        self.doc.package.save(&parts)
    }

    /// The same as a PDF: what Word would show of the saved file.
    fn pdf(&self, json: &str) -> Result<Vec<u8>, String> {
        pdf::write(&Document::open(self.docx(json)?)?)
    }
}

/// The text of a document, a line for each paragraph. Search reads files with it.
pub(crate) fn text_of_file(path: &str) -> Result<String, String> {
    Ok(WordDocument::from_file(path)?.plain_text())
}

impl WordDocument {
    fn from_bytes(bytes: Vec<u8>) -> Result<Self, String> {
        let doc = Document::open(bytes)?;
        let page = doc.page()?;
        Ok(Self {
            doc: Arc::new(doc),
            pictures: Arc::default(),
            page,
        })
    }

    fn create() -> Result<Self, String> {
        Self::from_bytes(blank::document()?)
    }

    fn from_file(path: &str) -> Result<Self, String> {
        let unreadable = |err| format!("The document cannot be read: {err}");
        if fs::metadata(path).map_err(unreadable)?.len() > MAX_FILE {
            return Err("The document is too large to open".to_owned());
        }
        Self::from_bytes(fs::read(path).map_err(unreadable)?)
    }

    fn job(&self, page: Option<NativeWordPage>) -> Job {
        Job {
            doc: Arc::clone(&self.doc),
            pictures: Arc::clone(&self.pictures),
            page: page.unwrap_or_else(|| self.page.clone()),
        }
    }
}

/// What to tell the user about what the editor does not show.
fn notes(doc: &Document) -> Vec<String> {
    let Seen {
        comments,
        changes,
        hidden,
        footnotes,
        boxes,
        fields,
        contents,
        equations,
        floating,
        letters,
        controls,
    } = doc.seen;
    let has = |kind: &str| {
        doc.main
            .relations
            .iter()
            .any(|relation| relation.kind == kind)
    };
    let columns = doc.sections.iter().any(|section| section.columns > 1);
    let first_pages = doc.sections.iter().any(|section| section.title_page);
    [
        (comments, "Comments are kept but not shown."),
        (
            changes,
            "Tracked changes are kept: added text shows as normal text and deleted text is hidden. New edits are not tracked.",
        ),
        (hidden, "Hidden text is kept but not shown."),
        (footnotes, "Footnotes and endnotes are kept. Their text cannot be edited here."),
        (boxes, "Text boxes are kept as they are. Their text cannot be edited here."),
        (equations, "Equations are kept as they are."),
        (contents, "The table of contents is kept as it is. Word updates it when asked to."),
        (fields, "Fields such as cross-references keep their last value until Word updates them."),
        (controls, "Form fields are kept as they are."),
        (floating, "Pictures that float beside the text show in the line they belong to."),
        (letters, "Lists numbered with letters or Roman numerals show plain numbers while you edit."),
        (columns, "Text in columns shows in one column."),
        (first_pages, "The first page has a header and footer of its own, which are kept but not shown."),
        (doc.sections.len() > 1, "The document has sections with their own page setup, which are kept."),
        (has("vbaProject"), "Macros are kept but never run."),
    ]
    .into_iter()
    .filter(|(applies, _)| *applies)
    .map(|(_, note)| note.to_owned())
    .collect()
}

fn styles_of(doc: &Document) -> Vec<NativeWordStyle> {
    let styles = &doc.defs.styles;
    let entry = |id: Option<&str>, name: &str, kind: &str, quick: bool| {
        let (para, character) = match kind {
            "character" => (None, id),
            "table" => (None, None),
            _ => (id, None),
        };
        let cell = (kind == "table").then(|| styles.whole_cell(id));
        let look = styles.look(para, None, character, &RunProps::default());
        let set = styles.para_look(para, cell.as_ref().map(|cell| &cell.para));
        let size = f64::from(look.size) / 2.0;
        NativeWordStyle {
            id: id.unwrap_or_default().to_owned(),
            name: name.to_owned(),
            kind: kind.to_owned(),
            heading_level: id
                .and_then(|id| styles.heading_level(id))
                .filter(|level| *level <= 6)
                .map_or(0, u32::from),
            quick_style: quick,
            font_family: look.font,
            font_size_pt: size,
            color: look.color,
            bold: look.bold,
            italic: look.italic,
            underline: look.underline,
            text_align: set.visible_align().unwrap_or(Align::Left).name().to_owned(),
            space_before: points(set.before.unwrap_or(0)),
            space_after: points(set.after.unwrap_or(0)),
            contextual_spacing: set.contextual == Some(true),
            line_height: match set.line {
                Some(Line::Multiple(n)) => f64::from(n) / 240.0,
                // A font's own line is about a fifth more than its size.
                Some(Line::Exact(n) | Line::AtLeast(n)) => {
                    (points(n) / (size * 1.2) * 100.0).round() / 100.0
                }
                None => 1.0,
            },
            indent_left: points(set.left.unwrap_or(0)),
            indent_first: points(set.first.unwrap_or(0)),
        }
    };
    let default = styles.default_para.as_deref();
    let name = default
        .and_then(|id| styles.get(id))
        .map_or("Normal", |style| style.name.as_str());
    let mut out = vec![entry(None, name, "default", true)];
    for style in styles
        .list
        .iter()
        .filter(|style| default != Some(&style.id))
    {
        let kind = match style.kind {
            StyleKind::Paragraph => "paragraph",
            StyleKind::Character => "character",
            StyleKind::Table => "table",
            StyleKind::Other => continue,
        };
        out.push(entry(Some(&style.id), &style.name, kind, style.quick));
    }
    out
}

/// The numbers of the headings in the editor's JSON.
fn heading_numbers(json: &str) -> Vec<String> {
    fn visit(node: &Value, out: &mut Vec<String>) {
        if node["type"] == "heading" {
            out.push(
                node["attrs"]["number"]
                    .as_str()
                    .unwrap_or_default()
                    .to_owned(),
            );
            return;
        }
        for child in node["content"].as_array().into_iter().flatten() {
            visit(child, out);
        }
    }
    let mut out = Vec::new();
    visit(&serde_json::from_str(json).unwrap_or_default(), &mut out);
    out
}

/// A picture for the editor to put into a document.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct NativeWordPicture {
    /// The address the editor shows it from, and saving finds it at.
    pub src: String,
    /// Its own width in pixels.
    pub width: u32,
    /// Its own height in pixels.
    pub height: u32,
}

#[class]
impl WordDocument {
    /// Makes ready a picture that was pasted or chosen. A picture that Word cannot hold is an error.
    pub async fn picture_async(bytes: Vec<u8>) -> Result<NativeWordPicture, String> {
        blocking(move || media::from_bytes(&bytes))
            .await
            .map_err(|err| format!("The picture could not be read: {err}"))?
    }

    /// Makes ready the picture of a file. The document does not need the file afterwards.
    pub async fn picture_from_file_async(file_path: String) -> Result<NativeWordPicture, String> {
        blocking(move || media::from_bytes(&media::read_source(&file_path)?))
            .await
            .map_err(|err| format!("The picture could not be read: {err}"))?
    }

    /// Makes an empty A4 document with Word's usual styles.
    pub async fn create_async() -> Result<Self, String> {
        blocking(Self::create)
            .await
            .map_err(|err| format!("The document could not be made: {err}"))?
    }

    /// Opens a `.docx` file without blocking the interface.
    pub async fn from_file_async(file_path: String) -> Result<Self, String> {
        blocking(move || Self::from_file(&file_path))
            .await
            .map_err(|err| format!("The document could not be opened: {err}"))?
    }

    /// The text for the editor, as the JSON of a `doc` node.
    pub fn content(&self) -> String {
        self.doc.json.clone()
    }

    /// The text without any formatting, a line for each paragraph and tabs between a table's cells.
    pub fn plain_text(&self) -> String {
        let mut out = String::new();
        plain_text(&self.doc.blocks, &mut out);
        out
    }

    /// What [`Self::plain_text`] is for the file that saving the editor's document writes.
    pub fn plain_text_of(&self, doc_json: String) -> Result<String, String> {
        Ok(Self::from_bytes(self.job(None).docx(&doc_json)?)?.plain_text())
    }

    /// The page most of the document has.
    pub fn page(&self) -> NativeWordPage {
        self.page.clone()
    }

    /// How each style looks. The first entry is text without a style.
    pub fn styles(&self) -> Vec<NativeWordStyle> {
        styles_of(&self.doc)
    }

    /// Whether headings of this file can have numbers.
    pub fn has_numbered_headings(&self) -> bool {
        let Document { defs, json, .. } = &*self.doc;
        let by_style = defs.styles.list.iter().any(|style| {
            let own = ParaProps {
                style: Some(style.id.clone()),
                ..ParaProps::default()
            };
            defs.styles.heading_level(&style.id).is_some()
                && defs.numbering.of(&own, &defs.styles).is_some()
        });
        by_style
            || heading_numbers(json)
                .iter()
                .any(|number| !number.is_empty())
    }

    /// The numbers that the headings of the editor's document have in the file that saving writes, in their order.
    /// Empty for a heading without one.
    pub async fn heading_numbers_async(
        this: Instance<Self>,
        doc_json: String,
    ) -> Result<Vec<String>, String> {
        let job = this.with(|this| this.job(None));
        blocking(move || Ok(heading_numbers(&Document::open(job.docx(&doc_json)?)?.json)))
            .await
            .map_err(|err| format!("The headings could not be numbered: {err}"))?
    }

    /// Plain sentences about what the file has that the editor does not show.
    pub fn notes(&self) -> Vec<String> {
        notes(&self.doc)
    }

    /// Saves the editor's document into the file it came from or another one, replacing it at once. Returns the
    /// size of the file. `page` is another page than [`Self::page`]; sections with the same one change along.
    pub async fn save_to_file_async(
        this: Instance<Self>,
        file_path: String,
        doc_json: String,
        page: Option<NativeWordPage>,
    ) -> Result<u64, String> {
        let job = this.with(|this| this.job(page));
        blocking(move || write_bytes_to_file(&file_path, &job.docx(&doc_json)?))
            .await
            .map_err(|err| format!("The document could not be saved: {err}"))?
    }

    /// Writes the editor's document as a PDF. Returns the size of the file. `page` is another page than
    /// [`Self::page`].
    pub async fn export_pdf_to_file_async(
        this: Instance<Self>,
        file_path: String,
        doc_json: String,
        page: Option<NativeWordPage>,
    ) -> Result<u64, String> {
        let job = this.with(|this| this.job(page));
        blocking(move || write_bytes_to_file(&file_path, &job.pdf(&doc_json)?))
            .await
            .map_err(|err| format!("The PDF could not be written: {err}"))?
    }
}
