//! Turns paragraphs and tables into strips: pieces as wide as the text and as high as a line or a row, which
//! `pdf` stacks on pages. Lengths are in points; inside a strip, `y` goes down from its top.

use std::collections::HashMap;
use std::sync::Arc;

use super::bidi::{is_rtl, mirrored, shaped, visual};
use super::fonts::{Choice, Fonts};
use super::media::{Picture, Pictures, load};
use super::model::{Align, Block, Inline, Marks, Para, Piece, Script, Table, color};
use super::read::{Document, SourceCell, SourceTable};
use super::styles::{
    Border, Borders, Counters, Line as Spacing, Look, ParaProps, RunProps, Stop, StyleKind, Styles,
    label, number_in,
};

/// The room beside the text of a cell where nothing is said, in twentieths of a point.
const CELL_PAD: i32 = 108;
const LINK_COLOR: [u8; 3] = [0x05, 0x63, 0xC1];
const PALE: [u8; 3] = [0x80, 0x80, 0x80];

pub(super) type Rgb = [u8; 3];

/// How signs are drawn.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Ink {
    pub(super) font: Choice,
    pub(super) size: f32,
    pub(super) color: Rgb,
    /// How far above the line they stand.
    rise: f32,
    underline: bool,
    strike: bool,
    back: Option<Rgb>,
    link: Option<usize>,
    /// Capitals for small letters, and how large.
    caps: Option<f32>,
}

/// Something to draw.
#[derive(Debug, Clone)]
pub(super) enum Op {
    /// Signs with the codes of their font, and whether each is a gap that `stretch` widens.
    Text {
        x: f32,
        y: f32,
        ink: usize,
        codes: Vec<(u16, bool)>,
        stretch: f32,
    },
    Fill {
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        color: Rgb,
    },
    Image {
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        picture: usize,
    },
    Link {
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        link: usize,
    },
}

/// Where a strip has to start.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum Start {
    #[default]
    Here,
    Page,
    Section(usize),
}

/// What a strip stays together with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum Keep {
    #[default]
    Free,
    /// The next line of its paragraph or row of its table.
    Line,
    /// The paragraph after its own.
    Next,
}

/// An edge of a cell.
pub(super) type Edge = Option<(f32, Rgb)>;

/// The part of a cell that is in one row.
#[derive(Debug, Clone)]
pub(super) struct Held {
    pub(super) x: f32,
    pub(super) width: f32,
    /// How far from its left edge the text starts.
    pub(super) pad: f32,
    pub(super) back: Option<Rgb>,
    /// Top, right, bottom and left.
    pub(super) edges: [Edge; 4],
    /// What is in it, and how far down.
    pub(super) strips: Vec<(f32, Strip)>,
}

#[derive(Debug, Clone)]
pub(super) enum Body {
    Ops(Vec<Op>),
    Row(Vec<Held>),
}

/// A line of text or a row of a table.
#[derive(Debug, Clone)]
pub(super) struct Strip {
    pub(super) start: Start,
    /// The room above it, which goes at the top of a page.
    pub(super) space: f32,
    pub(super) height: f32,
    /// Whether it stays on the page of the next one.
    pub(super) keep: Keep,
    /// Whether it is in a paragraph that stays with the next one.
    pub(super) chained: bool,
    /// The footnotes named in it.
    pub(super) notes: Vec<usize>,
    pub(super) body: Body,
    /// The rows to repeat above it at the top of a page.
    pub(super) head: Option<Arc<Vec<Strip>>>,
}

impl Strip {
    fn new(space: f32, height: f32, body: Body) -> Self {
        Self {
            start: Start::Here,
            space,
            height,
            keep: Keep::Free,
            chained: false,
            notes: Vec::new(),
            body,
            head: None,
        }
    }

    pub(super) fn starting(start: Start) -> Self {
        Self {
            start,
            ..Self::new(0.0, 0.0, Body::Ops(Vec::new()))
        }
    }
}

/// Strips one below the other.
#[derive(Debug, Clone, Default)]
pub(super) struct Stack {
    pub(super) strips: Vec<Strip>,
    /// The room below the last paragraph.
    pub(super) after: f32,
    /// The style of the last paragraph, and whether it stands close to others of its style.
    last: Option<(Option<String>, bool)>,
    /// Whether the last paragraph leaves the room below it to be chosen, and whether it is in a list.
    auto: (bool, bool),
    /// The lines and color around the last paragraph, and whether a line below it was drawn.
    frame: Option<(Borders, Option<String>, bool)>,
}

impl Stack {
    pub(super) fn height(&self) -> f32 {
        self.strips
            .iter()
            .map(|strip| strip.space + strip.height)
            .sum::<f32>()
            + self.after
    }

    /// Forgets the last paragraph: what follows does not stand next to it.
    fn end(&mut self) {
        self.after = 0.0;
        self.last = None;
        self.auto = (false, false);
        self.frame = None;
    }

    pub(super) fn start(&mut self, start: Start) {
        self.strips.push(Strip::starting(start));
        self.end();
    }
}

/// A document whose text is being set.
pub(super) struct Text<'d> {
    pub(super) doc: &'d Document,
    pub(super) counters: Counters,
    /// The number of the page and how many there are, above and below the text.
    pub(super) page: Option<(String, String)>,
    /// Whether this is the inside of a box.
    pub(super) inside: bool,
    /// The width of the page's text and the height a picture can have.
    pub(super) wide: f32,
    pub(super) tall: f32,
    /// How far a table may reach over the edge of the text.
    pub(super) spill: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Sort {
    Sign,
    Space,
    Tab,
    Break,
    PageBreak,
    Image(usize, f32),
    Note(usize),
}

/// One sign of a paragraph.
#[derive(Debug, Clone, Copy)]
struct Atom {
    sort: Sort,
    code: u16,
    c: char,
    ink: usize,
    width: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum End {
    Wrap,
    Break,
    Page,
    Last,
}

/// Which signs are on a line; `shown` is where the spaces at its end start.
#[derive(Debug, Clone, Copy)]
struct Line {
    from: usize,
    shown: usize,
    to: usize,
    width: f32,
    end: End,
}

/// Where the lines of a paragraph start and end.
struct Room<'s> {
    first: f32,
    left: f32,
    right: f32,
    stops: &'s [Stop],
    /// How far apart tabs stop after those.
    tab: f32,
}

/// Everything a PDF is made of, except for its pages.
pub(super) struct Press {
    pub(super) fonts: Fonts,
    pub(super) inks: Vec<Ink>,
    ink_ids: HashMap<(Option<String>, Marks), usize>,
    swapped: HashMap<(usize, usize), usize>,
    pub(super) pictures: Vec<Arc<Picture>>,
    picture_ids: HashMap<String, Option<usize>>,
    loaded: Pictures,
    pub(super) links: Vec<String>,
    pub(super) notes: Vec<Vec<Strip>>,
    pub(super) endnotes: Vec<String>,
}

fn pt(twips: i32) -> f32 {
    twips as f32 / 20.0
}

