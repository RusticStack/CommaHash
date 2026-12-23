//! The inside of a paragraph: text, pictures and the things the editor cannot show, each with its place in the
//! file, so an edited paragraph can be put together from its original pieces.

use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;

use super::model::{Image, Inline, Marks, Opaque, Piece, Script, push_inline};
use super::package::Relation;
use super::styles::{CellStyle, Look, Numbering, RunProps, Styles, is_code_font};
use super::xml::{El, Ns, Scope, attr_text};

/// A part of the package with text in it.
#[derive(Debug, Default)]
pub(super) struct Part {
    pub(super) name: String,
    pub(super) xml: String,
    pub(super) scope: Arc<Scope>,
    pub(super) relations: Vec<Relation>,
}

impl Part {
    pub(super) fn relation(&self, id: &str) -> Option<&Relation> {
        self.relations.iter().find(|relation| relation.id == id)
    }
}

/// What paragraphs refer to.
#[derive(Debug, Clone, Default)]
pub(super) struct Defs {
    pub(super) styles: Styles,
    pub(super) numbering: Numbering,
    pub(super) footnotes: HashMap<String, String>,
    pub(super) endnotes: HashMap<String, String>,
    /// Where the editor finds each picture it can show, by part.
    pub(super) media: HashMap<String, String>,
    pub(super) habits: Habits,
    /// What tells this opened document's ids from another's.
    pub(super) salt: u32,
}

/// What a document says about how Word lays it out.
#[derive(Debug, Clone, Copy)]
pub(super) struct Habits {
    /// Whether the room below a paragraph and above the next add up; else the larger one counts.
    pub(super) adds_room: bool,
    /// Whether pages on the left have headers and footers of their own.
    pub(super) even_pages: bool,
    /// Whether tables start at the edge of the text, as since Word 2013; before, the text in them did.
    pub(super) is_modern: bool,
    /// How far apart tabs stop, in twentieths of a point.
    pub(super) tab: i32,
}

impl Default for Habits {
    fn default() -> Self {
        Self {
            adds_room: false,
            even_pages: false,
            is_modern: false,
            tab: 720,
        }
    }
}

/// Things to tell the user about a document.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Seen {
    pub(super) comments: bool,
    pub(super) changes: bool,
    pub(super) hidden: bool,
    pub(super) footnotes: bool,
    pub(super) boxes: bool,
    pub(super) fields: bool,
    pub(super) contents: bool,
    pub(super) equations: bool,
    pub(super) floating: bool,
    pub(super) letters: bool,
    pub(super) controls: bool,
}

/// An element around runs that shows nothing itself, such as a link.
#[derive(Debug, Clone)]
pub(super) struct Cont {
    pub(super) open: Range<usize>,
    pub(super) close: Range<usize>,
    pub(super) parent: Option<usize>,
    pub(super) link: Option<String>,
}

#[derive(Debug, Clone)]
pub(super) struct Run {
    pub(super) range: Range<usize>,
    /// Its start tag's attributes, as written.
    pub(super) attrs: String,
    pub(super) props: Option<Range<usize>>,
    /// The character style, when it is more than a link's.
    pub(super) style: Option<String>,
    /// What its text looks like.
    pub(super) marks: Marks,
    /// What its text looks like in a link, for a run in the style of links.
    linked: Option<Marks>,
}

/// One visible thing.
#[derive(Debug, Clone)]
pub(super) struct Item {
    pub(super) piece: Piece,
    pub(super) marks: Marks,
    /// The run it is in; `None` for what stands beside runs.
    pub(super) run: Option<usize>,
    pub(super) range: Range<usize>,
    pub(super) cont: Option<usize>,
}

/// The pieces of a paragraph in their order.
#[derive(Debug, Clone)]
pub(super) enum Tok {
    /// Something without a look: a bookmark, a comment's anchor, deleted text.
    Raw {
        range: Range<usize>,
        cont: Option<usize>,
    },
    /// Something without a look inside a run that also has text.
    InRun {
        range: Range<usize>,
        run: usize,
    },
    Item(usize),
}

#[derive(Debug, Clone, Default)]
pub(super) struct Flat {
    pub(super) toks: Vec<Tok>,
    pub(super) items: Vec<Item>,
    pub(super) runs: Vec<Run>,
    pub(super) conts: Vec<Cont>,
    fields: Vec<(usize, Field)>,
    pub(super) seen: Seen,
}

#[derive(Debug, Clone)]
enum Field {
    Begin,
    Instruction(String),
    Separate,
    End,
}

/// What a run is read against.
pub(super) struct Reader<'a> {
    pub(super) part: &'a Part,
    pub(super) defs: &'a Defs,
    pub(super) para_style: Option<&'a str>,
    pub(super) cell: Option<&'a CellStyle>,
    /// How the paragraph's style looks: what the editor shows for text without marks.
    pub(super) base: Look,
}

