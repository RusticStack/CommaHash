//! The page: its size and margins, and what repeats above and below the text.

use std::ops::Range;
use std::sync::Arc;

use nsh_core::prelude::*;

use super::inline::{Part, Reader};
use super::model::{Inline, Marks, Piece, points, push_inline, twips};
use super::package::relations;
use super::read::Document;
use super::styles::ParaProps;
use super::write::{Changes, Saver, bind, splice};
use super::xml::{El, Ns, Props, Scope, attr_text, parse_one, parse_part, push_text, scope_in};

/// The order Word wants a section's settings in.
const SECTION_ORDER: &[&str] = &[
    "headerReference",
    "footerReference",
    "footnotePr",
    "endnotePr",
    "type",
    "pgSz",
    "pgMar",
    "paperSrc",
    "pgBorders",
    "lnNumType",
    "pgNumType",
    "cols",
    "formProt",
    "vAlign",
    "noEndnote",
    "titlePg",
    "textDirection",
    "bidi",
    "rtlGutter",
    "docGrid",
    "printerSettings",
    "sectPrChange",
    "",
];

/// The page of a Word document: size and margins in points, and what repeats on every page.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct NativeWordPage {
    /// Page width in points (595.3 for A4).
    pub width_pt: f64,
    /// Page height in points (841.9 for A4).
    pub height_pt: f64,
    /// Space above the text in points.
    pub margin_top: f64,
    /// Space to the right of the text in points.
    pub margin_right: f64,
    /// Space below the text in points.
    pub margin_bottom: f64,
    /// Space to the left of the text in points.
    pub margin_left: f64,
    /// Text above the page's text, a line for each paragraph.
    pub header_text: String,
    /// Text below the page's text, a line for each paragraph, without a line that only counts pages.
    pub footer_text: String,
    /// Whether pages are numbered.
    pub page_numbers: bool,
}

/// A stretch of the document with a page setup of its own. Lengths are in twentieths of a point.
#[derive(Debug, Clone)]
pub(super) struct Section {
    /// Where its settings are.
    pub(super) range: Range<usize>,
    /// The last block in it; the highest number for the last section.
    pub(super) end: usize,
    pub(super) width: i32,
    pub(super) height: i32,
    pub(super) top: i32,
    pub(super) right: i32,
    pub(super) bottom: i32,
    pub(super) left: i32,
    pub(super) header_at: i32,
    pub(super) footer_at: i32,
    headers: Vec<(String, String)>,
    footers: Vec<(String, String)>,
    /// Whether its first page has a header and footer of its own.
    pub(super) title_page: bool,
    pub(super) columns: i32,
    /// Whether it starts on the page the one before ends on.
    pub(super) continuous: bool,
    /// The number of its first page, when it counts anew.
    pub(super) first_number: Option<i32>,
    /// Word's name for the kind of its page numbers.
    pub(super) number_format: String,
}

/// Reads `w:sectPr`.
pub(super) fn read_section(el: &El<'_>, end: usize) -> Section {
    let size = el.child("pgSz");
    let margins = el.child("pgMar");
    let numbers = el.child("pgNumType");
    let length = |el: Option<&El<'_>>, name: &str, default: i32| {
        el.and_then(|el| el.int(name))
            .unwrap_or(default)
            .clamp(-31_680, 31_680)
    };
    let references = |name: &str| {
        el.els()
            .filter(|el| el.is(name))
            .filter_map(|el| {
                let kind = el.attr("type").unwrap_or("default").to_owned();
                Some((kind, el.attr_ns(Ns::R, "id")?.to_owned()))
            })
            .collect()
    };
    Section {
        range: el.range.clone(),
        end,
        width: length(size, "w", 12_240).max(720),
        height: length(size, "h", 15_840).max(720),
        top: length(margins, "top", 1440),
        right: length(margins, "right", 1440),
        bottom: length(margins, "bottom", 1440),
        left: length(margins, "left", 1440),
        header_at: length(margins, "header", 720).max(0),
        footer_at: length(margins, "footer", 720).max(0),
        headers: references("headerReference"),
        footers: references("footerReference"),
        title_page: el.switch("titlePg").unwrap_or(false),
        columns: el
            .child("cols")
            .and_then(|cols| cols.int("num"))
            .unwrap_or(1),
        continuous: el.val("type") == Some("continuous"),
        first_number: numbers.and_then(|numbers| numbers.int("start")),
        number_format: numbers
            .and_then(|numbers| numbers.attr("fmt"))
            .unwrap_or("decimal")
            .to_owned(),
    }
}