fn rgb(text: &str) -> Option<Rgb> {
    let text = color(text)?;
    let part = |at: usize| u8::from_str_radix(&text[at..at + 2], 16).ok();
    Some([part(1)?, part(3)?, part(5)?])
}

/// Signs lines can be broken at without a space, as in Chinese and Japanese.
fn is_ideograph(c: char) -> bool {
    matches!(c, '\u{2E80}'..='\u{9FFF}' | '\u{AC00}'..='\u{D7AF}' | '\u{F900}'..='\u{FAFF}' | '\u{FF00}'..='\u{FFEF}' | '\u{20000}'..='\u{3FFFF}')
}

/// Signs that do not start a line.
fn stays_with_last(c: char) -> bool {
    matches!(
        c,
        '、' | '。'
            | '，'
            | '．'
            | '）'
            | '」'
            | '』'
            | '】'
            | '》'
            | '〉'
            | '！'
            | '？'
            | '：'
            | '；'
            | 'ー'
            | '々'
            | '”'
            | '’'
    ) || c.is_ascii_punctuation() && !matches!(c, '(' | '[' | '{' | '<')
}

/// Signs that do not end a line.
fn stays_with_next(c: char) -> bool {
    matches!(
        c,
        '（' | '「' | '『' | '【' | '《' | '〈' | '“' | '‘' | '(' | '[' | '{'
    )
}

/// What a bullet of the symbol fonts looks like.
fn bullet(text: &str) -> String {
    text.chars()
        .map(|c| match u32::from(c) {
            0xF0A7 => '▪',
            0xF0D8 => '➢',
            0xF0FC => '✓',
            0xF076 => '❖',
            0xF0A8 | 0xF06F | 0xF071 => '☐',
            0xF0E0 | 0xF0F0 => '→',
            0xF02D => '–',
            0xE000..=0xF8FF => '•',
            _ => c,
        })
        .collect()
}

/// The place the text after a tab goes to.
fn next_stop(room: &Room<'_>, x: f32) -> Stop {
    let left = room.left;
    let plain = |at: f32| Stop {
        at: (at * 20.0) as i32,
        align: Align::Left,
        dots: false,
    };
    let found = room
        .stops
        .iter()
        .find(|stop| pt(stop.at) > x + 0.05)
        .copied();
    // Where the other lines start is a stop too.
    if x + 0.05 < left && found.is_none_or(|stop| pt(stop.at) > left) {
        return plain(left);
    }
    found.unwrap_or_else(|| plain((((x + 0.05) / room.tab).floor() + 1.0) * room.tab))
}

/// Breaks a paragraph into lines, setting how wide its tabs are.
fn break_lines(atoms: &mut [Atom], room: &Room<'_>) -> Vec<Line> {
    let mut lines = Vec::new();
    let mut from = 0;
    let mut start = room.first;
    let mut x = start;
    // After the last sign that is not a space: its place and `x`.
    let mut solid = (0, x);
    // The last place to break at, with `solid` there.
    let mut cut: Option<(usize, (usize, f32))> = None;
    let mut at = 0;
    while at < atoms.len() {
        let atom = atoms[at];
        let mut width = atom.width;
        match atom.sort {
            Sort::Break | Sort::PageBreak => {
                lines.push(Line {
                    from,
                    shown: solid.0.max(from),
                    to: at + 1,
                    width: solid.1 - start,
                    end: if atom.sort == Sort::Break {
                        End::Break
                    } else {
                        End::Page
                    },
                });
                at += 1;
                from = at;
                start = room.left;
                x = start;
                solid = (at, x);
                cut = None;
                continue;
            }
            Sort::Space => {
                x += width;
                at += 1;
                cut = Some((at, solid));
                continue;
            }
            Sort::Tab => {
                let stop = next_stop(room, x);
                let ahead: f32 = if stop.align == Align::Left {
                    0.0
                } else {
                    atoms[at + 1..]
                        .iter()
                        .take_while(|next| {
                            !matches!(next.sort, Sort::Tab | Sort::Break | Sort::PageBreak)
                        })
                        .map(|next| next.width)
                        .sum()
                };
                let part = if stop.align == Align::Center {
                    0.5
                } else {
                    1.0
                };
                // A stop at the edge of the text or beyond it still holds what ends there.
                let to = if stop.align == Align::Left {
                    pt(stop.at)
                } else {
                    pt(stop.at).min(room.right)
                };
                width =
                    (to - x - ahead * part).max(if stop.align == Align::Left { 0.0 } else { 2.0 });
                atoms[at].width = width;
            }
            Sort::Sign | Sort::Image(..) | Sort::Note(_) => {
                if at > from
                    && is_ideograph(atom.c)
                    && !stays_with_last(atom.c)
                    && !stays_with_next(atoms[at - 1].c)
                {
                    cut = Some((at, solid));
                }
            }
        }
        if x + width > room.right + 0.02 && at > from && width > 0.0 {
            let (to, end) = cut.filter(|(to, _)| *to > from).unwrap_or((at, solid));
            lines.push(Line {
                from,
                shown: end.0.max(from),
                to,
                width: end.1 - start,
                end: End::Wrap,
            });
            from = to;
            at = to;
            start = room.left;
            x = start;
            solid = (at, x);
            cut = None;
            continue;
        }
        x += width;
        at += 1;
        solid = (at, x);
        let breaks = match atom.sort {
            Sort::Tab => true,
            Sort::Sign => {
                matches!(atom.c, '-' | '–' | '—' | '\u{200B}')
                    || is_ideograph(atom.c)
                        && !stays_with_next(atom.c)
                        && atoms.get(at).is_none_or(|next| !stays_with_last(next.c))
            }
            _ => false,
        };
        if breaks {
            cut = Some((at, solid));
        }
    }
    lines.push(Line {
        from,
        shown: solid.0.max(from),
        to: at,
        width: solid.1 - start,
        end: End::Last,
    });
    lines
}

fn edge(candidates: [&Option<Border>; 3]) -> Edge {
    let border = candidates.into_iter().flatten().next()?;
    (border.width > 0.0).then(|| {
        (
            border.width.clamp(0.25, 12.0) as f32,
            rgb(&border.color).unwrap_or_default(),
        )
    })
}

impl Press {
    pub(super) fn new() -> Self {
        Self {
            fonts: Fonts::default(),
            inks: Vec::new(),
            ink_ids: HashMap::new(),
            swapped: HashMap::new(),
            pictures: Vec::new(),
            picture_ids: HashMap::new(),
            loaded: Pictures::default(),
            links: Vec::new(),
            notes: Vec::new(),
            endnotes: Vec::new(),
        }
    }

    fn add_ink(&mut self, ink: Ink) -> usize {
        self.inks.push(ink);
        self.inks.len() - 1
    }

