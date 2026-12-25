//! Sets notes and tables on A4 pages and writes them as a PDF.

use std::collections::{HashMap, HashSet};
use std::fmt::{self, Write as _};
use std::io::Write as _;
use std::ops::Range;

use flate2::Compression;
use flate2::write::ZlibEncoder;

use super::{Images, Paper, Printed, is_external_link, prop_text};
use crate::csv::CsvData;
use crate::markdown::{
    Align, Block, BlockKind, ListItem, Marker, Note, Place, Run, TableRow, image_label,
};
use crate::word::bidi::{is_rtl, mirrored, shaped, visual};
use crate::word::fonts::Fonts;
use crate::word::pdf::{address, on_all, picture_objects};

const A4: (f64, f64) = (595.28, 841.89);

const INK: &str = "0.09 0.1 0.12";
const MUTED: &str = "0.35 0.38 0.45";
const BORDER: &str = "0.86 0.88 0.91";
const CARD: &str = "0.96 0.97 0.98";
const PRIMARY: &str = "0.11 0.31 0.85";
const MARKER: &str = "1 0.94 0.54";

/// The color of a callout's title and edge, and the one behind it.
fn callout_colors(tone: &str) -> (&'static str, &'static str) {
    match tone {
        "tip" => ("0.05 0.48 0.44", "0.93 0.97 0.96"),
        "success" => ("0.1 0.5 0.22", "0.93 0.97 0.94"),
        "warning" => ("0.6 0.4 0", "0.99 0.96 0.91"),
        "danger" => ("0.78 0.16 0.16", "0.99 0.94 0.94"),
        "example" => ("0.43 0.25 0.79", "0.96 0.94 0.99"),
        "quote" => (MUTED, "0.95 0.96 0.97"),
        _ => ("0.11 0.39 0.72", "0.94 0.96 0.99"),
    }
}

/// A number as a PDF has it: with two decimals at most.
struct Num(f64);

impl fmt::Display for Num {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let hundredths = (self.0 * 100.0).round() as i64;
        if hundredths % 100 == 0 {
            write!(f, "{}", hundredths / 100)
        } else {
            write!(f, "{:.2}", hundredths as f64 / 100.0)
        }
    }
}

/* ── Fonts and signs ── */

/// The fonts that every PDF reader has.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Font {
    Regular,
    Bold,
    Italic,
    Mono,
    MonoBold,
    BoldItalic,
}

/// Their names, in the order of the numbers they have in the file.
const FONTS: [&str; 6] = [
    "Helvetica",
    "Helvetica-Bold",
    "Helvetica-Oblique",
    "Courier",
    "Courier-Bold",
    "Helvetica-BoldOblique",
];

impl Font {
    fn number(self) -> usize {
        self as usize + 1
    }

    fn is_mono(self) -> bool {
        matches!(self, Self::Mono | Self::MonoBold)
    }

    fn is_bold(self) -> bool {
        matches!(self, Self::Bold | Self::MonoBold | Self::BoldItalic)
    }

    fn is_italic(self) -> bool {
        matches!(self, Self::Italic | Self::BoldItalic)
    }

    /// The width of a sign it has, for a size of 1.
    fn width(self, c: char) -> f64 {
        if self.is_mono() {
            0.6
        } else {
            crate::workbook::helvetica_width(c.encode_utf8(&mut [0; 4]), self.is_bold(), 1.0)
        }
    }
}

/// Whether the usual fonts have a sign.
fn is_plain(c: char) -> bool {
    crate::textio::windows_1252_code(c).is_some()
}

/// Whether a line can end before and after a sign, as between Chinese and Japanese ones.
pub(crate) fn breaks_anywhere(c: char) -> bool {
    matches!(c, '\u{2E80}'..='\u{9FFF}' | '\u{F900}'..='\u{FAFF}' | '\u{FF00}'..='\u{FF60}' | '\u{20000}'..='\u{3FFFF}')
}

/// The signs to draw for a text, each with the letter it stands for. The ones that only steer it are left out.
fn drawn_signs(shaped: Vec<(char, char)>) -> impl Iterator<Item = (char, char)> {
    shaped.into_iter().filter_map(|(drawn, meant)| {
        Some(match meant {
            '\n' | '\u{A0}' => (meant, meant),
            '\u{AD}'
            | '\u{200B}'..='\u{200F}'
            | '\u{202A}'..='\u{202E}'
            | '\u{2060}'..='\u{206F}'
            | '\u{FE00}'..='\u{FE0F}'
            | '\u{FEFF}' => return None,
            '\u{2011}' => ('-', '-'),
            _ if meant.is_whitespace() => (' ', ' '),
            _ if meant.is_control() => return None,
            _ => (drawn, meant),
        })
    })
}

/// The signs that the usual fonts lack, from the fonts of this computer.
#[derive(Default)]
struct Glyphs {
    fonts: Fonts,
    /// `None` for a sign that no font has.
    known: HashMap<(char, Font), Option<Glyph>>,
    /// Those that no font has in any shape.
    missing: HashSet<char>,
}

/// Where a font has a sign.
#[derive(Clone, Copy)]
struct Glyph {
    face: usize,
    code: u16,
    width: f64,
}

impl Glyphs {
    fn has(&self, c: char, font: Font) -> bool {
        is_plain(c) || matches!(self.known.get(&(c, font)), Some(Some(_)))
    }

    fn learn(&mut self, c: char, font: Font) {
        if is_plain(c) || self.known.contains_key(&(c, font)) {
            return;
        }
        let family = if font.is_mono() {
            "Courier New"
        } else {
            "Arial"
        };
        let choice = self.fonts.choose(family, font.is_bold(), font.is_italic());
        let found = choice
            .ok()
            .and_then(|choice| self.fonts.glyph(choice.face, c));
        let glyph = found.map(|(face, code, width)| Glyph {
            face,
            code,
            width: f64::from(width),
        });
        self.known.insert((c, font), glyph);
    }

    fn learn_text(&mut self, text: &str, font: Font) {
        if text.is_ascii() {
            return;
        }
        let shaped = shaped(text, |both| {
            self.learn(both, font);
            self.has(both, font)
        });
        for (drawn, meant) in drawn_signs(shaped) {
            self.learn(drawn, font);
            if !self.has(drawn, font) {
                self.learn(meant, font);
                if !self.has(meant, font) {
                    self.missing.insert(meant);
                }
            }
        }
    }