/// What sets a run's look apart from its paragraph's.
fn marks_of(look: &Look, base: &Look, link: Option<&str>) -> Marks {
    let differs = |own: &Option<String>, base: &Option<String>, plain: &str| {
        (own != base).then(|| own.clone().unwrap_or_else(|| plain.to_owned()))
    };
    let mut marks = Marks {
        bold: look.bold && !base.bold,
        italic: look.italic && !base.italic,
        underline: look.underline && !base.underline,
        strike: look.strike && !base.strike,
        script: if look.script == base.script {
            Script::None
        } else {
            look.script
        },
        code: false,
        link: link.map(str::to_owned),
        highlight: look
            .highlight
            .clone()
            .filter(|_| look.highlight != base.highlight),
        color: differs(&look.color, &base.color, "#000000"),
        font: None,
        size: (look.size != base.size).then_some(look.size),
        background: look.shade.clone().filter(|_| look.shade != base.shade),
    };
    if look.font != base.font {
        // The editor's code mark stands alone.
        if is_code_font(&look.font) && !is_code_font(&base.font) && marks == Marks::default() {
            marks.code = true;
        } else {
            marks.font = Some(look.font.clone());
        }
    }
    marks
}

/// What a field shows, in a word or two.
pub(super) fn field_label(instruction: &str) -> &'static str {
    let word = instruction
        .split_whitespace()
        .next()
        .unwrap_or_default()
        .to_ascii_uppercase();
    match word.as_str() {
        "TOC" => "Table of contents",
        "INDEX" => "Index",
        "BIBLIOGRAPHY" => "Bibliography",
        "PAGE" | "NUMPAGES" | "SECTIONPAGES" => "Page number",
        "DATE" | "TIME" | "SAVEDATE" | "CREATEDATE" | "PRINTDATE" => "Date",
        "REF" | "PAGEREF" | "NOTEREF" | "STYLEREF" => "Cross-reference",
        "SEQ" => "Number",
        "MERGEFIELD" => "Merge field",
        "FORMCHECKBOX" => "Checkbox",
        "FORMTEXT" | "FORMDROPDOWN" => "Form field",
        "CITATION" | "ADDIN" => "Citation",
        "EQ" => "Equation",
        "HYPERLINK" => "Link",
        _ => "Field",
    }
}

/// Whether the checkbox of an old form is ticked: by whoever filled it in, else as the form has it.
fn is_ticked(xml: &str) -> bool {
    let state = |name: &str| {
        let rest = &xml[xml.find(name)? + name.len()..];
        let tag = &rest[..rest.find('>')?];
        Some(
            !["\"0\"", "\"false\"", "\"off\""]
                .iter()
                .any(|no| tag.contains(no)),
        )
    };
    state(":checked")
        .or_else(|| state(":default"))
        .unwrap_or(false)
}

/// The address in a link field's instruction.
fn field_link(instruction: &str) -> Option<String> {
    let rest = instruction.trim().strip_prefix("HYPERLINK")?;
    let mut address = String::new();
    let mut anchor = String::new();
    let mut words = Vec::new();
    let mut chars = rest.chars().peekable();
    while let Some(c) = chars.next() {
        if c.is_whitespace() {
            continue;
        }
        let mut word = String::new();
        if c == '"' {
            while let Some(c) = chars.next().filter(|c| *c != '"') {
                // A backslash is written twice.
                if c == '\\' && matches!(chars.peek(), Some('\\' | '"')) {
                    word.extend(chars.next());
                } else {
                    word.push(c);
                }
            }
        } else {
            word.push(c);
            while let Some(c) = chars.next_if(|c| !c.is_whitespace() && *c != '"') {
                word.push(c);
            }
        }
        words.push(word);
    }
    let mut words = words.into_iter();
    while let Some(word) = words.next() {
        match word.as_str() {
            "\\l" => anchor = words.next().unwrap_or_default(),
            "\\o" | "\\t" => {
                words.next();
            }
            _ if word.starts_with('\\') => {}
            _ => address = word,
        }
    }
    let link = if anchor.is_empty() {
        address
    } else {
        format!("{address}#{anchor}")
    };
    (!link.is_empty()).then_some(link)
}

/// Whether a content control only wraps text, so that what is in it can be edited freely.
pub(super) fn is_plain_control(sdt: &El<'_>) -> bool {
    let Some(props) = sdt.child("sdtPr") else {
        return true;
    };
    let locked = matches!(
        props.val("lock"),
        Some("contentLocked" | "sdtContentLocked")
    );
    !locked
        && !props.els().any(|el| {
            matches!(
                el.name,
                "docPartObj"
                    | "docPartList"
                    | "dataBinding"
                    | "showingPlcHdr"
                    | "dropDownList"
                    | "comboBox"
                    | "date"
                    | "checkbox"
                    | "picture"
                    | "citation"
                    | "bibliography"
                    | "equation"
                    | "group"
                    | "repeatingSection"
                    | "repeatingSectionItem"
            )
        })
}