    /// The ink for text in a paragraph style with marks on it.
    fn ink(
        &mut self,
        styles: &Styles,
        style: Option<&str>,
        marks: &Marks,
    ) -> Result<usize, String> {
        let key = (style.map(str::to_owned), marks.clone());
        if let Some(known) = self.ink_ids.get(&key) {
            return Ok(*known);
        }
        let base: Look = styles.look(style, None, None, &RunProps::default());
        let name = match &marks.font {
            Some(font) => font.as_str(),
            None if marks.code => "Consolas",
            None => &base.font,
        };
        let font = self
            .fonts
            .choose(name, base.bold || marks.bold, base.italic || marks.italic)?;
        let full = marks.size.unwrap_or(base.size).clamp(2, 3276) as f32 / 2.0;
        let script = if marks.script == Script::None {
            base.script
        } else {
            marks.script
        };
        let (size, rise) = match script {
            Script::None => (full, 0.0),
            Script::Super => (full * 0.65, full * 0.35),
            Script::Sub => (full * 0.65, full * -0.14),
        };
        // A jump inside the document looks like the text around it.
        let link = marks.link.as_deref().filter(|link| !link.starts_with('#'));
        let link_look = || {
            let id = styles
                .named("Hyperlink", StyleKind::Character)
                .map(|style| style.id.as_str());
            let look = styles.look(style, None, id, &RunProps::default());
            look.color
                .filter(|_| id.is_some())
                .as_deref()
                .and_then(rgb)
                .unwrap_or(LINK_COLOR)
        };
        let color = match marks.color.as_deref().and_then(rgb) {
            Some(color) => color,
            None if link.is_some() => link_look(),
            None => base.color.as_deref().and_then(rgb).unwrap_or_default(),
        };
        let back = [
            &marks.highlight,
            &marks.background,
            &base.highlight,
            &base.shade,
        ];
        let ink = Ink {
            font,
            size,
            color,
            rise,
            underline: base.underline || marks.underline || link.is_some(),
            strike: base.strike || marks.strike,
            back: back.into_iter().flatten().find_map(|color| rgb(color)),
            link: link.map(|link| self.link(link)),
            caps: if base.caps {
                Some(1.0)
            } else {
                base.small_caps.then_some(0.8)
            },
        };
        let at = self.add_ink(ink);
        self.ink_ids.insert(key, at);
        Ok(at)
    }

    fn link(&mut self, link: &str) -> usize {
        self.links
            .iter()
            .position(|known| known == link)
            .unwrap_or_else(|| {
                self.links.push(link.to_owned());
                self.links.len() - 1
            })
    }

    /// The same ink with another font.
    fn ink_with(&mut self, ink: usize, face: usize) -> usize {
        if self.inks[ink].font.face == face {
            return ink;
        }
        if let Some(known) = self.swapped.get(&(ink, face)) {
            return *known;
        }
        let mut other = self.inks[ink].clone();
        other.font.face = face;
        let at = self.add_ink(other);
        self.swapped.insert((ink, face), at);
        at
    }

    /// The same ink for small letters written as capitals.
    fn small_ink(&mut self, ink: usize, scale: f32) -> usize {
        // No font has this number.
        let key = (ink, usize::MAX);
        if let Some(known) = self.swapped.get(&key) {
            return *known;
        }
        let mut other = self.inks[ink].clone();
        other.size *= scale;
        let at = self.add_ink(other);
        self.swapped.insert(key, at);
        at
    }

    /// Whether a letter is drawn in the shape it takes. A font that has only the plain letter keeps it; for one that
    /// has neither, another font has to do.
    fn takes_shape(&mut self, shape: char, letter: char, face: usize) -> bool {
        let is_own = |found: Option<(usize, u16, f32)>| found.is_some_and(|(own, ..)| own == face);
        let found = self.fonts.glyph(face, shape);
        is_own(found) || found.is_some() && !is_own(self.fonts.glyph(face, letter))
    }

    fn sign(&mut self, drawn: char, meant: char, ink: usize) -> Option<Atom> {
        let face = self.inks[ink].font.face;
        let has_shape = drawn == meant || self.takes_shape(drawn, meant, face);
        let (face, code, width) = self
            .fonts
            .glyph(face, if has_shape { drawn } else { meant })?;
        let ink = self.ink_with(ink, face);
        Some(Atom {
            sort: Sort::Sign,
            code,
            c: meant,
            ink,
            width: width * self.inks[ink].size,
        })
    }

    fn push_text(&mut self, text: &str, ink: usize, out: &mut Vec<Atom>) {
        let plain = |sort: Sort, c: char| Atom {
            sort,
            code: 0,
            c,
            ink,
            width: 0.0,
        };
        let face = self.inks[ink].font.face;
        let signs = shaped(text, |both| self.takes_shape(both, 'ل', face));
        for (drawn, meant) in signs {
            match meant {
                '\t' => out.push(plain(Sort::Tab, meant)),
                '\n' => out.push(plain(Sort::Break, meant)),
                ' ' => {
                    if let Some(atom) = self.sign(' ', ' ', ink) {
                        out.push(Atom {
                            sort: Sort::Space,
                            ink,
                            ..atom
                        });
                    }
                }
                '\u{A0}' | '\u{202F}' => out.extend(self.sign(' ', '\u{A0}', ink)),
                '\u{2011}' => out.extend(self.sign('-', '\u{2011}', ink)),
                '\u{200B}' => out.push(plain(Sort::Sign, meant)),
                // Signs that only steer the text.
                '\u{AD}'
                | '\u{200C}'..='\u{200F}'
                | '\u{202A}'..='\u{202E}'
                | '\u{2060}'..='\u{206F}'
                | '\u{FE00}'..='\u{FE0F}'
                | '\u{FEFF}' => {}
                _ if meant.is_control() => {}
                _ => match self.inks[ink].caps {
                    Some(scale) if drawn == meant => {
                        let ink = if meant.is_lowercase() {
                            self.small_ink(ink, scale)
                        } else {
                            ink
                        };
                        for c in meant.to_uppercase() {
                            let atom = self.sign(c, c, ink).or_else(|| self.sign('?', c, ink));
                            out.extend(atom);
                        }
                    }
                    _ => {
                        let atom = self
                            .sign(drawn, meant, ink)
                            .or_else(|| self.sign('?', meant, ink));
                        out.extend(atom);
                    }
                },
            }
        }
    }

    fn picture(&mut self, src: &str) -> Option<usize> {
        if let Some(known) = self.picture_ids.get(src) {
            return *known;
        }
        let found = load(src, &self.loaded).ok().map(|picture| {
            self.pictures.push(picture);
            self.pictures.len() - 1
        });
        self.picture_ids.insert(src.to_owned(), found);
        found
    }

    /// The text of a note at the foot of the page.
    fn note(&mut self, text: &Text<'_>, content: &str) -> Result<(usize, String), String> {
        let number = (self.notes.len() + 1).to_string();
        let styles = &text.doc.defs.styles;
        let style = styles
            .named("footnote text", StyleKind::Paragraph)
            .map(|style| style.id.as_str());
        let size = style.is_none().then_some(20);
        let marks = |script: Script| Marks {
            size,
            script,
            ..Marks::default()
        };
        let mut atoms = Vec::new();
        let raised = self.ink(styles, style, &marks(Script::Super))?;
        let plain = self.ink(styles, style, &marks(Script::None))?;
        self.push_text(&number, raised, &mut atoms);
        self.push_text(&format!(" {content}"), plain, &mut atoms);
        let mut strips = Vec::new();
        self.plain_lines(&mut atoms, plain, 0.0, text.wide, Align::Left, &mut strips);
        self.notes.push(strips);
        Ok((self.notes.len() - 1, number))
    }

