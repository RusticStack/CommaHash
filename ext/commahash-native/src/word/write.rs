//! Puts an edited document back into its package. Blocks the user left alone are copied byte for byte; an edited
//! paragraph is put together from its original runs, and only what changed is written new.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::sync::Arc;

use super::blank::{built_in, styles as blank_styles};
use super::inline::{Flat, Part, RUN_ORDER, Reader, Tok, hex, restyle};
use super::media::{Pictures, load};
use super::model::{
    Align, Block, Cell, Image, Inline, List, ListKind, Marks, Opaque, Para, Piece, Row, Table,
    push_inline,
};
use super::package::{NewPart, relations_part};
use super::read::{
    Container, Document, Object, SourceCell, SourcePara, SourceRow, SourceTable, What, objects_in,
};
use super::styles::{CellStyle, Counters, Line, Look, Numbering, ParaProps, RunProps};
use super::xml::{El, Ns, Props, Scope, attr_text, check, parse_one, parse_part, push_text};

/// The order Word wants a paragraph's settings in.
const PARA_ORDER: &[&str] = &[
    "pStyle",
    "keepNext",
    "keepLines",
    "pageBreakBefore",
    "framePr",
    "widowControl",
    "numPr",
    "suppressLineNumbers",
    "pBdr",
    "shd",
    "tabs",
    "suppressAutoHyphens",
    "kinsoku",
    "wordWrap",
    "overflowPunct",
    "topLinePunct",
    "autoSpaceDE",
    "autoSpaceDN",
    "bidi",
    "adjustRightInd",
    "snapToGrid",
    "spacing",
    "ind",
    "contextualSpacing",
    "mirrorIndents",
    "suppressOverlap",
    "jc",
    "textDirection",
    "textAlignment",
    "textboxTightWrap",
    "outlineLvl",
    "divId",
    "cnfStyle",
    "rPr",
    "sectPr",
    "pPrChange",
    "",
];

const CELL_ORDER: &[&str] = &[
    "cnfStyle",
    "tcW",
    "gridSpan",
    "hMerge",
    "vMerge",
    "tcBorders",
    "shd",
    "noWrap",
    "tcMar",
    "textDirection",
    "tcFitText",
    "vAlign",
    "hideMark",
    "headers",
    "cellIns",
    "cellDel",
    "cellMerge",
    "tcPrChange",
    "",
];

/// A row's settings may stand in any order, except that tracked changes come last.
const ROW_ORDER: &[&str] = &[
    "cnfStyle",
    "divId",
    "gridBefore",
    "gridAfter",
    "wBefore",
    "wAfter",
    "cantSplit",
    "trHeight",
    "tblHeader",
    "tblCellSpacing",
    "jc",
    "hidden",
    "ins",
    "del",
    "trPrChange",
    "",
];

const WORD_NS: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
const RELATION_NS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

/// What a list in the editor becomes in the file.
struct ListNode {
    kind: ListKind,
    depth: usize,
    start: i32,
    parent: Option<usize>,
    /// The list and level its items get, once the first of them is written.
    chosen: Option<(i32, u8)>,
    /// What its first own item was in the file.
    first: Option<usize>,
}

/// Where a paragraph stands in the editor's lists.
#[derive(Debug, Clone, Copy)]
struct Place {
    node: usize,
    /// Whether it only goes on with an item.
    more: bool,
}

enum Leaf<'b> {
    Para(&'b Para),
    Made(Para),
    Table(&'b Table),
    PageBreak(Option<u64>),
    Opaque(&'b Opaque),
    Rule,
}

struct Placed<'b> {
    leaf: Leaf<'b>,
    place: Option<Place>,
}

/// New things the package needs for the document.
#[derive(Debug, Default)]
struct Additions {
    /// Id, kind, target and whether it leads out of the package.
    relations: Vec<(String, &'static str, String, bool)>,
    media: Vec<(String, Arc<super::media::Picture>)>,
    styles: Vec<&'static str>,
    definitions: Vec<i32>,
    instances: Vec<i32>,
}

/// Puts a document together.
pub(super) struct Saver<'a> {
    doc: &'a Document,
    pictures: &'a Pictures,
    /// Which paragraph, table or box of the editor stands for each block of the file.
    owners: HashMap<usize, usize>,
    /// Page breaks and the like that were already used.
    used: HashSet<usize>,
    lists: Vec<ListNode>,
    numbering: Numbering,
    counters: Counters,
    /// The definition for new lists of each kind, and the list for new bullets.
    new_definitions: HashMap<bool, i32>,
    new_bullets: Option<i32>,
    additions: Additions,
    next_relation: u32,
    next_drawing: Option<u32>,
    /// The width between the margins, in twentieths of a point.
    text_width: i32,
}

fn address<T>(value: &T) -> usize {
    std::ptr::from_ref(value).addr()
}

/// The longest run of increasing numbers; true for those in it.
fn increasing(values: &[usize]) -> Vec<bool> {
    let mut tails: Vec<usize> = Vec::new();
    let mut before: Vec<Option<usize>> = vec![None; values.len()];
    for (at, value) in values.iter().enumerate() {
        let slot = tails.partition_point(|&tail| values[tail] < *value);
        before[at] = slot.checked_sub(1).map(|slot| tails[slot]);
        if slot == tails.len() {
            tails.push(at);
        } else {
            tails[slot] = at;
        }
    }
    let mut out = vec![false; values.len()];
    let mut next = tails.last().copied();
    while let Some(at) = next {
        out[at] = true;
        next = before[at];
    }
    out
}

/// Whether both blocks are the same and come from the same place in the file.
fn same_block(a: &Block, b: &Block) -> bool {
    match (a, b) {
        (Block::Para(a), Block::Para(b)) => a.src == b.src && a.same(b),
        (Block::List(a), Block::List(b)) => {
            a.kind == b.kind
                && a.start == b.start
                && a.items.len() == b.items.len()
                && a.items
                    .iter()
                    .zip(&b.items)
                    .all(|(a, b)| a.checked == b.checked && same_blocks(&a.blocks, &b.blocks))
        }
        (Block::Table(a), Block::Table(b)) => a.src == b.src && same_table(a, b),
        (a, b) => a == b,
    }
}

fn same_blocks(a: &[Block], b: &[Block]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same_block(a, b))
}

fn same_row(a: &Row, b: &Row) -> bool {
    a.height == b.height
        && a.cells.len() == b.cells.len()
        && a.cells.iter().zip(&b.cells).all(|(a, b)| {
            a.header == b.header
                && a.colspan == b.colspan
                && a.rowspan == b.rowspan
                && a.colwidth == b.colwidth
                && a.background == b.background
                && same_blocks(&a.blocks, &b.blocks)
        })
}

fn same_table(a: &Table, b: &Table) -> bool {
    a.rows.len() == b.rows.len() && a.rows.iter().zip(&b.rows).all(|(a, b)| same_row(a, b))
}

/// Changes the attribute `name` in a start tag, or adds it.
pub(super) fn set_attr(tag: &str, name: &str, value: &str) -> String {
    let value = attr_text(value);
    for quote in ['"', '\''] {
        if let Some(at) = tag.find(&format!(" {name}={quote}")) {
            let from = at + name.len() + 3;
            if let Some(len) = tag[from..].find(quote) {
                // The other kind of quote is not escaped, so the value goes in double ones.
                return format!(
                    "{} {name}=\"{value}\"{}",
                    &tag[..at],
                    &tag[from + len + 1..]
                );
            }
        }
    }
    let end = tag
        .rfind("/>")
        .or_else(|| tag.rfind('>'))
        .unwrap_or(tag.len());
    format!(
        "{} {name}=\"{value}\"{}",
        tag[..end].trim_end(),
        &tag[end..]
    )
}

/// Puts the replacements, in their order, into the text.
pub(super) fn splice(source: &str, mut changes: Vec<(Range<usize>, String)>) -> String {
    changes.sort_by_key(|(range, _)| range.start);
    let mut out = String::with_capacity(source.len() + 256);
    let mut at = 0;
    for (range, text) in changes {
        out.push_str(&source[at..range.start]);
        out.push_str(&text);
        at = range.end;
    }
    out.push_str(&source[at..]);
    out
}

/// The name in a start tag, with its prefix.
fn tag_name(tag: &str) -> &str {
    let name = tag.trim_start_matches('<');
    let end = name
        .find(|c: char| c.is_ascii_whitespace() || c == '/' || c == '>')
        .unwrap_or(name.len());
    &name[..end]
}

/// A start tag that is not closed at once.
fn opened(tag: &str) -> String {
    match tag.strip_suffix("/>") {
        Some(open) => format!("{}>", open.trim_end()),
        None => tag.to_owned(),
    }
}

/// Adds the names new parts of the text use to the outermost element.
pub(super) fn bind(xml: &str) -> Result<String, String> {
    let (root, scope) = parse_part(xml)?;
    let mut tag = xml[root.open()].to_owned();
    for (prefix, ns, uri) in [("w", Ns::W, WORD_NS), ("r", Ns::R, RELATION_NS)] {
        if scope.binds(prefix, ns) {
            continue;
        }
        if tag.contains(&format!("xmlns:{prefix}=")) {
            return Err("The document uses names in a way that cannot be edited".to_owned());
        }
        tag = set_attr(&tag, &format!("xmlns:{prefix}"), uri);
    }
    Ok(splice(xml, vec![(root.open(), tag)]))
}

/// Puts elements at the end of the outermost one; `{p}` in them stands for its prefix.
pub(super) fn append(xml: &str, children: &str) -> Result<String, String> {
    let (root, _) = parse_part(xml)?;
    let name = tag_name(&xml[root.open()]).to_owned();
    let prefix = name
        .split_once(':')
        .map(|(prefix, _)| format!("{prefix}:"))
        .unwrap_or_default();
    let children = children.replace("{p}", &prefix);
    if root.is_single_tag() {
        let open = opened(&xml[root.open()]);
        return Ok(splice(
            xml,
            vec![(root.open(), format!("{open}{children}</{name}>"))],
        ));
    }
    Ok(splice(
        xml,
        vec![(root.inner.end..root.inner.end, children)],
    ))
}

/* ── What changed in a paragraph ── */

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Key<'k> {
    Char(char),
    Break,
    Object(&'k str),
    New(usize),
}

fn keys_of<'k>(piece: &'k Piece, new: usize, out: &mut Vec<Key<'k>>) {
    match piece {
        Piece::Text(text) => out.extend(text.chars().map(Key::Char)),
        Piece::Break => out.push(Key::Break),
        Piece::Image(image) => {
            out.push(image.embed_id.as_deref().map_or(Key::New(new), Key::Object))
        }
        Piece::Opaque(opaque) => out.push(Key::Object(&opaque.id)),
    }
}

