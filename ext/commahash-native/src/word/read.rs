//! Opens a document: finds its parts and turns its body into what the editor shows, remembering where each block
//! came from.

use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use super::inline::{
    Defs, Flat, Habits, Part, Reader, Seen, clip, control_label, field_label, is_plain_control,
    text_of,
};
use super::model::{
    Align, Block, Cell, List, ListItem, ListKind, Opaque, Para, Piece, Row, Table, color,
    px_of_twips, to_json,
};
use super::package::{Package, relations};
use super::page::{Section, read_section};
use super::styles::{
    Borders, CellStyle, Counters, Line, Numbering, Pads, ParaProps, Styles, TableLook, TableProps,
    Theme, label, shade,
};
use super::xml::{El, Ns, Scope, parse, parse_part, scope_in};

/// Bits of a `src` that say which block it is; the rest say of which opened document.
const SOURCE_BITS: u32 = 22;
/// Tables wider than Word allows are not taken apart.
const MAX_COLUMNS: usize = 512;
const MAX_CELLS: usize = 400_000;
/// Tables in tables in tables are kept, but as one thing.
const MAX_TABLE_DEPTH: usize = 3;

/// Where a paragraph is in a list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct ListPlace {
    pub(super) kind: ListKind,
    pub(super) depth: usize,
    pub(super) num: i32,
    pub(super) ilvl: u8,
    /// Its number, for a numbered list.
    pub(super) number: i32,
    /// Whether it starts its list.
    pub(super) first: bool,
    /// Whether it only goes on with the item before it.
    pub(super) more: bool,
}

/// A paragraph as the file has it.
#[derive(Debug)]
pub(super) struct SourcePara {
    pub(super) para: Para,
    pub(super) own: ParaProps,
    pub(super) list: Option<ListPlace>,
    pub(super) scope: Arc<Scope>,
    pub(super) cell: Option<Arc<CellStyle>>,
    /// The section that ends with it.
    pub(super) section: Option<usize>,
    /// Whether its text runs from right to left.
    pub(super) bidi: bool,
    /// The size of its end, which an empty one is as high as, in half points.
    pub(super) end_size: Option<i32>,
}

/// What a container's blocks are and where it is.
#[derive(Debug, Default)]
pub(super) struct Container {
    pub(super) inner: Range<usize>,
    pub(super) sources: Vec<usize>,
}

/// A cell of a table as the file has it.
#[derive(Debug)]
pub(super) struct SourceCell {
    pub(super) range: Range<usize>,
    /// Where its start tag ends.
    pub(super) open_end: usize,
    pub(super) props: Option<Range<usize>>,
    pub(super) content: Container,
    pub(super) col: usize,
    pub(super) span: usize,
    /// Whether it only goes on with the cell above.
    pub(super) goes_on: bool,
    pub(super) shade: Option<String>,
    pub(super) borders: Borders,
    /// The room around its text.
    pub(super) pads: Pads,
    pub(super) style: Arc<CellStyle>,
    /// How much of the room that is left goes above its text.
    pub(super) lowered: f32,
}

#[derive(Debug)]
pub(super) struct SourceRow {
    pub(super) range: Range<usize>,
    pub(super) inner: Range<usize>,
    pub(super) props: Option<Range<usize>>,
    pub(super) cells: Vec<SourceCell>,
    pub(super) header: bool,
    pub(super) height: Option<i32>,
    /// Columns left out before its first cell, and the paragraph that stands for them in the editor.
    pub(super) before: usize,
    pub(super) before_filler: Option<usize>,
    pub(super) after_filler: Option<usize>,
}

#[derive(Debug)]
pub(super) struct SourceTable {
    pub(super) table: Table,
    pub(super) scope: Arc<Scope>,
    pub(super) inner: Range<usize>,
    pub(super) props: Option<Range<usize>>,
    pub(super) grid: Option<Range<usize>>,
    pub(super) rows: Vec<SourceRow>,
    /// The widths of its columns, in twentieths of a point.
    pub(super) widths: Option<Vec<i32>>,
    pub(super) cols: usize,
    pub(super) borders: Borders,
    pub(super) pads: Pads,
    pub(super) indent: i32,
    /// Which side of the text it stands on.
    pub(super) align: Align,
}

#[derive(Debug)]
pub(super) enum What {
    Para(Box<SourcePara>),
    Table(Box<SourceTable>),
    PageBreak,
    Opaque {
        section: Option<usize>,
    },
    /// The empty cell that stands for columns a row leaves out.
    Filler,
}

/// A block and where it is.
#[derive(Debug)]
pub(super) struct Source {
    pub(super) range: Range<usize>,
    pub(super) what: What,
}

/// Something shown as a box or a picture, by its id.
#[derive(Debug, Clone)]
pub(super) struct Object {
    pub(super) range: Range<usize>,
    /// For what is inside a run: the run's settings, if any.
    pub(super) run: Option<Option<Range<usize>>>,
    /// For what stands as a block.
    pub(super) source: Option<usize>,
}