/// The name of a content control that is more than text.
pub(super) fn control_label(sdt: &El<'_>) -> &'static str {
    let gallery = sdt
        .child("sdtPr")
        .and_then(|props| props.child("docPartObj"))
        .and_then(|part| part.val("docPartGallery"))
        .unwrap_or_default()
        .to_ascii_lowercase();
    let has = |name: &str| {
        sdt.child("sdtPr")
            .is_some_and(|props| props.els().any(|el| el.name == name))
    };
    match gallery.as_str() {
        "table of contents" => "Table of contents",
        "bibliographies" => "Bibliography",
        "cover pages" => "Cover page",
        _ if has("checkbox") => "Checkbox",
        _ if has("bibliography") => "Bibliography",
        _ if has("citation") => "Citation",
        _ if has("date") => "Date",
        _ if has("dropDownList") || has("comboBox") => "Choice",
        _ => "Form field",
    }
}

/// The visible text anywhere in an element, a line for each paragraph.
pub(super) fn text_of(el: &El<'_>, out: &mut String) {
    if el.ns == Ns::Mc && el.name == "Fallback" {
        return;
    }
    if el.ns == Ns::M {
        if el.name == "t" {
            out.push_str(&el.own_text());
            return;
        }
    } else if el.ns == Ns::W {
        match el.name {
            "t" => {
                out.push_str(&el.own_text());
                return;
            }
            "tab" | "ptab" => out.push('\t'),
            "br" | "cr" => out.push('\n'),
            "noBreakHyphen" => out.push('-'),
            "del" | "moveFrom" | "instrText" | "delText" | "rPr" | "pPr" | "tblPr" | "tcPr"
            | "trPr" | "sdtPr" => {
                return;
            }
            "p" if !out.is_empty() && !out.ends_with('\n') => out.push('\n'),
            _ => {}
        }
    }
    for child in el.els() {
        text_of(child, out);
    }
}

fn short_text(el: &El<'_>) -> String {
    let mut out = String::new();
    text_of(el, &mut out);
    clip(out.trim())
}

/// Text short enough for a label.
pub(super) fn clip(text: &str) -> String {
    const MOST: usize = 4000;
    match text.char_indices().nth(MOST) {
        Some((at, _)) => format!("{}…", &text[..at]),
        None => text.to_owned(),
    }
}

/// The few signs of the symbol fonts that stand in most lists and forms.
fn symbol(font: &str, code: u32) -> char {
    let low = code & 0xFF;
    let wingdings = font.to_ascii_lowercase().contains("wingdings");
    match (wingdings, low) {
        (true, 0xFC) => '✓',
        (true, 0xFB) => '✗',
        (true, 0xFE | 0x52) => '☑',
        (true, 0xA8 | 0x6F | 0xA3) => '☐',
        (true, 0xE0 | 0xF0) => '→',
        (true, 0xA7) => '▪',
        (_, 0xB7) => '•',
        _ => char::from_u32(code)
            .filter(|c| !('\u{E000}'..='\u{F8FF}').contains(c) && !c.is_control())
            .unwrap_or('□'),
    }
}

/// Pixels from the units drawings are measured in.
fn px_of_emu(emu: &str) -> Option<i32> {
    let value = emu.trim().parse::<f64>().ok()? / 9525.0;
    (value > 0.0).then(|| value.round().clamp(1.0, 20_000.0) as i32)
}

/// A length in an old drawing's style (`width:120pt`), in pixels.
fn css_px(style: &str, name: &str) -> Option<i32> {
    let value = style
        .split(';')
        .filter_map(|part| part.split_once(':'))
        .find(|(key, _)| key.trim().eq_ignore_ascii_case(name))?
        .1
        .trim();
    let split = value
        .find(|c: char| c.is_ascii_alphabetic())
        .unwrap_or(value.len());
    let number: f64 = value[..split].parse().ok()?;
    let px = match &value[split..] {
        "in" => number * 96.0,
        "cm" => number * 96.0 / 2.54,
        "mm" => number * 96.0 / 25.4,
        "px" => number,
        _ => number / 0.75,
    };
    (px > 0.0).then(|| px.round().clamp(1.0, 20_000.0) as i32)
}

impl<'a> Reader<'a> {
    pub(super) fn new(
        part: &'a Part,
        defs: &'a Defs,
        para_style: Option<&'a str>,
        cell: Option<&'a CellStyle>,
    ) -> Self {
        Self {
            part,
            defs,
            para_style,
            cell,
            base: defs
                .styles
                .look(para_style, None, None, &RunProps::default()),
        }
    }

    /// Reads what a paragraph holds.
    pub(super) fn read(&self, para: &El<'_>) -> Flat {
        let mut flat = Flat::default();
        self.walk(para, None, None, &mut flat);
        self.fields(&mut flat);
        flat
    }

    fn id(&self, kind: char, range: &Range<usize>) -> String {
        format!("{kind}{}-{}-{}", self.defs.salt, range.start, range.end)
    }

    fn opaque(&self, range: &Range<usize>, label: &str, text: String) -> Piece {
        Piece::Opaque(Box::new(Opaque {
            id: self.id('i', range),
            label: label.to_owned(),
            text,
        }))
    }

    fn walk(&self, el: &El<'_>, cont: Option<usize>, link: Option<&str>, flat: &mut Flat) {
        for child in el.els() {
            let range = child.range.clone();
            let into =
                |flat: &mut Flat, content: &El<'_>, link: Option<&str>, own: Option<String>| {
                    flat.conts.push(Cont {
                        open: range.start..content.inner.start,
                        close: content.inner.end..range.end,
                        parent: cont,
                        link: own,
                    });
                    let at = flat.conts.len() - 1;
                    self.walk(content, Some(at), link, flat);
                };
            match (child.ns, child.name) {
                (Ns::W, "pPr") => {}
                (Ns::W, "r") => self.run(child, cont, link, flat),
                (Ns::W, "hyperlink") if !child.is_single_tag() => {
                    let address = child
                        .attr_ns(Ns::R, "id")
                        .and_then(|id| self.part.relation(id))
                        .map(|relation| relation.target.as_str())
                        .unwrap_or_default();
                    let href = match child.attr("anchor") {
                        Some(anchor) => format!("{address}#{anchor}"),
                        None => address.to_owned(),
                    };
                    let href = (!href.is_empty()).then_some(href);
                    into(flat, child, href.as_deref(), href.clone());
                }
                (Ns::W, "ins" | "moveTo") if !child.is_single_tag() => {
                    flat.seen.changes = true;
                    into(flat, child, link, None);
                }
                (Ns::W, "smartTag" | "customXml" | "dir" | "bdo") if !child.is_single_tag() => {
                    // Its properties stay first in it.
                    flat.conts.push(Cont {
                        open: range.start
                            ..child
                                .els()
                                .find(|el| el.is("smartTagPr") || el.is("customXmlPr"))
                                .map_or(child.inner.start, |el| el.range.end),
                        close: child.close(),
                        parent: cont,
                        link: None,
                    });
                    let at = flat.conts.len() - 1;
                    self.walk(child, Some(at), link, flat);
                }
                (Ns::W, "smartTagPr" | "customXmlPr") => {}
                (Ns::W, "sdt") => match child.child("sdtContent") {
                    Some(content) if is_plain_control(child) && !content.is_single_tag() => {
                        into(flat, content, link, None);
                    }
                    _ => {
                        flat.seen.controls = true;
                        let piece = self.opaque(&range, control_label(child), short_text(child));
                        self.beside(piece, range, cont, link, flat);
                    }
                },
                (Ns::W, "fldSimple") => {
                    let instruction = child.attr("instr").unwrap_or_default();
                    match field_link(instruction) {
                        Some(href) if !child.is_single_tag() => {
                            into(flat, child, Some(&href), Some(href.clone()));
                        }
                        _ => {
                            flat.seen.fields = true;
                            let piece =
                                self.opaque(&range, field_label(instruction), short_text(child));
                            self.beside(piece, range, cont, link, flat);
                        }
                    }
                }
                (Ns::M, "oMath" | "oMathPara") => {
                    flat.seen.equations = true;
                    let piece = self.opaque(&range, "Equation", short_text(child));
                    self.beside(piece, range, cont, link, flat);
                }
                (Ns::Mc, "AlternateContent") => {
                    let piece = self.drawing(child, &range, flat);
                    self.beside(piece, range, cont, link, flat);
                }
                (Ns::W, name) => {
                    match name {
                        "del" | "moveFrom" => flat.seen.changes = true,
                        "commentRangeStart" => flat.seen.comments = true,
                        _ => {}
                    }
                    flat.toks.push(Tok::Raw { range, cont });
                }
                _ => {
                    let text = short_text(child);
                    if text.is_empty() {
                        flat.toks.push(Tok::Raw { range, cont });
                    } else {
                        let piece = self.opaque(&range, "Object", text);
                        self.beside(piece, range, cont, link, flat);
                    }
                }
            }
        }
    }

    /// Adds something that is not in a run.
    fn beside(
        &self,
        piece: Piece,
        range: Range<usize>,
        cont: Option<usize>,
        link: Option<&str>,
        flat: &mut Flat,
    ) {
        flat.toks.push(Tok::Item(flat.items.len()));
        flat.items.push(Item {
            piece,
            marks: Marks {
                link: link.map(str::to_owned),
                ..Marks::default()
            },
            run: None,
            range,
            cont,
        });
    }

    fn run(&self, el: &El<'_>, cont: Option<usize>, link: Option<&str>, flat: &mut Flat) {
        let source = &self.part.xml;
        let props_el = el.child("rPr");
        let props = RunProps::read(props_el, &self.defs.styles.theme);
        let style = props
            .style
            .clone()
            .filter(|id| link.is_none() || !self.defs.styles.is_link_style(id));
        let look_in = |style: Option<&str>| {
            let cell = self.cell.map(|cell| &cell.run);
            self.defs.styles.look(self.para_style, cell, style, &props)
        };
        let look = look_in(style.as_deref());
        // Whether a field makes it a link shows only later.
        let linked = style
            .as_deref()
            .filter(|id| self.defs.styles.is_link_style(id))
            .map(|_| marks_of(&look_in(None), &self.base, None));
        let run = flat.runs.len();
        let open = &source[el.open()];
        flat.runs.push(Run {
            range: el.range.clone(),
            attrs: open
                .trim_end_matches('>')
                .trim_end_matches('/')
                .find(|c: char| c.is_ascii_whitespace())
                .map(|at| {
                    open[at..]
                        .trim_end_matches('>')
                        .trim_end_matches('/')
                        .trim_end()
                        .to_owned()
                })
                .unwrap_or_default(),
            props: props_el.map(|props| props.range.clone()),
            style,
            marks: marks_of(&look, &self.base, link),
            linked,
        });
        let marks = flat.runs[run].marks.clone();
        let first_tok = flat.toks.len();
        let first_item = flat.items.len();
        for child in el.els() {
            let range = child.range.clone();
            let mut hidden = false;
            let piece = match (child.ns, child.name) {
                (Ns::W, "rPr") => continue,
                (Ns::W, "t") => {
                    let mut text = child.own_text().replace(['\n', '\r', '\t'], " ");
                    let keeps = child
                        .attrs
                        .iter()
                        .any(|attr| attr.name == "space" && attr.value == "preserve");
                    if !keeps {
                        text = text.trim_matches(' ').to_owned();
                    }
                    if text.is_empty() {
                        hidden = true;
                    }
                    Piece::Text(text)
                }
                (Ns::W, "tab") => Piece::Text("\t".to_owned()),
                (Ns::W, "noBreakHyphen") => Piece::Text("\u{2011}".to_owned()),
                (Ns::W, "softHyphen") => Piece::Text("\u{AD}".to_owned()),
                (Ns::W, "cr") => Piece::Break,
                (Ns::W, "br") => match child.attr("type") {
                    Some("page") => self.opaque(&range, "Page break", String::new()),
                    Some("column") => self.opaque(&range, "Column break", String::new()),
                    _ => Piece::Break,
                },
                (Ns::W, "sym") => {
                    let code = child
                        .attr("char")
                        .and_then(|hex| u32::from_str_radix(hex, 16).ok())
                        .unwrap_or(0);
                    let sign = symbol(child.attr("font").unwrap_or_default(), code);
                    self.opaque(&range, "Symbol", sign.to_string())
                }
                (Ns::W, name @ ("footnoteReference" | "endnoteReference")) => {
                    flat.seen.footnotes = true;
                    let (label, notes) = if name == "footnoteReference" {
                        ("Footnote", &self.defs.footnotes)
                    } else {
                        ("Endnote", &self.defs.endnotes)
                    };
                    let text = child.attr("id").and_then(|id| notes.get(id)).cloned();
                    self.opaque(&range, label, text.unwrap_or_default())
                }
                (Ns::W, "drawing" | "pict" | "object") | (Ns::Mc, "AlternateContent") => {
                    self.drawing(child, &range, flat)
                }
                (Ns::W, "ruby") => {
                    let mut text = String::new();
                    if let Some(base) = child.child("rubyBase") {
                        text_of(base, &mut text);
                    }
                    self.opaque(&range, "Phonetic guide", text)
                }
                (Ns::W, "ptab") => self.opaque(&range, "Tab", "\t".to_owned()),
                (Ns::W, "pgNum") => self.opaque(&range, "Page number", String::new()),
                (Ns::W, "fldChar") => {
                    let field = match child.attr("fldCharType") {
                        Some("begin") => Field::Begin,
                        Some("separate") => Field::Separate,
                        _ => Field::End,
                    };
                    flat.fields.push((run, field));
                    hidden = true;
                    Piece::Break
                }
                (Ns::W, "instrText") => {
                    flat.fields
                        .push((run, Field::Instruction(child.own_text())));
                    hidden = true;
                    Piece::Break
                }
                (Ns::W, name) => {
                    match name {
                        "commentReference" => flat.seen.comments = true,
                        "delText" => flat.seen.changes = true,
                        _ => {}
                    }
                    hidden = true;
                    Piece::Break
                }
                _ => {
                    let text = short_text(child);
                    hidden = text.is_empty();
                    self.opaque(&range, "Object", text)
                }
            };
            if hidden || look.vanish {
                flat.seen.hidden |= look.vanish;
                flat.toks.push(Tok::InRun { range, run });
                continue;
            }
            let marks = match &piece {
                Piece::Text(_) => marks.clone(),
                _ => marks.clone().only_link(),
            };
            flat.toks.push(Tok::Item(flat.items.len()));
            flat.items.push(Item {
                piece,
                marks,
                run: Some(run),
                range,
                cont,
            });
        }
        // A run without anything to see is kept in one piece.
        if flat.items.len() == first_item {
            flat.toks.truncate(first_tok);
            flat.toks.push(Tok::Raw {
                range: el.range.clone(),
                cont,
            });
        }
    }

    /// A picture the editor can show, or a box that says what is there.
    fn drawing(&self, el: &El<'_>, range: &Range<usize>, flat: &mut Flat) -> Piece {
        // The first choice is what Word itself shows.
        let shown = if el.is_ns(Ns::Mc, "AlternateContent") {
            el.child_ns(Ns::Mc, "Choice").unwrap_or(el)
        } else {
            el
        };
        let props = shown.find(Ns::Wp, "docPr");
        let said = |name: &str| {
            props
                .and_then(|props| props.attr(name))
                .unwrap_or_default()
                .to_owned()
        };
        let kind = shown
            .find(Ns::A, "graphicData")
            .and_then(|data| data.attr("uri"))
            .unwrap_or_default();
        let source = |id: Option<&str>| {
            let target = &self.part.relation(id?).filter(|r| !r.external)?.target;
            self.defs.media.get(target).cloned()
        };
        if kind.ends_with("/picture") {
            let blip = shown.find(Ns::A, "blip");
            if let Some(src) = source(blip.and_then(|blip| blip.attr_ns(Ns::R, "embed"))) {
                flat.seen.floating |= shown.find(Ns::Wp, "anchor").is_some();
                let extent = shown.find(Ns::Wp, "extent");
                let size = |name: &str| extent.and_then(|e| e.attr(name)).and_then(px_of_emu);
                return Piece::Image(Box::new(Image {
                    src,
                    alt: said("descr"),
                    title: said("title"),
                    width: size("cx"),
                    height: size("cy"),
                    embed_id: Some(self.id('p', range)),
                }));
            }
        }
        let mut text = short_text(shown);
        if text.is_empty() {
            text = said("descr");
        }
        if shown.is("object") || shown.find(Ns::W, "object").is_some() {
            let program = {
                fn find<'e>(el: &'e El<'_>) -> Option<&'e str> {
                    el.attr("ProgID").or_else(|| el.els().find_map(find))
                }
                find(shown).unwrap_or_default().to_ascii_lowercase()
            };
            let label = if program.starts_with("equation") {
                flat.seen.equations = true;
                "Equation"
            } else if program.starts_with("excel") {
                "Embedded spreadsheet"
            } else {
                "Embedded object"
            };
            return self.opaque(range, label, text);
        }
        if let Some(image) = shown.find(Ns::V, "imagedata")
            && shown.find(Ns::V, "textbox").is_none()
        {
            let src = source(image.attr_ns(Ns::R, "id"));
            let style = shown
                .find(Ns::V, "shape")
                .or_else(|| shown.find(Ns::V, "rect"))
                .and_then(|shape| shape.attr("style"))
                .unwrap_or_default();
            if let Some(src) = src {
                return Piece::Image(Box::new(Image {
                    src,
                    alt: String::new(),
                    title: String::new(),
                    width: css_px(style, "width"),
                    height: css_px(style, "height"),
                    embed_id: Some(self.id('p', range)),
                }));
            }
        }
        let has_text = shown.find(Ns::W, "txbxContent").is_some();
        flat.seen.boxes |= has_text;
        let label = if has_text {
            "Text box"
        } else if kind.ends_with("/chart") || kind.contains("chartex") {
            "Chart"
        } else if kind.ends_with("/diagram") {
            "Diagram"
        } else if kind.ends_with("/picture") || shown.find(Ns::V, "imagedata").is_some() {
            "Picture"
        } else if kind.contains("ink") {
            "Ink"
        } else {
            "Shape"
        };
        self.opaque(range, label, text)
    }

    /// Puts the runs of each field together: a link stays open to editing, any other field is one thing.
    fn fields(&self, flat: &mut Flat) {
        struct Found {
            first: usize,
            last: usize,
            separate: Option<usize>,
            instruction: String,
            nested: bool,
        }
        if flat.fields.is_empty() {
            return;
        }
        let mut found: Vec<Found> = Vec::new();
        let mut open: Option<Found> = None;
        let mut depth = 0;
        for (run, field) in std::mem::take(&mut flat.fields) {
            match (field, &mut open) {
                (Field::Begin, None) => {
                    depth = 1;
                    open = Some(Found {
                        first: run,
                        last: run,
                        separate: None,
                        instruction: String::new(),
                        nested: false,
                    });
                }
                (Field::Begin, Some(field)) => {
                    depth += 1;
                    field.nested = true;
                }
                (Field::Instruction(text), Some(field))
                    if depth == 1 && field.separate.is_none() =>
                {
                    field.instruction.push_str(&text);
                }
                (Field::Separate, Some(field)) if depth == 1 => field.separate = Some(run),
                (Field::End, Some(field)) => {
                    depth -= 1;
                    if depth == 0 {
                        field.last = run;
                        found.extend(open.take());
                    }
                }
                _ => {}
            }
        }
        if let Some(mut field) = open {
            field.last = flat.runs.len() - 1;
            found.push(field);
        }
        for field in found.into_iter().rev() {
            self.join_field(
                flat,
                field.first,
                field.last,
                field.separate,
                &field.instruction,
                field.nested,
            );
        }
    }

    fn join_field(
        &self,
        flat: &mut Flat,
        first: usize,
        last: usize,
        separate: Option<usize>,
        instruction: &str,
        nested: bool,
    ) {
        let range_of = |flat: &Flat, tok: &Tok| match tok {
            Tok::Raw { range, .. } | Tok::InRun { range, .. } => range.clone(),
            Tok::Item(at) => flat.items[*at].range.clone(),
        };
        let cont_of = |flat: &Flat, run: usize| {
            let range = &flat.runs[run].range;
            flat.toks.iter().find_map(|tok| match tok {
                Tok::Raw { range: own, cont } if own == range => Some((*cont, true)),
                Tok::Item(at) if flat.items[*at].run == Some(run) => {
                    Some((flat.items[*at].cont, false))
                }
                _ => None,
            })
        };
        // A link: what comes before its text and after it opens and closes it.
        if let (Some(href), Some(separate), false) = (field_link(instruction), separate, nested)
            && let (Some((cont, true)), Some((middle, true)), Some((end, true))) = (
                cont_of(flat, first),
                cont_of(flat, separate),
                cont_of(flat, last),
            )
            && cont == middle
            && cont == end
            && separate < last
        {
            let open = flat.runs[first].range.start..flat.runs[separate].range.end;
            let close = flat.runs[last].range.clone();
            let own = flat.conts.len();
            for other in &mut flat.conts {
                if other.parent == cont
                    && other.open.start >= open.end
                    && other.close.end <= close.start
                {
                    other.parent = Some(own);
                }
            }
            let mut toks = std::mem::take(&mut flat.toks);
            toks.retain(|tok| {
                let range = range_of(flat, tok);
                !(open.start <= range.start && range.end <= open.end || range == close)
            });
            for tok in &mut toks {
                let range = range_of(flat, tok);
                if range.start < open.end || range.end > close.start {
                    continue;
                }
                match tok {
                    Tok::Raw { cont: at, .. } if *at == cont => *at = Some(own),
                    Tok::Item(at) => {
                        let item = &mut flat.items[*at];
                        if item.cont == cont {
                            item.cont = Some(own);
                        }
                        if let Some(run) = item.run.map(|run| &mut flat.runs[run]) {
                            if let Some(marks) = run.linked.take() {
                                run.marks = marks;
                                run.style = None;
                            }
                            run.marks.link = Some(href.clone());
                            if matches!(item.piece, Piece::Text(_)) {
                                item.marks = run.marks.clone();
                            }
                        }
                        item.marks.link = Some(href.clone());
                        item.marks.code = false;
                    }
                    _ => {}
                }
            }
            flat.toks = toks;
            flat.conts.push(Cont {
                open,
                close,
                parent: cont,
                link: Some(href),
            });
            return;
        }
        // Any other: one thing, together with every element that starts or ends inside it.
        let mut range = flat.runs[first].range.start..flat.runs[last].range.end;
        let mut cont = cont_of(flat, first).and_then(|(cont, _)| cont);
        while let Some(at) = cont {
            let own = &flat.conts[at];
            if own.open.end <= range.start && range.end <= own.close.start {
                break;
            }
            range = range.start.min(own.open.start)..range.end.max(own.close.end);
            cont = own.parent;
        }
        loop {
            let crossed = flat.conts.iter().find(|own| {
                own.open.start < range.end
                    && own.close.end > range.end
                    && own.open.start >= range.start
            });
            match crossed {
                Some(own) => range.end = own.close.end,
                None => break,
            }
        }
        let mut text = String::new();
        let mut at = None;
        let mut toks = std::mem::take(&mut flat.toks);
        let mut index = 0;
        toks.retain(|tok| {
            let own = range_of(flat, tok);
            let inside = range.start <= own.start && own.end <= range.end;
            if inside {
                at.get_or_insert(index);
                if let Tok::Item(item) = tok {
                    match &flat.items[*item].piece {
                        Piece::Text(more) => text.push_str(more),
                        Piece::Opaque(opaque) => text.push_str(&opaque.text),
                        _ => {}
                    }
                }
            } else {
                index += 1;
            }
            !inside
        });
        let label = field_label(instruction);
        if label == "Checkbox" && text.is_empty() {
            text.push(if is_ticked(&self.part.xml[range.clone()]) {
                '☒'
            } else {
                '☐'
            });
        }
        flat.seen.fields = true;
        let piece = self.opaque(&range, label, clip(&text));
        toks.insert(
            at.unwrap_or(index).min(toks.len()),
            Tok::Item(flat.items.len()),
        );
        let link = cont.and_then(|at| flat.conts[at].link.clone());
        flat.items.push(Item {
            piece,
            marks: Marks {
                link,
                ..Marks::default()
            },
            run: None,
            range,
            cont,
        });
        flat.toks = toks;
    }
}