impl Section {
    /// A page for a document that does not say what its pages are like.
    pub(super) fn plain(width: i32, height: i32) -> Self {
        Self {
            range: 0..0,
            end: usize::MAX,
            width,
            height,
            top: 1440,
            right: 1440,
            bottom: 1440,
            left: 1440,
            header_at: 720,
            footer_at: 720,
            headers: Vec::new(),
            footers: Vec::new(),
            title_page: false,
            columns: 1,
            continuous: false,
            first_number: None,
            number_format: "decimal".to_owned(),
        }
    }

    fn same_page(&self, other: &Self) -> bool {
        (
            self.width,
            self.height,
            self.top,
            self.right,
            self.bottom,
            self.left,
        ) == (
            other.width,
            other.height,
            other.top,
            other.right,
            other.bottom,
            other.left,
        )
    }
}

/// A paragraph above or below the text.
struct RunningLine {
    range: Range<usize>,
    scope: Arc<Scope>,
    style: Option<String>,
    text: String,
    /// Whether it counts pages.
    has_number: bool,
    /// Whether it does nothing else.
    only_number: bool,
    /// Whether it has something that is not text, such as a logo.
    has_picture: bool,
    /// Whether the paragraph may go: it is not alone in a table's cell.
    is_free: bool,
}

/// A header or a footer.
pub(super) struct Running {
    part: Part,
    lines: Vec<RunningLine>,
    pub(super) has_numbers: bool,
}

impl Running {
    pub(super) fn text(&self) -> String {
        let lines: Vec<&str> = self
            .lines
            .iter()
            .filter(|line| !line.only_number)
            .map(|line| line.text.trim_end())
            .collect();
        lines.join("\n").trim_end().to_owned()
    }
}

fn counts_pages(el: &El<'_>) -> bool {
    let counts = |text: &str| {
        text.split_whitespace()
            .next()
            .is_some_and(|word| word.eq_ignore_ascii_case("PAGE"))
    };
    if el.is("instrText") {
        return counts(&el.own_text());
    }
    (el.is("fldSimple") && el.attr("instr").is_some_and(counts)) || el.els().any(counts_pages)
}

/// Whether what is left beside a page number only names it: "Page … of …".
fn only_names_number(text: &str) -> bool {
    let words: Vec<&str> = text.split_whitespace().collect();
    words.len() <= 3 && words.iter().all(|word| word.chars().count() <= 7)
}

fn paragraphs<'e, 'x>(
    xml: &str,
    el: &'e El<'x>,
    scope: &Arc<Scope>,
    in_cell: bool,
    out: &mut Vec<(&'e El<'x>, Arc<Scope>, bool)>,
) -> Result<(), String> {
    for child in el.els().filter(|el| el.ns == Ns::W) {
        let scope = if xml[child.open()].contains("xmlns") {
            Arc::new(scope_in(xml, child.open(), scope)?)
        } else {
            Arc::clone(scope)
        };
        match child.name {
            "p" => out.push((child, scope, !in_cell)),
            "tc" => paragraphs(xml, child, &scope, true, out)?,
            "tbl" | "tr" | "sdt" | "sdtContent" | "customXml" | "ins" => {
                paragraphs(xml, child, &scope, in_cell, out)?;
            }
            _ => {}
        }
    }
    Ok(())
}