/// Splits into words and single signs; where each starts, and the end.
fn words(keys: &[Key<'_>]) -> Vec<usize> {
    let is_word = |key: &Key<'_>| matches!(key, Key::Char(c) if c.is_alphanumeric());
    let mut out = Vec::new();
    for (at, key) in keys.iter().enumerate() {
        if at == 0 || !is_word(key) || !is_word(&keys[at - 1]) {
            out.push(at);
        }
    }
    out.push(keys.len());
    out
}

/// For each old thing, the new one it became.
fn align(old: &[Key<'_>], new: &[Key<'_>]) -> Vec<Option<usize>> {
    let mut out = vec![None; old.len()];
    let start = old.iter().zip(new).take_while(|(a, b)| a == b).count();
    let end = old[start..]
        .iter()
        .rev()
        .zip(new[start..].iter().rev())
        .take_while(|(a, b)| a == b)
        .count();
    for (at, slot) in out.iter_mut().enumerate().take(start) {
        *slot = Some(at);
    }
    for at in 0..end {
        out[old.len() - 1 - at] = Some(new.len() - 1 - at);
    }
    let old_mid = &old[start..old.len() - end];
    let new_mid = &new[start..new.len() - end];
    let (old_words, new_words) = (words(old_mid), words(new_mid));
    let (rows, cols) = (old_words.len(), new_words.len());
    // The rest is new when it is too much to compare.
    if old_mid.is_empty() || new_mid.is_empty() || rows * cols > 4_000_000 {
        return out;
    }
    let old_word = |at: usize| &old_mid[old_words[at]..old_words[at + 1]];
    let new_word = |at: usize| &new_mid[new_words[at]..new_words[at + 1]];
    let mut best = vec![0u32; rows * cols];
    for i in (0..rows - 1).rev() {
        for j in (0..cols - 1).rev() {
            best[i * cols + j] = if old_word(i) == new_word(j) {
                best[(i + 1) * cols + j + 1] + old_word(i).len() as u32
            } else {
                best[(i + 1) * cols + j].max(best[i * cols + j + 1])
            };
        }
    }
    let (mut i, mut j) = (0, 0);
    while i + 1 < rows && j + 1 < cols {
        let is_match = old_word(i) == new_word(j)
            && best[i * cols + j] == best[(i + 1) * cols + j + 1] + old_word(i).len() as u32;
        if is_match {
            for at in 0..old_word(i).len() {
                out[start + old_words[i] + at] = Some(start + new_words[j] + at);
            }
            i += 1;
            j += 1;
        } else if best[(i + 1) * cols + j] >= best[i * cols + j + 1] {
            i += 1;
        } else {
            j += 1;
        }
    }
    out
}

/* ── Writing runs ── */

/// An element around runs, open while they are written.
#[derive(Debug, Clone, PartialEq)]
enum Wrap {
    /// One of the paragraph's own.
    Own(usize),
    /// A new link, by its start tag.
    Link(String),
}

#[derive(Debug, Default)]
struct OpenRun {
    attrs: String,
    props: String,
    text: String,
    xml: String,
}

struct Out<'o> {
    xml: String,
    open: Vec<Wrap>,
    run: Option<OpenRun>,
    source: &'o str,
    flat: &'o Flat,
}

fn flush_text(run: &mut OpenRun) {
    if !run.text.is_empty() {
        run.xml.push_str("<w:t xml:space=\"preserve\">");
        push_text(&mut run.xml, &run.text);
        run.xml.push_str("</w:t>");
        run.text.clear();
    }
}

impl Out<'_> {
    fn close_run(&mut self) {
        if let Some(mut run) = self.run.take() {
            flush_text(&mut run);
            if !run.xml.is_empty() {
                self.xml
                    .push_str(&format!("<w:r{}>{}{}</w:r>", run.attrs, run.props, run.xml));
            }
        }
    }

    fn wrap(&mut self, path: &[Wrap]) {
        if self.open == path {
            return;
        }
        self.close_run();
        let shared = self
            .open
            .iter()
            .zip(path)
            .take_while(|(a, b)| a == b)
            .count();
        while self.open.len() > shared {
            match self.open.pop() {
                Some(Wrap::Own(at)) => self
                    .xml
                    .push_str(&self.source[self.flat.conts[at].close.clone()]),
                _ => self.xml.push_str("</w:hyperlink>"),
            }
        }
        for wrap in &path[shared..] {
            match wrap {
                Wrap::Own(at) => self
                    .xml
                    .push_str(&self.source[self.flat.conts[*at].open.clone()]),
                Wrap::Link(tag) => self.xml.push_str(tag),
            }
            self.open.push(wrap.clone());
        }
    }

    /// The run that text with these settings goes into.
    fn run(&mut self, path: &[Wrap], attrs: &str, props: &str) -> &mut OpenRun {
        self.wrap(path);
        if self
            .run
            .as_ref()
            .is_none_or(|run| run.props != props || run.attrs != attrs)
        {
            self.close_run();
        }
        self.run.get_or_insert_with(|| OpenRun {
            attrs: attrs.to_owned(),
            props: props.to_owned(),
            ..OpenRun::default()
        })
    }

    fn put(&mut self, path: &[Wrap], attrs: &str, props: &str, key: Key<'_>, object: Option<&str>) {
        let run = self.run(path, attrs, props);
        let element = match (key, object) {
            (_, Some(xml)) => xml,
            (Key::Char('\t'), _) => "<w:tab/>",
            (Key::Char('\u{2011}'), _) => "<w:noBreakHyphen/>",
            (Key::Char('\u{AD}'), _) => "<w:softHyphen/>",
            (Key::Char(c), _) => {
                run.text.push(c);
                return;
            }
            (Key::Break, _) => "<w:br/>",
            _ => return,
        };
        flush_text(run);
        run.xml.push_str(element);
    }

    fn raw(&mut self, path: &[Wrap], xml: &str) {
        self.wrap(path);
        self.close_run();
        self.xml.push_str(xml);
    }
}

/// A paragraph that is written again: how it was read and how it is to look.
struct Rebuild<'r> {
    reader: &'r Reader<'r>,
    flat: &'r Flat,
    scope: &'r Scope,
    /// Whether what shows nothing (bookmarks and the like) stays with it.
    keep_hidden: bool,
    /// The look of the paragraph's new style, when that changed.
    restyled: Option<(Option<String>, Look)>,
}

impl<'r> Rebuild<'r> {
    /// A picture or box and the text of the part it is in. A header has its own, which the document does not know.
    fn object(&self, doc: &'r Document, id: &str) -> Option<(&'r str, Object)> {
        if let Some((_, object)) = objects_in(self.flat).find(|(own, _)| *own == id) {
            return Some((&self.reader.part.xml, object));
        }
        Some((&doc.main.xml, doc.objects.get(id)?.clone()))
    }
}

impl<'a> Saver<'a> {
    pub(super) fn new(doc: &'a Document, pictures: &'a Pictures, text_width: i32) -> Self {
        let next_relation = doc
            .main
            .relations
            .iter()
            .filter_map(|relation| relation.id.strip_prefix("rId")?.parse::<u32>().ok())
            .max()
            .unwrap_or(0)
            .saturating_add(1);
        Self {
            doc,
            pictures,
            owners: HashMap::new(),
            used: HashSet::new(),
            lists: Vec::new(),
            numbering: doc.defs.numbering.clone(),
            counters: Counters::default(),
            new_definitions: HashMap::new(),
            new_bullets: None,
            additions: Additions::default(),
            next_relation,
            next_drawing: None,
            text_width: text_width.max(1440),
        }
    }