    /// Adds a paragraph of plain text.
    pub(super) fn set_plain(
        &mut self,
        text: &Text<'_>,
        content: &str,
        marks: &Marks,
        width: f32,
        out: &mut Stack,
    ) -> Result<(), String> {
        let ink = self.ink(&text.doc.defs.styles, None, marks)?;
        let mut atoms = Vec::new();
        self.push_text(content, ink, &mut atoms);
        self.plain_lines(&mut atoms, ink, 0.0, width, Align::Left, &mut out.strips);
        Ok(())
    }

    /// Sets lines of plain text.
    fn plain_lines(
        &mut self,
        atoms: &mut [Atom],
        ink: usize,
        left: f32,
        right: f32,
        align: Align,
        out: &mut Vec<Strip>,
    ) {
        let room = Room {
            first: left,
            left,
            right,
            stops: &[],
            tab: 36.0,
        };
        for line in break_lines(atoms, &room) {
            let (above, below) = self.reach(&atoms[line.from..line.to], ink);
            let ops = self.draw(atoms, line, (left, right), above, align, false);
            out.push(Strip::new(0.0, above + below, Body::Ops(ops)));
        }
    }

    /// The text of something that has no other way to be shown.
    fn aside(
        &mut self,
        text: &Text<'_>,
        name: &str,
        content: &str,
        width: f32,
        out: &mut Stack,
    ) -> Result<(), String> {
        let is_framed = name == "Text box";
        let placeholder = format!("[{name}]");
        let (content, color) = match content.trim() {
            "" if matches!(
                name,
                "Shape" | "Ink" | "Object" | "Drawing" | "Text box" | "Section break"
            ) =>
            {
                return Ok(());
            }
            "" => (placeholder.as_str(), Some("#808080".to_owned())),
            content => (content, None),
        };
        let marks = Marks {
            color,
            ..Marks::default()
        };
        let ink = self.ink(&text.doc.defs.styles, None, &marks)?;
        let mut atoms = Vec::new();
        self.push_text(content, ink, &mut atoms);
        let pad = if is_framed {
            6.0f32.min(width / 4.0)
        } else {
            0.0
        };
        let align = if name == "Equation" {
            Align::Center
        } else {
            Align::Left
        };
        let mut strips = Vec::new();
        self.plain_lines(&mut atoms, ink, pad, width - pad, align, &mut strips);
        let count = strips.len();
        for (at, strip) in strips.iter_mut().enumerate() {
            if at == 0 {
                strip.space = out.after.max(4.0);
            }
            if let (true, Body::Ops(ops)) = (is_framed, &mut strip.body) {
                let line = |x: f32, y: f32, width: f32, height: f32| Op::Fill {
                    x,
                    y,
                    width,
                    height,
                    color: PALE,
                };
                ops.push(line(0.0, 0.0, 0.5, strip.height));
                ops.push(line(width - 0.5, 0.0, 0.5, strip.height));
                if at == 0 {
                    ops.push(line(0.0, 0.0, width, 0.5));
                }
                if at + 1 == count {
                    ops.push(line(0.0, strip.height, width, 0.5));
                }
            }
        }
        out.strips.append(&mut strips);
        out.end();
        out.after = 8.0;
        Ok(())
    }

    /// How far signs reach above and below their line.
    fn reach(&self, atoms: &[Atom], base: usize) -> (f32, f32) {
        let mut out: Option<(f32, f32)> = None;
        let mut last = usize::MAX;
        let mut add = |above: f32, below: f32| {
            let old = out.unwrap_or((0.0, 0.0));
            out = Some((old.0.max(above), old.1.max(below)));
        };
        let of = |ink: usize| {
            let ink = &self.inks[ink];
            let face = &self.fonts.faces[ink.font.face];
            // Raised and lowered signs leave the line as it is.
            let size = if ink.rise == 0.0 {
                ink.size
            } else {
                ink.size / 0.65
            };
            (face.ascent * size, (face.descent + face.gap) * size)
        };
        for atom in atoms {
            match atom.sort {
                Sort::Image(_, height) => add(height, of(base).1),
                Sort::Sign | Sort::Space | Sort::Tab if atom.ink != last => {
                    last = atom.ink;
                    let (above, below) = of(atom.ink);
                    add(above, below);
                }
                _ => {}
            }
        }
        out.unwrap_or_else(|| of(base))
    }