    /// The signs of a text that was learned.
    fn signs(&self, text: &str, font: Font) -> impl Iterator<Item = char> {
        drawn_signs(shaped(text, |both| self.has(both, font))).map(move |(drawn, meant)| {
            if self.has(drawn, font) { drawn } else { meant }
        })
    }

    fn width(&self, c: char, font: Font) -> f64 {
        match self.known.get(&(c, font)) {
            Some(Some(glyph)) => glyph.width,
            Some(None) => font.width('?'),
            None => font.width(c),
        }
    }

    /// How many different signs no font of this computer has.
    fn missing(&self) -> usize {
        self.missing.len()
    }

    /// The signs of one line that fit a width, in the order they are seen. A cut text ends in dots.
    fn clipped(&self, text: &str, font: Font, size: f64, width: f64) -> (Vec<char>, f64) {
        const DOTS: char = '…';
        let mut signs: Vec<char> = self
            .signs(text, font)
            .map(|c| if c == '\n' { ' ' } else { c })
            .collect();
        let widths = signs.iter().map(|c| self.width(*c, font) * size);
        let mut used: f64 = widths.sum();
        if used > width {
            used += font.width(DOTS) * size;
            while used > width
                && let Some(last) = signs.pop()
            {
                used -= self.width(last, font) * size;
            }
            signs.push(DOTS);
        }
        if signs.iter().any(|c| is_rtl(*c)) {
            let order = visual(&signs, starts_from_right(&signs));
            let seen = order.into_iter().map(|(at, turned)| {
                let turned = turned.then(|| mirrored(signs[at])).flatten();
                turned.unwrap_or(signs[at])
            });
            signs = seen.collect();
        }
        (signs, used)
    }

    /// Writes signs where the text is at. The font is the one that is set, and is set again at the end.
    fn push_signs(
        &self,
        out: &mut String,
        signs: impl IntoIterator<Item = char>,
        font: Font,
        size: f64,
    ) {
        let own_font = format!("/F{} {} Tf\n", font.number(), Num(size));
        let mut face = None;
        let mut is_open = false;
        for c in signs {
            let glyph = self.known.get(&(c, font)).copied().flatten();
            let next = glyph.map(|glyph| glyph.face);
            if !is_open || next != face {
                if is_open {
                    out.push_str(if face.is_some() { "> Tj\n" } else { ") Tj\n" });
                }
                match next {
                    Some(next) => {
                        let _ = write!(out, "/E{next} {} Tf\n<", Num(size));
                    }
                    None => {
                        if face.is_some() {
                            out.push_str(&own_font);
                        }
                        out.push('(');
                    }
                }
                face = next;
                is_open = true;
            }
            match (glyph, c) {
                (Some(glyph), _) => {
                    let _ = write!(out, "{:04X}", glyph.code);
                }
                (None, '(' | ')' | '\\') => out.extend(['\\', c]),
                (None, ' '..='~') => out.push(c),
                (None, _) => match crate::textio::windows_1252_code(c) {
                    Some(code) => {
                        let _ = write!(out, "\\{code:03o}");
                    }
                    None => out.push('?'),
                },
            }
        }
        if is_open {
            out.push_str(if face.is_some() { "> Tj\n" } else { ") Tj\n" });
        }
        if face.is_some() {
            out.push_str(&own_font);
        }
    }
}

fn starts_from_right(signs: &[char]) -> bool {
    let first = signs.iter().find(|c| c.is_alphabetic());
    first.is_some_and(|c| is_rtl(*c))
}

/* ── Lines ── */

/// How a sign looks.
#[derive(Clone, Copy, PartialEq)]
struct Look<'a> {
    font: Font,
    size: f64,
    color: &'static str,
    back: Option<&'static str>,
    strike: bool,
    link: Option<&'a str>,
}

impl<'a> Look<'a> {
    fn new(font: Font, size: f64, color: &'static str) -> Self {
        Self {
            font,
            size,
            color,
            back: None,
            strike: false,
            link: None,
        }
    }

    /// This look with what a run adds to it.
    fn with(self, run: &'a Run) -> Self {
        let bold = run.bold || self.font.is_bold();
        let italic = run.italic || self.font.is_italic();
        let is_code = run.code && !self.font.is_mono();
        Self {
            font: match (run.code || self.font.is_mono(), bold, italic) {
                (true, false, _) => Font::Mono,
                (true, true, _) => Font::MonoBold,
                (false, false, false) => Font::Regular,
                (false, true, false) => Font::Bold,
                (false, false, true) => Font::Italic,
                (false, true, true) => Font::BoldItalic,
            },
            size: if is_code { self.size * 0.92 } else { self.size },
            color: if run.link.is_some() {
                PRIMARY
            } else {
                self.color
            },
            back: if run.highlight {
                Some(MARKER)
            } else if is_code {
                Some(CARD)
            } else {
                self.back
            },
            strike: run.strike,
            link: run.link.as_deref(),
        }
    }
}

#[derive(Clone, Copy)]
struct Sign<'a> {
    c: char,
    width: f64,
    look: Look<'a>,
}

/// A line of text, its signs in the order they are seen.
struct Line<'a> {
    signs: Vec<Sign<'a>>,
    width: f64,
    /// How much of the text was shown at its end, without blanks.
    chars: usize,
    from_right: bool,
}

impl Glyphs {
    /// Divides a text into lines of a width.
    fn lines<'a>(&mut self, runs: &'a [Run], base: Look<'a>, width: f64) -> Vec<Line<'a>> {
        let mut signs: Vec<Sign<'a>> = Vec::new();
        for run in runs {
            let look = base.with(run);
            self.learn_text(&run.text, look.font);
            for c in self.signs(&run.text, look.font) {
                let after_blank = signs.last().is_none_or(|last| matches!(last.c, ' ' | '\n'));
                if c != ' ' || !after_blank {
                    let width = self.width(c, look.font) * look.size;
                    signs.push(Sign { c, width, look });
                }
            }
        }
        broken(&signs, width, true)
    }

    /// Divides a line of code, which keeps its blanks.
    fn code_lines<'a>(&mut self, code: &str, look: Look<'a>, width: f64) -> Vec<Line<'a>> {
        let code = code.replace('\t', "    ");
        self.learn_text(&code, look.font);
        let signs: Vec<Sign<'a>> = self
            .signs(&code, look.font)
            .map(|c| Sign {
                c,
                width: self.width(c, look.font) * look.size,
                look,
            })
            .collect();
        broken(&signs, width, false)
    }
}