impl Flat {
    /// What the editor gets.
    pub(super) fn inlines(&self) -> Vec<Inline> {
        let mut out = Vec::new();
        for item in self.shown() {
            push_inline(&mut out, item.piece.clone(), item.marks.clone());
        }
        out
    }

    /// The visible things in their order.
    pub(super) fn shown(&self) -> impl Iterator<Item = &Item> {
        self.toks.iter().filter_map(|tok| match tok {
            Tok::Item(at) => Some(&self.items[*at]),
            _ => None,
        })
    }
}

/// The settings that make a run look as its marks say, laid over what it had. `before` are the marks the settings
/// stand for already; `None` checks all of them, as after a change of the paragraph's style.
pub(super) fn restyle(
    props: &mut super::xml::Props,
    before: Option<&Marks>,
    marks: &Marks,
    base: &Look,
    styled: &Look,
) {
    let changed =
        |same: fn(&Marks, &Marks) -> bool| before.is_none_or(|before| !same(before, marks));
    let mut switch = |names: &[&str], wanted: bool, given: bool| {
        for name in names {
            props.remove(name);
            if wanted != given {
                let xml = if wanted {
                    format!("<w:{name}/>")
                } else {
                    format!("<w:{name} w:val=\"0\"/>")
                };
                props.set(name, xml);
            }
        }
    };
    if changed(|a, b| a.bold == b.bold) {
        switch(&["b", "bCs"], marks.bold || base.bold, styled.bold);
    }
    if changed(|a, b| a.italic == b.italic) {
        switch(&["i", "iCs"], marks.italic || base.italic, styled.italic);
    }
    if changed(|a, b| a.strike == b.strike) {
        switch(&["strike"], marks.strike || base.strike, styled.strike);
        props.remove("dstrike");
    }
    if changed(|a, b| a.underline == b.underline) {
        let wanted = marks.underline || base.underline;
        props.remove("u");
        if wanted != styled.underline {
            let kind = if wanted { "single" } else { "none" };
            props.set("u", format!("<w:u w:val=\"{kind}\"/>"));
        }
    }
    if changed(|a, b| a.script == b.script) {
        let wanted = if marks.script == Script::None {
            base.script
        } else {
            marks.script
        };
        props.remove("vertAlign");
        if wanted != styled.script {
            let kind = match wanted {
                Script::Super => "superscript",
                Script::Sub => "subscript",
                Script::None => "baseline",
            };
            props.set("vertAlign", format!("<w:vertAlign w:val=\"{kind}\"/>"));
        }
    }
    if changed(|a, b| a.color == b.color) {
        let wanted = marks.color.as_ref().or(base.color.as_ref());
        props.remove("color");
        if wanted != styled.color.as_ref() {
            props.set("color", format!("<w:color w:val=\"{}\"/>", hex(wanted)));
        }
    }
    if changed(|a, b| a.size == b.size) {
        let wanted = marks.size.unwrap_or(base.size);
        for name in ["sz", "szCs"] {
            props.remove(name);
            if wanted != styled.size {
                props.set(name, format!("<w:{name} w:val=\"{wanted}\"/>"));
            }
        }
    }
    if changed(|a, b| a.font == b.font && a.code == b.code) {
        let wanted = match &marks.font {
            Some(font) => font.as_str(),
            None if marks.code => "Consolas",
            None => base.font.as_str(),
        };
        // Which font other scripts use is a matter of its own.
        let others: String = ["w:eastAsia", "w:eastAsiaTheme", "w:hint"]
            .iter()
            .filter_map(|name| {
                let old = props.get("rFonts")?;
                let from = old.find(&format!(" {name}="))?;
                let value = &old[from + name.len() + 2..];
                let quote = value.chars().next()?;
                let end = value[1..].find(quote)?;
                Some(format!(" {name}={}", &value[..end + 2]))
            })
            .collect();
        props.remove("rFonts");
        if wanted != styled.font {
            let font = attr_text(wanted);
            props.set(
                "rFonts",
                format!(
                    "<w:rFonts w:ascii=\"{font}\" w:hAnsi=\"{font}\"{others} w:cs=\"{font}\"/>"
                ),
            );
        }
    }
    if changed(|a, b| a.highlight == b.highlight && a.background == b.background) {
        let marker = marks.highlight.as_ref().or(base.highlight.as_ref());
        let named = marker.and_then(|color| super::styles::highlight_name(color));
        props.remove("highlight");
        if marker.is_none() && styled.highlight.is_some() {
            props.set("highlight", "<w:highlight w:val=\"none\"/>".to_owned());
        } else if let Some(name) = named
            && marker != styled.highlight.as_ref()
        {
            props.set("highlight", format!("<w:highlight w:val=\"{name}\"/>"));
        }
        // Word has 16 marker colors; any other is a background.
        let wanted = match (marker, named) {
            (Some(color), None) => Some(color),
            _ => marks.background.as_ref().or(base.shade.as_ref()),
        };
        props.remove("shd");
        if wanted != styled.shade.as_ref() {
            props.set(
                "shd",
                format!(
                    "<w:shd w:val=\"clear\" w:color=\"auto\" w:fill=\"{}\"/>",
                    hex(wanted)
                ),
            );
        }
    }
}

/// A color as Word writes it.
pub(super) fn hex(color: Option<&String>) -> String {
    color.map_or_else(
        || "auto".to_owned(),
        |c| c.trim_start_matches('#').to_uppercase(),
    )
}

/// The order Word wants a run's settings in.
pub(super) const RUN_ORDER: &[&str] = &[
    "rStyle",
    "rFonts",
    "b",
    "bCs",
    "i",
    "iCs",
    "caps",
    "smallCaps",
    "strike",
    "dstrike",
    "outline",
    "shadow",
    "emboss",
    "imprint",
    "noProof",
    "snapToGrid",
    "vanish",
    "webHidden",
    "color",
    "spacing",
    "w",
    "kern",
    "position",
    "sz",
    "szCs",
    "highlight",
    "u",
    "effect",
    "bdr",
    "shd",
    "fitText",
    "vertAlign",
    "rtl",
    "cs",
    "em",
    "lang",
    "eastAsianLayout",
    "specVanish",
    "oMath",
    "",
];