    /// Draws a line whose letters stand on `foot`, between `left` and `right`.
    fn draw(
        &mut self,
        atoms: &[Atom],
        line: Line,
        (left, right): (f32, f32),
        foot: f32,
        align: Align,
        from_right: bool,
    ) -> Vec<Op> {
        let shown = &atoms[line.from..line.shown];
        let slack = (right - left - line.width).max(0.0);
        let last_tab = shown.iter().rposition(|atom| atom.sort == Sort::Tab);
        let gaps = shown
            .iter()
            .skip(last_tab.map_or(0, |at| at + 1))
            .filter(|atom| atom.sort == Sort::Space)
            .count();
        let is_full = align == Align::Justify && line.end == End::Wrap && gaps > 0;
        let stretch = if is_full { slack / gaps as f32 } else { 0.0 };
        let mut x = left
            + match align {
                Align::Center => slack / 2.0,
                Align::Right => slack,
                Align::Justify if from_right && !is_full => slack,
                _ => 0.0,
            };
        let order: Vec<(usize, bool)> = if from_right || shown.iter().any(|atom| is_rtl(atom.c)) {
            let signs: Vec<char> = shown.iter().map(|atom| atom.c).collect();
            visual(&signs, from_right)
        } else {
            (0..shown.len()).map(|at| (at, false)).collect()
        };

        let mut backs = Vec::new();
        let mut ops = Vec::new();
        let mut at = 0;
        while let Some(&(place, _)) = order.get(at) {
            let atom = shown[place];
            let ink = self.inks[atom.ink].clone();
            let from = x;
            match atom.sort {
                Sort::Sign | Sort::Space => {
                    let widen = if last_tab.is_none_or(|tab| place > tab) {
                        stretch
                    } else {
                        0.0
                    };
                    let mut codes = Vec::new();
                    while let Some(&(place, turned)) = order.get(at) {
                        let next = shown[place];
                        if next.ink != atom.ink || !matches!(next.sort, Sort::Sign | Sort::Space) {
                            break;
                        }
                        at += 1;
                        let is_gap = next.sort == Sort::Space;
                        x += next.width + if is_gap { widen } else { 0.0 };
                        if next.c == '\u{200B}' {
                            continue;
                        }
                        let turned = mirrored(next.c).filter(|_| turned);
                        let code = turned
                            .and_then(|c| self.fonts.glyph(ink.font.face, c))
                            .map_or(next.code, |(_, code, _)| code);
                        codes.push((code, is_gap));
                    }
                    if !codes.is_empty() {
                        ops.push(Op::Text {
                            x: from,
                            y: foot - ink.rise,
                            ink: atom.ink,
                            codes,
                            stretch: widen,
                        });
                    }
                }
                Sort::Tab => {
                    at += 1;
                    x += atom.width;
                    if atom.code != 0
                        && let Some((face, code, width)) = self.fonts.glyph(ink.font.face, '.')
                        && face == ink.font.face
                    {
                        // Dots that lead to the text after the tab.
                        let step = (width * ink.size).max(0.5);
                        let count = ((atom.width - 2.0) / step).floor().clamp(0.0, 2000.0);
                        ops.push(Op::Text {
                            x: x - 1.0 - count * step,
                            y: foot,
                            ink: atom.ink,
                            codes: vec![(code, false); count as usize],
                            stretch: 0.0,
                        });
                    }
                }
                Sort::Image(picture, height) => {
                    at += 1;
                    x += atom.width;
                    ops.push(Op::Image {
                        x: from,
                        y: foot - height,
                        width: atom.width,
                        height,
                        picture,
                    });
                }
                Sort::Break | Sort::PageBreak | Sort::Note(_) => {
                    at += 1;
                    continue;
                }
            }
            let width = x - from;
            let face = &self.fonts.faces[ink.font.face];
            let fill = |ops: &mut Vec<Op>, y: f32, height: f32, color: Rgb| {
                ops.push(Op::Fill {
                    x: from,
                    y,
                    width,
                    height,
                    color,
                });
            };
            if matches!(atom.sort, Sort::Image(..)) {
                // Lines do not cross pictures.
            } else {
                if let Some(color) = ink.back {
                    let top = foot - ink.rise - face.ascent * ink.size;
                    fill(
                        &mut backs,
                        top,
                        (face.ascent + face.descent) * ink.size,
                        color,
                    );
                }
                let thick = (ink.size * 0.05).max(0.4);
                if ink.underline {
                    fill(
                        &mut ops,
                        foot - ink.rise.min(0.0) + ink.size * 0.09,
                        thick,
                        ink.color,
                    );
                }
                if ink.strike {
                    fill(
                        &mut ops,
                        foot - ink.rise - ink.size * 0.27,
                        thick,
                        ink.color,
                    );
                }
            }
            if let Some(link) = ink.link {
                let height = match atom.sort {
                    Sort::Image(_, height) => height,
                    _ => ink.size,
                };
                ops.push(Op::Link {
                    x: from,
                    y: foot - height,
                    width,
                    height: height + ink.size * 0.2,
                    link,
                });
            }
        }
        backs.append(&mut ops);
        backs
    }

    /// The signs of a paragraph. What cannot stand in a line goes to `asides`.
    fn atoms(
        &mut self,
        text: &Text<'_>,
        style: Option<&str>,
        inlines: &[Inline],
        width: f32,
        asides: &mut Vec<(String, String)>,
    ) -> Result<Vec<Atom>, String> {
        let styles = &text.doc.defs.styles;
        let mut out = Vec::new();
        for Inline { piece, marks } in inlines {
            let ink = self.ink(styles, style, marks)?;
            let bare = |sort: Sort, c: char, width: f32| Atom {
                sort,
                code: 0,
                c,
                ink,
                width,
            };
            match piece {
                Piece::Text(content) => self.push_text(content, ink, &mut out),
                Piece::Break => out.push(bare(Sort::Break, '\n', 0.0)),
                Piece::Image(image) => {
                    let Some(picture) = self.picture(&image.src) else {
                        asides.push(("Picture".to_owned(), image.alt.clone()));
                        continue;
                    };
                    let own = &self.pictures[picture];
                    let ratio = own.height as f32 / own.width.max(1) as f32;
                    let (wide, high) = match (image.width, image.height) {
                        (Some(w), Some(h)) => (w as f32, h as f32),
                        (Some(w), None) => (w as f32, w as f32 * ratio),
                        (None, Some(h)) => (h as f32 / ratio.max(0.001), h as f32),
                        (None, None) => (own.width as f32, own.height as f32),
                    };
                    let (wide, high) = ((wide * 0.75).max(0.1), (high * 0.75).max(0.1));
                    let scale = (width / wide).min(text.tall / high).min(1.0);
                    out.push(bare(
                        Sort::Image(picture, high * scale),
                        '\u{FFFC}',
                        wide * scale,
                    ));
                }
                Piece::Opaque(opaque) => match opaque.label.as_str() {
                    "Page break" => out.push(bare(Sort::PageBreak, '\n', 0.0)),
                    "Column break" => out.push(bare(Sort::Break, '\n', 0.0)),
                    kind @ ("Footnote" | "Endnote") => {
                        let raised = Marks {
                            script: Script::Super,
                            ..Marks::default()
                        };
                        let raised = self.ink(styles, style, &raised)?;
                        if kind == "Footnote" {
                            let (note, number) = self.note(text, &opaque.text)?;
                            self.push_text(&number, raised, &mut out);
                            out.push(bare(Sort::Note(note), '\u{FFFC}', 0.0));
                        } else {
                            self.endnotes.push(opaque.text.clone());
                            let number = number_in(self.endnotes.len() as i32, "lowerRoman");
                            self.push_text(&number, raised, &mut out);
                        }
                    }
                    "Page number" => {
                        let counts_all = || {
                            let range = text
                                .doc
                                .objects
                                .get(&opaque.id)
                                .map(|object| object.range.clone());
                            range
                                .and_then(|range| text.doc.main.xml.get(range))
                                .is_some_and(|xml| {
                                    xml.contains("NUMPAGES") || xml.contains("SECTIONPAGES")
                                })
                        };
                        let shown = match &text.page {
                            Some((_, count)) if counts_all() => count,
                            Some((number, _)) => number,
                            None => &opaque.text,
                        };
                        self.push_text(shown, ink, &mut out);
                    }
                    "Text box"
                    | "Shape"
                    | "Chart"
                    | "Diagram"
                    | "Picture"
                    | "Ink"
                    | "Object"
                    | "Embedded spreadsheet"
                    | "Embedded object"
                    | "Drawing" => asides.push((opaque.label.clone(), opaque.text.clone())),
                    _ => self.push_text(&opaque.text, ink, &mut out),
                },
            }
        }
        Ok(out)
    }