fn broken<'a>(signs: &[Sign<'a>], width: f64, at_words: bool) -> Vec<Line<'a>> {
    let letters: Vec<char> = signs.iter().map(|sign| sign.c).collect();
    let from_right = at_words && starts_from_right(&letters);
    let mut lines = Vec::new();
    let mut chars = 0;
    let mut push = |range: Range<usize>| {
        chars += letters[range.clone()]
            .iter()
            .filter(|c| !c.is_whitespace())
            .count();
        let blanks = letters[range.clone()]
            .iter()
            .rev()
            .take_while(|c| **c == ' ')
            .count();
        let range = range.start..range.end - blanks;
        let line = &signs[range.clone()];
        let letters = &letters[range];
        let line = if letters.iter().any(|c| is_rtl(*c)) {
            let order = visual(letters, from_right).into_iter();
            order
                .map(|(at, turned)| Sign {
                    c: turned
                        .then(|| mirrored(letters[at]))
                        .flatten()
                        .unwrap_or(letters[at]),
                    ..line[at]
                })
                .collect()
        } else {
            line.to_vec()
        };
        lines.push(Line {
            width: line.iter().map(|sign| sign.width).sum(),
            signs: line,
            chars,
            from_right,
        });
    };

    let mut start = 0;
    let mut used = 0.0;
    // Where the line can end, and where the next one starts then.
    let mut cut = None;
    for (at, sign) in signs.iter().enumerate() {
        if sign.c == '\n' {
            push(start..at);
            (start, used, cut) = (at + 1, 0.0, None);
            continue;
        }
        if at_words && sign.c == ' ' {
            cut = Some((at, at + 1));
            used += sign.width;
            continue;
        }
        if at_words && at > start && (breaks_anywhere(sign.c) || breaks_anywhere(letters[at - 1])) {
            cut = Some((at, at));
        }
        if used + sign.width > width && at > start {
            let (end, next) = cut.take().unwrap_or((at, at));
            push(start..end);
            start = next;
            used = signs[start..at].iter().map(|sign| sign.width).sum();
        }
        used += sign.width;
    }
    push(start..signs.len());
    lines
}

/* ── Pages ── */

type Links = Vec<([f64; 4], String)>;

#[derive(Default)]
struct Page {
    out: String,
    links: Links,
}

impl Page {
    fn rect(&mut self, [x, y, width, height]: [f64; 4], fill: &str) {
        let (x, y, width, height) = (Num(x), Num(y), Num(width), Num(height));
        let _ = write!(self.out, "q\n{fill} rg\n{x} {y} {width} {height} re f\nQ\n");
    }

    fn frame(&mut self, [x, y, width, height]: [f64; 4], thick: f64, color: &str) {
        let (x, y, width, height) = (Num(x), Num(y), Num(width), Num(height));
        let thick = Num(thick);
        let _ = write!(
            self.out,
            "q\n{thick} w\n{color} RG\n{x} {y} {width} {height} re S\nQ\n"
        );
    }

    fn rule(&mut self, from: (f64, f64), to: (f64, f64), thick: f64, color: &str) {
        let (x1, y1, x2, y2) = (Num(from.0), Num(from.1), Num(to.0), Num(to.1));
        let thick = Num(thick);
        let _ = write!(
            self.out,
            "q\n{thick} w\n{color} RG\n{x1} {y1} m {x2} {y2} l S\nQ\n"
        );
    }

    /// Writes a line with its left end and its foot at a point.
    fn line(&mut self, glyphs: &Glyphs, line: &Line<'_>, mut x: f64, y: f64) {
        for piece in line.signs.chunk_by(|a, b| a.look == b.look) {
            let look = piece[0].look;
            let width: f64 = piece.iter().map(|sign| sign.width).sum();
            if let Some(back) = look.back {
                self.rect([x, y - look.size * 0.24, width, look.size * 1.18], back);
            }
            let _ = write!(
                self.out,
                "BT\n/F{} {} Tf\n{} rg\n1 0 0 1 {} {} Tm\n",
                look.font.number(),
                Num(look.size),
                look.color,
                Num(x),
                Num(y)
            );
            let signs = piece.iter().map(|sign| sign.c);
            glyphs.push_signs(&mut self.out, signs, look.font, look.size);
            self.out.push_str("ET\n");
            let mut stroke = |height: f64| {
                let y = y + height * look.size;
                self.rule((x, y), (x + width, y), 0.05 * look.size, look.color);
            };
            if look.strike {
                stroke(0.28);
            }
            if let Some(link) = look.link.filter(|link| is_external_link(link)) {
                stroke(-0.12);
                let area = [x, y - look.size * 0.24, x + width, y + look.size];
                self.links.push((area, address(link)));
            }
            x += width;
        }
    }

    /// Writes what is above and below the text of a page.
    fn stamp(&mut self, glyphs: &Glyphs, paper: Paper<'_>, number: usize, count: usize) {
        const SIZE: f64 = 8.5;
        let left = paper.margin();
        let right = A4.0 - left;
        let mut text = |signs: Vec<char>, x: f64, y: f64| {
            let (x, y) = (Num(x), Num(y));
            let _ = write!(
                self.out,
                "BT\n/F1 {SIZE} Tf\n{MUTED} rg\n1 0 0 1 {x} {y} Tm\n"
            );
            glyphs.push_signs(&mut self.out, signs, Font::Regular, SIZE);
            self.out.push_str("ET\n");
        };
        if paper.footer {
            let y = left + 4.0;
            let clip = |text: &str| glyphs.clipped(text, Font::Regular, SIZE, right - left);
            text(clip("CommaHash").0, left, y);
            let (label, width) = clip(&format!("Page {number} of {count}"));
            text(label, right - width, y);
        }
        if paper.header {
            let y = A4.1 - left - 8.0;
            let title = glyphs.clipped(paper.title, Font::Regular, SIZE, right - left);
            text(title.0, left, y);
            self.rule((left, y - 6.0), (right, y - 6.0), 0.5, BORDER);
        }
        if paper.footer {
            self.rule((left, left + 17.0), (right, left + 17.0), 0.5, BORDER);
        }
    }
}

/// What stands before the first line of an item.
enum Mark<'a> {
    Text(Line<'a>),
    Box(bool),
}