/// The pictures and boxes among the text of a paragraph, by their ids.
pub(super) fn objects_in(flat: &Flat) -> impl Iterator<Item = (&String, Object)> {
    flat.shown().filter_map(|item| {
        let id = match &item.piece {
            Piece::Opaque(opaque) => &opaque.id,
            Piece::Image(image) => image.embed_id.as_ref()?,
            _ => return None,
        };
        let object = Object {
            range: item.range.clone(),
            run: item.run.map(|run| flat.runs[run].props.clone()),
            source: None,
        };
        Some((id, object))
    })
}

/// An opened document.
#[derive(Debug, Default)]
pub(super) struct Document {
    pub(super) package: Package,
    pub(super) main: Arc<Part>,
    pub(super) defs: Arc<Defs>,
    pub(super) sources: Vec<Source>,
    pub(super) body: Container,
    pub(super) blocks: Vec<Block>,
    pub(super) objects: HashMap<String, Object>,
    pub(super) sections: Vec<Section>,
    pub(super) seen: Seen,
    /// The document as the editor's JSON.
    pub(super) json: String,
}

impl Document {
    /// The number the editor knows a block by.
    fn src(salt: u32, at: usize) -> u64 {
        (u64::from(salt) << SOURCE_BITS) | at as u64
    }

    /// The block a `src` of the editor means, when it is one of this document.
    pub(super) fn source(&self, src: Option<u64>) -> Option<usize> {
        let src = src?;
        let at = (src & ((1 << SOURCE_BITS) - 1)) as usize;
        (src >> SOURCE_BITS == u64::from(self.defs.salt) && at < self.sources.len()).then_some(at)
    }

    pub(super) fn para(&self, at: usize) -> Option<&SourcePara> {
        match &self.sources.get(at)?.what {
            What::Para(para) => Some(para),
            _ => None,
        }
    }

    pub(super) fn table(&self, at: usize) -> Option<&SourceTable> {
        match &self.sources.get(at)?.what {
            What::Table(table) => Some(table),
            _ => None,
        }
    }

    /// The part of a kind that the main part names.
    pub(super) fn related(&self, kind: &str) -> Option<&str> {
        related(&self.main, kind)
    }

    /// Reads a document from its bytes.
    pub(super) fn open(bytes: Vec<u8>) -> Result<Self, String> {
        static OPENED: AtomicU32 = AtomicU32::new(0);
        let package = Package::open(bytes)?;
        let main = relations(&package, "")?
            .into_iter()
            .find(|relation| relation.kind == "officeDocument" && !relation.external)
            .map_or_else(
                || "word/document.xml".to_owned(),
                |relation| relation.target,
            );
        let xml = package
            .text(&main)?
            .ok_or_else(|| "This is not a Word document".to_owned())?;
        let relations = relations(&package, &main)?;
        let mut part = Part {
            name: main,
            xml,
            scope: Arc::default(),
            relations,
        };
        let mut defs = read_defs(&package, &part)?;
        defs.salt = OPENED.fetch_add(1, Ordering::Relaxed);
        let mut document = Self {
            package,
            defs: Arc::new(defs),
            ..Self::default()
        };
        let (root, scope) = parse_part(&part.xml)?;
        if !root.is("document") {
            return Err("This is not a Word document".to_owned());
        }
        let body = root
            .child("body")
            .ok_or_else(|| "The document is damaged: it has no text".to_owned())?;
        let scope = Arc::new(scope_in(&part.xml, body.open(), &scope)?);
        let mut loader = Loader::new(&part, &document.defs);
        let (container, blocks) = loader.container(body, body.inner.clone(), &scope, None, 0)?;
        if let Some(last) = body.child("sectPr") {
            loader.sections.push(read_section(last, usize::MAX));
        }
        let Loader {
            sources,
            objects,
            sections,
            seen,
            ..
        } = loader;
        if sources.len() >= 1 << SOURCE_BITS {
            return Err("The document is too large to open".to_owned());
        }
        document.body = container;
        document.sources = sources;
        document.objects = objects;
        document.sections = sections;
        document.seen = seen;
        document.json = to_json(&blocks);
        document.blocks = blocks;
        part.scope = scope;
        document.main = Arc::new(part);
        Ok(document)
    }

    /// What is above or below the text of a page, as a document of its own, to draw it.
    pub(super) fn part(&self, name: &str) -> Result<Option<Self>, String> {
        let Some(xml) = self.package.text(name)? else {
            return Ok(None);
        };
        let mut part = Part {
            name: name.to_owned(),
            xml,
            scope: Arc::default(),
            relations: relations(&self.package, name)?,
        };
        let mut defs = Defs::clone(&self.defs);
        defs.media = super::media::show_all(&self.package, &part.relations);
        let (root, scope) = parse_part(&part.xml)?;
        let scope = Arc::new(scope);
        let mut loader = Loader::new(&part, &defs);
        loader.plain = true;
        let (_, blocks) = loader.container(&root, root.inner.clone(), &scope, None, 0)?;
        let (sources, objects) = (loader.sources, loader.objects);
        part.scope = scope;
        Ok(Some(Self {
            main: Arc::new(part),
            defs: Arc::new(defs),
            sources,
            objects,
            blocks,
            ..Self::default()
        }))
    }