    fn para(
        &mut self,
        text: &mut Text<'_>,
        para: &Para,
        width: f32,
        out: &mut Stack,
    ) -> Result<(), String> {
        let doc = text.doc;
        let (styles, numbering) = (&doc.defs.styles, &doc.defs.numbering);
        let known = doc.source(para.src).and_then(|at| doc.para(at));
        let none = ParaProps::default();
        let own = known.map_or(&none, |known| &known.own);
        let style = own.style.as_deref();
        let cell = known.and_then(|known| known.cell.as_deref());
        let mut set = styles.para_look(style, cell.map(|cell| &cell.para));
        let mut sign = String::new();
        if let Some((num, ilvl)) = numbering.of(own, styles) {
            let values = text.counters.next(numbering, num, ilvl);
            sign = label(numbering, num, ilvl, &values);
            if let Some(level) = numbering.level(num, ilvl) {
                // The list says where its items stand, unless their style, which names the list, does.
                let by_style = if own.num.is_none() {
                    styles.para_of(style)
                } else {
                    ParaProps::default()
                };
                if by_style.left.is_none() {
                    set.left = level.left.or(set.left);
                }
                if by_style.first.is_none() {
                    set.first = level.first.or(set.first);
                }
                if level.format == "bullet" {
                    sign = bullet(&sign);
                }
            }
        }
        set.merge(own);

        let from_right = known.is_some_and(|known| known.bidi);
        let align = set.visible_align().unwrap_or(Align::Left);
        let (mut left, mut right) = (pt(set.left.unwrap_or(0)), pt(set.right.unwrap_or(0)));
        if from_right {
            std::mem::swap(&mut left, &mut right);
        }
        let mut right = width - right;
        if right - left < 8.0 {
            (left, right) = (0.0, width);
        }
        let first = left
            + if from_right {
                0.0
            } else {
                pt(set.first.unwrap_or(0))
            };
        let first = first.min(right - 4.0);

        let base = self.ink(styles, style, &Marks::default())?;
        let mut asides = Vec::new();
        let mut atoms = self.atoms(text, style, &para.inlines, right - left, &mut asides)?;

        // The number or bullet of an item is as large as its text.
        let mut mark: Vec<Atom> = Vec::new();
        let mut room = Room {
            first,
            left,
            right,
            stops: &set.tabs,
            tab: pt(doc.defs.habits.tab),
        };
        if !sign.is_empty() {
            let of_text = para
                .inlines
                .iter()
                .find(|inline| matches!(inline.piece, Piece::Text(_)));
            let marks = Marks {
                size: of_text.and_then(|inline| inline.marks.size),
                font: of_text.and_then(|inline| inline.marks.font.clone()),
                ..Marks::default()
            };
            let ink = self.ink(styles, style, &marks)?;
            self.push_text(&sign, ink, &mut mark);
            let wide: f32 = mark.iter().map(|atom| atom.width).sum();
            if !from_right {
                room.first = pt(next_stop(&room, first + wide).at).min(right - 4.0);
            }
        }
        let lines = break_lines(&mut atoms, &room);
        self.lead(&mut atoms, &lines, &room);

        // Where paragraphs of one style follow each other, the room between them can go.
        let key = style.map(str::to_owned);
        let is_same = out.last.as_ref().is_some_and(|(last, _)| *last == key);
        let is_close = set.contextual == Some(true);
        let before = if is_close && is_same {
            0.0
        } else {
            pt(set.before.unwrap_or(0)).max(0.0)
        };
        let last_close = out.last.as_ref().is_some_and(|(_, close)| *close);
        let after = if last_close && is_same {
            0.0
        } else {
            out.after
        };
        // Room that is left to be chosen is what a web page would have: the larger of the two, none between the
        // items of a list and none at the top.
        let (auto_before, auto_after) =
            (set.auto_before == Some(true), set.auto_after == Some(true));
        let in_list = !sign.is_empty();
        let both_in_list = in_list && out.auto.1;
        let gap = if auto_before || out.auto.0 {
            let before = if auto_before && (both_in_list || out.strips.is_empty()) {
                0.0
            } else {
                before
            };
            let after = if out.auto.0 && both_in_list {
                0.0
            } else {
                after
            };
            before.max(after)
        } else if doc.defs.habits.adds_room {
            before + after
        } else {
            before.max(after)
        };

        let end_ink = match known
            .and_then(|known| known.end_size)
            .filter(|_| atoms.is_empty())
        {
            Some(size) => {
                let marks = Marks {
                    size: Some(size),
                    ..Marks::default()
                };
                self.ink(styles, style, &marks)?
            }
            None => base,
        };

        let shade = set.shade.clone().filter(|shade| !shade.is_empty());
        let has_frame = shade.is_some() || set.borders != Borders::default();
        let goes_on = has_frame
            && out
                .frame
                .as_ref()
                .is_some_and(|(borders, own, _)| *borders == set.borders && *own == shade);
        if goes_on
            && let Some((_, _, true)) = out.frame
            && let Some(Strip {
                body: Body::Ops(ops),
                ..
            }) = out.strips.last_mut()
        {
            ops.pop();
        }
        let [top, right_edge, bottom, left_edge] = {
            let borders = &set.borders;
            [&borders.top, &borders.right, &borders.bottom, &borders.left]
                .map(|border| edge([border, &None, &None]))
        };

        let count = lines.len();
        let mut starts_page = set.break_before == Some(true);
        for (at, line) in lines.iter().enumerate() {
            // Nothing follows a page break at the end of a paragraph.
            if at > 0 && at + 1 == count && line.from == line.to && starts_page {
                break;
            }
            let on_line = &atoms[line.from..line.to];
            let (above, below) = self.reach(on_line, end_ink);
            let natural = above + below;
            let (mut height, mut foot) = match set.line {
                None => (natural, above),
                Some(Spacing::Multiple(n)) => {
                    let has_picture = on_line
                        .iter()
                        .any(|atom| matches!(atom.sort, Sort::Image(..)));
                    let height = natural * (n.clamp(24, 24_000) as f32 / 240.0);
                    if height < natural && !has_picture {
                        (height, above - (natural - height))
                    } else if has_picture {
                        (natural, above)
                    } else {
                        (height, above)
                    }
                }
                Some(Spacing::Exact(n)) => (pt(n), above + (pt(n) - natural) / 2.0),
                Some(Spacing::AtLeast(n)) => {
                    (natural.max(pt(n)), above + (pt(n) - natural).max(0.0))
                }
            };
            let span = if at == 0 {
                (room.first, right)
            } else {
                (left, right)
            };
            let is_first = at == 0;
            let is_last = at + 1 == count;
            let above_text = if is_first && !goes_on {
                top.map_or(0.0, |(width, _)| width + 1.0)
            } else {
                0.0
            };
            foot += above_text;
            height += above_text;

            let mut ops = Vec::new();
            let mut fill = |x: f32, y: f32, width: f32, height: f32, color: Rgb| {
                ops.push(Op::Fill {
                    x,
                    y,
                    width,
                    height,
                    color,
                });
            };
            let edges = (left.min(first), right);
            let over = if is_first && goes_on { gap } else { 0.0 };
            if is_last && bottom.is_some() {
                height += 1.0;
            }
            if let Some(color) = shade.as_deref().and_then(rgb) {
                fill(edges.0, -over, edges.1 - edges.0, height + over, color);
            }
            for (side, x) in [(left_edge, edges.0 - 4.0), (right_edge, edges.1 + 4.0)] {
                if let Some((wide, color)) = side {
                    fill(x - wide / 2.0, -over, wide, height + over, color);
                }
            }
            let sides = (
                edges.0 - if left_edge.is_some() { 4.0 } else { 0.0 },
                edges.1 + if right_edge.is_some() { 4.0 } else { 0.0 },
            );
            if let (true, false, Some((wide, color))) = (is_first, goes_on, top) {
                fill(sides.0, 0.0, sides.1 - sides.0, wide, color);
            }
            if is_first && !mark.is_empty() {
                let wide: f32 = mark.iter().map(|atom| atom.width).sum();
                let at = if from_right {
                    (right, right + wide + 4.0)
                } else {
                    (first, first + wide)
                };
                let whole = Line {
                    from: 0,
                    shown: mark.len(),
                    to: mark.len(),
                    width: wide,
                    end: End::Last,
                };
                let side = if from_right {
                    Align::Right
                } else {
                    Align::Left
                };
                ops.append(&mut self.draw(&mark, whole, at, foot, side, from_right));
            }
            ops.append(&mut self.draw(&atoms, *line, span, foot, align, from_right));
            if let (true, Some((wide, color))) = (is_last, bottom) {
                ops.push(Op::Fill {
                    x: sides.0,
                    y: height,
                    width: sides.1 - sides.0,
                    height: wide,
                    color,
                });
            }

            let mut strip = Strip::new(if is_first { gap } else { 0.0 }, height, Body::Ops(ops));
            if starts_page {
                strip.start = Start::Page;
            }
            starts_page = line.end == End::Page;
            // No first or last line alone on a page.
            let is_joined =
                !is_last && set.keep_lines == Some(true) || at == 0 && count > 1 || at + 2 == count;
            strip.chained = set.keep_next == Some(true);
            strip.keep = match () {
                () if starts_page => Keep::Free,
                () if is_joined => Keep::Line,
                () if is_last && strip.chained => Keep::Next,
                () => Keep::Free,
            };
            strip.notes = on_line
                .iter()
                .filter_map(|atom| match atom.sort {
                    Sort::Note(note) => Some(note),
                    _ => None,
                })
                .collect();
            out.strips.push(strip);
        }
        out.after = pt(set.after.unwrap_or(0)).max(0.0);
        out.last = Some((key, is_close));
        out.auto = (auto_after, in_list);
        out.frame = has_frame.then(|| (set.borders.clone(), shade, bottom.is_some()));
        if starts_page {
            out.start(Start::Page);
        }
        for (name, content) in asides {
            self.aside(text, &name, &content, width, out)?;
        }
        Ok(())
    }