/// A line with its place on the page and in the note.
struct Row<'a> {
    line: Line<'a>,
    mark: Option<(Mark<'a>, f64)>,
    x: f64,
    /// The room it has from there.
    width: f64,
    height: f64,
    size: f64,
    place: Place,
}

/// What is around some rows.
struct Frame {
    back: &'static str,
    has_border: bool,
    /// The color and the width of its left edge.
    edge: Option<(&'static str, f64)>,
    above: f64,
    below: f64,
    after: f64,
}

/// A row of a table: the lines in each cell.
struct Cells<'a> {
    cells: Vec<Vec<Line<'a>>>,
    size: f64,
    /// Its height without the lines.
    around: f64,
}

impl Cells<'_> {
    fn leading(&self) -> f64 {
        self.size * 1.35
    }

    fn count(&self) -> usize {
        self.cells.iter().map(Vec::len).max().unwrap_or(1)
    }

    fn height(&self, lines: usize) -> f64 {
        self.around + lines as f64 * self.leading()
    }
}

/// Puts one thing under the other and starts pages as they fill up.
pub(super) struct Pager<'a> {
    paper: Paper<'a>,
    images: &'a Images,
    width: f64,
    top: f64,
    bottom: f64,
    y: f64,
    glyphs: Glyphs,
    page: Page,
    pages: Vec<Page>,
    /// Where in the note each page starts.
    pub(super) starts: Vec<Place>,
}

impl<'a> Pager<'a> {
    fn new(paper: Paper<'a>, images: &'a Images) -> Self {
        let margin = paper.margin();
        let top = A4.1 - margin - if paper.header { 24.0 } else { 0.0 };
        Self {
            paper,
            images,
            width: A4.0 - margin * 2.0,
            top,
            bottom: margin + if paper.footer { 24.0 } else { 0.0 },
            y: top,
            glyphs: Glyphs::default(),
            page: Page::default(),
            pages: Vec::new(),
            starts: vec![Place::default()],
        }
    }

    fn room(&self) -> f64 {
        self.y - self.bottom
    }

    fn full_height(&self) -> f64 {
        self.top - self.bottom
    }

    fn next_page(&mut self, start: Place) {
        self.pages.push(std::mem::take(&mut self.page));
        self.starts.push(start);
        self.y = self.top;
    }

    /// Starts a page for what does not fit on this one.
    fn make_room(&mut self, height: f64, start: Place) {
        if height > self.room() && !self.page.out.is_empty() {
            self.next_page(start);
        }
    }