    pub(super) fn doc(&self) -> &'a Document {
        self.doc
    }

    /// Writes what a paragraph of a header or footer holds.
    pub(super) fn rebuild_line(
        &mut self,
        reader: &Reader<'_>,
        flat: &Flat,
        scope: &Scope,
        inlines: &[Inline],
    ) -> Result<String, String> {
        let from = Rebuild {
            reader,
            flat,
            scope,
            keep_hidden: true,
            restyled: None,
        };
        self.rebuild(&from, inlines)
    }

    /* ── Things the text refers to ── */

    pub(super) fn relate(&mut self, kind: &'static str, target: &str, external: bool) -> String {
        let known = self
            .additions
            .relations
            .iter()
            .find(|(_, own, to, out)| *own == kind && to == target && *out == external);
        if let Some((id, ..)) = known {
            return id.clone();
        }
        let id = format!("rId{}", self.next_relation);
        self.next_relation = self.next_relation.saturating_add(1);
        self.additions
            .relations
            .push((id.clone(), kind, target.to_owned(), external));
        id
    }

    /// The start tag of a link to an address.
    fn link_tag(&mut self, href: &str) -> String {
        let (address, anchor) = match href.split_once('#') {
            Some(("", anchor)) => ("", anchor),
            _ => (href, ""),
        };
        let mut tag = "<w:hyperlink".to_owned();
        if !address.is_empty() {
            let known = self
                .doc
                .main
                .relations
                .iter()
                .find(|r| r.kind == "hyperlink" && r.external && r.target == address)
                .map(|r| r.id.clone());
            let id = known.unwrap_or_else(|| self.relate("hyperlink", address, true));
            tag.push_str(&format!(" r:id=\"{}\"", attr_text(&id)));
        }
        if !anchor.is_empty() {
            tag.push_str(&format!(" w:anchor=\"{}\"", attr_text(anchor)));
        }
        tag.push_str(" w:history=\"1\">");
        tag
    }

    /// The id of a style in this document, adding one Word has built in when it is missing.
    fn style(&mut self, id: &str) -> Option<String> {
        if self.doc.defs.styles.get(id).is_some() {
            return Some(id.to_owned());
        }
        let known = built_in(id)?;
        if let Some(style) = self.doc.defs.styles.named(known.name, known.kind) {
            return Some(style.id.clone());
        }
        if !self.additions.styles.contains(&known.id) {
            self.additions.styles.push(known.id);
        }
        Some(known.id.to_owned())
    }

    fn drawing_id(&mut self) -> u32 {
        let next = self.next_drawing.unwrap_or_else(|| {
            let mut last = 0;
            for (at, _) in self.doc.main.xml.match_indices("docPr ") {
                let tag = &self.doc.main.xml[at..];
                let tag = &tag[..tag.find('>').unwrap_or(tag.len())];
                let id = tag
                    .split(" id=\"")
                    .nth(1)
                    .and_then(|rest| rest.split('"').next());
                last = last.max(id.and_then(|id| id.parse().ok()).unwrap_or(0));
            }
            // Ids beyond what Word takes start over.
            if last > 0x7FFF_0000 { 1 } else { last + 1 }
        });
        self.next_drawing = Some(next + 1);
        next
    }

    fn drawing(&mut self, relation: &str, image: &Image, natural: (u32, u32)) -> String {
        let (natural_w, natural_h) = (f64::from(natural.0.max(1)), f64::from(natural.1.max(1)));
        let ratio = natural_h / natural_w;
        let widest = f64::from(self.text_width) / 15.0;
        let (width, height) = match (image.width, image.height) {
            (Some(w), Some(h)) => (f64::from(w), f64::from(h)),
            (Some(w), None) => (f64::from(w), f64::from(w) * ratio),
            (None, Some(h)) => (f64::from(h) / ratio, f64::from(h)),
            (None, None) => {
                let width = natural_w.min(widest);
                (width, width * ratio)
            }
        };
        let emu = |px: f64| (px * 9525.0).round().clamp(1.0, 27_273_042_316_900.0) as i64;
        let (cx, cy) = (emu(width), emu(height));
        let id = self.drawing_id();
        let said = |name: &str, text: &str| {
            if text.is_empty() {
                String::new()
            } else {
                format!(" {name}=\"{}\"", attr_text(text))
            }
        };
        let about = format!(
            "{}{}",
            said("descr", &image.alt),
            said("title", &image.title)
        );
        format!(
            "<w:drawing><wp:inline xmlns:wp=\"http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing\" distT=\"0\" distB=\"0\" distL=\"0\" distR=\"0\"><wp:extent cx=\"{cx}\" cy=\"{cy}\"/><wp:docPr id=\"{id}\" name=\"Picture {id}\"{about}/><wp:cNvGraphicFramePr><a:graphicFrameLocks xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" noChangeAspect=\"1\"/></wp:cNvGraphicFramePr><a:graphic xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\"><a:graphicData uri=\"http://schemas.openxmlformats.org/drawingml/2006/picture\"><pic:pic xmlns:pic=\"http://schemas.openxmlformats.org/drawingml/2006/picture\"><pic:nvPicPr><pic:cNvPr id=\"{id}\" name=\"Picture {id}\"/><pic:cNvPicPr/></pic:nvPicPr><pic:blipFill><a:blip r:embed=\"{}\"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill><pic:spPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"{cx}\" cy=\"{cy}\"/></a:xfrm><a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></pic:spPr></pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing>",
            attr_text(relation)
        )
    }

    /// The drawing for a picture that is new in the document.
    fn new_picture(&mut self, image: &Image) -> Result<String, String> {
        let picture = load(&image.src, self.pictures)?;
        let folder = self.folder();
        let known = self
            .additions
            .media
            .iter()
            .find(|(_, own)| Arc::ptr_eq(own, &picture))
            .map(|(name, _)| name.clone());
        let name = known.unwrap_or_else(|| {
            let extension = picture.kind.extension();
            let name = (1..)
                .map(|n| format!("{folder}media/image{n}.{extension}"))
                .find(|name| {
                    !self.doc.package.has(name)
                        && !self.additions.media.iter().any(|(own, _)| own == name)
                })
                .unwrap_or_default();
            self.additions
                .media
                .push((name.clone(), Arc::clone(&picture)));
            name
        });
        let target = name.strip_prefix(&folder).unwrap_or(&name).to_owned();
        let relation = self.relate("image", &target, false);
        Ok(self.drawing(&relation, image, (picture.width, picture.height)))
    }

    /// The folder of the main part, with its slash.
    fn folder(&self) -> String {
        self.doc
            .main
            .name
            .rsplit_once('/')
            .map(|(folder, _)| format!("{folder}/"))
            .unwrap_or_default()
    }

    /// An original picture with a new size, text or, for a copy, id.
    fn changed_picture(
        &mut self,
        raw: &str,
        scope: &Scope,
        old: Option<&Image>,
        new: &Image,
        copy: bool,
    ) -> Result<String, String> {
        if old == Some(new) && !copy {
            return Ok(raw.to_owned());
        }
        let el = parse_one(raw, 0..raw.len(), scope)?;
        let emu = |px: i32| (i64::from(px) * 9525).to_string();
        let mut changes = Vec::new();
        let resized = old.is_none_or(|old| old.width != new.width || old.height != new.height);
        if let Some(shape) = el.find(Ns::Wp, "extent") {
            let boxes = [
                Some(shape),
                el.find(Ns::A, "xfrm")
                    .and_then(|xfrm| xfrm.child_ns(Ns::A, "ext")),
            ];
            for shape in boxes.into_iter().flatten().filter(|_| resized) {
                let mut tag = raw[shape.open()].to_owned();
                for (name, size) in [("cx", new.width), ("cy", new.height)] {
                    if let Some(size) = size {
                        tag = set_attr(&tag, name, &emu(size));
                    }
                }
                changes.push((shape.open(), tag));
            }
        } else if resized && let (Some(width), Some(height)) = (new.width, new.height) {
            // An old kind of picture: the same file in a new frame.
            let relation = el
                .find(Ns::V, "imagedata")
                .and_then(|data| data.attr_ns(Ns::R, "id"));
            if let Some(relation) = relation {
                return Ok(self.drawing(relation, new, (width as u32, height as u32)));
            }
        }
        if let Some(about) = el.find(Ns::Wp, "docPr") {
            let mut tag = raw[about.open()].to_owned();
            if old.is_none_or(|old| old.alt != new.alt) {
                tag = set_attr(&tag, "descr", &new.alt);
            }
            if old.is_none_or(|old| old.title != new.title) {
                tag = set_attr(&tag, "title", &new.title);
            }
            if copy {
                tag = set_attr(&tag, "id", &self.drawing_id().to_string());
            }
            changes.push((about.open(), tag));
        }
        Ok(splice(raw, changes))
    }

    /* ── Paragraphs ── */

    /// The settings of a run with other marks.
    fn run_props(
        &mut self,
        from: &Rebuild<'_>,
        run: Option<usize>,
        marks: &Marks,
        before: Option<&Marks>,
    ) -> Result<String, String> {
        let source = &from.reader.part.xml;
        let run = run.map(|at| &from.flat.runs[at]);
        let raw = run
            .and_then(|run| run.props.clone())
            .map(|range| &source[range]);
        let mut props = Props::new("w:rPr", RUN_ORDER, raw, from.scope)?;
        let mut style = run.and_then(|run| run.style.clone());
        let styles = &self.doc.defs.styles;
        let had_link = run.is_some_and(|run| run.marks.link.is_some());
        if marks.link.is_some() && !had_link && style.is_none() {
            if let Some(id) = self.style("Hyperlink") {
                props.set(
                    "rStyle",
                    format!("<w:rStyle w:val=\"{}\"/>", attr_text(&id)),
                );
            }
        } else if marks.link.is_none() && had_link && style.is_none() {
            props.remove("rStyle");
        }
        let styles_only = RunProps::default();
        let (para_style, base) = match &from.restyled {
            Some((style, look)) => (style.as_deref(), look),
            None => (from.reader.para_style, &from.reader.base),
        };
        let cell = from.reader.cell.map(|cell| &cell.run);
        if style.as_deref().is_some_and(|id| styles.get(id).is_none()) {
            style = None;
        }
        let styled = styles.look(para_style, cell, style.as_deref(), &styles_only);
        let before = before.filter(|_| from.restyled.is_none());
        restyle(&mut props, before, marks, base, &styled);
        Ok(props.xml())
    }

    /// Writes what a paragraph holds, taking all it can from the original.
    fn rebuild(&mut self, from: &Rebuild<'_>, new: &[Inline]) -> Result<String, String> {
        let flat = from.flat;
        let source = from.reader.part.xml.as_str();

        // Old and new, one thing or character at a time.
        let mut old_keys = Vec::new();
        let mut old_items = Vec::new();
        let mut first_key = vec![0; flat.items.len()];
        for tok in &flat.toks {
            if let Tok::Item(at) = tok {
                first_key[*at] = old_keys.len();
                keys_of(&flat.items[*at].piece, usize::MAX, &mut old_keys);
                old_items.resize(old_keys.len(), *at);
            }
        }
        let mut new_keys = Vec::new();
        let mut new_items = Vec::new();
        for (at, inline) in new.iter().enumerate() {
            keys_of(&inline.piece, at, &mut new_keys);
            new_items.resize(new_keys.len(), at);
        }
        let kept = align(&old_keys, &new_keys);
        // What is new, by the old place it goes to: right after the last old thing before it.
        let mut inserts: HashMap<usize, Range<usize>> = HashMap::new();
        let mut done = 0;
        let mut place = 0;
        for (at, to) in kept.iter().enumerate() {
            if let Some(to) = to {
                if *to > done {
                    inserts.insert(place, done..*to);
                }
                done = to + 1;
                place = at + 1;
            }
        }
        if done < new_keys.len() {
            inserts.insert(place, done..new_keys.len());
        }

        let chain = |mut cont: Option<usize>| {
            let mut out = Vec::new();
            while let Some(at) = cont {
                out.push(at);
                cont = flat.conts[at].parent;
            }
            out.reverse();
            out
        };
        let link_of = |chain: &[usize]| {
            chain
                .iter()
                .rev()
                .find_map(|at| flat.conts[*at].link.as_deref())
        };
        // Links that no longer apply are left out of the way to a thing, new ones added.
        let link_tags: RefCell<HashMap<String, String>> = RefCell::default();
        let path_to = |saver: &mut Self, cont: Option<usize>, link: Option<&String>| -> Vec<Wrap> {
            let chain = chain(cont);
            if link_of(&chain) == link.map(String::as_str) {
                return chain.into_iter().map(Wrap::Own).collect();
            }
            let mut out: Vec<Wrap> = chain
                .into_iter()
                .filter(|at| flat.conts[*at].link.is_none())
                .map(Wrap::Own)
                .collect();
            if let Some(href) = link {
                let mut tags = link_tags.borrow_mut();
                let tag = tags
                    .entry(href.clone())
                    .or_insert_with(|| saver.link_tag(href));
                out.push(Wrap::Link(tag.clone()));
            }
            out
        };

        // Which elements around runs still have something in them.
        let mut alive = vec![false; flat.conts.len()];
        let mut had = vec![false; flat.conts.len()];
        let mut key = 0;
        for item in flat.shown() {
            let mut len = Vec::new();
            keys_of(&item.piece, usize::MAX, &mut len);
            let chain = chain(item.cont);
            for at in &chain {
                had[*at] = true;
            }
            for to in kept[key..key + len.len()].iter().flatten() {
                if new[new_items[*to]].marks.link.as_deref() == link_of(&chain) {
                    for at in &chain {
                        alive[*at] = true;
                    }
                }
            }
            key += len.len();
        }
        let hidden_path = |cont: Option<usize>| -> Vec<Wrap> {
            chain(cont)
                .into_iter()
                .take_while(|at| alive[*at] || !had[*at])
                .map(Wrap::Own)
                .collect()
        };

        // Runs that stay exactly as they are.
        let mut intact = vec![from.restyled.is_none(); flat.runs.len()];
        for (at, item) in old_items.iter().enumerate() {
            let old = &flat.items[*item];
            let Some(run) = old.run else { continue };
            let same = kept[at].is_some_and(|to| {
                let inline = &new[new_items[to]];
                let same_piece = match (&old.piece, &inline.piece) {
                    (Piece::Image(a), Piece::Image(b)) => a == b,
                    _ => true,
                };
                same_piece && inline.marks == old.marks
            });
            let is_split = at > 0 && inserts.contains_key(&at) && {
                let last = &flat.items[old_items[at - 1]];
                last.run == Some(run)
            };
            if !same || is_split {
                intact[run] = false;
            }
        }
        if !from.keep_hidden {
            for tok in &flat.toks {
                if let Tok::InRun { run, .. } = tok {
                    intact[*run] = false;
                }
            }
        }
        let mut run_path: Vec<Option<Vec<Wrap>>> = vec![None; flat.runs.len()];
        for item in flat.shown() {
            if let Some(run) = item.run {
                run_path[run].get_or_insert_with(|| hidden_path(item.cont));
            }
        }

        let mut out = Out {
            xml: String::with_capacity(256),
            open: Vec::new(),
            run: None,
            source,
            flat,
        };
        let mut props_cache: HashMap<(Option<usize>, Marks), String> = HashMap::new();
        let mut insert = |saver: &mut Self, out: &mut Out<'_>, at: usize| -> Result<(), String> {
            let Some(range) = inserts.get(&at) else {
                return Ok(());
            };
            let item_at = |at: usize| old_items.get(at).map(|item| &flat.items[*item]);
            let before = at.checked_sub(1).and_then(item_at);
            let deleted = item_at(at).filter(|_| kept[at].is_none());
            let after = kept[at.min(kept.len())..]
                .iter()
                .position(Option::is_some)
                .and_then(|skip| item_at(at + skip));
            for to in range.clone() {
                let inline = &new[new_items[to]];
                let marks = &inline.marks;
                // The settings come from a neighbour that looks the same, or the nearest one.
                let runs = [deleted, before, after];
                let same = runs
                    .iter()
                    .flatten()
                    .filter_map(|item| item.run)
                    .find(|run| flat.runs[*run].marks.without_link() == marks.without_link());
                let nearest = [before, deleted, after]
                    .iter()
                    .flatten()
                    .find_map(|item| item.run);
                let run = same.or(nearest);
                // What takes the place of something goes into the same link or control.
                let near = [deleted, before, after]
                    .into_iter()
                    .flatten()
                    .find(|item| link_of(&chain(item.cont)) == marks.link.as_deref())
                    .or(before)
                    .or(after);
                let path = path_to(saver, near.and_then(|item| item.cont), marks.link.as_ref());
                let slot = (run, marks.clone());
                let props = match props_cache.get(&slot) {
                    Some(props) => props.clone(),
                    None => {
                        let before = run.map(|run| flat.runs[run].marks.clone());
                        let props = saver.run_props(from, run, marks, before.as_ref())?;
                        props_cache.insert(slot, props.clone());
                        props
                    }
                };
                match &inline.piece {
                    Piece::Image(image) => saver.put_image(from, out, &path, &props, image)?,
                    Piece::Opaque(opaque) => saver.put_object(from, out, &path, &props, opaque)?,
                    _ => out.put(&path, "", &props, new_keys[to], None),
                }
            }
            Ok(())
        };

        let mut started = false;
        let mut skip_run = None;
        for tok in &flat.toks {
            match tok {
                Tok::Raw { range, cont } => {
                    if from.keep_hidden {
                        out.raw(&hidden_path(*cont), &source[range.clone()]);
                    }
                }
                Tok::InRun { range, run } => {
                    let xml = &source[range.clone()];
                    let is_layout = tag_name(xml).ends_with("lastRenderedPageBreak");
                    if skip_run == Some(*run) || !from.keep_hidden || is_layout {
                        continue;
                    }
                    let own = &flat.runs[*run];
                    if intact[*run] {
                        // Its first visible thing brings the whole run.
                        continue;
                    }
                    let props = own
                        .props
                        .clone()
                        .map(|props| &source[props])
                        .unwrap_or_default();
                    let path = run_path[*run].clone().unwrap_or_default();
                    out.put(&path, &own.attrs, props, Key::Break, Some(xml));
                }
                Tok::Item(at) => {
                    let item = &flat.items[*at];
                    let first = first_key[*at];
                    let len = old_items[first..]
                        .iter()
                        .take_while(|own| *own == at)
                        .count();
                    if !started {
                        started = true;
                        insert(self, &mut out, 0)?;
                    }
                    if let Some(run) = item.run.filter(|run| intact[*run]) {
                        if skip_run != Some(run) {
                            skip_run = Some(run);
                            let path = path_to(self, item.cont, item.marks.link.as_ref());
                            out.raw(&path, &source[flat.runs[run].range.clone()]);
                        }
                        insert(self, &mut out, first + len)?;
                        continue;
                    }
                    for at in first..first + len {
                        if let Some(to) = kept[at] {
                            let inline = &new[new_items[to]];
                            let path = path_to(self, item.cont, inline.marks.link.as_ref());
                            let Some(run) = item.run else {
                                out.raw(&path, &source[item.range.clone()]);
                                insert(self, &mut out, at + 1)?;
                                continue;
                            };
                            let own = &flat.runs[run];
                            let props = if from.restyled.is_none() && inline.marks == item.marks {
                                own.props
                                    .clone()
                                    .map(|range| source[range].to_owned())
                                    .unwrap_or_default()
                            } else {
                                // What is not text has no marks to tell; it keeps those of its run.
                                let marks = match &inline.piece {
                                    Piece::Text(_) => inline.marks.clone(),
                                    _ => Marks {
                                        link: inline.marks.link.clone(),
                                        ..own.marks.clone()
                                    },
                                };
                                self.run_props(from, Some(run), &marks, Some(&own.marks))?
                            };
                            match (&item.piece, &inline.piece) {
                                (Piece::Image(old), Piece::Image(new)) => {
                                    let xml = if old.src == new.src {
                                        self.changed_picture(
                                            &source[item.range.clone()],
                                            from.scope,
                                            Some(old),
                                            new,
                                            !from.keep_hidden,
                                        )?
                                    } else {
                                        self.new_picture(new)?
                                    };
                                    out.put(&path, &own.attrs, &props, Key::Break, Some(&xml));
                                }
                                (Piece::Opaque(_), _) => {
                                    let xml = &source[item.range.clone()];
                                    out.put(&path, &own.attrs, &props, Key::Break, Some(xml));
                                }
                                _ => out.put(&path, &own.attrs, &props, old_keys[at], None),
                            }
                        }
                        insert(self, &mut out, at + 1)?;
                    }
                }
            }
        }
        if !started {
            insert(self, &mut out, 0)?;
        }
        out.wrap(&[]);
        out.close_run();
        Ok(out.xml)
    }

    fn put_image(
        &mut self,
        from: &Rebuild<'_>,
        out: &mut Out<'_>,
        path: &[Wrap],
        props: &str,
        image: &Image,
    ) -> Result<(), String> {
        // One of this document's pictures in another place.
        let object = image
            .embed_id
            .as_ref()
            .and_then(|id| from.object(self.doc, id));
        let xml = match object {
            Some((source, object)) if self.is_shown_as(&image.src) => {
                self.changed_picture(&source[object.range], from.scope, None, image, true)?
            }
            _ => self.new_picture(image)?,
        };
        out.put(path, "", props, Key::Break, Some(&xml));
        Ok(())
    }

    /// Whether a `src` is that of one of the document's own pictures.
    fn is_shown_as(&self, src: &str) -> bool {
        self.doc.defs.media.values().any(|known| known == src)
    }

    fn put_object(
        &mut self,
        from: &Rebuild<'_>,
        out: &mut Out<'_>,
        path: &[Wrap],
        props: &str,
        opaque: &Opaque,
    ) -> Result<(), String> {
        match from.object(self.doc, &opaque.id) {
            Some((source, object)) if object.source.is_none() => match &object.run {
                Some(run) => {
                    let props = run.clone().map(|range| &source[range]).unwrap_or_default();
                    out.put(
                        path,
                        "",
                        props,
                        Key::Break,
                        Some(&source[object.range.clone()]),
                    );
                }
                None => out.raw(path, &source[object.range.clone()]),
            },
            // From another document: only its text can come along.
            _ => {
                for c in opaque.text.chars() {
                    let key = if c == '\n' { Key::Break } else { Key::Char(c) };
                    out.put(path, "", props, key, None);
                }
            }
        }
        Ok(())
    }

    /// The id of the style a paragraph is to have; `None` for the basic one.
    fn wanted_style(&mut self, para: &Para) -> Option<String> {
        let styles = &self.doc.defs.styles;
        let level = |id: &str| styles.heading_level(id).filter(|level| *level <= 6);
        let known = self.doc.source(para.src).and_then(|at| self.doc.para(at));
        let is_own = |id: &str| known.is_some_and(|known| known.own.style.as_deref() == Some(id));
        match (para.level, &para.style) {
            (Some(wanted), Some(id)) if level(id) == Some(wanted) => Some(id.clone()),
            (Some(wanted), _) => match styles.heading_style(wanted) {
                Some(style) => Some(style.id.clone()),
                None => self.style(&format!("Heading{wanted}")),
            },
            // A heading made plain again may still name its old style.
            (None, Some(id))
                if level(id).is_some()
                    || (styles.get(id).is_none() && id.starts_with("Heading")) =>
            {
                None
            }
            // A name the file uses without saying what it is stays in use.
            (None, Some(id)) if is_own(id) => Some(id.clone()),
            (None, Some(id)) => self.style(id),
            (None, None) => None,
        }
    }

    /// The list and level for a paragraph in the editor's lists.
    fn choose(&mut self, at: usize) -> (i32, u8) {
        if let Some(chosen) = self.lists[at].chosen {
            return chosen;
        }
        let parent = self.lists[at].parent.map(|parent| self.choose(parent));
        let node = &self.lists[at];
        let (kind, depth, start) = (node.kind, node.depth, node.start);
        let known = node
            .first
            .and_then(|source| self.doc.para(source))
            .and_then(|para| para.list);
        let fits = |num: i32, ilvl: usize| {
            u8::try_from(ilvl)
                .ok()
                .filter(|ilvl| self.numbering.kind(num, *ilvl) == Some(kind))
                .map(|ilvl| (num, ilvl))
        };
        let own = known.filter(|place| place.kind == kind).and_then(|place| {
            fits(
                place.num,
                (usize::from(place.ilvl) + depth).checked_sub(place.depth)?,
            )
        });
        let nested = || parent.and_then(|(num, ilvl)| fits(num, usize::from(ilvl) + 1));
        let mut chosen = own.or_else(nested).unwrap_or_else(|| {
            let ilvl = depth.min(8) as u8;
            let definition = *self
                .new_definitions
                .entry(kind == ListKind::Bullet)
                .or_insert_with(|| {
                    let id = self.numbering.add_definition(kind);
                    self.additions.definitions.push(id);
                    id
                });
            let num = match (kind, self.new_bullets) {
                (ListKind::Bullet, Some(num)) => num,
                _ => {
                    let start = (kind == ListKind::Ordered).then_some((ilvl, start));
                    let num = self.numbering.add_instance(definition, start);
                    self.additions.instances.push(num);
                    num
                }
            };
            if kind == ListKind::Bullet {
                self.new_bullets = Some(num);
            }
            (num, ilvl)
        });
        if kind == ListKind::Ordered {
            let (num, ilvl) = chosen;
            // A list that goes on from an earlier one keeps doing so when that one grew.
            let goes_on = known.is_some_and(|place| place.first && place.number == start);
            if !goes_on
                && self.counters.upcoming(&self.numbering, num, ilvl) != start
                && let Some(definition) = self.numbering.definition_of(num)
            {
                let num = self.numbering.add_instance(definition, Some((ilvl, start)));
                self.additions.instances.push(num);
                chosen = (num, ilvl);
            }
        }
        self.lists[at].chosen = Some(chosen);
        chosen
    }

    /// Writes the paragraph's own settings. `ends_section` as for [`Self::para`].
    fn para_props(
        &mut self,
        para: &Para,
        style: Option<&str>,
        place: Option<Place>,
        known: Option<(&SourcePara, Option<&str>, bool)>,
        ends_section: bool,
        scope: &Scope,
    ) -> Result<String, String> {
        let raw = known.and_then(|(_, raw, _)| raw);
        let mut props = Props::new("w:pPr", PARA_ORDER, raw, scope)?;
        let none = Para::default();
        let no_props = ParaProps::default();
        let before = known.map_or(&none, |(known, ..)| &known.para);
        let own = known.map_or(&no_props, |(known, ..)| &known.own);
        if known.is_some_and(|(_, _, claimed)| !claimed) {
            props.remove("pPrChange");
        }
        if !ends_section {
            props.remove("sectPr");
        }
        let bidi = known.is_some_and(|(known, ..)| known.bidi);
        let default = self.doc.defs.styles.default_para.clone();
        let old_style = own
            .style
            .as_deref()
            .filter(|id| default.as_deref() != Some(id));
        if style != old_style {
            match style {
                Some(id) => props.set("pStyle", format!("<w:pStyle w:val=\"{}\"/>", attr_text(id))),
                None => props.remove("pStyle"),
            }
        }
        if para.align != before.align {
            props.remove("jc");
            let name = match (para.align, bidi) {
                (None, _) => None,
                // From right to left, "left" is where the text starts.
                (Some(Align::Left), true) => Some("right"),
                (Some(Align::Right), true) => Some("left"),
                (Some(Align::Justify), _) => Some("both"),
                (Some(align), _) => Some(align.name()),
            };
            if let Some(name) = name {
                props.set("jc", format!("<w:jc w:val=\"{name}\"/>"));
            }
        }
        if para.space_before != before.space_before
            || para.space_after != before.space_after
            || para.line != before.line
        {
            let mut xml = String::new();
            for (name, value) in [("before", para.space_before), ("after", para.space_after)] {
                if let Some(value) = value {
                    xml.push_str(&format!(" w:{name}=\"{}\"", value.max(0)));
                }
            }
            let line = if para.line == before.line {
                own.line
            } else {
                para.line.map(Line::Multiple)
            };
            if let Some(line) = line {
                let (value, rule) = match line {
                    Line::Multiple(n) => (n, "auto"),
                    Line::Exact(n) => (n, "exact"),
                    Line::AtLeast(n) => (n, "atLeast"),
                };
                xml.push_str(&format!(" w:line=\"{value}\" w:lineRule=\"{rule}\""));
            }
            props.remove("spacing");
            if !xml.is_empty() {
                props.set("spacing", format!("<w:spacing{xml}/>"));
            }
        }
        if para.page_break_before != before.page_break_before {
            props.remove("pageBreakBefore");
            if para.page_break_before {
                props.set("pageBreakBefore", "<w:pageBreakBefore/>".to_owned());
            }
        }

        // Its place in a list, and how far it is set in.
        let mut indent = (para.indent_left, para.indent_first);
        let was_listed = known.is_some_and(|(known, ..)| known.list.is_some());
        let mut moved =
            para.indent_left != before.indent_left || para.indent_first != before.indent_first;
        let old_num = self.doc.defs.numbering.of(own, &self.doc.defs.styles);
        let by_style = |saver: &Self| {
            let inherited = ParaProps {
                style: style.map(str::to_owned),
                ..ParaProps::default()
            };
            saver
                .doc
                .defs
                .numbering
                .of(&inherited, &saver.doc.defs.styles)
        };
        match place {
            Some(place) if self.lists[place.node].kind == ListKind::Task => {
                let left = 360 * (self.lists[place.node].depth as i32 + 1);
                indent = (Some(left), Some(if place.more { 0 } else { -360 }));
                moved = true;
                props.remove("numPr");
            }
            Some(place) if !place.more => {
                let chosen = self.choose(place.node);
                if old_num != Some(chosen) {
                    props.remove("numPr");
                    if by_style(self) != Some(chosen) {
                        let (num, ilvl) = chosen;
                        props.set(
                            "numPr",
                            format!("<w:numPr><w:ilvl w:val=\"{ilvl}\"/><w:numId w:val=\"{num}\"/></w:numPr>"),
                        );
                    }
                    // The list says how far its items are set in.
                    moved = true;
                }
                self.counters.next(&self.numbering, chosen.0, chosen.1);
            }
            Some(place) => {
                let chosen = self.choose(place.node);
                let same = known.is_some_and(|(known, ..)| {
                    known
                        .list
                        .is_some_and(|list| list.more && (list.num, list.ilvl) == chosen)
                });
                if !same {
                    let level = self.numbering.level(chosen.0, chosen.1);
                    indent = (level.and_then(|level| level.left), Some(0));
                    moved = true;
                    props.remove("numPr");
                    if by_style(self).is_some() {
                        props.set(
                            "numPr",
                            "<w:numPr><w:numId w:val=\"0\"/></w:numPr>".to_owned(),
                        );
                    }
                }
            }
            None => {
                let is_numbered_heading = para.level.is_some() && before.level.is_some();
                if was_listed || (old_num.is_some() && !is_numbered_heading) {
                    props.remove("numPr");
                    moved = true;
                    if by_style(self).is_some() {
                        props.set(
                            "numPr",
                            "<w:numPr><w:numId w:val=\"0\"/></w:numPr>".to_owned(),
                        );
                    }
                } else if let Some((num, ilvl)) = old_num {
                    self.counters.next(&self.numbering, num, ilvl);
                }
            }
        }
        if moved {
            props.remove("ind");
            let mut xml = String::new();
            if let Some(left) = indent.0 {
                xml.push_str(&format!(" w:left=\"{left}\""));
            }
            if let Some(right) = own.right {
                xml.push_str(&format!(" w:right=\"{right}\""));
            }
            match indent.1 {
                Some(first) if first < 0 => xml.push_str(&format!(" w:hanging=\"{}\"", -first)),
                Some(first) => xml.push_str(&format!(" w:firstLine=\"{first}\"")),
                None => {}
            }
            if !xml.is_empty() {
                props.set("ind", format!("<w:ind{xml}/>"));
            }
        }
        Ok(props.xml())
    }

    /// Writes a paragraph. `at` is the block it comes from and whether it stands for it, `ends_section` whether
    /// the section that ends with that block ends here.
    fn para(
        &mut self,
        para: &Para,
        place: Option<Place>,
        at: Option<(usize, bool)>,
        ends_section: bool,
        cell: Option<&Arc<CellStyle>>,
    ) -> Result<String, String> {
        let doc = self.doc;
        let known = at.and_then(|(at, claimed)| Some((&doc.sources[at], doc.para(at)?, claimed)));
        let mut style = self.wanted_style(para);
        let Some((source, own, claimed)) = known else {
            let is_item = place.is_some_and(|place| self.lists[place.node].kind != ListKind::Task);
            if is_item && style.is_none() {
                style = self.style("ListParagraph");
            }
            let part = Part::default();
            let props = self.para_props(para, style.as_deref(), place, None, false, &part.scope)?;
            if para.inlines.is_empty() {
                return Ok(if props.is_empty() {
                    "<w:p/>".to_owned()
                } else {
                    format!("<w:p>{props}</w:p>")
                });
            }
            let reader = Reader::new(&part, &doc.defs, style.as_deref(), cell.map(|cell| &**cell));
            let runs = self.rebuild(
                &Rebuild {
                    reader: &reader,
                    flat: &Flat::default(),
                    scope: &doc.main.scope,
                    keep_hidden: false,
                    // There is nothing yet, so every mark counts.
                    restyled: Some((style.clone(), reader.base.clone())),
                },
                &para.inlines,
            )?;
            return Ok(format!("<w:p>{props}{runs}</w:p>"));
        };

        let xml = doc.main.xml.as_str();
        let el = parse_one(xml, source.range.clone(), &own.scope)?;
        let raw_props = el.child("pPr").map(|props| &xml[props.range.clone()]);
        let props = self.para_props(
            para,
            style.as_deref(),
            place,
            Some((own, raw_props, claimed)),
            ends_section,
            &own.scope,
        )?;
        let default = doc.defs.styles.default_para.as_deref();
        let old_style = own.own.style.as_deref().filter(|id| default != Some(id));
        let restyled = style.as_deref() != old_style;
        let props = if claimed && props_unchanged(&props, raw_props) {
            raw_props.unwrap_or_default().to_owned()
        } else {
            props
        };
        let content = if claimed && !restyled && para.inlines == own.para.inlines {
            let from = el
                .child("pPr")
                .map_or(el.inner.start, |props| props.range.end);
            xml[from..el.inner.end].to_owned()
        } else {
            let reader = Reader::new(
                &doc.main,
                &doc.defs,
                own.own.style.as_deref(),
                own.cell.as_deref(),
            );
            let flat = reader.read(&el);
            let restyled = restyled.then(|| {
                let look = doc
                    .defs
                    .styles
                    .look(style.as_deref(), None, None, &RunProps::default());
                (style.clone(), look)
            });
            self.rebuild(
                &Rebuild {
                    reader: &reader,
                    flat: &flat,
                    scope: &own.scope,
                    keep_hidden: claimed,
                    restyled,
                },
                &para.inlines,
            )?
        };
        let (open, name) = if claimed {
            let open = opened(&xml[el.open()]);
            let name = tag_name(&open).to_owned();
            (open, name)
        } else {
            ("<w:p>".to_owned(), "w:p".to_owned())
        };
        Ok(format!("{open}{props}{content}</{name}>"))
    }

    /* ── Blocks ── */

    /// Notes which block of the editor stands for each of the file; of several, the one that was not changed.
    pub(super) fn claim(&mut self, blocks: &[Block]) {
        for block in blocks {
            match block {
                Block::Para(para) => {
                    if let Some(at) = self.doc.source(para.src) {
                        let is_same = self.doc.para(at).is_some_and(|own| own.para.same(para));
                        let slot = self.owners.entry(at);
                        if is_same {
                            // Only the first of several that did not change.
                            if self.used.insert(at) {
                                slot.insert_entry(address(para));
                            }
                        } else {
                            slot.or_insert(address(para));
                        }
                    }
                }
                Block::Table(table) => {
                    if let Some(at) = self.doc.source(table.src) {
                        self.owners.entry(at).or_insert(address(table));
                    }
                    for cell in table.rows.iter().flat_map(|row| &row.cells) {
                        self.claim(&cell.blocks);
                    }
                }
                Block::Opaque(opaque) => {
                    if let Some(at) = self
                        .doc
                        .objects
                        .get(&opaque.id)
                        .and_then(|object| object.source)
                    {
                        self.owners.entry(at).or_insert(address(opaque));
                    }
                }
                Block::List(list) => {
                    for item in &list.items {
                        self.claim(&item.blocks);
                    }
                }
                Block::Quote(blocks) => self.claim(blocks),
                Block::PageBreak(src) => {
                    if let Some(at) = self.doc.source(*src) {
                        self.owners.entry(at).or_insert(address(src));
                    }
                }
                Block::Code(_) | Block::Rule => {}
            }
        }
    }

    fn owns<T>(&self, at: usize, value: &T) -> bool {
        self.owners.get(&at) == Some(&address(value))
    }

    /// Lays lists and quotes out as the plain row of paragraphs the file has.
    fn flatten<'b>(
        &mut self,
        blocks: &'b [Block],
        parent: Option<usize>,
        quote: bool,
        out: &mut Vec<Placed<'b>>,
    ) {
        for (at, block) in blocks.iter().enumerate() {
            // Only paragraphs go on with an item; they are never its first.
            let more = parent.map(|node| Place { node, more: at > 0 });
            let leaf = match block {
                Block::Para(para) => {
                    if quote && para.style.is_none() && para.level.is_none() && parent.is_none() {
                        Leaf::Made(Para {
                            style: Some("Quote".to_owned()),
                            ..para.clone()
                        })
                    } else {
                        Leaf::Para(para)
                    }
                }
                Block::List(list) => {
                    self.flatten_list(list, parent, quote, out);
                    continue;
                }
                Block::Table(table) => Leaf::Table(table),
                Block::PageBreak(src) => Leaf::PageBreak(*src),
                Block::Opaque(opaque) => Leaf::Opaque(opaque),
                Block::Rule => Leaf::Rule,
                Block::Quote(blocks) => {
                    self.flatten(blocks, parent, true, out);
                    continue;
                }
                Block::Code(text) => {
                    for line in text.split('\n') {
                        let mut inlines = Vec::new();
                        let marks = Marks {
                            code: true,
                            ..Marks::default()
                        };
                        push_inline(
                            &mut inlines,
                            Piece::Text(line.trim_end_matches('\r').to_owned()),
                            marks,
                        );
                        out.push(Placed {
                            leaf: Leaf::Made(Para {
                                inlines,
                                space_before: Some(0),
                                space_after: Some(0),
                                ..Para::default()
                            }),
                            place: more.filter(|place| place.more),
                        });
                    }
                    continue;
                }
            };
            let is_para = match &leaf {
                Leaf::Para(para) => para.level.is_none() || at == 0,
                Leaf::Made(_) => true,
                _ => false,
            };
            out.push(Placed {
                leaf,
                place: more.filter(|_| is_para),
            });
        }
    }

    fn flatten_list<'b>(
        &mut self,
        list: &'b List,
        parent: Option<usize>,
        quote: bool,
        out: &mut Vec<Placed<'b>>,
    ) {
        let node = self.lists.len();
        let first = list
            .items
            .iter()
            .find_map(|item| match item.blocks.first() {
                Some(Block::Para(para)) => {
                    let at = self
                        .doc
                        .source(para.src)
                        .filter(|at| self.owns(*at, para))?;
                    let place = self.doc.para(at)?.list?;
                    (place.kind == list.kind && !place.more).then_some(at)
                }
                _ => None,
            });
        self.lists.push(ListNode {
            kind: list.kind,
            depth: parent.map_or(0, |parent| self.lists[parent].depth + 1),
            start: list.start,
            parent,
            chosen: None,
            first,
        });
        for item in &list.items {
            let from = out.len();
            self.flatten(&item.blocks, Some(node), quote, out);
            if list.kind != ListKind::Task {
                continue;
            }
            // Word has no list of tasks; a box before the text says as much.
            if let Some(Placed { leaf, .. }) = out.get_mut(from) {
                let sign = if item.checked { "☑ " } else { "☐ " };
                let made = match leaf {
                    Leaf::Para(para) => Some((*para).clone()),
                    Leaf::Made(para) => Some(para.clone()),
                    _ => None,
                };
                if let Some(mut para) = made {
                    let marks = para
                        .inlines
                        .first()
                        .map(|inline| inline.marks.without_link())
                        .unwrap_or_default();
                    let mut inlines = Vec::new();
                    push_inline(&mut inlines, Piece::Text(sign.to_owned()), marks);
                    for inline in para.inlines {
                        push_inline(&mut inlines, inline.piece, inline.marks);
                    }
                    para.inlines = inlines;
                    *leaf = Leaf::Made(para);
                }
            }
        }
    }

    /// Goes past a block that is copied, counting the lists in it.
    fn pass(&mut self, at: usize) {
        match &self.doc.sources[at].what {
            What::Para(para) => {
                if let Some((num, ilvl)) =
                    self.doc.defs.numbering.of(&para.own, &self.doc.defs.styles)
                {
                    self.counters.next(&self.numbering, num, ilvl);
                }
            }
            What::Table(table) => {
                for cell in table.rows.iter().flat_map(|row| &row.cells) {
                    for at in &cell.content.sources {
                        self.pass(*at);
                    }
                }
            }
            _ => {}
        }
    }

    /// What must outlive a block the user deleted: the ends of bookmarks and comments that go on elsewhere, and
    /// a section's page setup.
    fn left_over(&self, at: usize) -> Result<String, String> {
        let source = &self.doc.sources[at];
        let xml = self.doc.main.xml.as_str();
        let mut out = String::new();
        let What::Para(para) = &source.what else {
            return Ok(out);
        };
        let raw = &xml[source.range.clone()];
        if raw.contains("Range") || raw.contains("bookmark") || raw.contains(":perm") {
            let el = parse_one(xml, source.range.clone(), &para.scope)?;
            let mut marks: Vec<(String, String, Range<usize>)> = Vec::new();
            collect_marks(&el, &mut marks);
            for (at, (name, id, range)) in marks.iter().enumerate() {
                let is_pair = marks
                    .iter()
                    .enumerate()
                    .any(|(other, (own, own_id, _))| other != at && own == name && own_id == id);
                if !is_pair {
                    out.push_str(&xml[range.clone()]);
                }
            }
        }
        if let Some(section) = para.section {
            let from = section
                .checked_sub(1)
                .and_then(|before| self.doc.sections.get(before))
                .map_or(0, |before| before.end + 1);
            let goes_on = self
                .doc
                .body
                .sources
                .iter()
                .any(|other| (from..at).contains(other) && self.owners.contains_key(other));
            if goes_on && let Some(section) = self.doc.sections.get(section) {
                out.push_str(&format!(
                    "<w:p><w:pPr>{}</w:pPr></w:p>",
                    &xml[section.range.clone()]
                ));
            }
        }
        Ok(out)
    }

    /// Writes the blocks of the body or a cell. `whole` says whether it stands for the original one.
    fn container(
        &mut self,
        known: Option<&Container>,
        blocks: &[Block],
        whole: bool,
        cell: Option<&Arc<CellStyle>>,
        is_cell: bool,
    ) -> Result<String, String> {
        let doc = self.doc;
        let xml = doc.main.xml.as_str();
        let nothing = Container::default();
        let known = known.unwrap_or(&nothing);
        let mut leaves = Vec::new();
        self.flatten(blocks, None, false, &mut leaves);

        // Which block of the file each stands for.
        let mut at_of: Vec<Option<(usize, bool)>> = Vec::with_capacity(leaves.len());
        let mut last_break = 0;
        for Placed { leaf, .. } in &leaves {
            let found = match leaf {
                Leaf::Para(para) => doc.source(para.src).map(|at| (at, self.owns(at, *para))),
                // One made from a paragraph of the editor that stands for it.
                Leaf::Made(para) => doc.source(para.src).map(|at| (at, self.used.insert(at))),
                Leaf::Table(table) => doc.source(table.src).map(|at| (at, self.owns(at, *table))),
                Leaf::Opaque(opaque) => doc
                    .objects
                    .get(&opaque.id)
                    .and_then(|object| object.source)
                    .map(|at| (at, self.owns(at, *opaque))),
                Leaf::PageBreak(src) => {
                    // An editor that does not carry their numbers still has them in order.
                    let next = known.sources.iter().copied().find(|at| {
                        *at >= last_break
                            && matches!(doc.sources[*at].what, What::PageBreak)
                            && !self.used.contains(at)
                    });
                    let at = doc
                        .source(*src)
                        .filter(|at| !self.used.contains(at))
                        .or(next);
                    at.inspect(|at| {
                        self.used.insert(*at);
                        self.owners.insert(*at, 0);
                        last_break = *at;
                    })
                    .map(|at| (at, true))
                }
                Leaf::Rule => None,
            };
            at_of.push(found.filter(|(at, _)| !matches!(doc.sources[*at].what, What::Filler)));
        }

        // A section ends with a paragraph; when that was split, with the last part of it.
        let mut ends_section = Vec::with_capacity(at_of.len());
        for parts in at_of.chunk_by(|a, b| a.map(|(at, _)| at) == b.map(|(at, _)| at)) {
            let is_kept = parts.iter().flatten().any(|(_, claimed)| *claimed);
            ends_section.extend((1..=parts.len()).map(|nth| is_kept && nth == parts.len()));
        }

        let place_of = |at: usize| known.sources.binary_search(&at).ok();
        let own: Vec<(usize, usize)> = at_of
            .iter()
            .enumerate()
            .filter_map(|(leaf, found)| {
                let (at, claimed) = (*found)?;
                Some((leaf, place_of(at).filter(|_| claimed)?))
            })
            .collect();
        let order = increasing(&own.iter().map(|(_, place)| *place).collect::<Vec<_>>());
        let mut anchor: Vec<Option<usize>> = vec![None; leaves.len()];
        for ((leaf, place), in_order) in own.into_iter().zip(order) {
            anchor[leaf] = in_order.then_some(place);
        }

        let mut out = String::new();
        let mut next_gap = 0;
        // What stands between the blocks goes before the first one that came after it.
        let gaps =
            |saver: &Self, out: &mut String, next: &mut usize, to: usize| -> Result<(), String> {
                while *next <= to {
                    let from = next.checked_sub(1).map_or(known.inner.start, |before| {
                        doc.sources[known.sources[before]].range.end
                    });
                    if let Some(before) = next.checked_sub(1)
                        && !saver.owners.contains_key(&known.sources[before])
                    {
                        out.push_str(&saver.left_over(known.sources[before])?);
                    }
                    let end = known
                        .sources
                        .get(*next)
                        .map_or(known.inner.end, |at| doc.sources[*at].range.start);
                    out.push_str(&xml[from..end]);
                    *next += 1;
                }
                Ok(())
            };
        let count = leaves.len();
        let is_last_original = anchor
            .last()
            .copied()
            .flatten()
            .is_some_and(|place| place + 1 == known.sources.len());
        let mut before_table: Option<Option<usize>> = None;
        let mut ends_in_para = false;
        for (leaf_at, (Placed { leaf, place }, found)) in leaves.into_iter().zip(at_of).enumerate()
        {
            if whole && let Some(to) = anchor[leaf_at] {
                gaps(self, &mut out, &mut next_gap, to)?;
            }
            let copy = found.filter(|(_, claimed)| *claimed).map(|(at, _)| at);
            ends_in_para = !matches!(leaf, Leaf::Table(_));
            let is_table = !ends_in_para;
            if is_table && let Some(before) = before_table {
                // Word joins tables with nothing between them.
                let stay = before.zip(anchor[leaf_at]).is_some_and(|(a, b)| a + 1 == b);
                if !stay {
                    out.push_str("<w:p/>");
                }
            }
            before_table = is_table.then_some(anchor[leaf_at]);
            match &leaf {
                Leaf::Para(_) | Leaf::Made(_) => {
                    let para = match &leaf {
                        Leaf::Para(para) => para,
                        Leaf::Made(para) => para,
                        _ => continue,
                    };
                    let ends_section = ends_section[leaf_at];
                    let unchanged = copy.filter(|at| {
                        self.is_unchanged(*at, para, place)
                            && (ends_section
                                || doc.para(*at).is_some_and(|own| own.section.is_none()))
                    });
                    match unchanged {
                        Some(at) => {
                            self.pass(at);
                            out.push_str(&xml[doc.sources[at].range.clone()]);
                        }
                        None => out.push_str(&self.para(para, place, found, ends_section, cell)?),
                    }
                }
                Leaf::Table(table) => out.push_str(&self.table(table, found)?),
                Leaf::PageBreak(_) | Leaf::Opaque(_) => match (found, &leaf) {
                    (Some((at, _)), _) => {
                        self.pass(at);
                        out.push_str(&xml[doc.sources[at].range.clone()]);
                    }
                    (None, Leaf::Opaque(opaque)) => {
                        for line in opaque.text.lines() {
                            out.push_str("<w:p><w:r><w:t xml:space=\"preserve\">");
                            push_text(&mut out, line);
                            out.push_str("</w:t></w:r></w:p>");
                        }
                    }
                    _ => out.push_str("<w:p><w:r><w:br w:type=\"page\"/></w:r></w:p>"),
                },
                Leaf::Rule => out.push_str(
                    "<w:p><w:pPr><w:pBdr><w:bottom w:val=\"single\" w:sz=\"6\" w:space=\"1\" w:color=\"auto\"/></w:pBdr></w:pPr></w:p>",
                ),
            }
        }
        // Text must follow a table, and a cell must not be empty.
        let is_original_end = whole && is_last_original;
        if (count == 0 && is_cell) || (count > 0 && !ends_in_para && !is_original_end) {
            out.push_str("<w:p/>");
        }
        if whole {
            gaps(self, &mut out, &mut next_gap, known.sources.len())?;
        }
        Ok(out)
    }

    /// Whether a paragraph can be copied as it is.
    fn is_unchanged(&mut self, at: usize, para: &Para, place: Option<Place>) -> bool {
        let Some(known) = self.doc.para(at) else {
            return false;
        };
        if !known.para.same(para) {
            return false;
        }
        match (place, known.list) {
            (None, None) => true,
            (Some(place), Some(list)) if place.more == list.more => {
                self.lists[place.node].kind != ListKind::Task
                    && self.choose(place.node) == (list.num, list.ilvl)
            }
            _ => false,
        }
    }

    /* ── Tables ── */

    fn table(&mut self, table: &Table, at: Option<(usize, bool)>) -> Result<String, String> {
        let doc = self.doc;
        let xml = doc.main.xml.as_str();
        let known = at.and_then(|(at, claimed)| Some((&doc.sources[at], doc.table(at)?, claimed)));
        if let (Some((at, _)), Some((source, own, _))) = (at, known)
            && same_table(table, &own.table)
        {
            self.pass(at);
            return Ok(xml[source.range.clone()].to_owned());
        }
        let grid = lay_out(table);
        if grid.cols == 0 {
            return Ok(String::new());
        }
        let own = known.map(|(_, own, _)| own);
        let whole = known.is_some_and(|(_, _, claimed)| claimed);
        let widths = self.widths(table, &grid, own);
        let same_widths = own.is_some_and(|own| {
            own.cols == grid.cols
                && match &own.widths {
                    Some(old) => old.iter().zip(&widths).all(|(a, b)| (a - b).abs() <= 15),
                    // The editor only says how wide columns are once the user changed that.
                    None => table
                        .rows
                        .iter()
                        .flat_map(|row| &row.cells)
                        .flat_map(|cell| cell.colwidth.iter().flatten())
                        .all(|px| *px == 0),
                }
        });

        // Which rows and cells of the file these are, told by what is in them.
        let mut cell_of: HashMap<usize, (usize, usize)> = HashMap::new();
        for (r, row) in own.into_iter().flat_map(|own| own.rows.iter().enumerate()) {
            for (c, cell) in row.cells.iter().enumerate() {
                for at in &cell.content.sources {
                    cell_of.insert(*at, (r, c));
                }
            }
        }
        let find_cell = |cell: &Cell| {
            fn first(
                blocks: &[Block],
                find: &dyn Fn(&Block) -> Option<(usize, usize)>,
            ) -> Option<(usize, usize)> {
                blocks.iter().find_map(|block| match block {
                    Block::List(list) => {
                        list.items.iter().find_map(|item| first(&item.blocks, find))
                    }
                    Block::Quote(blocks) => first(blocks, find),
                    _ => find(block),
                })
            }
            first(&cell.blocks, &|block| {
                let at = match block {
                    Block::Para(para) => doc.source(para.src),
                    Block::Table(table) => doc.source(table.src),
                    Block::Opaque(opaque) => doc.objects.get(&opaque.id)?.source,
                    _ => None,
                };
                cell_of.get(&at?).copied()
            })
        };
        let mut taken_rows = HashSet::new();
        let mut row_of: Vec<Option<usize>> = table
            .rows
            .iter()
            .map(|row| {
                let found = row.cells.iter().find_map(&find_cell)?.0;
                taken_rows.insert(found).then_some(found)
            })
            .collect();
        if own.is_some_and(|own| own.rows.len() == table.rows.len()) {
            for (at, row) in row_of.iter_mut().enumerate() {
                if row.is_none() && taken_rows.insert(at) {
                    *row = Some(at);
                }
            }
        }

        let mut out = String::new();
        match (own, known) {
            (Some(own), Some((source, ..))) => {
                out.push_str(&opened(&xml[source.range.start..own.inner.start]));
                let first_row = own
                    .rows
                    .first()
                    .map_or(own.inner.end, |row| row.range.start);
                let props_end = own.props.clone().map_or(own.inner.start, |props| props.end);
                let grid_range = own.grid.clone().unwrap_or(props_end..props_end);
                out.push_str(&xml[own.inner.start..grid_range.start]);
                if same_widths {
                    out.push_str(&xml[grid_range.clone()]);
                } else {
                    out.push_str(&grid_xml(&widths));
                }
                out.push_str(&xml[grid_range.end..first_row]);
            }
            _ => {
                let style = self
                    .style("TableGrid")
                    .unwrap_or_else(|| "TableGrid".to_owned());
                out.push_str(&format!(
                    "<w:tbl><w:tblPr><w:tblStyle w:val=\"{}\"/><w:tblW w:w=\"{}\" w:type=\"dxa\"/><w:tblLook w:val=\"04A0\" w:firstRow=\"1\" w:lastRow=\"0\" w:firstColumn=\"1\" w:lastColumn=\"0\" w:noHBand=\"0\" w:noVBand=\"1\"/></w:tblPr>",
                    attr_text(&style),
                    widths.iter().sum::<i32>(),
                ));
                out.push_str(&grid_xml(&widths));
            }
        }

        let found: Vec<(usize, usize)> = row_of
            .iter()
            .enumerate()
            .filter_map(|(at, row)| Some((at, (*row)?)))
            .collect();
        let order = increasing(&found.iter().map(|(_, row)| *row).collect::<Vec<_>>());
        let mut anchor = vec![None; table.rows.len()];
        for ((at, row), in_order) in found.into_iter().zip(order) {
            anchor[at] = in_order.then_some(row);
        }
        let mut next_gap = 1;
        let gaps = |out: &mut String, next: &mut usize, to: usize| {
            let Some(own) = own.filter(|_| whole) else {
                return;
            };
            while *next <= to {
                let end = own
                    .rows
                    .get(*next)
                    .map_or(own.inner.end, |row| row.range.start);
                out.push_str(&xml[own.rows[*next - 1].range.end..end]);
                *next += 1;
            }
        };

        // Cells that go on downwards from the rows above, by column.
        for (r, row) in table.rows.iter().enumerate() {
            if let Some(to) = anchor[r] {
                gaps(&mut out, &mut next_gap, to);
            }
            let known_row = own.zip(row_of[r]).map(|(own, at)| (at, &own.rows[at]));
            // A new row looks like the one above it.
            let model = own.and_then(|own| {
                let above = (0..r).rev().find_map(|at| row_of[at]);
                let at = above.or_else(|| row_of[r..].iter().find_map(|row| *row))?;
                own.rows.get(at)
            });
            let written = self.row(RowParts {
                table,
                grid: &grid,
                widths: &widths,
                same_widths,
                at: r,
                known: known_row,
                model,
                find: &find_cell,
                whole,
                is_new: own.is_none(),
            })?;
            debug_assert!(row.cells.is_empty() || !written.is_empty());
            out.push_str(&written);
        }
        match (own, known) {
            (Some(own), Some((source, ..))) => {
                if whole {
                    gaps(&mut out, &mut next_gap, own.rows.len());
                }
                let name = tag_name(&xml[source.range.start..own.inner.start]).to_owned();
                out.push_str(&format!("</{name}>"));
            }
            _ => out.push_str("</w:tbl>"),
        }
        Ok(out)
    }

    /// The widths of the columns, in twentieths of a point.
    fn widths(&self, table: &Table, grid: &Grid, own: Option<&SourceTable>) -> Vec<i32> {
        let mut widths = vec![0; grid.cols];
        for (row, cols) in table.rows.iter().zip(&grid.cells) {
            for (cell, col) in row.cells.iter().zip(cols) {
                for (at, px) in cell
                    .colwidth
                    .iter()
                    .flatten()
                    .take(cell.colspan)
                    .enumerate()
                {
                    if let Some(width) = widths.get_mut(col + at)
                        && *width == 0
                    {
                        *width = px * 15;
                    }
                }
            }
        }
        // The editor counts in whole pixels; what it did not change stays exact.
        let is_same = |width: i32, old: i32| (width - old).abs() <= 8 || width == 15 && old < 15;
        match own.and_then(|own| own.widths.as_ref()) {
            Some(old) if old.len() == grid.cols => {
                for (width, old) in widths.iter_mut().zip(old) {
                    if *width == 0 || is_same(*width, *old) {
                        *width = *old;
                    }
                }
            }
            // Columns came or went: the others are still in order.
            Some(old) => {
                let mut rest = old.as_slice();
                for width in &mut widths {
                    if let Some(at) = rest.iter().position(|old| is_same(*width, *old)) {
                        *width = rest[at];
                        rest = &rest[at + 1..];
                    }
                }
            }
            None => {}
        }
        let missing = widths.iter().filter(|width| **width == 0).count() as i32;
        if missing > 0 {
            let used: i32 = widths.iter().sum();
            let each = ((self.text_width - used) / missing).max(720);
            for width in widths.iter_mut().filter(|width| **width == 0) {
                *width = each;
            }
        }
        widths
    }

    fn row(&mut self, parts: RowParts<'_>) -> Result<String, String> {
        let RowParts {
            table,
            grid,
            widths,
            same_widths,
            at,
            known,
            model,
            find,
            whole,
            is_new,
        } = parts;
        let doc = self.doc;
        let xml = doc.main.xml.as_str();
        let row = &table.rows[at];
        let cols = &grid.cells[at];
        let known_row = known.map(|(_, row)| row);
        let own_table = doc.source(table.src).and_then(|at| doc.table(at));
        let old_row = own_table.zip(known).map(|(own, (r, _))| &own.table.rows[r]);

        if let (Some(known), Some(old)) = (known_row, old_row)
            && whole
            && same_widths
            && same_row(row, old)
        {
            // The cells from above must reach down as they did.
            let mut from_above = known.cells.iter().filter(|cell| cell.goes_on);
            let is_covered = |cell: &SourceCell| {
                grid.above(at, cell.col)
                    .is_some_and(|(r, c)| table.rows[r].cells[c].colspan == cell.span)
            };
            let count = (0..grid.cols)
                .filter(|col| grid.above(at, *col).is_some())
                .count();
            if known.cells.iter().filter(|cell| cell.goes_on).count() == count
                && from_above.all(is_covered)
            {
                for source in known.cells.iter().flat_map(|cell| &cell.content.sources) {
                    self.pass(*source);
                }
                return Ok(xml[known.range.clone()].to_owned());
            }
        }

        // Each cell's original: by its text, or by its place in the row.
        let mut taken = HashSet::new();
        let mut from: Vec<Option<(usize, usize)>> = row
            .cells
            .iter()
            .map(|cell| find(cell).filter(|found| taken.insert(*found)))
            .collect();
        if let Some((r, known)) = known {
            for (slot, col) in from.iter_mut().zip(cols) {
                if slot.is_none() {
                    let same_place = known
                        .cells
                        .iter()
                        .position(|own| own.col == *col && !own.goes_on);
                    *slot = same_place
                        .map(|c| (r, c))
                        .filter(|found| taken.insert(*found));
                }
            }
        }
        let is_filler = |cell: &Cell, filler: Option<usize>| {
            filler.is_some()
                && matches!(cell.blocks.as_slice(), [Block::Para(para)]
                    if doc.source(para.src) == filler && para.inlines.is_empty())
        };
        let skips_first = known_row.is_some_and(|known| {
            row.cells.first().is_some_and(|cell| {
                is_filler(cell, known.before_filler) && cell.colspan == known.before
            })
        });
        let skips_last = known_row.is_some_and(|known| {
            row.cells.len() > 1
                && row
                    .cells
                    .last()
                    .is_some_and(|cell| is_filler(cell, known.after_filler))
        });

        // Every cell, with the place of its original in the row of the file.
        let mut cells: Vec<(Option<usize>, String)> = Vec::new();
        let mut col = 0;
        let mut next = 0;
        while col < grid.cols {
            // A cell from a row above that reaches down to here.
            if let Some((root_row, root_cell)) = grid.above(at, col) {
                let span = table.rows[root_row].cells[root_cell].colspan;
                let same = known_row.and_then(|known| {
                    known
                        .cells
                        .iter()
                        .position(|cell| cell.goes_on && cell.col == col && cell.span == span)
                        .map(|c| (c, &known.cells[c]))
                });
                cells.push(match same.filter(|_| same_widths && whole) {
                    Some((c, cell)) => (Some(c), xml[cell.range.clone()].to_owned()),
                    None => (
                        None,
                        format!(
                            "<w:tc><w:tcPr><w:tcW w:w=\"{}\" w:type=\"dxa\"/>{}<w:vMerge/></w:tcPr><w:p/></w:tc>",
                            widths[col..col + span].iter().sum::<i32>(),
                            span_xml(span),
                        ),
                    ),
                });
                col += span;
                continue;
            }
            let Some(cell) = row.cells.get(next).filter(|_| cols[next] == col) else {
                // The editor's tables have no holes, but a file made by hand may.
                col += 1;
                continue;
            };
            let is_first = next == 0;
            let is_last = next + 1 == row.cells.len();
            let found = from[next];
            next += 1;
            col += cell.colspan;
            if (is_first && skips_first) || (is_last && skips_last) {
                continue;
            }
            let original = found.and_then(|(r, c)| own_table?.rows.get(r)?.cells.get(c));
            let model = original.or_else(|| {
                let row = known_row.or(model)?;
                let at = cols[next - 1];
                row.cells
                    .iter()
                    .find(|own| own.col == at && !own.goes_on)
                    .or_else(|| row.cells.iter().rev().find(|own| own.col <= at))
            });
            let place = found
                .filter(|(r, _)| known.is_some_and(|(at, _)| at == *r))
                .map(|(_, c)| c);
            let written = self.cell(CellParts {
                cell,
                original,
                model,
                width: widths[cols[next - 1]..cols[next - 1] + cell.colspan]
                    .iter()
                    .sum(),
                same_widths,
                scope: own_table.map(|table| &*table.scope),
                whole,
                is_new,
            })?;
            cells.push((place, written));
        }

        let header = !row.cells.is_empty() && row.cells.iter().all(|cell| cell.header);
        let no_scope = Arc::new(Scope::default());
        let scope = own_table.map_or(&no_scope, |table| &table.scope);
        let from_row = known_row.or(model);
        let raw = from_row
            .and_then(|row| row.props.clone())
            .map(|range| &xml[range]);
        let mut props = Props::new("w:trPr", ROW_ORDER, raw, scope)?;
        let before = props.xml();
        let was_header = from_row.is_some_and(|row| row.header);
        if header != was_header {
            props.remove("tblHeader");
            if header {
                props.set("tblHeader", "<w:tblHeader/>".to_owned());
            }
        }
        if row.height != old_row.and_then(|row| row.height) {
            props.remove("trHeight");
            if let Some(px) = row.height {
                props.set("trHeight", format!("<w:trHeight w:val=\"{}\"/>", px * 15));
            }
        }
        if !skips_first {
            props.remove("gridBefore");
            props.remove("wBefore");
        }
        if !skips_last {
            props.remove("gridAfter");
            props.remove("wAfter");
        }
        let props_xml = props.xml();
        let Some(known) = known_row else {
            let cells: String = cells.into_iter().map(|(_, xml)| xml).collect();
            return Ok(format!("<w:tr>{props_xml}{cells}</w:tr>"));
        };
        let open = opened(&xml[known.range.start..known.inner.start]);
        let name = tag_name(&open).to_owned();
        // Exceptions to the table's settings stand before the row's own, wrappers of cells after them.
        let first_cell = known
            .cells
            .first()
            .map_or(known.inner.end, |cell| cell.range.start);
        let props_at = known
            .props
            .clone()
            .unwrap_or(known.inner.start..known.inner.start);
        let mut out = format!("{open}{}", &xml[known.inner.start..props_at.start]);
        if props_xml == before {
            out.push_str(&xml[props_at.clone()]);
        } else {
            out.push_str(&props_xml);
        }
        let in_place = whole
            && cells.len() == known.cells.len()
            && cells
                .iter()
                .enumerate()
                .all(|(at, (place, _))| *place == Some(at));
        if in_place {
            let mut from = props_at.end;
            for ((_, cell), own) in cells.iter().zip(&known.cells) {
                out.push_str(&xml[from..own.range.start]);
                out.push_str(cell);
                from = own.range.end;
            }
            out.push_str(&xml[from..known.inner.end]);
        } else {
            let head = &xml[props_at.end..first_cell];
            // A wrapper around the first cell would open here and never close.
            if !head.contains("sdt") && !head.contains("customXml") {
                out.push_str(head);
            }
            out.extend(cells.into_iter().map(|(_, xml)| xml));
        }
        out.push_str(&format!("</{name}>"));
        Ok(out)
    }

    fn cell(&mut self, parts: CellParts<'_>) -> Result<String, String> {
        let CellParts {
            cell,
            original,
            model,
            width,
            same_widths,
            scope,
            whole,
            is_new,
        } = parts;
        let doc = self.doc;
        let xml = doc.main.xml.as_str();
        let raw = model
            .and_then(|model| model.props.clone())
            .map(|range| &xml[range]);
        let none = Scope::default();
        let mut props = Props::new("w:tcPr", CELL_ORDER, raw, scope.unwrap_or(&none))?;
        let before = props.xml();
        let old_span = model.map(|model| model.span);
        if original.is_none() || !same_widths || old_span != Some(cell.colspan) {
            props.set("tcW", format!("<w:tcW w:w=\"{width}\" w:type=\"dxa\"/>"));
        }
        if old_span.unwrap_or(1) != cell.colspan {
            props.remove("gridSpan");
            if cell.colspan > 1 {
                props.set("gridSpan", span_xml(cell.colspan));
            }
        }
        // A merged cell that no longer reaches down may keep saying where it starts.
        let is_merged = props
            .get("vMerge")
            .is_some_and(|merge| merge.contains("restart"));
        if cell.rowspan > 1 && !is_merged {
            props.set("vMerge", "<w:vMerge w:val=\"restart\"/>".to_owned());
        } else if cell.rowspan == 1 && original.is_none_or(|own| own.goes_on) {
            props.remove("vMerge");
        }
        let old_shade = model.and_then(|model| model.shade.clone());
        if cell.background != old_shade {
            props.remove("shd");
            let styled = model
                .and_then(|model| model.style.table.shade.clone())
                .filter(|s| !s.is_empty());
            if cell.background != styled {
                props.set(
                    "shd",
                    format!(
                        "<w:shd w:val=\"clear\" w:color=\"auto\" w:fill=\"{}\"/>",
                        hex(cell.background.as_ref())
                    ),
                );
            }
        } else if is_new && cell.header && cell.background.is_none() {
            props.set(
                "shd",
                "<w:shd w:val=\"clear\" w:color=\"auto\" w:fill=\"F2F2F2\"/>".to_owned(),
            );
        }
        let style = model.map(|model| &model.style);
        let content = self.container(
            original.map(|own| &own.content),
            &cell.blocks,
            whole && original.is_some(),
            style,
            true,
        )?;
        let props_xml = props.xml();
        let Some(own) = original else {
            return Ok(format!("<w:tc>{props_xml}{content}</w:tc>"));
        };
        let head_end = own
            .props
            .clone()
            .map_or(own.content.inner.start, |props| props.start);
        let open_end = own.open_end;
        let open = opened(&xml[own.range.start..open_end]);
        let name = tag_name(&open).to_owned();
        let props_xml = match &own.props {
            Some(range) if props_xml == before => xml[range.clone()].to_owned(),
            _ => props_xml,
        };
        let head = xml.get(open_end..head_end).unwrap_or_default();
        Ok(format!("{open}{head}{props_xml}{content}</{name}>"))
    }

    /* ── The package ── */

    /// The main part with the blocks in place of its own; `None` when that changes nothing.
    pub(super) fn body(&mut self, blocks: &[Block]) -> Result<Option<String>, String> {
        self.claim(blocks);
        self.used.clear();
        let doc = self.doc;
        let body = self.container(Some(&doc.body), blocks, true, None, false)?;
        let xml = doc.main.xml.as_str();
        let inner = &doc.body.inner;
        if xml[inner.clone()] == body {
            return Ok(None);
        }
        Ok(Some(format!(
            "{}{body}{}",
            &xml[..inner.start],
            &xml[inner.end..]
        )))
    }

    /// The parts that have to change, besides those in `changed` already.
    pub(super) fn parts(mut self, mut changed: Changes) -> Result<Vec<NewPart>, String> {
        let doc = self.doc;
        let package = &doc.package;
        let folder = self.folder();
        let mut types = String::new();

        if !self.additions.styles.is_empty() {
            let normal = doc.defs.styles.default_para.as_deref();
            let known = doc
                .related("styles")
                .filter(|part| package.has(part))
                .map(str::to_owned);
            match known {
                Some(part) => {
                    let new: String = self
                        .additions
                        .styles
                        .iter()
                        .filter_map(|id| Some(built_in(id)?.xml(normal)))
                        .collect();
                    let text = package.text(&part)?.unwrap_or_default();
                    changed.set(&part, append(&bind(&text)?, &new)?);
                }
                None => {
                    let part = format!("{folder}styles.xml");
                    changed.set(&part, blank_styles());
                    self.relate("styles", "styles.xml", false);
                    types.push_str(&type_of(&part, "styles"));
                }
            }
        }
        if !self.additions.instances.is_empty() {
            let definitions: String = self
                .additions
                .definitions
                .iter()
                .map(|id| self.numbering.definition_xml(*id))
                .collect();
            let instances: String = self
                .additions
                .instances
                .iter()
                .map(|id| self.numbering.instance_xml(*id))
                .collect();
            let known = doc
                .related("numbering")
                .filter(|part| package.has(part))
                .map(str::to_owned);
            match known {
                Some(part) => {
                    let text = bind(&package.text(&part)?.unwrap_or_default())?;
                    let text = add_lists(&text, &definitions, &instances)?;
                    changed.set(&part, text);
                }
                None => {
                    let part = format!("{folder}numbering.xml");
                    changed.set(
                        &part,
                        format!(
                            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<w:numbering xmlns:w=\"{WORD_NS}\">{definitions}{instances}</w:numbering>"
                        ),
                    );
                    self.relate("numbering", "numbering.xml", false);
                    types.push_str(&type_of(&part, "numbering"));
                }
            }
        }
        for (part, kind) in std::mem::take(&mut changed.new_text_parts) {
            types.push_str(&type_of(&part, kind));
        }

        let content_types = "[Content_Types].xml";
        let types_text = package
            .text(content_types)?
            .ok_or_else(|| "The document is damaged: it does not list its parts".to_owned())?;
        for kind in self
            .additions
            .media
            .iter()
            .map(|(_, picture)| picture.kind)
            .collect::<Vec<_>>()
        {
            let default = format!("<{{p}}Default Extension=\"{}\"", kind.extension());
            let is_known = types_text
                .to_lowercase()
                .contains(&format!("extension=\"{}\"", kind.extension()));
            if !is_known && !types.contains(&default) {
                types.push_str(&format!("{default} ContentType=\"{}\"/>", kind.mime()));
            }
        }
        if !types.is_empty() {
            changed.set(content_types, append(&types_text, &types)?);
        }
        if !self.additions.relations.is_empty() {
            let part = relations_part(&doc.main.name);
            let text = package.text(&part)?.unwrap_or_else(|| {
                "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"></Relationships>".to_owned()
            });
            // A strict document names its relations by other addresses.
            let base = if text.contains("purl.oclc.org") {
                "http://purl.oclc.org/ooxml/officeDocument/relationships"
            } else {
                RELATION_NS
            };
            let new: String = self
                .additions
                .relations
                .iter()
                .map(|(id, kind, target, external)| {
                    let mode = if *external { " TargetMode=\"External\"" } else { "" };
                    format!(
                        "<{{p}}Relationship Id=\"{id}\" Type=\"{base}/{kind}\" Target=\"{}\"{mode}/>",
                        attr_text(target).replace("{p}", "%7Bp}")
                    )
                })
                .collect();
            changed.set(&part, append(&text, &new)?);
        }
        let mut out = Vec::new();
        for (part, text) in changed.parts {
            // Nothing broken leaves the app, whatever the file had in store.
            check(&text)?;
            out.push((part, Some(text.into_bytes())));
        }
        for (part, picture) in self.additions.media {
            out.push((part, Some(picture.bytes.clone())));
        }
        Ok(out)
    }
}