/// Reads a header or footer part.
fn read_running(doc: &Document, name: &str) -> Result<Option<Running>, String> {
    let Some(xml) = doc.package.text(name)? else {
        return Ok(None);
    };
    let mut part = Part {
        name: name.to_owned(),
        xml,
        scope: Arc::default(),
        relations: relations(&doc.package, name)?,
    };
    let (root, scope) = parse_part(&part.xml)?;
    let scope = Arc::new(scope);
    let mut found = Vec::new();
    paragraphs(&part.xml, &root, &scope, false, &mut found)?;
    let has_numbers = counts_pages(&root);
    let mut lines = Vec::with_capacity(found.len());
    for (el, scope, is_free) in found {
        let own = ParaProps::read(el.child("pPr"), &doc.defs.styles.theme);
        let flat = Reader::new(&part, &doc.defs, own.style.as_deref(), None).read(el);
        let mut text = String::new();
        let mut has_number = false;
        let mut has_picture = false;
        for item in flat.shown() {
            match &item.piece {
                Piece::Text(more) => text.push_str(more),
                Piece::Break => text.push(' '),
                Piece::Opaque(opaque) => match opaque.label.as_str() {
                    "Page number" => has_number = true,
                    "Tab" => {}
                    _ => has_picture = true,
                },
                Piece::Image(_) => has_picture = true,
            }
        }
        lines.push(RunningLine {
            range: el.range.clone(),
            scope,
            style: own.style,
            only_number: has_number && only_names_number(&text),
            text,
            has_number,
            has_picture,
            is_free,
        });
    }
    part.scope = scope;
    Ok(Some(Running {
        part,
        lines,
        has_numbers,
    }))
}

impl Document {
    /// The section most of the text is in.
    pub(super) fn main_section(&self) -> Option<usize> {
        let mut counts = vec![0usize; self.sections.len()];
        for at in &self.body.sources {
            let section = self.sections.partition_point(|section| section.end < *at);
            if let Some(count) = counts.get_mut(section) {
                *count += 1;
            }
        }
        let most = counts.iter().copied().max()?;
        counts.iter().position(|count| *count == most)
    }

    /// The part above or below the text of a section; one without its own has that of the section before.
    /// `kind` is Word's name for the pages: `default`, `first` or `even`.
    pub(super) fn running_part(&self, section: usize, above: bool, kind: &str) -> Option<String> {
        let id = self
            .sections
            .get(..=section)?
            .iter()
            .rev()
            .find_map(|section| {
                let references = if above {
                    &section.headers
                } else {
                    &section.footers
                };
                references
                    .iter()
                    .find(|(own, _)| own == kind)
                    .map(|(_, id)| id)
            })?;
        self.main
            .relation(id)
            .map(|relation| relation.target.clone())
    }

    /// The header or the footer most pages have.
    pub(super) fn running(&self, above: bool) -> Result<Option<Running>, String> {
        let part = self
            .main_section()
            .and_then(|section| self.running_part(section, above, "default"));
        match part {
            Some(part) => read_running(self, &part),
            None => Ok(None),
        }
    }

    /// The page most of the document has.
    pub(super) fn page(&self) -> Result<NativeWordPage, String> {
        let header = self.running(true)?;
        let footer = self.running(false)?;
        let section = self.main_section().map(|at| &self.sections[at]);
        let length = |of: fn(&Section) -> i32, default: i32| points(section.map_or(default, of));
        let has_numbers =
            |running: &Option<Running>| running.as_ref().is_some_and(|r| r.has_numbers);
        Ok(NativeWordPage {
            width_pt: length(|s| s.width, 12_240),
            height_pt: length(|s| s.height, 15_840),
            margin_top: length(|s| s.top.abs(), 1440),
            margin_right: length(|s| s.right, 1440),
            margin_bottom: length(|s| s.bottom.abs(), 1440),
            margin_left: length(|s| s.left, 1440),
            page_numbers: has_numbers(&header) || has_numbers(&footer),
            header_text: header.as_ref().map(Running::text).unwrap_or_default(),
            footer_text: footer.as_ref().map(Running::text).unwrap_or_default(),
        })
    }
}