    fn text_rows<'r>(
        &mut self,
        runs: &'r [Run],
        look: Look<'r>,
        (x, width): (f64, f64),
        height: f64,
        line: usize,
    ) -> Vec<Row<'r>> {
        let lines = self.glyphs.lines(runs, look, width);
        let mut chars = 0;
        let rows = lines.into_iter().map(|text| {
            let place = Place { line, chars };
            chars = text.chars;
            Row {
                line: text,
                mark: None,
                x,
                width,
                height,
                size: look.size,
                place,
            }
        });
        rows.collect()
    }

    fn item_rows<'r>(
        &mut self,
        item: &'r ListItem,
        look: Look<'r>,
        (x, width): (f64, f64),
        height: f64,
    ) -> Vec<Row<'r>> {
        let indent = 14.0 * item.depth as f64;
        let mark = match item.marker {
            Marker::Bullet => Some("•".to_owned()),
            Marker::Number(number) => Some(format!("{number}.")),
            Marker::Task(_) | Marker::None => None,
        };
        let mark = match item.marker {
            Marker::Task(checked) => Some(Mark::Box(checked)),
            _ => mark.map(|text| {
                let look = Look::new(Font::Bold, look.size, MUTED);
                Mark::Text(self.glyphs.code_lines(&text, look, f64::MAX).remove(0))
            }),
        };
        let text_at = match &mark {
            _ if item.depth == 0 => 0.0,
            Some(Mark::Text(line)) => indent + (line.width - 6.0).max(10.0),
            _ => indent + 10.0,
        };
        // An empty line between two paragraphs is less high than one with text.
        let is_gap = item.runs.is_empty() && mark.is_none();
        let height = if is_gap { height / 2.0 } else { height };
        let area = (x + text_at, (width - text_at).max(40.0));
        let mut rows = self.text_rows(&item.runs, look, area, height, item.lines.start);
        rows[0].mark = mark.map(|mark| (mark, x + indent - 10.0));
        rows
    }

    fn row(&mut self, row: &Row<'_>) {
        let y = self.y - row.size;
        let spare = if row.line.from_right {
            row.width - row.line.width
        } else {
            0.0
        };
        match &row.mark {
            Some((Mark::Text(line), x)) => self.page.line(&self.glyphs, line, *x, y),
            Some((Mark::Box(checked), x)) => {
                let side = row.size * 0.78;
                let y = y - row.size * 0.06;
                self.page.frame([*x, y, side, side], 0.8, MUTED);
                if *checked {
                    let at = |across: f64, up: f64| (x + side * across, y + side * up);
                    self.page.rule(at(0.2, 0.5), at(0.42, 0.25), 1.1, PRIMARY);
                    self.page.rule(at(0.42, 0.25), at(0.82, 0.78), 1.1, PRIMARY);
                }
            }
            None => {}
        }
        self.page.line(&self.glyphs, &row.line, row.x + spare, y);
        self.y -= row.height;
    }

    /// Prints rows one after the other. `keeps` is for ones that stay on one page if they can.
    fn rows(&mut self, rows: &[Row<'_>], keeps: bool) {
        let height: f64 = rows.iter().map(|row| row.height).sum();
        if let Some(first) = rows
            .first()
            .filter(|_| keeps && height <= self.full_height())
        {
            self.make_room(height, first.place);
        }
        for row in rows {
            self.make_room(row.height, row.place);
            self.row(row);
        }
    }

    /// Prints rows in a frame, which goes on over the next pages if it has to.
    fn framed(&mut self, mut rows: &[Row<'_>], frame: &Frame) {
        let Some(first) = rows.first() else {
            return;
        };
        let around = frame.above + frame.below;
        let height = |rows: &[Row<'_>]| rows.iter().map(|row| row.height).sum::<f64>() + around;
        let whole = height(rows);
        if whole <= self.full_height() {
            self.make_room(whole, first.place);
        } else {
            self.make_room(height(&rows[..rows.len().min(3)]), first.place);
        }
        let left = self.paper.margin();
        while !rows.is_empty() {
            let mut room = self.room() - around;
            let fits = rows.iter().take_while(|row| {
                room -= row.height;
                room >= 0.0
            });
            let (now, later) = rows.split_at(fits.count().max(1));
            let high = height(now);
            let area = [left, self.y - high, self.width, high];
            self.page.rect(area, frame.back);
            if frame.has_border {
                self.page.frame(area, 0.5, BORDER);
            }
            if let Some((color, width)) = frame.edge {
                self.page.rect([left, self.y - high, width, high], color);
            }
            self.y -= frame.above;
            for row in now {
                self.row(row);
            }
            self.y -= frame.below;
            rows = later;
            if let Some(next) = rows.first() {
                self.next_page(next.place);
            }
        }
        self.y -= frame.after;
    }

    fn cells<'r>(&mut self, cells: &'r [Vec<Run>], look: Look<'r>, height: f64) -> Cells<'r> {
        let width = self.width / cells.len() as f64 - 10.0;
        let cells = cells
            .iter()
            .map(|runs| self.glyphs.lines(runs, look, width));
        Cells {
            cells: cells.collect(),
            size: look.size,
            around: height - look.size * 1.35,
        }
    }

    fn table_row(
        &mut self,
        row: &Cells<'_>,
        lines: Range<usize>,
        aligns: &[Align],
        back: Option<&str>,
    ) {
        let left = self.paper.margin();
        let column = self.width / row.cells.len() as f64;
        let height = row.height(lines.len());
        let area = [left, self.y - height, self.width, height];
        if let Some(back) = back {
            self.page.rect(area, back);
        }
        self.page.frame(area, 0.5, BORDER);
        let first = self.y - (row.around + row.leading()) / 2.0 - row.size * 0.35;
        for (at, (cell, align)) in row.cells.iter().zip(aligns).enumerate() {
            let x = left + at as f64 * column;
            if at > 0 {
                self.page
                    .rule((x, self.y), (x, self.y - height), 0.5, BORDER);
            }
            for (i, line) in cell.iter().skip(lines.start).take(lines.len()).enumerate() {
                let spare = column - 10.0 - line.width;
                let spare = match align {
                    Align::Center => spare / 2.0,
                    Align::Right => spare,
                    Align::Left if line.from_right => spare,
                    Align::Left => 0.0,
                };
                let y = first - i as f64 * row.leading();
                self.page.line(&self.glyphs, line, x + 5.0 + spare, y);
            }
        }
        self.y -= height;
    }

    fn table(&mut self, line: usize, head: &[Vec<Run>], rows: &[TableRow], aligns: &[Align]) {
        let size = if head.len() > 7 { 7.5 } else { 8.5 };
        let head = self.cells(head, Look::new(Font::Bold, size, INK), 22.0);
        let head_height = head.height(head.count());
        let print_head = |pager: &mut Self| {
            pager.table_row(&head, 0..head.count(), aligns, Some(CARD));
        };
        // What a row needs to start on a page: all of it, or one line when it is too high for any.
        let needs = |row: &Cells<'_>, full: f64| {
            let whole = row.height(row.count());
            if head_height + whole <= full {
                whole
            } else {
                row.height(1)
            }
        };
        let full = self.full_height();
        let look = Look::new(Font::Regular, size, INK);
        let rows = rows.iter().map(|row| {
            let place = Place {
                line: row.line,
                chars: 0,
            };
            (place, self.cells(&row.cells, look, 19.0))
        });
        let rows: Vec<(Place, Cells<'_>)> = rows.collect();
        let first = rows.first().map_or(0.0, |(_, row)| needs(row, full));
        self.make_room(head_height + first, Place { line, chars: 0 });
        print_head(self);
        for (i, (place, row)) in rows.iter().enumerate() {
            let back = (i % 2 == 1).then_some(CARD);
            let mut from = 0;
            while from < row.count() {
                let needed = if from == 0 {
                    needs(row, full)
                } else {
                    row.height(1)
                };
                if needed > self.room() {
                    self.next_page(*place);
                    if head_height <= full / 3.0 {
                        print_head(self);
                    }
                }
                let fits = (self.room() - row.around) / row.leading() + 0.01;
                let to = (from + (fits as usize).max(1)).min(row.count());
                self.table_row(row, from..to, aligns, back);
                from = to;
            }
        }
        self.y -= 10.0;
    }

    fn block(&mut self, block: &Block) {
        let left = self.paper.margin();
        let start = block.lines.start;
        let place = Place {
            line: start,
            chars: 0,
        };
        let whole = (left, self.width);
        match &block.kind {
            BlockKind::Properties(props) => {
                let cell = |text: String| {
                    vec![Run {
                        text,
                        ..Run::default()
                    }]
                };
                let head = ["Property", "Value"].map(|title| cell(title.to_owned()));
                let rows = props.iter().map(|prop| TableRow {
                    line: start,
                    cells: vec![cell(prop.key.clone()), cell(prop_text(prop))],
                });
                let rows: Vec<TableRow> = rows.collect();
                self.table(start, &head, &rows, &[Align::Left; 2]);
            }
            BlockKind::Heading { level, runs } => {
                const SIZES: [f64; 6] = [20.0, 15.5, 13.0, 11.5, 10.5, 10.0];
                let size = SIZES[(*level as usize).clamp(1, 6) - 1];
                let color = if *level == 3 { PRIMARY } else { INK };
                let look = Look::new(Font::Bold, size, color);
                let rows = self.text_rows(runs, look, whole, size * 1.35, start);
                let before = if *level == 1 { 10.0 } else { 8.0 };
                self.make_room(before + rows.len() as f64 * size * 1.35 + 8.0, place);
                self.y -= before;
                self.rows(&rows, false);
                if *level == 1 {
                    let y = self.y - 2.0;
                    self.page
                        .rule((left, y), (left + self.width, y), 0.7, BORDER);
                    self.y -= 8.0;
                } else {
                    self.y -= 4.0;
                }
            }
            BlockKind::Paragraph(runs) => {
                let look = Look::new(Font::Regular, 10.5, INK);
                let rows = self.text_rows(runs, look, whole, 15.5, start);
                self.rows(&rows, false);
                self.y -= 7.0;
            }
            BlockKind::List(items) => {
                let look = Look::new(Font::Regular, 10.2, INK);
                for item in items {
                    let rows = self.item_rows(item, look, whole, 15.0);
                    self.rows(&rows, true);
                    self.y -= 2.0;
                }
                self.y -= 6.0;
            }
            BlockKind::Quote(items) => {
                let look = Look::new(Font::Italic, 10.0, MUTED);
                let area = (left + 12.0, self.width - 22.0);
                let rows = items
                    .iter()
                    .flat_map(|item| self.item_rows(item, look, area, 14.5));
                let rows: Vec<Row<'_>> = rows.collect();
                let frame = Frame {
                    back: CARD,
                    has_border: false,
                    edge: Some((PRIMARY, 3.0)),
                    above: 6.0,
                    below: 6.0,
                    after: 8.0,
                };
                self.framed(&rows, &frame);
            }
            BlockKind::Callout { tone, title, body } => {
                let (accent, soft) = callout_colors(tone);
                let area = (left + 12.0, self.width - 24.0);
                let look = Look::new(Font::Bold, 10.0, accent);
                let mut rows = self.text_rows(title, look, area, 14.0, start);
                if let Some(last) = rows.last_mut() {
                    last.height = 19.0;
                }
                let look = Look::new(Font::Regular, 9.8, INK);
                for item in body {
                    rows.extend(self.item_rows(item, look, area, 14.0));
                }
                let frame = Frame {
                    back: soft,
                    has_border: true,
                    edge: Some((accent, 3.5)),
                    above: 5.0,
                    below: 8.0,
                    after: 10.0,
                };
                self.framed(&rows, &frame);
            }
            BlockKind::Code { language, lines } => {
                let area = (left + 10.0, self.width - 20.0);
                let mut rows = Vec::new();
                let mut add = |pager: &mut Self, text: &str, look: Look<'static>, height, line| {
                    let place = Place { line, chars: 0 };
                    let lines = pager.glyphs.code_lines(text, look, area.1);
                    rows.extend(lines.into_iter().map(|line| Row {
                        line,
                        mark: None,
                        x: area.0,
                        width: area.1,
                        height,
                        size: look.size,
                        place,
                    }));
                };
                if !language.is_empty() {
                    add(
                        self,
                        language,
                        Look::new(Font::MonoBold, 7.5, MUTED),
                        14.0,
                        start,
                    );
                }
                for (line, code) in lines {
                    add(self, code, Look::new(Font::Mono, 8.6, INK), 12.2, *line);
                }
                if lines.is_empty() {
                    add(self, "", Look::new(Font::Mono, 8.6, INK), 12.2, start);
                }
                let frame = Frame {
                    back: CARD,
                    has_border: true,
                    edge: None,
                    above: if language.is_empty() { 8.0 } else { 4.0 },
                    below: 6.0,
                    after: 8.0,
                };
                self.framed(&rows, &frame);
            }
            BlockKind::Table { head, rows, aligns } => self.table(start, head, rows, aligns),
            BlockKind::Image { src, alt, width } => self.image(place, src, alt, *width),
            BlockKind::Rule => {
                self.make_room(16.0, place);
                let y = self.y - 7.0;
                self.page
                    .rule((left, y), (left + self.width, y), 0.7, BORDER);
                self.y -= 16.0;
            }
            BlockKind::PageBreak => {}
        }
    }

    fn image(&mut self, place: Place, src: &str, alt: &str, width: Option<u32>) {
        let left = self.paper.margin();
        let images = self.images;
        let picture = images
            .by_src
            .get(src)
            .map(|at| (*at, &images.pictures[*at]));
        let text = Run {
            text: match picture {
                Some(_) => alt.to_owned(),
                None => image_label(alt, src),
            },
            ..Run::default()
        };
        let look = Look::new(Font::Italic, 8.5, MUTED);
        let runs = [text];
        let mut caption = self.text_rows(&runs, look, (left, self.width), 12.0, place.line);
        caption.retain(|row| !row.line.signs.is_empty());
        let below: f64 = 10.0 + caption.iter().map(|row| row.height).sum::<f64>();
        if let Some((at, picture)) = picture {
            let (across, down) = (f64::from(picture.width), f64::from(picture.height));
            // One without a width of its own leaves room for text on the page.
            let most = self.full_height() - below;
            let most = if width.is_some() {
                most
            } else {
                most.min(360.0)
            };
            let wide = width.map_or(across * 0.72, f64::from);
            let wide = wide.min(self.width).min(most * across / down);
            let high = wide * down / across;
            self.make_room(high + below, place);
            let _ = write!(
                self.page.out,
                "q\n{} 0 0 {} {} {} cm\n/Im{at} Do\nQ\n",
                Num(wide),
                Num(high),
                Num(left),
                Num(self.y - high)
            );
            self.y -= high + 4.0;
        }
        self.make_room(below, place);
        for row in &caption {
            self.row(row);
        }
        self.y -= 6.0;
    }
}

pub(super) fn lay_out<'a>(note: &Note<'_>, paper: Paper<'a>, images: &'a Images) -> Pager<'a> {
    let mut pager = Pager::new(paper, images);
    let mut breaks = false;
    for block in &note.blocks {
        if block.kind == BlockKind::PageBreak {
            breaks = true;
            continue;
        }
        // A break with nothing before or after it makes no empty page.
        if std::mem::take(&mut breaks) && !pager.page.out.is_empty() {
            pager.next_page(Place {
                line: block.lines.start,
                chars: 0,
            });
        }
        pager.block(block);
    }
    pager
}