    /// What is in something the editor shows as a box, as a document of its own, to draw it.
    pub(super) fn inside(&self, id: &str) -> Option<Self> {
        let range = self.objects.get(id)?.range.clone();
        let nodes = parse(&self.main.xml, range.clone(), &self.main.scope).ok()?;
        let whole = El {
            ns: Ns::Other,
            name: "",
            attrs: Vec::new(),
            nodes,
            range: range.clone(),
            inner: range.clone(),
        };
        let mut loader = Loader::new(&self.main, &self.defs);
        loader.plain = true;
        let (_, blocks) = loader
            .container(&whole, range, &self.main.scope, None, 0)
            .ok()?;
        let (sources, objects) = (loader.sources, loader.objects);
        Some(Self {
            main: Arc::clone(&self.main),
            defs: Arc::clone(&self.defs),
            sources,
            objects,
            blocks,
            ..Self::default()
        })
    }
}

/// The part of a kind that another one names.
fn related<'p>(part: &'p Part, kind: &str) -> Option<&'p str> {
    part.relations
        .iter()
        .find(|relation| relation.kind == kind && !relation.external)
        .map(|relation| relation.target.as_str())
}

/// Reads the parts that say how text looks and what notes say.
fn read_defs(package: &Package, main: &Part) -> Result<Defs, String> {
    let text = |kind: &str| match related(main, kind) {
        Some(part) => package.text(part),
        None => Ok(None),
    };
    let theme = match text("theme")? {
        Some(source) => Theme::read(&source).unwrap_or_default(),
        None => Theme::default(),
    };
    let styles = match text("styles")? {
        Some(source) => Styles::read(&source, theme)?,
        None => Styles::default(),
    };
    let numbering = match text("numbering")? {
        Some(source) => Numbering::read(&source, &styles)?,
        None => Numbering::default(),
    };
    let notes = |kind: &str| -> Result<HashMap<String, String>, String> {
        let Some(source) = text(kind)? else {
            return Ok(HashMap::new());
        };
        let (root, _) = parse_part(&source)?;
        Ok(root
            .els()
            .filter_map(|note| {
                let mut text = String::new();
                text_of(note, &mut text);
                Some((note.attr("id")?.to_owned(), clip(text.trim())))
            })
            .collect())
    };
    let mut habits = Habits::default();
    if let Some(source) = text("settings")? {
        let (root, _) = parse_part(&source)?;
        let compat = root.child("compat");
        habits.adds_room = compat
            .and_then(|compat| compat.switch("doNotUseHTMLParagraphAutoSpacing"))
            == Some(true);
        let mode = compat
            .into_iter()
            .flat_map(El::els)
            .find(|el| el.attr("name") == Some("compatibilityMode"));
        // Without it the file is as old as Word 2007.
        habits.is_modern = mode.and_then(|mode| mode.int("val")).unwrap_or(12) >= 15;
        habits.even_pages = root.switch("evenAndOddHeaders") == Some(true);
        let tab = root.child("defaultTabStop").and_then(|tab| tab.int("val"));
        habits.tab = tab.unwrap_or(habits.tab).clamp(20, 31_680);
    }
    Ok(Defs {
        footnotes: notes("footnotes")?,
        endnotes: notes("endnotes")?,
        media: super::media::show_all(package, &main.relations),
        styles,
        numbering,
        habits,
        salt: 0,
    })
}

struct Loader<'a> {
    part: &'a Part,
    defs: &'a Defs,
    sources: Vec<Source>,
    objects: HashMap<String, Object>,
    sections: Vec<Section>,
    counters: Counters,
    seen: Seen,
    /// Whether to take apart what the editor shows as boxes.
    plain: bool,
}

/// A block-level element and what its names mean.
struct Kid<'e, 'x> {
    el: &'e El<'x>,
    scope: Arc<Scope>,
    /// Which wrapper it is in.
    wrap: usize,
    /// What the content control around it is called, when the text in that one is not for editing.
    control: Option<&'static str>,
}

/// A block on its way into lists.
struct Entry {
    block: Block,
    source: usize,
    /// List, level, kind and number.
    num: Option<(i32, u8, ListKind, i32)>,
    /// Where its text starts, when it could go on with an item.
    left: Option<i32>,
}

struct OpenList {
    num: i32,
    ilvl: u8,
    list: List,
}

/// Puts a finished list where it belongs.
fn close_list(open: &mut Vec<OpenList>, out: &mut Vec<Block>) {
    if let Some(done) = open.pop() {
        let into = open
            .last_mut()
            .and_then(|parent| parent.list.items.last_mut())
            .map_or(out, |item| &mut item.blocks);
        into.push(Block::List(done.list));
    }
}

/// The balance of field starts and ends in an element.
fn field_balance(el: &El<'_>) -> i32 {
    if el.is("fldChar") {
        return match el.attr("fldCharType") {
            Some("begin") => 1,
            Some("end") => -1,
            _ => 0,
        };
    }
    el.els().map(field_balance).sum()
}