impl NativeWordPage {
    /// Refuses a page no text fits on.
    pub(super) fn check(&self) -> Result<(), String> {
        let sizes = [self.width_pt, self.height_pt];
        // Word's own limits: a tenth of an inch to 22 inches.
        if !sizes.iter().all(|size| (7.2..=1584.0).contains(size)) {
            return Err("The page must be between 0.1 and 22 inches wide and high".to_owned());
        }
        let margins = [
            self.margin_top,
            self.margin_right,
            self.margin_bottom,
            self.margin_left,
        ];
        if !margins.iter().all(|margin| (0.0..=1584.0).contains(margin)) {
            return Err("The page margins must be between 0 and 22 inches".to_owned());
        }
        if self.margin_left + self.margin_right > self.width_pt - 7.2
            || self.margin_top + self.margin_bottom > self.height_pt - 7.2
        {
            return Err("The page margins leave no room for text".to_owned());
        }
        Ok(())
    }

    fn same_size(&self, other: &Self) -> bool {
        [
            (self.width_pt, other.width_pt),
            (self.height_pt, other.height_pt),
            (self.margin_top, other.margin_top),
            (self.margin_right, other.margin_right),
            (self.margin_bottom, other.margin_bottom),
            (self.margin_left, other.margin_left),
        ]
        .iter()
        .all(|(a, b)| twips(*a) == twips(*b))
    }
}

const NUMBER_FIELD: &str = "<w:fldSimple w:instr=\" PAGE \"><w:r><w:t>1</w:t></w:r></w:fldSimple>";

/// A paragraph for above or below the text.
fn new_line(text: &str, style: Option<&str>, centered: bool, number: bool) -> String {
    let mut out = "<w:p>".to_owned();
    let style = style
        .map(|id| format!("<w:pStyle w:val=\"{}\"/>", attr_text(id)))
        .unwrap_or_default();
    let centered = if centered {
        "<w:jc w:val=\"center\"/>"
    } else {
        ""
    };
    if !style.is_empty() || !centered.is_empty() {
        out.push_str(&format!("<w:pPr>{style}{centered}</w:pPr>"));
    }
    if !text.is_empty() {
        out.push_str("<w:r><w:t xml:space=\"preserve\">");
        push_text(&mut out, text);
        out.push_str("</w:t></w:r>");
    }
    if number {
        out.push_str(NUMBER_FIELD);
    }
    out.push_str("</w:p>");
    out
}