pub(super) fn print_note(
    note: &Note<'_>,
    paper: Paper<'_>,
    mut images: Images,
) -> Result<Printed, String> {
    let pictures = on_all(&images.pictures, |at, picture| {
        picture_objects(picture, PICTURES + at * 2 + 1)
    });
    images.by_src.retain(|_, at| pictures[*at].is_some());
    let pager = lay_out(note, paper, &images);
    let Pager {
        glyphs,
        page,
        mut pages,
        ..
    } = pager;
    pages.push(page);
    let count = pages.len();
    for (at, page) in pages.iter_mut().enumerate() {
        page.stamp(&glyphs, paper, at + 1, count);
    }
    let sheets = on_all(&pages, |_, page| zlib_compress_fast(page.out.as_bytes()));
    let links = pages.into_iter().map(|page| page.links);
    let sheets = sheets.into_iter().zip(links).collect();
    Ok(Printed {
        bytes: assemble(sheets, pictures, &glyphs.fonts, A4)?,
        missing: glyphs.missing(),
    })
}

/* ── Tables from CSV files ── */

pub(super) const HEAD_HEIGHT: f64 = 22.0;
pub(super) const ROW_HEIGHT: f64 = 19.0;
/// The height of the title on the first page.
pub(super) const TITLE_HEIGHT: f64 = 45.0;