fn first_instruction(el: &El<'_>, out: &mut String) {
    if el.is("instrText") {
        out.push_str(&el.own_text());
        return;
    }
    for child in el.els() {
        first_instruction(child, out);
        if child.find(Ns::W, "fldChar").is_some() && !out.trim().is_empty() {
            return;
        }
    }
}

/// Whether a content control stands around rows or cells of a table.
fn holds_cells(control: &El<'_>) -> bool {
    control.child("sdtContent").is_some_and(|content| {
        content
            .els()
            .any(|el| el.is("tr") || el.is("tc") || el.is("sdt") && holds_cells(el))
    })
}

impl<'a> Loader<'a> {
    fn new(part: &'a Part, defs: &'a Defs) -> Self {
        Self {
            part,
            defs,
            sources: Vec::new(),
            objects: HashMap::new(),
            sections: Vec::new(),
            counters: Counters::default(),
            seen: Seen::default(),
            plain: false,
        }
    }

    fn scope_of(&self, el: &El<'_>, outer: &Arc<Scope>) -> Result<Arc<Scope>, String> {
        if self.part.xml[el.open()].contains("xmlns") {
            return Ok(Arc::new(scope_in(&self.part.xml, el.open(), outer)?));
        }
        Ok(Arc::clone(outer))
    }