/// The parts with new text, by name.
#[derive(Debug, Default)]
pub(super) struct Changes {
    parts: Vec<(String, String)>,
    /// Parts the package did not have, with the last word of their type.
    pub(super) new_text_parts: Vec<(String, &'static str)>,
}

impl Changes {
    pub(super) fn set(&mut self, part: &str, text: String) {
        match self.parts.iter_mut().find(|(name, _)| name == part) {
            Some((_, old)) => *old = text,
            None => self.parts.push((part.to_owned(), text)),
        }
    }
}

fn type_of(part: &str, kind: &str) -> String {
    format!(
        "<{{p}}Override PartName=\"/{part}\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.{kind}+xml\"/>"
    )
}

/// Adds lists to the numbering part, definitions first as Word wants them.
fn add_lists(xml: &str, definitions: &str, instances: &str) -> Result<String, String> {
    let (root, _) = parse_part(xml)?;
    if root.is_single_tag() {
        return append(xml, &format!("{definitions}{instances}"));
    }
    let first = root.els().find(|el| el.is("num")).map(|el| el.range.start);
    let last = root
        .els()
        .filter(|el| el.is("num") || el.is("abstractNum"))
        .last()
        .map_or(root.inner.start, |el| el.range.end);
    Ok(match first {
        Some(first) => splice(
            xml,
            vec![
                (first..first, definitions.to_owned()),
                (last..last, instances.to_owned()),
            ],
        ),
        None => splice(xml, vec![(last..last, format!("{definitions}{instances}"))]),
    })
}

/// Whether settings that went through a change and back still say the same.
fn props_unchanged(new: &str, old: Option<&str>) -> bool {
    let squeeze = |text: &str| text.split_whitespace().collect::<String>();
    match old {
        Some(old) => squeeze(new) == squeeze(old),
        None => new.is_empty(),
    }
}

/// The starts and ends of ranges in an element: what kind, which one and where.
fn collect_marks(el: &El<'_>, out: &mut Vec<(String, String, Range<usize>)>) {
    for child in el.els() {
        let kind = child
            .name
            .strip_suffix("Start")
            .or_else(|| child.name.strip_suffix("End"));
        if let (Ns::W, Some(kind), Some(id)) = (child.ns, kind, child.attr("id")) {
            out.push((kind.to_owned(), id.to_owned(), child.range.clone()));
        }
        collect_marks(child, out);
    }
}

/// Where the cells of a table are.
struct Grid {
    cols: usize,
    /// The first column of each cell, by row.
    cells: Vec<Vec<usize>>,
    /// For each row and column where one starts: the cell from above that covers it.
    covered: HashMap<(usize, usize), (usize, usize)>,
}

impl Grid {
    fn above(&self, row: usize, col: usize) -> Option<(usize, usize)> {
        self.covered.get(&(row, col)).copied()
    }
}

fn lay_out(table: &Table) -> Grid {
    let mut grid = Grid {
        cols: 0,
        cells: Vec::with_capacity(table.rows.len()),
        covered: HashMap::new(),
    };
    // For each column: how many more rows a cell from above covers it.
    let mut open: Vec<usize> = Vec::new();
    for (r, row) in table.rows.iter().enumerate() {
        let mut starts = Vec::with_capacity(row.cells.len());
        let mut covering: Vec<usize> = open.clone();
        let mut col = 0;
        for (c, cell) in row.cells.iter().enumerate() {
            while open.get(col).is_some_and(|rows| *rows > 0) {
                col += 1;
            }
            starts.push(col);
            let end = col + cell.colspan;
            if covering.len() < end {
                covering.resize(end, 0);
            }
            let rows = cell.rowspan.min(table.rows.len() - r);
            covering[col..end].fill(rows);
            for below in r + 1..r + rows {
                grid.covered.insert((below, col), (r, c));
            }
            col = end;
        }
        grid.cols = grid.cols.max(covering.len());
        open = covering
            .into_iter()
            .map(|rows| rows.saturating_sub(1))
            .collect();
        grid.cells.push(starts);
    }
    grid
}

fn grid_xml(widths: &[i32]) -> String {
    let cols: String = widths
        .iter()
        .map(|width| format!("<w:gridCol w:w=\"{width}\"/>"))
        .collect();
    format!("<w:tblGrid>{cols}</w:tblGrid>")
}

fn span_xml(span: usize) -> String {
    if span > 1 {
        format!("<w:gridSpan w:val=\"{span}\"/>")
    } else {
        String::new()
    }
}

/// What a row is written from.
struct RowParts<'r> {
    table: &'r Table,
    grid: &'r Grid,
    widths: &'r [i32],
    same_widths: bool,
    at: usize,
    known: Option<(usize, &'r SourceRow)>,
    model: Option<&'r SourceRow>,
    find: &'r dyn Fn(&Cell) -> Option<(usize, usize)>,
    whole: bool,
    is_new: bool,
}

/// What a cell is written from.
struct CellParts<'r> {
    cell: &'r Cell,
    original: Option<&'r SourceCell>,
    model: Option<&'r SourceCell>,
    width: i32,
    same_widths: bool,
    scope: Option<&'r Scope>,
    whole: bool,
    is_new: bool,
}
