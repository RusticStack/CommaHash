//! Writes notes and tables as PDF files and Word documents.

mod docx;
mod pdf;
#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::io::Write as _;
use std::path::{Path, PathBuf};

use nsh_core::prelude::*;

use crate::csv::CsvData;
use crate::markdown::{BlockKind, MOST_COLUMNS, NativeFrontmatterProp, Note, read_note};
use crate::textio::write_file;
use crate::word::media::Picture;
use crate::workbook::NativePrintResult;
pub(crate) use pdf::{breaks_anywhere, pdf_from_streams, zlib_compress_fast};

/// A file of the vault, for images that a note names without its folder.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct NativeAssetPair {
    /// Its name, or its path in the vault, in small letters.
    pub key: String,
    /// Where it is on the disk.
    pub path: String,
}

/// What an exported file looks like, and where a note's images are.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct NativeExportOptions {
    /// The text above every page.
    pub title: String,
    pub margin_mm: f64,
    pub show_header: bool,
    pub show_footer: bool,
    /// Whether the properties of a note are shown.
    pub include_frontmatter: bool,
    /// Where the note is.
    pub doc_path: Option<String>,
    pub vault_root: Option<String>,
    pub vault_assets: Vec<NativeAssetPair>,
}

/// How many rows of a table the pages of a PDF hold.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct NativePageRows {
    /// On the first page, which has the title.
    pub first: u32,
    pub others: u32,
}

/// What is around the text of a page.
#[derive(Clone, Copy)]
pub(crate) struct Paper<'a> {
    pub(crate) title: &'a str,
    pub(crate) margin_mm: f64,
    pub(crate) header: bool,
    pub(crate) footer: bool,
}

impl Paper<'_> {
    /// The margin in points.
    fn margin(self) -> f64 {
        self.margin_mm / 25.4 * 72.0
    }
}

impl NativeExportOptions {
    fn paper(&self) -> Paper<'_> {
        Paper {
            title: &self.title,
            margin_mm: self.margin_mm,
            header: self.show_header,
            footer: self.show_footer,
        }
    }
}

/// A finished PDF.
pub(crate) struct Printed {
    bytes: Vec<u8>,
    /// How many different characters no font of this computer has.
    missing: usize,
}

impl Printed {
    fn write(&self, path: &str) -> Result<NativePrintResult, String> {
        Ok(NativePrintResult {
            bytes: write_bytes_to_file(path, &self.bytes)?,
            missing_characters: self.missing as u32,
        })
    }
}

/// Writes bytes to a file and gives their number. Makes the folders it is in.
pub(crate) fn write_bytes_to_file(out_path: &str, bytes: &[u8]) -> Result<u64, String> {
    write_file(out_path, |w| w.write_all(bytes))?;
    Ok(bytes.len() as u64)
}

pub(crate) fn export_note_pdf(
    source: &str,
    options: &NativeExportOptions,
    out_path: &str,
) -> Result<NativePrintResult, String> {
    let note = read_note(source, options.include_frontmatter);
    let images = Images::of(&note, options);
    pdf::print_note(&note, options.paper(), images)?.write(out_path)
}

pub(crate) fn export_note_docx(
    source: &str,
    options: &NativeExportOptions,
    out_path: &str,
) -> Result<u64, String> {
    let note = read_note(source, options.include_frontmatter);
    let images = Images::of(&note, options);
    let bytes = docx::write_note(&note, options.paper(), &images).map_err(not_written)?;
    write_bytes_to_file(out_path, &bytes)
}

/// The Markdown on each page that the PDF of a note has.
pub(crate) fn sheets_of_note(source: &str, options: &NativeExportOptions) -> Vec<String> {
    let note = read_note(source, options.include_frontmatter);
    let images = Images::of(&note, options);
    note.sheets(&pdf::lay_out(&note, options.paper(), &images).starts)
}

pub(crate) fn export_csv_pdf(
    data: &CsvData,
    paper: Paper<'_>,
    out_path: &str,
) -> Result<NativePrintResult, String> {
    pdf::print_csv(data, paper)?.write(out_path)
}

pub(crate) fn export_csv_docx(
    data: &CsvData,
    paper: Paper<'_>,
    out_path: &str,
) -> Result<u64, String> {
    let columns = data.headers_slice().len();
    if columns > MOST_COLUMNS {
        return Err(format!(
            "A table in Word has at most {MOST_COLUMNS} columns, and this one has {columns}. Export it as a PDF, or open it as an Excel workbook."
        ));
    }
    let bytes = docx::write_csv(data, paper).map_err(not_written)?;
    write_bytes_to_file(out_path, &bytes)
}

fn not_written(error: zip::result::ZipError) -> String {
    format!("The document could not be written: {error}")
}

/// What the exports tell the preview about their pages.
#[module]
pub struct ExportNative;