/// A table that is printed with one line for each row.
struct Grid<'a> {
    data: &'a CsvData,
    paper: Paper<'a>,
    glyphs: Glyphs,
    size: f64,
    /// Where the columns start and the last one ends, from the left margin.
    edges: Vec<f64>,
    top: f64,
}

/// What is left free beside the text of a cell, on both sides together.
const CELL_PADDING: f64 = 10.0;

/// The size of a table's text, and the widths of its columns: what their widest text takes. When that does not fit,
/// the widest ones share what the others leave.
pub(super) fn table_columns(data: &CsvData, paper: Paper<'_>) -> (f64, Vec<f64>) {
    let titles = data.headers_slice();
    let count = titles.len();
    let size = if count > 7 { 7.5 } else { 8.5 };
    let text_width = |text: &str, font: Font| -> f64 {
        let widths = text.chars().map(|c| {
            if breaks_anywhere(c) {
                1.0
            } else {
                font.width(c)
            }
        });
        widths.sum::<f64>() * size + CELL_PADDING + 0.5
    };
    let titles = titles.iter().map(|title| text_width(title, Font::Bold));
    let mut widths: Vec<f64> = titles.collect();
    for row in 0..data.row_count_usize() {
        for (column, width) in widths.iter_mut().enumerate() {
            *width = width.max(text_width(data.cell_str(row, column), Font::Regular));
        }
    }

    let mut room = A4.0 - paper.margin() * 2.0;
    let spare = (room - widths.iter().sum::<f64>()) / count.max(1) as f64;
    if spare >= 0.0 {
        widths.iter_mut().for_each(|width| *width += spare);
        return (size, widths);
    }
    let mut order: Vec<usize> = (0..count).collect();
    order.sort_by(|a, b| widths[*a].total_cmp(&widths[*b]));
    for (done, column) in order.into_iter().enumerate() {
        widths[column] = widths[column].min(room / (count - done) as f64);
        room -= widths[column];
    }
    (size, widths)
}

/// How many rows of a table the first page holds, and how many the others.
pub(super) fn rows_on_pages(paper: Paper<'_>) -> (usize, usize) {
    let bottom = paper.margin() + if paper.footer { 28.0 } else { 8.0 };
    let room = grid_top(paper) - bottom - HEAD_HEIGHT;
    let rows = |room: f64| ((room / ROW_HEIGHT) as usize).max(1);
    (rows(room - TITLE_HEIGHT), rows(room))
}

fn grid_top(paper: Paper<'_>) -> f64 {
    A4.1 - paper.margin() - if paper.header { 26.0 } else { 4.0 }
}

impl Grid<'_> {
    /// Prints a row of cells and gives the height of the page below it.
    fn row<'c>(
        &self,
        page: &mut Page,
        y: f64,
        cells: impl Iterator<Item = &'c str>,
        (font, height, back): (Font, f64, Option<&str>),
    ) -> f64 {
        let left = self.paper.margin();
        let [_, inner @ .., width] = self.edges.as_slice() else {
            return y - height;
        };
        let area = [left, y - height, *width, height];
        if let Some(back) = back {
            page.rect(area, back);
        }
        page.frame(area, 0.4, BORDER);
        for edge in inner {
            let x = left + edge;
            page.rule((x, y), (x, y - height), 0.4, BORDER);
        }
        let size = Num(self.size);
        let foot = Num(y - height / 2.0 - self.size * 0.35);
        let _ = write!(page.out, "BT\n/F{} {size} Tf\n{INK} rg\n", font.number());
        for (at, text) in cells.enumerate().filter(|(_, text)| !text.is_empty()) {
            let room = self.edges[at + 1] - self.edges[at] - CELL_PADDING;
            let (signs, width) = self.glyphs.clipped(text, font, self.size, room);
            let columns = self.data.columns_slice();
            let is_number = columns.get(at).is_some_and(|column| column.is_numeric);
            let spare = if is_number {
                (room - width).max(0.0)
            } else {
                0.0
            };
            let x = Num(left + self.edges[at] + CELL_PADDING / 2.0 + spare);
            let _ = writeln!(page.out, "1 0 0 1 {x} {foot} Tm");
            self.glyphs
                .push_signs(&mut page.out, signs, font, self.size);
        }
        page.out.push_str("ET\n");
        y - height
    }

    fn page(&self, at: usize, count: usize) -> Page {
        let mut page = Page::default();
        let mut y = self.top;
        let (first, others) = rows_on_pages(self.paper);
        let rows = if at == 0 {
            const SIZE: f64 = 20.0;
            let left = self.paper.margin();
            let right = A4.0 - left;
            let (title, _) = self
                .glyphs
                .clipped(self.paper.title, Font::Bold, SIZE, right - left);
            let foot = Num(y - 10.0 - SIZE);
            let _ = write!(
                page.out,
                "BT\n/F2 {SIZE} Tf\n{INK} rg\n1 0 0 1 {} {foot} Tm\n",
                Num(left)
            );
            self.glyphs
                .push_signs(&mut page.out, title, Font::Bold, SIZE);
            page.out.push_str("ET\n");
            y -= TITLE_HEIGHT;
            page.rule((left, y + 6.0), (right, y + 6.0), 0.7, BORDER);
            0..first
        } else {
            let start = first + (at - 1) * others;
            start..start + others
        };
        let head = self.data.headers_slice().iter().map(String::as_str);
        y = self.row(&mut page, y, head, (Font::Bold, HEAD_HEIGHT, Some(CARD)));
        for row in rows.start..rows.end.min(self.data.row_count_usize()) {
            let columns = 0..self.data.headers_slice().len();
            let cells = columns.map(|column| self.data.cell_str(row, column));
            let back = (row % 2 == 1).then_some(CARD);
            y = self.row(&mut page, y, cells, (Font::Regular, ROW_HEIGHT, back));
        }
        page.stamp(&self.glyphs, self.paper, at + 1, count);
        page
    }
}