    /// Notes which tabs have dots before them, now that it is known where they stop.
    fn lead(&self, atoms: &mut [Atom], lines: &[Line], room: &Room<'_>) {
        if !room.stops.iter().any(|stop| stop.dots) {
            return;
        }
        for (at, line) in lines.iter().enumerate() {
            let mut x = if at == 0 { room.first } else { room.left };
            for atom in &mut atoms[line.from..line.to] {
                if atom.sort == Sort::Tab {
                    atom.code = u16::from(next_stop(room, x).dots);
                }
                x += atom.width;
            }
        }
    }

    pub(super) fn blocks(
        &mut self,
        text: &mut Text<'_>,
        blocks: &[Block],
        width: f32,
        out: &mut Stack,
    ) -> Result<(), String> {
        for block in blocks {
            match block {
                Block::Para(para) => self.para(text, para, width, out)?,
                Block::List(list) => {
                    for item in &list.items {
                        self.blocks(text, &item.blocks, width, out)?;
                    }
                }
                Block::Table(table) => self.table(text, table, width, out)?,
                Block::PageBreak(_) => out.start(Start::Page),
                Block::Opaque(opaque) => {
                    let inner = if text.inside {
                        None
                    } else {
                        text.doc.inside(&opaque.id)
                    };
                    if let Some(inner) = inner.filter(|inner| !inner.blocks.is_empty()) {
                        let mut inside = Text {
                            doc: &inner,
                            counters: std::mem::take(&mut text.counters),
                            page: text.page.clone(),
                            inside: true,
                            ..*text
                        };
                        self.blocks(&mut inside, &inner.blocks, width, out)?;
                        text.counters = inside.counters;
                    } else {
                        self.aside(text, &opaque.label, &opaque.text, width, out)?;
                    }
                }
                // Only the editor makes these; in a file they are paragraphs.
                Block::Quote(_) | Block::Code(_) | Block::Rule => {}
            }
        }
        Ok(())
    }

    fn table(
        &mut self,
        text: &mut Text<'_>,
        table: &Table,
        width: f32,
        out: &mut Stack,
    ) -> Result<(), String> {
        let doc = text.doc;
        let Some(own) = doc.source(table.src).and_then(|at| doc.table(at)) else {
            return Ok(());
        };
        let mut cols: Vec<f32> = match &own.widths {
            Some(widths) => widths.iter().map(|width| pt(*width)).collect(),
            None => vec![width / own.cols.max(1) as f32; own.cols],
        };
        let total: f32 = cols.iter().sum();
        let most = width + text.spill;
        if total > most {
            cols.iter_mut().for_each(|col| *col *= most / total);
        }
        let total = total.min(most);
        let hang = if doc.defs.habits.is_modern {
            0.0
        } else {
            pt(own.pads.left.unwrap_or(CELL_PAD))
        };
        let mut x = match own.align {
            Align::Center => (width - total) / 2.0,
            Align::Right => width - total + hang,
            _ => (pt(own.indent) - hang).clamp(-72.0, width / 2.0),
        };
        let mut lefts = Vec::with_capacity(cols.len() + 1);
        for col in &cols {
            lefts.push(x);
            x += col;
        }
        lefts.push(x);

        // Every cell with its text, by the row it starts in.
        struct Set<'c> {
            row: usize,
            rows: usize,
            cell: &'c SourceCell,
            pad: f32,
            back: Option<Rgb>,
            stack: Stack,
        }
        let count = own.rows.len();
        let mut heights: Vec<f32> = own
            .rows
            .iter()
            .map(|row| pt(row.height.unwrap_or(0)).clamp(4.0, 1600.0))
            .collect();
        let mut sets: Vec<Set<'_>> = Vec::new();
        let spill = std::mem::replace(&mut text.spill, 0.0);
        for (at, (row, shown)) in own.rows.iter().zip(&table.rows).enumerate() {
            let mut models = shown.cells.iter().skip(usize::from(row.before > 0));
            for cell in row.cells.iter().filter(|cell| !cell.goes_on) {
                let Some(model) = models.next() else {
                    break;
                };
                let wide = lefts[cell.col + cell.span] - lefts[cell.col];
                let sides =
                    [cell.pads.left, cell.pads.right].map(|pad| pt(pad.unwrap_or(CELL_PAD)));
                let ends = [cell.pads.top, cell.pads.bottom].map(|pad| pt(pad.unwrap_or(0)));
                let mut stack = Stack::default();
                self.blocks(
                    text,
                    &model.blocks,
                    (wide - sides[0] - sides[1]).max(4.0),
                    &mut stack,
                )?;
                // The line above a row takes room in it.
                let line = cell_edges(own, cell, at, at)[0].map_or(0.0, |(width, _)| width);
                stack.after += ends[1] + line;
                if let Some(first) = stack.strips.first_mut() {
                    first.space += ends[0];
                }
                if model.rowspan == 1 {
                    heights[at] = heights[at].max(stack.height());
                }
                sets.push(Set {
                    row: at,
                    rows: model.rowspan.clamp(1, count - at),
                    cell,
                    pad: sides[0],
                    back: model.background.as_deref().and_then(rgb),
                    stack,
                });
            }
        }
        text.spill = spill;
        for set in sets.iter().filter(|set| set.rows > 1) {
            let last = set.row + set.rows - 1;
            let has: f32 = heights[set.row..=last].iter().sum();
            heights[last] += (set.stack.height() - has).max(0.0);
        }