impl Saver<'_> {
    /// Changes a header or footer that exists.
    fn edit_running(
        &mut self,
        running: &Running,
        text: Option<&str>,
        numbers: Option<bool>,
    ) -> Result<String, String> {
        let xml = running.part.xml.as_str();
        let mut changes: Vec<(Range<usize>, String)> = Vec::new();
        let mut added = String::new();
        let shown: Vec<&RunningLine> = running
            .lines
            .iter()
            .filter(|line| !line.only_number)
            .collect();
        let mut removed = 0;
        let drop_numbers = numbers == Some(false);
        let mut change = |saver: &mut Self, line: &RunningLine, text: &str| -> Result<(), String> {
            changes.push((
                line.range.clone(),
                saver.running_line(running, line, text, drop_numbers)?,
            ));
            Ok(())
        };
        if let Some(text) = text {
            let new: Vec<&str> = text
                .split('\n')
                .map(|line| line.trim_end_matches('\r'))
                .collect();
            for (at, line) in shown.iter().enumerate() {
                match new.get(at) {
                    Some(text)
                        if *text == line.text.trim_end() && !(drop_numbers && line.has_number) => {}
                    Some(text) => change(self, line, text)?,
                    None if line.is_free
                        && !line.has_number
                        && !line.has_picture
                        && removed + 1 < running.lines.len() =>
                    {
                        removed += 1;
                        change(self, line, "\0")?;
                    }
                    None => change(self, line, "")?,
                }
            }
            for text in new.iter().skip(shown.len()) {
                let style = shown.last().and_then(|line| line.style.as_deref());
                added.push_str(&new_line(text, style, false, false));
            }
        } else if drop_numbers {
            for line in shown.iter().filter(|line| line.has_number) {
                change(self, line, line.text.trim_end())?;
            }
        }
        if drop_numbers {
            for line in running.lines.iter().filter(|line| line.only_number) {
                if line.is_free && !line.has_picture && removed + 1 < running.lines.len() {
                    removed += 1;
                    change(self, line, "\0")?;
                } else {
                    change(self, line, "")?;
                }
            }
        }
        if numbers == Some(true) {
            added.push_str(&new_line("", None, true, true));
        }
        let changed = bind(&splice(xml, changes))?;
        super::write::append(&changed, &added)
    }

    /// Writes a line with other text; one that is to go becomes nothing.
    fn running_line(
        &mut self,
        running: &Running,
        line: &RunningLine,
        text: &str,
        drop_numbers: bool,
    ) -> Result<String, String> {
        if text == "\0" {
            return Ok(String::new());
        }
        let xml = running.part.xml.as_str();
        let el = parse_one(xml, line.range.clone(), &line.scope)?;
        let reader = Reader::new(&running.part, &self.doc().defs, line.style.as_deref(), None);
        let flat = reader.read(&el);
        // What stands before and after the change stays, with the pictures and page numbers in it.
        let old: Vec<char> = line.text.trim_end().chars().collect();
        let new: Vec<char> = text.chars().collect();
        let head = old.iter().zip(&new).take_while(|(a, b)| a == b).count();
        let tail = old[head..]
            .iter()
            .rev()
            .zip(new[head..].iter().rev())
            .take_while(|(a, b)| a == b)
            .count();
        let end = old.len() - tail;
        // Spaces at the end are not shown to the user, but a page number may follow them.
        let last = if drop_numbers || text.is_empty() {
            old.len()
        } else {
            usize::MAX
        };
        // New text looks like what it replaces, or else like what it follows.
        let model = if head < end {
            head
        } else {
            head.saturating_sub(1)
        };
        let mut marks = Marks::default();
        let mut inlines: Vec<Inline> = Vec::new();
        let mut after: Vec<Inline> = Vec::new();
        let mut at = 0;
        for item in flat.shown() {
            let is_number =
                matches!(&item.piece, Piece::Opaque(opaque) if opaque.label == "Page number");
            if is_number && drop_numbers {
                continue;
            }
            let pieces = match &item.piece {
                Piece::Text(text) => text.chars().map(|c| Piece::Text(c.into())).collect(),
                piece => vec![piece.clone()],
            };
            for piece in pieces {
                if matches!(piece, Piece::Text(_) | Piece::Break) {
                    if at == model {
                        marks = item.marks.without_link();
                    }
                    if at < head {
                        push_inline(&mut inlines, piece, item.marks.clone());
                    } else if (end..last).contains(&at) {
                        push_inline(&mut after, piece, item.marks.clone());
                    }
                    at += 1;
                } else if at == 0 || at <= head && at < end {
                    push_inline(&mut inlines, piece, item.marks.clone());
                } else {
                    push_inline(&mut after, piece, item.marks.clone());
                }
            }
        }
        let changed = new[head..new.len() - tail].iter().collect();
        push_inline(&mut inlines, Piece::Text(changed), marks);
        for inline in after {
            push_inline(&mut inlines, inline.piece, inline.marks);
        }
        let content = self.rebuild_line(&reader, &flat, &line.scope, &inlines)?;
        let props = el
            .child("pPr")
            .map(|props| &xml[props.range.clone()])
            .unwrap_or_default();
        Ok(format!("<w:p>{props}{content}</w:p>"))
    }

    /// Changes the page setup in the main part and the headers and footers.
    pub(super) fn page(
        &mut self,
        page: &NativeWordPage,
        main: Option<String>,
        changed: &mut Changes,
    ) -> Result<Option<String>, String> {
        let doc = self.doc();
        let old = doc.page()?;
        if *page == old {
            return Ok(main);
        }
        page.check()?;
        let mut references: Vec<String> = Vec::new();
        let texts = [
            (true, &page.header_text, &old.header_text),
            (false, &page.footer_text, &old.footer_text),
        ];
        for (above, new, old_text) in texts {
            let text = (new.trim_end() != old_text.as_str()).then_some(new.trim_end());
            let running = doc.running(above)?;
            // New page numbers go below the text; old ones leave wherever they are.
            let numbers = match (old.page_numbers, page.page_numbers) {
                (false, true) if !above => Some(true),
                (true, false) if running.as_ref().is_some_and(|running| running.has_numbers) => {
                    Some(false)
                }
                _ => None,
            };
            if text.is_none() && numbers.is_none() {
                continue;
            }
            if let Some(running) = running {
                let xml = self.edit_running(&running, text, numbers)?;
                changed.set(&running.part.name, xml);
                continue;
            }
            let (tag, kind) = if above {
                ("hdr", "header")
            } else {
                ("ftr", "footer")
            };
            let folder = doc
                .main
                .name
                .rsplit_once('/')
                .map(|(folder, _)| format!("{folder}/"))
                .unwrap_or_default();
            let name = (1..)
                .map(|n| format!("{kind}{n}.xml"))
                .find(|name| !doc.package.has(&format!("{folder}{name}")))
                .unwrap_or_default();
            let lines: String = text
                .unwrap_or_default()
                .split('\n')
                .filter(|line| !line.is_empty() || text.is_some_and(|text| !text.is_empty()))
                .map(|line| new_line(line.trim_end_matches('\r'), None, false, false))
                .collect();
            let number = if numbers == Some(true) {
                new_line("", None, true, true)
            } else {
                String::new()
            };
            changed.set(
                &format!("{folder}{name}"),
                format!(
                    "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<w:{tag} xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\">{lines}{number}</w:{tag}>"
                ),
            );
            changed
                .new_text_parts
                .push((format!("{folder}{name}"), kind));
            let id = self.relate(kind, &name, false);
            references.push(format!(
                "<w:{kind}Reference w:type=\"default\" r:id=\"{id}\"/>"
            ));
        }

        let resized = !page.same_size(&old);
        let mut xml = main.unwrap_or_else(|| doc.main.xml.clone());
        let main_section = doc.main_section().map(|at| &doc.sections[at]);
        let mut done: Vec<&str> = Vec::new();
        for (at, section) in doc.sections.iter().enumerate() {
            let raw = &doc.main.xml[section.range.clone()];
            let takes_size = resized && main_section.is_some_and(|main| main.same_page(section));
            // The sections after the first have its header and footer unless they say otherwise.
            let takes_references = at == 0 && !references.is_empty();
            if done.contains(&raw) || !(takes_size || takes_references) {
                continue;
            }
            done.push(raw);
            let mut props = Props::new("w:sectPr", SECTION_ORDER, Some(raw), &doc.main.scope)?;
            // What leads has no place in the order, so the size must find its own before.
            if takes_size {
                page.write_size(&mut props);
            }
            if takes_references {
                props.lead(&references);
            }
            xml = xml.replace(raw, &props.xml());
        }
        if doc.sections.is_empty() {
            let mut props = Props::new("w:sectPr", SECTION_ORDER, None, &doc.main.scope)?;
            page.write_size(&mut props);
            props.lead(&references);
            let end = xml.rfind("</").and_then(|root| xml[..root].rfind("</"));
            let end = end.ok_or_else(|| super::xml::BROKEN.to_owned())?;
            xml.insert_str(end, &props.xml());
        }
        Ok(Some(xml))
    }
}

impl NativeWordPage {
    fn write_size(&self, props: &mut Props) {
        let (width, height) = (twips(self.width_pt), twips(self.height_pt));
        let mut size = props.get("pgSz").unwrap_or("<w:pgSz/>").to_owned();
        size = super::write::set_attr(&size, "w:w", &width.to_string());
        size = super::write::set_attr(&size, "w:h", &height.to_string());
        let turned = if width > height {
            "landscape"
        } else {
            "portrait"
        };
        if width > height || size.contains("w:orient=") {
            size = super::write::set_attr(&size, "w:orient", turned);
        }
        props.set("pgSz", size);
        let mut margins = props
            .get("pgMar")
            .unwrap_or("<w:pgMar w:header=\"708\" w:footer=\"708\" w:gutter=\"0\"/>")
            .to_owned();
        for (name, value) in [
            ("w:top", self.margin_top),
            ("w:right", self.margin_right),
            ("w:bottom", self.margin_bottom),
            ("w:left", self.margin_left),
        ] {
            margins = super::write::set_attr(&margins, name, &twips(value).to_string());
        }
        props.set("pgMar", margins);
    }
}