pub(crate) fn print_csv(data: &CsvData, paper: Paper<'_>) -> Result<Printed, String> {
    let columns = data.headers_slice().len();
    let mut glyphs = Glyphs::default();
    for title in data
        .headers_slice()
        .iter()
        .map(String::as_str)
        .chain([paper.title])
    {
        glyphs.learn_text(title, Font::Bold);
    }
    glyphs.learn_text(paper.title, Font::Regular);
    let row_count = data.row_count_usize();
    for row in 0..row_count {
        for column in 0..columns {
            glyphs.learn_text(data.cell_str(row, column), Font::Regular);
        }
    }
    let (size, widths) = table_columns(data, paper);
    let mut edges = vec![0.0];
    edges.extend(widths.iter().scan(0.0, |end, width| {
        *end += width;
        Some(*end)
    }));
    let grid = Grid {
        data,
        paper,
        glyphs,
        size,
        edges,
        top: grid_top(paper),
    };
    let (first, others) = rows_on_pages(paper);
    let count = 1 + row_count.saturating_sub(first).div_ceil(others);
    let numbers: Vec<usize> = (0..count).collect();
    let sheets = on_all(&numbers, |_, at| {
        let page = grid.page(*at, count);
        (zlib_compress_fast(page.out.as_bytes()), page.links)
    });
    Ok(Printed {
        bytes: assemble(sheets, Vec::new(), &grid.glyphs.fonts, A4)?,
        missing: grid.glyphs.missing(),
    })
}

/* ── The file ── */

pub(crate) fn zlib_compress_fast(raw: &[u8]) -> Vec<u8> {
    let mut enc = ZlibEncoder::new(
        Vec::with_capacity((raw.len() / 3).max(64)),
        Compression::fast(),
    );
    let _ = enc.write_all(raw);
    enc.finish().unwrap_or_default()
}

/// Assembles pages of any size, given in points. Their streams can use the fonts F1 to F6.
pub(crate) fn pdf_from_streams(streams: &[String], page: (f64, f64)) -> Vec<u8> {
    let sheets = streams
        .iter()
        .map(|s| (zlib_compress_fast(s.as_bytes()), Vec::new()));
    // Only a font that is put in can fail.
    assemble(sheets.collect(), Vec::new(), &Fonts::default(), page).unwrap_or_default()
}

/// The number of the first picture's object, after the catalog, the list of pages, the resources and the fonts.
const PICTURES: usize = 4 + FONTS.len();

/// Puts the file together from packed pages with their links, the objects of the pictures and the fonts in use.
fn assemble(
    sheets: Vec<(Vec<u8>, Links)>,
    pictures: Vec<Option<Vec<Vec<u8>>>>,
    fonts: &Fonts,
    page: (f64, f64),
) -> Result<Vec<u8>, String> {
    // The first three are known at the end.
    let mut objects: Vec<Vec<u8>> = vec![Vec::new(); 3];
    let mut resources = "<< /Font <<".to_owned();
    for (at, name) in FONTS.iter().enumerate() {
        let _ = write!(resources, " /F{} {} 0 R", at + 1, objects.len() + 1);
        let font = format!(
            "<< /Type /Font /Subtype /Type1 /BaseFont /{name} /Encoding /WinAnsiEncoding >>"
        );
        objects.push(font.into_bytes());
    }
    let mut pictures_in_use = String::new();
    for (at, picture) in pictures.into_iter().enumerate() {
        let _ = write!(pictures_in_use, " /Im{at} {} 0 R", objects.len() + 1);
        // Every picture has two numbers, whether it needs the second or not.
        let mut picture = picture.unwrap_or_default();
        picture.resize(2, b"null".to_vec());
        objects.append(&mut picture);
    }
    let faces: Vec<usize> = (0..fonts.faces.len())
        .filter(|at| fonts.faces[*at].is_used())
        .collect();
    let first = objects.len() + 1;
    let faces_in_use = on_all(&faces, |at, face| {
        fonts.faces[*face].objects(*face, first + at * 5)
    });
    for (face, font) in faces.iter().zip(faces_in_use) {
        let _ = write!(resources, " /E{face} {} 0 R", objects.len() + 1);
        let font = font.ok_or("The PDF could not be written: a font cannot be read")?;
        objects.extend(font);
    }
    let _ = write!(resources, " >> /XObject <<{pictures_in_use} >> >>");
    objects[2] = resources.into_bytes();

    let mut kids = String::new();
    let count = sheets.len();
    for (content, links) in sheets {
        let head = format!(
            "<< /Filter /FlateDecode /Length {} >>\nstream\n",
            content.len()
        );
        objects.push([head.as_bytes(), &content, b"\nendstream"].concat());
        let mut sheet = format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {} {}] /Resources 3 0 R /Contents {} 0 R",
            Num(page.0),
            Num(page.1),
            objects.len()
        );
        if !links.is_empty() {
            sheet.push_str(" /Annots [");
            for ([left, bottom, right, top], link) in links {
                let area = [left, bottom, right, top]
                    .map(|side| Num(side).to_string())
                    .join(" ");
                let _ = write!(
                    sheet,
                    "<< /Type /Annot /Subtype /Link /Border [0 0 0] /Rect [{area}] /A << /S /URI /URI ({link}) >> >>"
                );
            }
            sheet.push(']');
        }
        sheet.push_str(" >>");
        objects.push(sheet.into_bytes());
        let _ = write!(kids, " {} 0 R", objects.len());
    }
    objects[0] = b"<< /Type /Catalog /Pages 2 0 R >>".to_vec();
    objects[1] = format!("<< /Type /Pages /Kids [{kids} ] /Count {count} >>").into_bytes();

    let size: usize = objects.iter().map(|object| object.len() + 48).sum();
    let mut out = Vec::with_capacity(size + 256);
    out.extend_from_slice(b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n");
    let mut table = String::new();
    for (at, object) in objects.iter().enumerate() {
        let _ = writeln!(table, "{:010} 00000 n ", out.len());
        out.extend_from_slice(format!("{} 0 obj\n", at + 1).as_bytes());
        out.extend_from_slice(object);
        out.extend_from_slice(b"\nendobj\n");
    }
    let table_at = out.len();
    let count = objects.len() + 1;
    let end = format!(
        "xref\n0 {count}\n0000000000 65535 f \n{table}trailer\n<< /Size {count} /Root 1 0 R >>\nstartxref\n{table_at}\n%%EOF\n"
    );
    out.extend_from_slice(end.as_bytes());
    Ok(out)
}