#[module]
impl ExportNative {
    /// How many rows of a table the PDF puts on its pages.
    pub fn csv_page_rows(margin_mm: f64, show_header: bool, show_footer: bool) -> NativePageRows {
        let (first, others) = pdf::rows_on_pages(Paper {
            title: "",
            margin_mm,
            header: show_header,
            footer: show_footer,
        });
        NativePageRows {
            first: first as u32,
            others: others as u32,
        }
    }
}

/// How a table is printed, in points.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct NativeTableLayout {
    pub text_size: f64,
    /// The height of the title on the first page.
    pub title_height: f64,
    pub head_height: f64,
    pub row_height: f64,
    /// The widths of the columns.
    pub columns: Vec<f64>,
}

/// How the PDF of a table looks, for the preview.
pub(crate) fn table_layout(data: &CsvData, margin_mm: f64) -> NativeTableLayout {
    let paper = Paper {
        title: "",
        margin_mm,
        header: true,
        footer: true,
    };
    let (text_size, columns) = pdf::table_columns(data, paper);
    NativeTableLayout {
        text_size,
        title_height: pdf::TITLE_HEIGHT,
        head_height: pdf::HEAD_HEIGHT,
        row_height: pdf::ROW_HEIGHT,
        columns,
    }
}

/* ── What both kinds of file need ── */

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

fn prop_text(prop: &NativeFrontmatterProp) -> String {
    match prop.value_kind.as_str() {
        "boolean" => prop.bool_val.to_string(),
        "number" => prop.num_val.to_string(),
        "array" => prop.list_val.join(", "),
        _ => prop.str_val.clone(),
    }
}

/// The images of a note, by how it names them. One that cannot be read is not there.
#[derive(Default)]
struct Images {
    by_src: HashMap<String, usize>,
    pictures: Vec<Picture>,
}

impl Images {
    fn of(note: &Note<'_>, options: &NativeExportOptions) -> Self {
        let assets: HashMap<String, String> = options
            .vault_assets
            .iter()
            .map(|asset| (asset.key.to_lowercase(), asset.path.clone()))
            .collect();
        let mut images = Self::default();
        for block in &note.blocks {
            if let BlockKind::Image { src, .. } = &block.kind
                && !images.by_src.contains_key(src)
                && let Some(picture) = load_image(src, options, &assets)
            {
                images.by_src.insert(src.clone(), images.pictures.len());
                images.pictures.push(picture);
            }
        }
        images
    }
}

fn load_image(
    src: &str,
    options: &NativeExportOptions,
    assets: &HashMap<String, String>,
) -> Option<Picture> {
    let src = src.trim();
    let bytes = if src.is_empty() || is_external_link(src) {
        return None;
    } else if src.starts_with("data:image/") {
        let (meta, data) = src.split_once(',')?;
        decode_base64(data).filter(|_| meta.contains(";base64"))?
    } else if has_prefix_ignore_case(src, "file:") {
        std::fs::read(file_uri_to_local_path(src)).ok()?
    } else {
        std::fs::read(resolve_image_path(src, options, assets)?).ok()?
    };
    Picture::of(bytes).ok()
}

/// The file an image of the note names: from the note's folder first, then anywhere in the vault by its path
/// or bare name (Obsidian's `![[image.png]]`).
fn resolve_image_path(
    src: &str,
    options: &NativeExportOptions,
    assets: &HashMap<String, String>,
) -> Option<PathBuf> {
    let decoded = percent_decode_path(src);
    let target = Path::new(&decoded);
    let beside_note = options
        .doc_path
        .as_deref()
        .and_then(|doc| Path::new(doc).parent())
        .map(|folder| folder.join(target))
        .filter(|path| path.is_file());
    if beside_note.is_some() {
        return beside_note;
    }
    let key = decoded.replace('\\', "/").to_lowercase();
    let key = key.trim_start_matches("./").trim_start_matches('/');
    let name = key.rsplit('/').next().unwrap_or(key);
    if let Some(asset) = assets.get(key).or_else(|| assets.get(name)) {
        return Some(PathBuf::from(asset));
    }
    let root = options.vault_root.as_deref()?;
    Some(Path::new(root).join(target))
}

/// The width and height of a JPEG.
pub(crate) fn jpeg_size(bytes: &[u8]) -> Option<(u32, u32)> {
    let mut at = 2;
    while let Some(head) = bytes.get(at..at + 9) {
        let marker = head[1];
        if head[0] != 0xFF || marker == 0xFF {
            at += 1;
            continue;
        }
        let number = |at: usize| u32::from(u16::from_be_bytes([head[at], head[at + 1]]));
        if matches!(marker, 0xC0..=0xC3 | 0xC5..=0xC7 | 0xC9..=0xCB | 0xCD..=0xCF) {
            let (height, width) = (number(5), number(7));
            return (width > 0 && height > 0).then_some((width, height));
        }
        if matches!(marker, 0xD9 | 0xDA) {
            return None;
        }
        at += 2 + number(2).max(2) as usize;
    }
    None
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