    /// The blocks in an element, also those in wrappers that show nothing themselves.
    fn kids<'e, 'x>(
        &mut self,
        el: &'e El<'x>,
        scope: &Arc<Scope>,
        wanted: fn(&El<'_>) -> bool,
        out: &mut Vec<Kid<'e, 'x>>,
    ) -> Result<(), String> {
        let wrap = el.range.start;
        for child in el.els() {
            let is_closed = child.is("sdt") && !self.plain && !is_plain_control(child);
            let is_wrapper = child.ns == Ns::W
                && match child.name {
                    // A table must have all its cells.
                    "sdt" => !is_closed || holds_cells(child),
                    "customXml" | "ins" | "moveTo" => true,
                    _ => false,
                };
            if is_wrapper {
                let from = out.len();
                let scope = self.scope_of(child, scope)?;
                match child.child("sdtContent").filter(|_| child.name == "sdt") {
                    Some(content) => {
                        let scope = self.scope_of(content, &scope)?;
                        self.kids(content, &scope, wanted, out)?;
                    }
                    None => self.kids(child, &scope, wanted, out)?,
                }
                if is_closed {
                    self.seen.controls = true;
                    for kid in &mut out[from..] {
                        kid.control = Some(control_label(child));
                    }
                }
            } else if wanted(child) {
                out.push(Kid {
                    el: child,
                    scope: self.scope_of(child, scope)?,
                    wrap,
                    control: None,
                });
            }
        }
        Ok(())
    }

    fn container(
        &mut self,
        el: &El<'_>,
        inner: Range<usize>,
        scope: &Arc<Scope>,
        cell: Option<&Arc<CellStyle>>,
        depth: usize,
    ) -> Result<(Container, Vec<Block>), String> {
        let mut kids = Vec::new();
        self.kids(
            el,
            scope,
            |el| match el.ns {
                Ns::W => matches!(el.name, "p" | "tbl" | "altChunk" | "sdt"),
                Ns::M => el.name == "oMathPara" || el.name == "oMath",
                Ns::Mc => el.name == "AlternateContent",
                _ => false,
            },
            &mut kids,
        )?;
        let mut entries = Vec::with_capacity(kids.len());
        let mut at = 0;
        while at < kids.len() {
            let kid = &kids[at];
            // A field that goes on over several paragraphs is one thing.
            if !self.plain
                && kid.el.is("p")
                && self.part.xml[kid.el.range.clone()].contains("fldChar")
            {
                let mut balance = field_balance(kid.el);
                let mut end = at;
                while balance > 0 && end + 1 < kids.len() && kids[end + 1].wrap == kid.wrap {
                    end += 1;
                    balance += field_balance(kids[end].el);
                }
                if balance <= 0 && end > at {
                    let mut instruction = String::new();
                    first_instruction(kid.el, &mut instruction);
                    let mut text = String::new();
                    for kid in &kids[at..=end] {
                        text_of(kid.el, &mut text);
                    }
                    let label = field_label(&instruction);
                    self.seen.contents |= label == "Table of contents";
                    let range = kid.el.range.start..kids[end].el.range.end;
                    let section = self.sections_in(&kids[at..=end]);
                    entries.push(self.opaque(range, label, &text, section));
                    at = end + 1;
                    continue;
                }
            }
            if let Some(entry) = self.block(kid, cell, depth)? {
                entries.push(entry);
            }
            at += 1;
        }
        let container = Container {
            inner,
            sources: entries.iter().map(|entry| entry.source).collect(),
        };
        Ok((container, self.nest(entries)))
    }

    /// Notes the sections that end in the elements; the last of them.
    fn sections_in(&mut self, kids: &[Kid<'_, '_>]) -> Option<usize> {
        let mut last = None;
        for kid in kids {
            if let Some(section) = kid.el.child("pPr").and_then(|props| props.child("sectPr")) {
                last = Some(self.sections.len());
                self.sections
                    .push(read_section(section, self.sources.len()));
            }
        }
        last
    }

    fn add(&mut self, range: Range<usize>, what: What) -> usize {
        self.sources.push(Source { range, what });
        self.sources.len() - 1
    }

    fn opaque(
        &mut self,
        range: Range<usize>,
        label: &str,
        text: &str,
        section: Option<usize>,
    ) -> Entry {
        let id = format!("b{}-{}-{}", self.defs.salt, range.start, range.end);
        let source = self.add(range.clone(), What::Opaque { section });
        self.objects.insert(
            id.clone(),
            Object {
                range,
                run: None,
                source: Some(source),
            },
        );
        Entry {
            block: Block::Opaque(Opaque {
                id,
                label: label.to_owned(),
                text: clip(text.trim()),
            }),
            source,
            num: None,
            left: None,
        }
    }

    fn block(
        &mut self,
        kid: &Kid<'_, '_>,
        cell: Option<&Arc<CellStyle>>,
        depth: usize,
    ) -> Result<Option<Entry>, String> {
        let el = kid.el;
        if el.is("p") {
            return Ok(self.para(el, &kid.scope, cell));
        }
        if el.is("tbl") {
            let table = if depth < MAX_TABLE_DEPTH {
                self.table(el, &kid.scope, depth)?
            } else {
                None
            };
            if let Some(entry) = table {
                return Ok(Some(entry));
            }
        }
        let mut text = String::new();
        text_of(el, &mut text);
        let label = match (el.ns, el.name) {
            (Ns::M, _) => {
                self.seen.equations = true;
                "Equation"
            }
            (Ns::Mc, _) => "Drawing",
            (_, "tbl") => "Table",
            (_, "altChunk") => "Inserted file",
            _ => control_label(el),
        };
        self.seen.contents |= label == "Table of contents";
        self.seen.controls |= el.is("sdt") && label != "Table of contents";
        Ok(Some(self.opaque(el.range.clone(), label, &text, None)))
    }

    fn para(
        &mut self,
        el: &El<'_>,
        scope: &Arc<Scope>,
        cell: Option<&Arc<CellStyle>>,
    ) -> Option<Entry> {
        let styles = &self.defs.styles;
        let props = el.child("pPr");
        let own = ParaProps::read(props, &styles.theme);
        let reader = Reader::new(
            self.part,
            self.defs,
            own.style.as_deref(),
            cell.map(|cell| &**cell),
        );
        let flat = reader.read(el);
        self.seen.add(flat.seen);
        let section = props.and_then(|props| props.child("sectPr"));
        let is_empty = flat.shown().next().is_none();
        let mark = props.and_then(|props| props.child("rPr"));
        if is_empty && section.is_none() && mark.is_some_and(|mark| mark.child("del").is_some()) {
            // A paragraph somebody deleted while changes were tracked.
            self.seen.changes = true;
            return None;
        }
        self.seen.changes |=
            mark.is_some_and(|m| m.child("ins").is_some() || m.child("del").is_some());

        let mut look = styles.para_look(own.style.as_deref(), cell.map(|cell| &cell.para));
        look.merge(&own);
        let num = self.defs.numbering.of(&own, styles);
        let values = num.map(|(num, ilvl)| self.counters.next(&self.defs.numbering, num, ilvl));

        let section = section.map(|section| {
            self.sections
                .push(read_section(section, self.sources.len()));
            self.sections.len() - 1
        });
        if is_empty && num.is_none() && section.is_some() {
            return Some(self.opaque(el.range.clone(), "Section break", "", section));
        }
        self.objects
            .extend(objects_in(&flat).map(|(id, object)| (id.clone(), object)));
        let mut shown = flat.shown();
        if let (Some(only), None) = (shown.next(), shown.next())
            && matches!(&only.piece, Piece::Opaque(opaque) if opaque.label == "Page break")
            && num.is_none()
            && section.is_none()
        {
            let source = self.add(el.range.clone(), What::PageBreak);
            return Some(Entry {
                block: Block::PageBreak(Some(Document::src(self.defs.salt, source))),
                source,
                num: None,
                left: None,
            });
        }

        let level = own
            .style
            .as_deref()
            .and_then(|id| styles.heading_level(id))
            .filter(|level| *level <= 6);
        let bidi = look.bidi == Some(true);
        let mut para = Para {
            level,
            style: own
                .style
                .clone()
                .filter(|id| styles.default_para.as_deref() != Some(id)),
            align: if bidi {
                look.visible_align()
            } else {
                own.align
            },
            indent_left: own.left,
            indent_first: own.first,
            space_before: own.before,
            space_after: own.after,
            line: match own.line {
                Some(Line::Multiple(n)) => Some(n),
                _ => None,
            },
            page_break_before: own.break_before == Some(true),
            inlines: flat.inlines(),
            src: Some(Document::src(self.defs.salt, self.sources.len())),
            number: None,
        };
        let mut entry_num = None;
        if let (Some((num, ilvl)), Some(values)) = (num, &values) {
            let format = self
                .defs
                .numbering
                .level(num, ilvl)
                .map_or("decimal", |level| level.format.as_str());
            if level.is_some() {
                if format != "bullet" {
                    para.number = Some(label(&self.defs.numbering, num, ilvl, values));
                }
            } else {
                let kind = if format == "bullet" {
                    ListKind::Bullet
                } else {
                    ListKind::Ordered
                };
                self.seen.letters |= kind == ListKind::Ordered && format != "decimal";
                entry_num = Some((num, ilvl, kind, values.last().copied().unwrap_or(1)));
                // The editor sets lists in by itself.
                para.indent_left = None;
                para.indent_first = None;
            }
        }
        let source = self.add(
            el.range.clone(),
            What::Para(Box::new(SourcePara {
                para: para.clone(),
                own,
                list: None,
                scope: Arc::clone(scope),
                cell: cell.map(Arc::clone),
                section,
                bidi,
                end_size: mark
                    .and_then(|mark| mark.child("sz"))
                    .and_then(|size| size.int("val")),
            })),
        );
        Some(Entry {
            block: Block::Para(para),
            source,
            num: entry_num,
            left: look.left.filter(|left| *left > 0 && level.is_none()),
        })
    }

    /// Builds the lists out of the paragraphs that are in one.
    fn nest(&mut self, entries: Vec<Entry>) -> Vec<Block> {
        let mut out = Vec::with_capacity(entries.len());
        let mut open: Vec<OpenList> = Vec::new();
        for entry in entries {
            let Entry {
                mut block,
                source,
                num,
                left,
            } = entry;
            let mut place = None;
            if let Some((num, ilvl, kind, number)) = num {
                while open.last().is_some_and(|top| {
                    top.ilvl > ilvl || top.ilvl == ilvl && (top.num != num || top.list.kind != kind)
                }) {
                    close_list(&mut open, &mut out);
                }
                let first = open.last().is_none_or(|top| top.ilvl != ilvl);
                if first {
                    open.push(OpenList {
                        num,
                        ilvl,
                        list: List {
                            kind,
                            start: if kind == ListKind::Ordered { number } else { 1 },
                            items: Vec::new(),
                        },
                    });
                }
                place = Some(ListPlace {
                    kind,
                    depth: open.len() - 1,
                    num,
                    ilvl,
                    number,
                    first,
                    more: false,
                });
            } else if let (Block::Para(para), Some(left)) = (&mut block, left)
                && let Some(depth) = open.iter().rposition(|list| {
                    self.defs
                        .numbering
                        .level(list.num, list.ilvl)
                        .and_then(|level| level.left)
                        == Some(left)
                })
            {
                while open.len() > depth + 1 {
                    close_list(&mut open, &mut out);
                }
                para.indent_left = None;
                para.indent_first = None;
                let list = &open[depth];
                place = Some(ListPlace {
                    kind: list.list.kind,
                    depth,
                    num: list.num,
                    ilvl: list.ilvl,
                    number: 0,
                    first: false,
                    more: true,
                });
            } else {
                while !open.is_empty() {
                    close_list(&mut open, &mut out);
                }
            }
            if let (Some(place), Some(top)) = (place, open.last_mut()) {
                if let (What::Para(known), Block::Para(para)) =
                    (&mut self.sources[source].what, &block)
                {
                    known.list = Some(place);
                    known.para = para.clone();
                }
                match top.list.items.last_mut() {
                    Some(item) if place.more => item.blocks.push(block),
                    _ => top.list.items.push(ListItem {
                        checked: false,
                        blocks: vec![block],
                    }),
                }
            } else {
                out.push(block);
            }
        }
        while !open.is_empty() {
            close_list(&mut open, &mut out);
        }
        out
    }

    fn filler(&mut self, at: usize) -> (usize, Block) {
        let source = self.add(at..at, What::Filler);
        let para = Para {
            src: Some(Document::src(self.defs.salt, source)),
            ..Para::default()
        };
        (source, Block::Para(para))
    }

    fn table(
        &mut self,
        el: &El<'_>,
        scope: &Arc<Scope>,
        depth: usize,
    ) -> Result<Option<Entry>, String> {
        let styles = &self.defs.styles;
        let theme = &styles.theme;
        let props = el.child("tblPr");
        let style = props.and_then(|props| props.val("tblStyle"));
        let look = TableLook::read(props);
        let TableProps {
            mut borders,
            mut pads,
            ..
        } = self.defs.styles.table_props(style);
        pads.merge(&Pads::read(
            props.and_then(|props| props.child("tblCellMar")),
        ));
        let grid = el.child("tblGrid");

        struct RawCell<'e, 'x> {
            el: &'e El<'x>,
            scope: Arc<Scope>,
            col: usize,
            span: usize,
            merge: Option<bool>,
            control: Option<&'static str>,
        }
        let mut row_kids = Vec::new();
        self.kids(el, scope, |el| el.is("tr"), &mut row_kids)?;
        let mut raw_rows = Vec::with_capacity(row_kids.len());
        let mut cols = 0;
        let mut count = 0;
        for kid in &row_kids {
            let row_props = kid.el.child("trPr");
            if row_props.is_some_and(|props| props.child("del").is_some()) {
                self.seen.changes = true;
                continue;
            }
            let skipped = |name: &str| {
                row_props
                    .and_then(|props| props.child(name))
                    .and_then(|el| el.int("val"))
                    .unwrap_or(0)
                    .clamp(0, 1000) as usize
            };
            let before = skipped("gridBefore");
            let mut cell_kids = Vec::new();
            self.kids(kid.el, &kid.scope, |el| el.is("tc"), &mut cell_kids)?;
            let mut col = before;
            let mut cells = Vec::with_capacity(cell_kids.len());
            for cell in cell_kids {
                let props = cell.el.child("tcPr");
                let span = props
                    .and_then(|props| props.child("gridSpan"))
                    .and_then(|el| el.int("val"))
                    .unwrap_or(1)
                    .clamp(1, 1000) as usize;
                let merge = props
                    .and_then(|props| props.child("vMerge"))
                    .map(|merge| merge.attr("val") == Some("restart"));
                cells.push(RawCell {
                    el: cell.el,
                    scope: cell.scope,
                    col,
                    span,
                    merge,
                    control: cell.control.or(kid.control),
                });
                col += span;
            }
            count += cells.len();
            cols = cols.max(col + skipped("gridAfter"));
            raw_rows.push((kid.el, before, cells));
        }
        if raw_rows.is_empty() || cols == 0 || cols > MAX_COLUMNS || count > MAX_CELLS {
            return Ok(None);
        }

        let cell_width = |cell: &RawCell<'_, '_>| {
            let width = cell.el.child("tcPr")?.child("tcW")?;
            let is_length = matches!(width.attr("type"), None | Some("dxa"));
            width.int("w").filter(|width| is_length && *width > 0)
        };
        let widths = {
            let mut widths: Vec<i32> = grid
                .into_iter()
                .flat_map(El::els)
                .filter(|col| col.is("gridCol"))
                .map(|col| col.int("w").unwrap_or(0).max(0))
                .collect();
            widths.resize(cols, 0);
            for (_, _, cells) in &raw_rows {
                for cell in cells.iter().filter(|cell| cell.span == 1) {
                    if let (0, Some(width)) = (widths[cell.col], cell_width(cell)) {
                        widths[cell.col] = width.max(0);
                    }
                }
            }
            // Some programs write a grid that only counts the columns; the cells know better.
            let wanted = |col: usize| {
                let mut cells = raw_rows.iter().flat_map(|(_, _, cells)| cells);
                cells
                    .find(|cell| cell.col == col && cell.span == 1)
                    .and_then(cell_width)
            };
            let all: Option<Vec<i32>> = (0..cols.min(100)).map(wanted).collect();
            if let Some(all) = all.filter(|all| all.len() == cols)
                && all.iter().map(|width| i64::from(*width)).sum::<i64>()
                    > 2 * widths.iter().map(|width| i64::from(*width)).sum::<i64>()
            {
                widths = all;
            }
            widths
                .iter()
                .all(|width| (1..=31_680).contains(width))
                .then_some(widths)
        };
        let px = |col: usize, span: usize| {
            widths.as_ref().map(|widths| {
                let widths = widths[col..col + span].iter();
                widths
                    .map(|width| px_of_twips(*width).max(1))
                    .collect::<Vec<_>>()
            })
        };

        let total = raw_rows.len();
        let mut table = Table::default();
        let mut rows: Vec<SourceRow> = Vec::with_capacity(total);
        // For each column: the cell that goes on downwards, its place and how wide it is.
        let mut merged: Vec<Option<(usize, usize, usize)>> = vec![None; cols];
        for (at, (row_el, before, cells)) in raw_rows.into_iter().enumerate() {
            let row_props = row_el.child("trPr");
            let height = row_props
                .and_then(|props| props.child("trHeight"))
                .and_then(|h| h.int("val"));
            let header = row_props
                .and_then(|props| props.switch("tblHeader"))
                .unwrap_or(false);
            let mut row = Row {
                height: height
                    .filter(|h| *h > 0)
                    .map(|h| px_of_twips(h).clamp(1, 20_000)),
                cells: Vec::with_capacity(cells.len()),
            };
            let mut known = SourceRow {
                range: row_el.range.clone(),
                inner: row_el.inner.clone(),
                props: row_props.map(|props| props.range.clone()),
                cells: Vec::with_capacity(cells.len()),
                header,
                height,
                before,
                before_filler: None,
                after_filler: None,
            };
            let mut open = std::mem::replace(&mut merged, vec![None; cols]);
            let filler_cell = |col: usize, span: usize, block: Block| Cell {
                header: false,
                colspan: span,
                rowspan: 1,
                colwidth: px(col, span),
                background: None,
                blocks: vec![block],
            };
            if before > 0 {
                let (source, block) = self.filler(row_el.range.start);
                known.before_filler = Some(source);
                row.cells.push(filler_cell(0, before, block));
            }
            let mut end = before;
            for raw in cells {
                let RawCell {
                    el: cell_el,
                    scope,
                    col,
                    span,
                    merge,
                    control,
                } = raw;
                end = col + span;
                let cell_props = cell_el.child("tcPr");
                let cell_style = Arc::new(self.defs.styles.cell_style(
                    style,
                    look,
                    (at, col),
                    (total, cols),
                ));
                let inner = cell_props.map_or(cell_el.inner.start, |props| props.range.end)
                    ..cell_el.inner.end;
                let (content, blocks) = match control {
                    Some(label) => {
                        let mut text = String::new();
                        text_of(cell_el, &mut text);
                        let entry = self.opaque(inner.clone(), label, &text, None);
                        let sources = vec![entry.source];
                        (Container { inner, sources }, vec![entry.block])
                    }
                    None => self.container(cell_el, inner, &scope, Some(&cell_style), depth + 1)?,
                };
                let own_shade = cell_props
                    .and_then(|props| props.child("shd"))
                    .map(|shd| shade(shd, theme));
                let shown_shade = own_shade.clone().or_else(|| cell_style.table.shade.clone());
                let above = open[col]
                    .take()
                    .filter(|(_, _, wide)| merge == Some(false) && *wide == span);
                if let Some((root_row, root_cell, _)) = above {
                    table_cell(&mut table, &mut row, root_row, at, root_cell).rowspan += 1;
                    merged[col] = above;
                } else {
                    if merge.is_some() {
                        merged[col] = Some((at, row.cells.len(), span));
                    }
                    row.cells.push(Cell {
                        header,
                        colspan: span,
                        rowspan: 1,
                        colwidth: px(col, span),
                        background: shown_shade.as_deref().and_then(color),
                        blocks: if blocks.is_empty() {
                            vec![Block::Para(Para::default())]
                        } else {
                            blocks
                        },
                    });
                }
                known.cells.push(SourceCell {
                    range: cell_el.range.clone(),
                    open_end: cell_el.inner.start,
                    props: cell_props.map(|props| props.range.clone()),
                    content,
                    col,
                    span,
                    goes_on: above.is_some(),
                    shade: shown_shade.filter(|s| !s.is_empty()),
                    borders: Borders::read(
                        cell_props.and_then(|props| props.child("tcBorders")),
                        theme,
                    ),
                    pads: {
                        let mut own = pads;
                        own.merge(&Pads::read(
                            cell_props.and_then(|props| props.child("tcMar")),
                        ));
                        own
                    },
                    lowered: match cell_props.and_then(|props| props.val("vAlign")) {
                        Some("center") => 0.5,
                        Some("bottom") => 1.0,
                        _ => 0.0,
                    },
                    style: cell_style,
                });
            }
            if end < cols {
                let (source, block) = self.filler(row_el.range.end);
                known.after_filler = Some(source);
                row.cells.push(filler_cell(end, cols - end, block));
            }
            table.rows.push(row);
            rows.push(known);
        }

        borders.merge(&Borders::read(
            props.and_then(|props| props.child("tblBorders")),
            theme,
        ));
        table.src = Some(Document::src(self.defs.salt, self.sources.len()));
        table.style = style.map(str::to_owned);
        let source = self.add(
            el.range.clone(),
            What::Table(Box::new(SourceTable {
                table: table.clone(),
                scope: Arc::clone(scope),
                inner: el.inner.clone(),
                props: props.map(|props| props.range.clone()),
                grid: grid.map(|grid| grid.range.clone()),
                rows,
                widths,
                cols,
                borders,
                pads,
                indent: props
                    .and_then(|props| props.child("tblInd"))
                    .and_then(|indent| indent.int("w"))
                    .unwrap_or(0),
                align: match props.and_then(|props| props.val("jc")) {
                    Some("center") => Align::Center,
                    Some("right" | "end") => Align::Right,
                    _ => Align::Left,
                },
            })),
        );
        Ok(Some(Entry {
            block: Block::Table(table),
            source,
            num: None,
            left: None,
        }))
    }
}

/// The cell at a place of the rows read so far.
fn table_cell<'t>(
    table: &'t mut Table,
    row: &'t mut Row,
    at: usize,
    current: usize,
    cell: usize,
) -> &'t mut Cell {
    if at == current {
        &mut row.cells[cell]
    } else {
        &mut table.rows[at].cells[cell]
    }
}

impl Seen {
    fn add(&mut self, other: Self) {
        self.comments |= other.comments;
        self.changes |= other.changes;
        self.hidden |= other.hidden;
        self.footnotes |= other.footnotes;
        self.boxes |= other.boxes;
        self.fields |= other.fields;
        self.contents |= other.contents;
        self.equations |= other.equations;
        self.floating |= other.floating;
        self.letters |= other.letters;
        self.controls |= other.controls;
    }
}