        let mut rows: Vec<Vec<Held>> = vec![Vec::new(); count];
        let mut joined = vec![false; count];
        for set in sets {
            let last = set.row + set.rows - 1;
            joined[set.row..last].fill(true);
            let edges = cell_edges(own, set.cell, set.row, last);
            let whole: f32 = heights[set.row..=last].iter().sum();
            let mut held: Vec<Held> = (set.row..=last)
                .map(|row| Held {
                    x: lefts[set.cell.col],
                    width: lefts[set.cell.col + set.cell.span] - lefts[set.cell.col],
                    pad: set.pad,
                    back: set.back,
                    edges: [
                        edges[0].filter(|_| row == set.row),
                        edges[1],
                        edges[2].filter(|_| row == last),
                        edges[3],
                    ],
                    strips: Vec::new(),
                })
                .collect();
            // A tall cell goes on in the rows below, so that it can go on on the next page.
            let mut y = (whole - set.stack.height()).max(0.0) * set.cell.lowered;
            let (mut row, mut top) = (0, 0.0);
            for strip in set.stack.strips {
                y += strip.space;
                while row + 1 < held.len() && y >= top + heights[set.row + row] {
                    top += heights[set.row + row];
                    row += 1;
                }
                let height = strip.height;
                held[row].strips.push((y - top, strip));
                y += height;
            }
            for (at, held) in held.into_iter().enumerate() {
                rows[set.row + at].push(held);
            }
        }

        let heads = own.rows.iter().take_while(|row| row.header).count();
        let heads = if heads < count { heads } else { 0 };
        let mut head: Option<Arc<Vec<Strip>>> = None;
        let mut repeated = Vec::new();
        for (at, cells) in rows.into_iter().enumerate() {
            let space = if at == 0 { out.after } else { 0.0 };
            let mut strip = Strip::new(space, heights[at], Body::Row(Vec::new()));
            for (_, inner) in cells.iter().flat_map(|cell| &cell.strips) {
                strip.notes.extend(&inner.notes);
            }
            strip.body = Body::Row(cells);
            if joined[at] || at < heads {
                strip.keep = Keep::Line;
            }
            if at < heads {
                repeated.push(Strip {
                    space: 0.0,
                    notes: Vec::new(),
                    ..strip.clone()
                });
                if at + 1 == heads && heights[..heads].iter().sum::<f32>() < text.tall * 0.4 {
                    head = Some(Arc::new(std::mem::take(&mut repeated)));
                }
            } else {
                strip.head.clone_from(&head);
            }
            out.strips.push(strip);
        }
        out.end();
        Ok(())
    }
}

/// The lines around a cell that reaches from one row to another: top, right, bottom and left.
fn cell_edges(table: &SourceTable, cell: &SourceCell, row: usize, last: usize) -> [Edge; 4] {
    let (own, style, all) = (&cell.borders, &cell.style.table.borders, &table.borders);
    let is_left = cell.col == 0;
    let is_right = cell.col + cell.span >= table.cols;
    [
        edge([
            &own.top,
            &style.top,
            if row == 0 { &all.top } else { &all.inside_h },
        ]),
        edge([
            &own.right,
            if is_right {
                &style.right
            } else {
                &style.inside_v
            },
            if is_right { &all.right } else { &all.inside_v },
        ]),
        edge([
            &own.bottom,
            &style.bottom,
            if last + 1 == table.rows.len() {
                &all.bottom
            } else {
                &all.inside_h
            },
        ]),
        edge([
            &own.left,
            if is_left {
                &style.left
            } else {
                &style.inside_v
            },
            if is_left { &all.left } else { &all.inside_v },
        ]),
    ]
}

/// Whether something in a row ends above `room`, so that the row can be cut there.
fn can_split(strip: &Strip, room: f32) -> bool {
    let Body::Row(cells) = &strip.body else {
        return false;
    };
    cells
        .iter()
        .filter_map(|cell| cell.strips.first())
        .any(|(y, inner)| {
            // A row of a table in the cell can be cut too.
            y + inner.height <= room || can_split(inner, room - y)
        })
}

/// Cuts a row in two at `room`. Gives it back when nothing in it ends above.
pub(super) fn split(strip: Strip, room: f32) -> Result<(Strip, Strip), Box<Strip>> {
    if !can_split(&strip, room) {
        return Err(Box::new(strip));
    }
    let Strip {
        height,
        keep,
        body: Body::Row(mut above),
        head,
        ..
    } = strip
    else {
        return Err(Box::new(strip));
    };
    let mut below = Vec::with_capacity(above.len());
    let mut rest = 0.0f32;
    for cell in &mut above {
        // Everything after the first piece that does not fit goes down with it.
        let count = cell
            .strips
            .iter()
            .take_while(|(y, inner)| y + inner.height <= room)
            .count();
        let mut down = cell.strips.split_off(count);
        let mut shift = down.first().map_or(0.0, |(y, _)| *y);
        if down
            .first()
            .is_some_and(|(y, inner)| can_split(inner, room - y))
        {
            let (y, row) = down.remove(0);
            let old = row.height;
            match split(row, room - y) {
                Ok((upper, lower)) => {
                    // What follows moves up by what the row has lost.
                    shift = y + old - lower.height;
                    cell.strips.push((y, upper));
                    down.insert(0, (shift, lower));
                }
                Err(row) => down.insert(0, (y, *row)),
            }
        }
        for (y, inner) in &mut down {
            *y -= shift;
            rest = rest.max(*y + inner.height);
        }
        below.push(Held {
            strips: down,
            ..*cell
        });
    }
    let half = |height: f32, keep: Keep, cells: Vec<Held>| {
        let inner = cells.iter().flat_map(|cell| &cell.strips);
        Strip {
            keep,
            notes: inner
                .flat_map(|(_, inner)| inner.notes.iter().copied())
                .collect(),
            ..Strip::new(0.0, height, Body::Row(cells))
        }
    };
    let lower = Strip {
        head,
        ..half((height - room).clamp(rest, rest + 40.0), keep, below)
    };
    Ok((
        Strip {
            space: strip.space,
            ..half(room, Keep::Free, above)
        },
        lower,
    ))
}
