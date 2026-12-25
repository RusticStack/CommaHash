//! Opening a workbook: everything in the package is read once, checked, and either goes into the model
//! or is kept for the file that is saved later. Files are not trusted: whatever they claim, reading
//! ends with a workbook or with a sentence that says what is wrong.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;

use ironcalc_base::expressions::parser::static_analysis::add_implicit_intersection;
use ironcalc_base::expressions::parser::stringify::to_rc_format;
use ironcalc_base::expressions::parser::{Node, Parser, new_parser_english};
use ironcalc_base::expressions::token::Error;
use ironcalc_base::expressions::types::CellReferenceRC;
use ironcalc_base::types::{
    ArrayKind, BorderStyle, Cell, Col, Color, FormulaValue, Link, MergedCell, Row, SheetData,
    SheetState, SpillValue, Styles, Workbook, Worksheet,
};
use quick_xml::Reader;
use quick_xml::escape::{resolve_predefined_entity, unescape};
use quick_xml::events::{BytesStart, Event};

use super::chart::{self, Sizes};
use super::engine::{Engine, any_node, blank_model, has_mistake, nesting, to_i32, to_usize};
use super::extras::{Drawing, Extras, Name, Part, SheetExtra};
use super::input::{self, Conventions, Typed};
use super::package::{Package, Rel};
use super::refs::{self, Axis, Host, LAST_COL, LAST_ROW, Rect};
use super::tables::{self, Tables};
use super::value;
use super::xml::{self, Element, Node as XmlNode, local_name};

/// The most cells the merged blocks of a sheet may cover together with whole columns counted once.
const MAX_MERGED: usize = 200_000;
const MAX_ARRAY: i64 = 1_000_000;

/// What the opened file held that the model does not.
#[derive(Debug, Clone)]
pub(super) struct Original {
    pub(super) package: Package,
    pub(super) workbook_part: String,
    pub(super) workbook: Element,
    pub(super) rels: Vec<Rel>,
    pub(super) styles_part: String,
    pub(super) styles: Element,
    /// Shared strings with more than plain text, as they were.
    pub(super) rich: HashMap<i32, String>,
    /// Tabs that are no worksheets: their entries in the workbook and their relationships.
    pub(super) other_tabs: Vec<(Element, Rel)>,
    pub(super) has_macros: bool,
    /// What is dropped when the workbook is saved.
    pub(super) losses: BTreeSet<&'static str>,
    /// What is kept but not shown.
    pub(super) unseen: BTreeSet<&'static str>,
}

fn damaged() -> String {
    "the workbook is damaged".to_owned()
}

/// Reads a workbook from the bytes of an .xlsx or .xlsm file.
pub(super) fn open(bytes: &[u8]) -> Result<(Engine, Original), String> {
    let mut package = Package::read(bytes)?;
    package.make_transitional();
    let start = package.rels("");
    let workbook_part = match start.iter().find(|r| r.is("officeDocument")) {
        Some(rel) => rel.target.clone(),
        None => "xl/workbook.xml".to_owned(),
    };
    if workbook_part.ends_with(".bin") {
        return Err("workbooks in the .xlsb format cannot be opened".to_owned());
    }
    let not_workbook = || "this is not an Excel workbook".to_owned();
    let data = package.part(&workbook_part).ok_or_else(not_workbook)?;
    let workbook = xml::parse(data, true)?;
    if workbook.local() != "workbook" {
        return Err(not_workbook());
    }
    let rels = package.rels(&workbook_part);

    let mut losses = BTreeSet::new();
    let mut unseen = BTreeSet::new();
    let tabs = read_tabs(&package, &workbook, &rels)?;
    let (mut strings, rich) = read_strings(&package, &rels)?;
    let (styles_part, styles) = read_styles(&package, &rels)?;

    let mut shells = Vec::new();
    for tab in &tabs.sheets {
        let data = package.part(&tab.part).ok_or_else(damaged)?;
        shells.push(split_sheet(data)?);
    }
    let theme = rels.iter().find(|r| r.is("theme"));
    let theme = theme.and_then(|r| package.part(&r.target));
    let looks = read_looks(&styles, theme.map(|t| &t[..]), &shells)?;

    let mut extras = Extras::default();
    extras.names = Arc::new(read_names(&workbook, &tabs));
    let mut docs = BTreeMap::new();
    for rel in rels.iter().filter(|r| r.is("pivotCacheDefinition")) {
        keep_doc(&package, &rel.target, &mut docs);
    }

    // Tables come first: formulas of any sheet can name them.
    let mut sheet_rels = Vec::new();
    let mut tables = HashMap::new();
    for tab in &tabs.sheets {
        let rels = package.rels(&tab.part);
        for rel in rels.iter().filter(|r| r.is("table")) {
            keep_doc(&package, &rel.target, &mut docs);
            let table = docs.get(&rel.target);
            if let Some(table) = table.and_then(|d| super::engine::table_of(d, &tab.name)) {
                tables.insert(table.name.clone(), table);
            }
        }
        sheet_rels.push(rels);
    }
    let names: Vec<String> = tabs.sheets.iter().map(|t| t.name.clone()).collect();
    let mut formulas = FormulaReader {
        parser: new_parser_english(
            names,
            defined_names(&extras.names, &tabs, &tables),
            tables.clone(),
        ),
        named: extras.names.iter().map(|n| n.name.to_lowercase()).collect(),
        tables,
    };

    let mut charts = Vec::new();
    let mut worksheets = Vec::new();
    let formats = looks.styles.cell_xfs.len();
    for (((tab, (shell, cells)), rels), conditional) in tabs
        .sheets
        .iter()
        .zip(shells)
        .zip(sheet_rels)
        .zip(looks.conditional)
    {
        let mut extra = SheetExtra {
            part: Some(tab.part.clone()),
            root: shell.attrs.clone(),
            ..SheetExtra::default()
        };
        let mut sheet = Worksheet {
            dimension: "A1".to_owned(),
            cols: read_cols(&shell, &mut extra, formats),
            rows: Vec::new(),
            name: tab.name.clone(),
            sheet_data: SheetData::new(),
            shared_formulas: Vec::new(),
            sheet_id: tab.id,
            state: tab.state.clone(),
            color: tab_color(&shell),
            merged_cells: read_merged(&shell),
            comments: Vec::new(),
            frozen_rows: 0,
            frozen_columns: 0,
            show_grid_lines: true,
            conditional_formatting: conditional,
            links: read_links(&shell, &rels),
        };
        read_view(&shell, &mut sheet);
        read_defaults(&shell, &mut extra);
        let mut reader = CellReader {
            formulas: &mut formulas,
            strings: &mut strings,
            formats,
            sheet: &mut sheet,
            extra: &mut extra,
            losses: &mut losses,
            shared: HashMap::new(),
            known: HashMap::new(),
            lookup: HashMap::new(),
            arrays: Vec::new(),
            row: 0,
            col: 0,
        };
        reader.read(cells.text())?;
        read_parts(
            &package,
            shell,
            rels,
            &mut extra,
            &mut docs,
            &mut losses,
            &mut unseen,
        );
        charts.extend(take_charts(
            &package,
            &mut extra,
            &mut docs,
            &mut unseen,
            tab.id,
        ));
        worksheets.push(sheet);
        *extras.sheet_mut(tab.id) = extra;
    }
    extras.docs = Arc::new(docs);

    let date1904 = workbook
        .find("workbookPr")
        .and_then(|p| p.attr("date1904"))
        .is_some_and(|v| v == "1" || v == "true");
    if date1904 {
        for sheet in &mut worksheets {
            shift_dates(sheet, &looks.styles);
        }
    }
    let mut model = blank_model()?.workbook;
    model.shared_strings = strings;
    model.worksheets = worksheets;
    model.styles = looks.styles;
    model.theme = looks.theme;
    let rich_ids = rich.keys().copied().collect();
    let mut engine = Engine::new(model, extras, rich_ids)?;
    engine.origins.patterns = patterned_fills(&styles);
    engine.reserved = tabs
        .others
        .iter()
        .filter_map(|(e, _)| e.attr("name").map(str::to_owned))
        .collect();
    let used_ids = tabs.others.iter().filter_map(|(e, _)| e.attr("sheetId"));
    let used_ids = used_ids.filter_map(|id| id.parse::<u32>().ok());
    engine.next_id = used_ids
        .map(|id| id.saturating_add(1))
        .fold(engine.next_id, u32::max);
    place_charts(&mut engine, charts);

    // What the workbook itself points to.
    for rel in &rels {
        let kept = match rel.kind.rsplit('/').next().unwrap_or_default() {
            "externalLink" => "links to other workbooks",
            "pivotCacheDefinition" => "pivot tables",
            "slicerCache" | "timelineCache" => "slicers",
            "connections" => "data connections",
            "revisionHeaders" | "usernames" => {
                losses.insert("the history of a shared workbook");
                continue;
            }
            kind if kind.starts_with("rdRichValue") || kind == "richValueRel" => {
                losses.insert("pictures and data types inside cells");
                continue;
            }
            _ => continue,
        };
        unseen.insert(kept);
    }
    if !tabs.others.is_empty() {
        unseen.insert("chart sheets");
    }
    if workbook.find("customWorkbookViews").is_some() {
        losses.insert("custom views");
    }
    if start.iter().any(|r| r.kind.contains("digital-signature")) {
        losses.insert("the digital signature");
    }
    let has_macros = rels.iter().any(|r| r.is("vbaProject"));
    for tab in &tabs.sheets {
        // The cells are in the model now.
        package.remove(&tab.part);
    }
    for rel in rels
        .iter()
        .filter(|r| r.is("sharedStrings") || r.is("calcChain"))
    {
        package.remove(&rel.target);
    }
    let original = Original {
        package,
        workbook_part,
        workbook,
        rels,
        styles_part,
        styles,
        rich,
        other_tabs: tabs.others,
        has_macros,
        losses,
        unseen,
    };
    Ok((engine, original))
}

fn keep_doc(package: &Package, part: &str, docs: &mut BTreeMap<String, Arc<Element>>) {
    if let Some(root) = package.part(part).and_then(|d| xml::parse(d, false).ok()) {
        docs.insert(part.to_owned(), Arc::new(root));
    }
}

// --- The workbook part ----------------------------------------------------------------------

struct Tab {
    name: String,
    id: u32,
    state: SheetState,
    part: String,
}

struct Tabs {
    sheets: Vec<Tab>,
    others: Vec<(Element, Rel)>,
    /// The id of the worksheet at each position of the list, counting the other tabs.
    order: Vec<Option<u32>>,
}

fn read_tabs(package: &Package, workbook: &Element, rels: &[Rel]) -> Result<Tabs, String> {
    let mut tabs = Tabs {
        sheets: Vec::new(),
        others: Vec::new(),
        order: Vec::new(),
    };
    let list = workbook.find("sheets").ok_or_else(damaged)?;
    let mut ids = HashSet::new();
    let entries: Vec<&Element> = list.elements().filter(|e| e.local() == "sheet").collect();
    let claimed = |e: &Element| e.attr("sheetId").and_then(|id| id.parse::<u32>().ok());
    let mut next = entries.iter().filter_map(|e| claimed(e)).max().unwrap_or(0);
    for entry in entries {
        let rel = entry
            .attr_prefixed("id")
            .and_then(|id| rels.iter().find(|r| r.id == id));
        let rel = rel.ok_or_else(|| "a sheet of the workbook is missing".to_owned())?;
        if !rel.is("worksheet") {
            tabs.others.push((entry.clone(), rel.clone()));
            tabs.order.push(None);
            continue;
        }
        if !package.has(&rel.target) {
            return Err("a sheet of the workbook is missing".to_owned());
        }
        let mut id = claimed(entry).unwrap_or(0);
        if id == 0 || id == u32::MAX || !ids.insert(id) {
            next = next.saturating_add(1);
            id = next;
            ids.insert(id);
        }
        let name = entry.attr("name").unwrap_or_default().to_owned();
        let taken = |name: &str| {
            let mut sheets = tabs.sheets.iter();
            name.is_empty() || sheets.any(|t| refs::same_sheet(&t.name, name))
        };
        let name = if taken(&name) {
            format!("Sheet {id}")
        } else {
            name
        };
        tabs.sheets.push(Tab {
            name,
            id,
            state: match entry.attr("state") {
                Some("hidden") => SheetState::Hidden,
                Some("veryHidden") => SheetState::VeryHidden,
                _ => SheetState::Visible,
            },
            part: rel.target.clone(),
        });
        tabs.order.push(Some(id));
    }
    if tabs.sheets.is_empty() {
        return Err("the workbook has no sheet with cells".to_owned());
    }
    if tabs.sheets.iter().all(|t| t.state != SheetState::Visible) {
        tabs.sheets[0].state = SheetState::Visible;
    }
    Ok(tabs)
}

fn read_names(workbook: &Element, tabs: &Tabs) -> Vec<Name> {
    let Some(list) = workbook.find("definedNames") else {
        return Vec::new();
    };
    let read = |e: &Element| {
        let sheet = match e.attr("localSheetId") {
            Some(at) => Some((*tabs.order.get(at.parse::<usize>().ok()?)?)?),
            None => None,
        };
        let own = |name: &str| name == "name" || name == "localSheetId";
        Some(Name {
            name: e.attr("name")?.to_owned(),
            formula: e.text().trim().trim_start_matches('=').to_owned(),
            sheet,
            attrs: e.attrs.iter().filter(|(n, _)| !own(n)).cloned().collect(),
        })
    };
    list.elements().filter_map(read).collect()
}

fn defined_names(
    names: &[Name],
    tabs: &Tabs,
    tables: &Tables,
) -> Vec<(String, Option<u32>, String)> {
    let position = |id: u32| {
        let at = tabs.sheets.iter().position(|t| t.id == id)?;
        u32::try_from(at).ok()
    };
    names
        .iter()
        .filter_map(|n| {
            let formula = tables::flatten(&n.formula, tables)?;
            Some((n.name.clone(), n.sheet.and_then(position), formula))
        })
        .collect()
}

// --- Strings --------------------------------------------------------------------------------

/// Characters XML cannot hold are written as `_x000D_`.
fn unescape_text(text: &str) -> String {
    if !text.contains("_x") {
        return text.to_owned();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find("_x") {
        out.push_str(&rest[..at]);
        let code = rest
            .get(at + 2..at + 6)
            .filter(|_| rest.as_bytes().get(at + 6) == Some(&b'_'));
        let c = code
            .and_then(|c| u32::from_str_radix(c, 16).ok())
            .and_then(char::from_u32);
        match c {
            Some(c) => {
                out.push(c);
                rest = &rest[at + 7..];
            }
            None => {
                out.push_str("_x");
                rest = &rest[at + 2..];
            }
        }
    }
    out.push_str(rest);
    out.replace("\r\n", "\n")
}

type Strings = (Vec<String>, HashMap<i32, String>);

fn read_strings(package: &Package, rels: &[Rel]) -> Result<Strings, String> {
    let mut strings = Vec::new();
    let mut rich = HashMap::new();
    let part = rels.iter().find(|r| r.is("sharedStrings"));
    let Some(data) = part.and_then(|r| package.part(&r.target)) else {
        return Ok((strings, rich));
    };
    let data = std::str::from_utf8(data).map_err(|_| damaged())?;
    let mut reader = Reader::from_str(data);
    let mut text = String::new();
    let (mut in_text, mut phonetic, mut special) = (false, 0, false);
    let mut start = 0;
    loop {
        let before = usize::try_from(reader.buffer_position()).unwrap_or(0);
        match reader.read_event().map_err(|_| damaged())? {
            Event::Start(e) => match local_name(e.name().as_ref()) {
                "si" => {
                    text.clear();
                    special = false;
                    start = before;
                }
                "t" => in_text = phonetic == 0,
                "rPh" => {
                    phonetic += 1;
                    special = true;
                }
                "r" | "phoneticPr" => special = true,
                _ => {}
            },
            Event::Empty(e) => match local_name(e.name().as_ref()) {
                "si" => strings.push(String::new()),
                "phoneticPr" => special = true,
                _ => {}
            },
            Event::End(e) => match local_name(e.name().as_ref()) {
                "si" => {
                    if special {
                        let end = usize::try_from(reader.buffer_position()).unwrap_or(0);
                        let mut raw = data.get(start..end).unwrap_or_default().to_owned();
                        if e.name().as_ref() != "si" {
                            // The saved list has no prefixes.
                            let item = xml::parse(raw.as_bytes(), true)?;
                            raw.clear();
                            item.write(&mut raw);
                        }
                        rich.insert(to_i32(strings.len()), raw);
                    }
                    strings.push(unescape_text(&text));
                }
                "t" => in_text = false,
                "rPh" => phonetic -= 1,
                _ => {}
            },
            event => {
                if in_text {
                    push_text(&mut text, &event)?;
                }
                if matches!(event, Event::Eof) {
                    return Ok((strings, rich));
                }
            }
        }
    }
}

/// Appends what a text event stands for.
fn push_text(out: &mut String, event: &Event<'_>) -> Result<(), String> {
    match event {
        Event::Text(text) => out.push_str(text),
        Event::CData(text) => out.push_str(text),
        Event::GeneralRef(reference) => {
            match reference.resolve_char_ref().map_err(|_| damaged())? {
                Some(c) => out.push(c),
                None => {
                    let known = resolve_predefined_entity(reference);
                    out.push_str(known.ok_or_else(damaged)?);
                }
            }
        }
        Event::DocType(_) => return Err(damaged()),
        _ => {}
    }
    Ok(())
}

// --- Looks ----------------------------------------------------------------------------------

/// The part with the styles of a workbook that has none.
const PLAIN_STYLES: &str =
    "<styleSheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\"/>";

/// The styles of a new workbook.
pub(super) fn plain_styles() -> Result<Element, String> {
    let mut styles = xml::parse(PLAIN_STYLES.as_bytes(), true)?;
    mend_styles(&mut styles);
    Ok(styles)
}

/// Reads the styles and mends what would make readers fail: missing lists and numbers that point
/// past the end of one.
fn read_styles(package: &Package, rels: &[Rel]) -> Result<(String, Element), String> {
    let part = rels.iter().find(|r| r.is("styles"));
    let data = part.and_then(|r| package.part(&r.target));
    let name = part.map_or("xl/styles.xml", |r| r.target.as_str());
    let mut styles = match data {
        Some(data) => xml::parse(data, true)?,
        None => xml::parse(PLAIN_STYLES.as_bytes(), true)?,
    };
    mend_styles(&mut styles);
    Ok((name.to_owned(), styles))
}

/// The order of the parts of a style sheet.
const STYLE_PARTS: [&str; 11] = [
    "numFmts",
    "fonts",
    "fills",
    "borders",
    "cellStyleXfs",
    "cellXfs",
    "cellStyles",
    "dxfs",
    "tableStyles",
    "colors",
    "extLst",
];

/// The list of a style sheet with this name, added in its place if it is missing.
pub(super) fn style_list<'a>(styles: &'a mut Element, name: &str) -> &'a mut Element {
    let rank = |name: &str| STYLE_PARTS.iter().position(|p| *p == name).unwrap_or(99);
    let at = styles
        .children
        .iter()
        .position(|n| matches!(n, XmlNode::Element(e) if e.local() == name));
    let at = at.unwrap_or_else(|| {
        let later = styles
            .children
            .iter()
            .position(|n| matches!(n, XmlNode::Element(e) if rank(e.local()) > rank(name)));
        let at = later.unwrap_or(styles.children.len());
        let list = XmlNode::Element(Element::new(name));
        styles.children.insert(at, list);
        at
    });
    match &mut styles.children[at] {
        XmlNode::Element(e) => e,
        XmlNode::Text(_) => unreachable!("the position is that of an element"),
    }
}

fn mend_styles(styles: &mut Element) {
    styles.children.retain(|n| matches!(n, XmlNode::Element(_)));
    let val = |name: &str, value: &str| Element::new(name).with("val", value);
    let font = || {
        Element::new("font")
            .child(val("sz", "11"))
            .child(val("name", "Calibri"))
            .child(val("family", "2"))
    };
    let fill = |kind: &str| {
        Element::new("fill").child(Element::new("patternFill").with("patternType", kind))
    };
    let border = || {
        ["left", "right", "top", "bottom", "diagonal"]
            .iter()
            .fold(Element::new("border"), |b, side| {
                b.child(Element::new(side))
            })
    };
    let xf = || {
        let ids = ["numFmtId", "fontId", "fillId", "borderId"];
        ids.iter().fold(Element::new("xf"), |x, id| x.with(id, 0))
    };
    let style = Element::new("cellStyle")
        .with("name", "Normal")
        .with("xfId", 0)
        .with("builtinId", 0);
    let mut counts = HashMap::new();
    for (list, item, usual) in [
        ("fonts", "font", vec![font()]),
        ("fills", "fill", vec![fill("none"), fill("gray125")]),
        ("borders", "border", vec![border()]),
        ("cellStyleXfs", "xf", vec![xf()]),
        ("cellXfs", "xf", vec![xf().with("xfId", 0)]),
        ("cellStyles", "cellStyle", vec![style]),
    ] {
        let list_element = style_list(styles, list);
        list_element
            .children
            .retain(|n| matches!(n, XmlNode::Element(e) if e.local() == item));
        let have = list_element.children.len();
        let missing = usual.into_iter().skip(have);
        list_element.children.extend(missing.map(XmlNode::Element));
        let count = list_element.children.len();
        list_element.set("count", count);
        counts.insert(list, count);
    }
    for (list, ids) in [
        ("cellStyleXfs", &["fontId", "fillId", "borderId"][..]),
        ("cellXfs", &["fontId", "fillId", "borderId", "xfId"][..]),
        ("cellStyles", &["xfId"][..]),
    ] {
        for xf in style_list(styles, list).elements_mut() {
            for id in ids {
                let of = match *id {
                    "fontId" => "fonts",
                    "fillId" => "fills",
                    "borderId" => "borders",
                    _ => "cellStyleXfs",
                };
                let Some(value) = xf.attr(id) else {
                    continue;
                };
                let good = value.parse::<usize>().is_ok_and(|v| v < counts[of]);
                if !good {
                    xf.set(id, 0);
                }
            }
            let format = xf.attr("numFmtId").map(|id| id.parse::<u16>().is_ok());
            if format == Some(false) {
                xf.set("numFmtId", 0);
            }
        }
    }
}

struct Looks {
    styles: Styles,
    theme: ironcalc_base::types::Theme,
    conditional: Vec<Vec<ironcalc_base::cf_types::ConditionalFormatting>>,
}

/// Has IronCalc read the styles, the theme and the conditional formats, from a small workbook made
/// of nothing else.
fn read_looks(styles: &Element, theme: Option<&[u8]>, shells: &[Shell]) -> Result<Looks, String> {
    let count = shells.len();
    let read = |with_rules: bool| -> Option<Workbook> {
        let bytes = looks_package(styles, theme, shells, with_rules).ok()?;
        let read = || ironcalc::import::load_from_xlsx_bytes(&bytes, "x", "en", "UTC");
        catch_unwind(AssertUnwindSafe(read)).ok()?.ok()
    };
    let workbook = read(true).or_else(|| read(false));
    let workbook = workbook.ok_or_else(|| "the styles of the workbook are damaged".to_owned())?;
    let mut conditional: Vec<_> = workbook
        .worksheets
        .into_iter()
        .map(|s| s.conditional_formatting)
        .collect();
    conditional.resize_with(count, Vec::new);
    for (list, name) in [
        (workbook.styles.fonts.len(), "fonts"),
        (workbook.styles.fills.len(), "fills"),
        (workbook.styles.borders.len(), "borders"),
        (workbook.styles.cell_xfs.len(), "cellXfs"),
    ] {
        // Everything new is counted from here, so the two lists have to agree.
        if styles.find(name).map(|l| l.elements().count()) != Some(list) {
            return Err("the styles of the workbook are damaged".to_owned());
        }
    }
    let mut looks = workbook.styles;
    correct_looks(&mut looks, styles);
    Ok(Looks {
        styles: looks,
        theme: workbook.theme,
        conditional,
    })
}

/// Puts right what IronCalc misreads: sizes with decimals, properties that are turned off, and kinds
/// of lines it takes for thin ones.
fn correct_looks(looks: &mut Styles, styles: &Element) {
    let list = |name: &str| styles.find(name).into_iter().flat_map(Element::elements);
    for (font, e) in looks.fonts.iter_mut().zip(list("fonts")) {
        let on = |name: &str| {
            let property = e.find(name);
            property.is_some_and(|p| !matches!(p.attr("val"), Some("0" | "false" | "none")))
        };
        (font.b, font.i) = (on("b"), on("i"));
        (font.u, font.strike) = (on("u"), on("strike"));
        let size = e.find("sz").and_then(|e| number::<f64>(e, "val"));
        if let Some(size) = size.filter(|s| (1.0..=409.0).contains(s)) {
            font.sz = format!("{}", size.round()).parse().unwrap_or(font.sz);
        }
    }
    for (border, e) in looks.borders.iter_mut().zip(list("borders")) {
        for (name, side) in [
            ("left", &mut border.left),
            ("right", &mut border.right),
            ("top", &mut border.top),
            ("bottom", &mut border.bottom),
        ] {
            let style = match e.find(name).and_then(|e| e.attr("style")) {
                Some("none") => {
                    *side = None;
                    continue;
                }
                Some("dotted" | "hair") => BorderStyle::Dotted,
                Some("dashed" | "mediumDashed") => BorderStyle::MediumDashed,
                Some("dashDot" | "mediumDashDot") => BorderStyle::MediumDashDot,
                Some("dashDotDot" | "mediumDashDotDot") => BorderStyle::MediumDashDotDot,
                Some("slantDashDot") => BorderStyle::SlantDashDot,
                _ => continue,
            };
            if let Some(line) = side {
                line.style = style;
            }
        }
    }
}

/// The fills that are more than one color.
fn patterned_fills(styles: &Element) -> HashSet<i32> {
    let fills = styles.find("fills").into_iter().flat_map(Element::elements);
    let plain = |fill: &Element| {
        let pattern = fill.find("patternFill").and_then(|p| p.attr("patternType"));
        matches!(pattern, None | Some("none" | "solid"))
    };
    let patterned = (0..).zip(fills).filter(|(_, fill)| !plain(fill));
    patterned.map(|(i, _)| i).collect()
}

const MAIN_NS: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const RELS_NS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

fn looks_package(
    styles: &Element,
    theme: Option<&[u8]>,
    shells: &[Shell],
    with_rules: bool,
) -> Result<Vec<u8>, String> {
    use super::package::Rels;
    let mut package = Package::default();
    let mut rels = Rels::default();
    let mut list = Element::new("sheets");
    for (at, (shell, _)) in shells.iter().enumerate() {
        let part = format!("xl/worksheets/sheet{}.xml", at + 1);
        let mut sheet = Element::new("worksheet");
        sheet.attrs.clone_from(&shell.attrs);
        sheet = sheet.child(Element::new("sheetData"));
        if with_rules {
            let rules = shell.elements().filter(|e| {
                e.local() == "conditionalFormatting"
                    || e.local() == "extLst" && e.any(&|e| e.local() == "conditionalFormattings")
            });
            for rule in rules {
                sheet = sheet.child(rule.clone());
            }
        }
        package.put(&part, sheet.to_part(), None);
        let id = rels.add("worksheet", &format!("worksheets/sheet{}.xml", at + 1));
        list = list.child(
            Element::new("sheet")
                .with("name", format!("S{}", at + 1))
                .with("sheetId", at + 1)
                .with("r:id", id),
        );
    }
    let workbook = Element::new("workbook")
        .with("xmlns", MAIN_NS)
        .with("xmlns:r", RELS_NS)
        .child(list);
    package.put("xl/workbook.xml", workbook.to_part(), None);
    package.put("xl/styles.xml", styles.to_part(), None);
    rels.add("styles", "styles.xml");
    if let Some(theme) = theme {
        package.put("xl/theme/theme1.xml", theme.to_vec(), None);
        rels.add("theme", "theme/theme1.xml");
    }
    let empty = "<sst xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\"/>";
    package.put("xl/sharedStrings.xml", empty.as_bytes().to_vec(), None);
    rels.add("sharedStrings", "sharedStrings.xml");
    package.put_rels_relative("xl/workbook.xml", &rels.list);
    package.write_stored()
}

// --- Sheets ---------------------------------------------------------------------------------

/// A sheet without its cells, and the text of its cells.
type Shell = (Element, CellText);

struct CellText(Arc<[u8]>, std::ops::Range<usize>);

impl CellText {
    fn text(&self) -> &str {
        std::str::from_utf8(&self.0[self.1.clone()]).unwrap_or_default()
    }
}

/// Cuts the cells out of a sheet: they are read one by one, the rest as a tree.
fn split_sheet(data: &Arc<[u8]>) -> Result<Shell, String> {
    let text = std::str::from_utf8(data).map_err(|_| damaged())?;
    let mut start = None;
    let mut from = 0;
    while let Some(at) = text[from..].find("sheetData") {
        let at = from + at;
        from = at + 9;
        let next = text.as_bytes().get(from);
        if !matches!(next, Some(b'>' | b'/' | b' ' | b'\r' | b'\n' | b'\t')) {
            continue;
        }
        let open = text[..at].rfind('<').ok_or_else(damaged)?;
        let prefix = &text[open + 1..at];
        if prefix.is_empty() || prefix.ends_with(':') && !prefix.contains('/') {
            start = Some((open, prefix.to_owned()));
            break;
        }
    }
    let Some((open, prefix)) = start else {
        let shell = xml::parse(data, true)?;
        return Ok((shell, CellText(Arc::clone(data), 0..0)));
    };
    let inside = open + text[open..].find('>').ok_or_else(damaged)? + 1;
    let empty = text[..inside].ends_with("/>");
    let (end, after) = if empty {
        (inside, inside)
    } else {
        let close = format!("</{prefix}sheetData");
        let end = text.rfind(&close).ok_or_else(damaged)?;
        let after = end + text[end..].find('>').ok_or_else(damaged)? + 1;
        (end, after)
    };
    if end < inside {
        return Err(damaged());
    }
    let shell = [&text[..open], &text[after..]].concat();
    let shell = xml::parse(shell.as_bytes(), true)?;
    if shell.local() != "worksheet" {
        return Err(damaged());
    }
    Ok((shell, CellText(Arc::clone(data), inside..end)))
}

fn number<T: std::str::FromStr>(e: &Element, name: &str) -> Option<T> {
    e.attr(name)?.trim().parse().ok()
}

fn truth(e: &Element, name: &str, usual: bool) -> bool {
    e.attr(name).map_or(usual, |v| v == "1" || v == "true")
}

fn read_cols(shell: &Element, extra: &mut SheetExtra, formats: usize) -> Vec<Col> {
    let mut cols: Vec<Col> = Vec::new();
    let Some(list) = shell.find("cols") else {
        return cols;
    };
    for e in list.elements() {
        let (Some(min), Some(max)) = (number::<i32>(e, "min"), number::<i32>(e, "max")) else {
            continue;
        };
        let max = max.min(LAST_COL);
        // Stretches come in order and do not overlap.
        if min < 1 || min > max || cols.last().is_some_and(|c| c.max >= min) {
            continue;
        }
        let width = number::<f64>(e, "width").filter(|w| (0.0..=255.0).contains(w));
        let style = number::<i32>(e, "style").filter(|s| *s > 0 && to_usize(*s) < formats);
        cols.push(Col {
            min,
            max,
            width: width.unwrap_or(super::ops::DEFAULT_WIDTH),
            custom_width: width.is_some_and(|w| w > 0.0),
            hidden: truth(e, "hidden", false) || width == Some(0.0),
            style,
        });
        let level = number::<u8>(e, "outlineLevel").unwrap_or(0).min(7);
        let closed = truth(e, "collapsed", false);
        if level > 0 || closed {
            extra.col_groups.push((min, max, level, closed));
        }
    }
    cols
}

fn tab_color(shell: &Element) -> Color {
    let color = shell.path(&["sheetPr", "tabColor"]);
    let Some(color) = color else {
        return Color::None;
    };
    if let Some(rgb) = color.attr("rgb") {
        let digits = rgb.get(rgb.len().saturating_sub(6)..).unwrap_or_default();
        return Color::from_rgb(&format!("#{digits}")).unwrap_or_default();
    }
    match number::<i32>(color, "theme") {
        Some(theme @ 0..=11) => {
            let tint = number::<f64>(color, "tint").unwrap_or(0.0).clamp(-1.0, 1.0);
            Color::Theme(theme, tint)
        }
        _ => Color::None,
    }
}

fn read_merged(shell: &Element) -> Vec<MergedCell> {
    let mut merged: Vec<MergedCell> = Vec::new();
    let Some(list) = shell.find("mergeCells") else {
        return merged;
    };
    for e in list.elements().take(MAX_MERGED) {
        let Some(rect) = e.attr("ref").and_then(refs::parse_range) else {
            continue;
        };
        if rect.count() > 1 {
            merged.push(MergedCell {
                row: rect.r1,
                column: rect.c1,
                width: rect.cols(),
                height: rect.rows(),
            });
        }
    }
    // Overlapping blocks make Excel repair the file; the first one wins.
    merged.sort_by_key(|m| (m.row, m.column));
    let mut open: Vec<Rect> = Vec::new();
    merged.retain(|m| {
        let rect = super::ops::rect_of(m);
        open.retain(|o| o.r2 >= rect.r1);
        let free = !open.iter().any(|o| o.meets(&rect));
        if free {
            open.push(rect);
        }
        free
    });
    merged
}

fn read_links(shell: &Element, rels: &[Rel]) -> HashMap<(i32, i32), Link> {
    let mut links = HashMap::new();
    let Some(list) = shell.find("hyperlinks") else {
        return links;
    };
    for e in list.elements() {
        let Some(rect) = e.attr("ref").and_then(refs::parse_range) else {
            continue;
        };
        let tooltip = e.attr("tooltip").map(str::to_owned);
        let location = e.attr("location");
        let rel = e
            .attr_prefixed("id")
            .and_then(|id| rels.iter().find(|r| r.id == id));
        let link = match (rel, location) {
            (Some(rel), location) => Link::External {
                target: match location {
                    Some(location) => format!("{}#{location}", rel.target),
                    None => rel.target.clone(),
                },
                tooltip,
            },
            (None, Some(location)) => Link::Internal {
                location: location.to_owned(),
                tooltip,
            },
            (None, None) => continue,
        };
        // A link on a block belongs to every cell of it.
        let block = if rect.count() > 10_000 {
            Rect::cell(rect.r1, rect.c1)
        } else {
            rect
        };
        for row in block.r1..=block.r2 {
            for col in block.c1..=block.c2 {
                links.insert((row, col), link.clone());
            }
        }
    }
    links
}

fn read_view(shell: &Element, sheet: &mut Worksheet) {
    let Some(view) = shell.path(&["sheetViews", "sheetView"]) else {
        return;
    };
    sheet.show_grid_lines = truth(view, "showGridLines", true);
    let Some(pane) = view.find("pane") else {
        return;
    };
    if matches!(pane.attr("state"), Some("frozen" | "frozenSplit")) {
        let split = |name: &str, last: i32| {
            let lines = number::<f64>(pane, name).unwrap_or(0.0);
            let lines = lines.clamp(0.0, f64::from(last - 1)).floor();
            format!("{lines}").parse::<i32>().unwrap_or(0)
        };
        sheet.frozen_rows = split("ySplit", LAST_ROW);
        sheet.frozen_columns = split("xSplit", LAST_COL);
    }
}

fn read_defaults(shell: &Element, extra: &mut SheetExtra) {
    let Some(format) = shell.find("sheetFormatPr") else {
        return;
    };
    let size =
        |name: &str, most: f64| number::<f64>(format, name).filter(|s| *s > 0.0 && *s <= most);
    let base = size("baseColWidth", 255.0).map(|chars| chars + 5.0 / 7.0);
    extra.default_width = size("defaultColWidth", 255.0).or(base.filter(|b| *b != 8.0 + 5.0 / 7.0));
    extra.default_height = size("defaultRowHeight", 409.5);
}

/// Sorts the other elements and parts of a sheet into those that are read and those that are kept.
fn read_parts(
    package: &Package,
    shell: Element,
    rels: Vec<Rel>,
    extra: &mut SheetExtra,
    docs: &mut BTreeMap<String, Arc<Element>>,
    losses: &mut BTreeSet<&'static str>,
    unseen: &mut BTreeSet<&'static str>,
) {
    let mut drawing = None;
    for node in shell.children {
        let XmlNode::Element(e) = node else {
            continue;
        };
        match e.local() {
            "dimension" | "cols" | "sheetData" | "mergeCells" | "hyperlinks" | "tableParts" => {}
            "drawing" => drawing = e.attr_prefixed("id").map(str::to_owned),
            "customSheetViews" => drop(losses.insert("custom views")),
            "smartTags" => drop(losses.insert("smart tags")),
            _ => {
                // These two can be in a choice between versions.
                for (name, what) in [
                    ("controls", "form controls"),
                    ("oleObjects", "embedded objects"),
                ] {
                    if e.any(&|e| e.local() == name) {
                        unseen.insert(what);
                    }
                }
                match e.local() {
                    "dataValidations" => drop(unseen.insert("data validation")),
                    "autoFilter" => drop(unseen.insert("filters")),
                    "sheetProtection" if matches!(e.attr("sheet"), Some("1" | "true")) => {
                        unseen.insert("sheet protection");
                    }
                    "extLst" => {
                        if e.any(&|e| e.local() == "sparklineGroup") {
                            unseen.insert("sparklines");
                        }
                        if e.any(&|e| e.local() == "dataValidations") {
                            unseen.insert("data validation");
                        }
                    }
                    _ => {}
                }
                extra.kept.push(e);
            }
        }
    }
    let shapes = extra.kept.iter().find(|e| e.local() == "legacyDrawing");
    let shapes = shapes
        .and_then(|e| e.attr_prefixed("id"))
        .map(str::to_owned);
    let part = |name: &str| -> Option<Part> {
        let root = xml::parse(package.part(name)?, false).ok()?;
        Some(Part {
            name: name.to_owned(),
            root,
        })
    };
    for rel in rels {
        match rel.kind.rsplit('/').next().unwrap_or_default() {
            "hyperlink" => continue,
            "drawing" => {
                if drawing.as_deref() == Some(rel.id.as_str())
                    && let Some(part) = part(&rel.target)
                {
                    extra.drawing = Some(Drawing {
                        rels: package.rels(&rel.target),
                        part,
                    });
                }
                continue;
            }
            "comments" => {
                extra.comments = part(&rel.target);
                unseen.insert("comments");
            }
            "threadedComment" => extra.threads = part(&rel.target),
            "vmlDrawing" if shapes.as_deref() == Some(rel.id.as_str()) => {
                extra.vml = part(&rel.target).or_else(|| {
                    // Excel does not close the line breaks in the texts of these shapes.
                    let text = std::str::from_utf8(package.part(&rel.target)?).ok()?;
                    let text = text.replace("<br>", "<br/>");
                    Some(Part {
                        name: rel.target.clone(),
                        root: xml::parse(text.as_bytes(), false).ok()?,
                    })
                });
            }
            "pivotTable" => keep_doc(package, &rel.target, docs),
            "table" => drop(unseen.insert("the look and filters of tables")),
            _ => {}
        }
        extra.rels.push(rel);
    }
}

/// Takes the charts that can be edited out of the drawing of a sheet. Their places are not known in
/// pixels yet.
fn take_charts(
    package: &Package,
    extra: &mut SheetExtra,
    docs: &mut BTreeMap<String, Arc<Element>>,
    unseen: &mut BTreeSet<&'static str>,
    sheet: u32,
) -> Vec<chart::Chart> {
    let mut found = Vec::new();
    let Some(drawing) = &mut extra.drawing else {
        return found;
    };
    let rels = drawing.rels.clone();
    let anchors = std::mem::take(&mut drawing.part.root.children);
    for node in anchors {
        let XmlNode::Element(anchor) = node else {
            continue;
        };
        if !anchor.any(&|e| e.local() == "graphicFrame") {
            if anchor.any(&|e| e.local() == "pic") {
                unseen.insert("pictures");
            } else if anchor.any(&|e| matches!(e.local(), "sp" | "cxnSp" | "grpSp")) {
                unseen.insert("shapes and text boxes");
            }
            drawing.part.root.children.push(XmlNode::Element(anchor));
            continue;
        }
        let direct = matches!(anchor.local(), "twoCellAnchor" | "oneCellAnchor")
            && anchor.find("graphicFrame").is_some();
        let mut ids = Vec::new();
        anchor.walk(&mut |e| {
            if e.local() == "chart"
                && let Some(id) = e.attr_prefixed("id")
            {
                ids.push(id.to_owned());
            }
        });
        let parts: Vec<&Rel> = rels.iter().filter(|r| ids.contains(&r.id)).collect();
        let xml = match parts[..] {
            [rel] if rel.is("chart") => {
                let data = package.part(&rel.target);
                data.and_then(|d| xml::parse(d, false).ok())
            }
            _ => None,
        };
        let read = xml.as_ref().filter(|_| direct).and_then(chart::read);
        if let (Some(mut chart), Some(xml), [rel]) = (read, xml, &parts[..]) {
            chart.sheet = sheet;
            chart.source = Some(Arc::new(chart::Source {
                part: rel.target.clone(),
                xml,
                frame: anchor,
                rels: package.rels(&rel.target),
            }));
            drawing.rels.retain(|r| r.id != rel.id);
            found.push(chart);
            continue;
        }
        unseen.insert("charts of a kind that is not drawn here");
        for rel in parts {
            keep_doc(package, &rel.target, docs);
        }
        drawing.part.root.children.push(XmlNode::Element(anchor));
    }
    found
}

fn place_charts(engine: &mut Engine, found: Vec<chart::Chart>) {
    let mut charts = Vec::new();
    for mut chart in found {
        let Ok(index) = engine.index_of(chart.sheet) else {
            continue;
        };
        let cols = Sizes::of(engine, index, Axis::Col);
        let rows = Sizes::of(engine, index, Axis::Row);
        let frame = chart.source.as_ref().map(|s| &s.frame);
        if let Some((at, offset, size)) = frame.and_then(|f| chart::read_anchor(f, &cols, &rows)) {
            (chart.at, chart.offset, chart.size) = (at, offset, size);
        }
        chart.id = engine.free_chart_id();
        charts.push(Arc::new(chart));
    }
    engine.extras.charts = Arc::new(charts);
}

/// Dates of old Mac workbooks count from 1904.
fn shift_dates(sheet: &mut Worksheet, styles: &Styles) {
    let mut dates = HashMap::new();
    let mut moved = Vec::new();
    for (row, col, cell) in sheet.sheet_data.cells() {
        let Cell::NumberCell { v, s } = &*cell else {
            continue;
        };
        let is_date = dates.entry(*s).or_insert_with(|| {
            let format = super::style::style_of(styles, *s).num_fmt;
            value::is_moment(&format) && format.contains(['y', 'd', 'Y', 'D'])
        });
        if *is_date {
            moved.push((row, col, v + 1462.0, *s));
        }
    }
    for (row, col, v, s) in moved {
        sheet
            .sheet_data
            .set_cell(row, col, Cell::NumberCell { v, s });
    }
}

// --- Cells ----------------------------------------------------------------------------------

pub(super) struct FormulaReader {
    parser: Parser<'static>,
    tables: Tables,
    /// Defined names in lower case: a name can be a function.
    named: HashSet<String>,
}

impl FormulaReader {
    /// A reader for formulas of the workbook as it is now.
    pub(super) fn of(engine: &Engine) -> Self {
        let workbook = &engine.model.workbook;
        let names = workbook.worksheets.iter().map(|s| s.name.clone());
        let position = |id: u32| {
            let at = workbook.worksheets.iter().position(|s| s.sheet_id == id)?;
            u32::try_from(at).ok()
        };
        let defined = workbook.defined_names.iter();
        let defined = defined.map(|n| {
            let sheet = n.sheet_id.and_then(position);
            (n.name.clone(), sheet, n.formula.clone())
        });
        let tables = workbook.tables.clone();
        let named = workbook.defined_names.iter().map(|n| n.name.to_lowercase());
        Self {
            parser: new_parser_english(names.collect(), defined.collect(), tables.clone()),
            tables,
            named: named.collect(),
        }
    }

    /// A formula of this workbook, read with its names as they are.
    pub(super) fn node(&mut self, formula: &str, sheet: &str, row: i32, col: i32) -> Option<Node> {
        let context = CellReferenceRC {
            sheet: sheet.to_owned(),
            row,
            column: col,
        };
        let parser = &mut self.parser;
        let parse = AssertUnwindSafe(|| parser.parse(formula, &context));
        catch_unwind(parse).ok()
    }

    /// The stored form of a formula of the file, or `None` if it cannot be calculated here.
    pub(super) fn read(
        &mut self,
        formula: &str,
        sheet: &str,
        row: i32,
        col: i32,
        array: bool,
    ) -> Option<String> {
        if formula.len() > 32_768 || nesting(formula) > 64 {
            return None;
        }
        if refs::find_refs(formula).iter().any(|r| r.foreign) {
            return None;
        }
        let host = Host { sheet, row, col };
        let formula = &*tables::prepare(formula, &self.tables, host).ok()?;
        let context = CellReferenceRC {
            sheet: sheet.to_owned(),
            row,
            column: col,
        };
        let parser = &mut self.parser;
        let parse = AssertUnwindSafe(|| parser.parse(formula, &context));
        let mut node = catch_unwind(parse).ok()?;
        if has_mistake(&node) {
            return None;
        }
        // Functions with names of their own come from LET, LAMBDA and defined names.
        let upper = formula.to_uppercase();
        let own = upper.contains("LET(") || upper.contains("LAMBDA(");
        let unknown = |n: &Node| match n {
            Node::NamedFunctionKind { name, .. } => {
                !own && !self.named.contains(&name.to_lowercase())
            }
            _ => false,
        };
        if any_node(&node, &unknown) {
            return None;
        }
        if !array {
            add_implicit_intersection(&mut node, true);
        }
        Some(tables::keep_names(to_rc_format(&node), formula))
    }
}

struct Array {
    rect: Rect,
    dynamic: bool,
}

struct CellReader<'a> {
    formulas: &'a mut FormulaReader,
    strings: &'a mut Vec<String>,
    formats: usize,
    sheet: &'a mut Worksheet,
    extra: &'a mut SheetExtra,
    losses: &'a mut BTreeSet<&'static str>,
    /// Formulas that several cells share: the text and the cell it is written for.
    shared: HashMap<u32, (String, i32, i32)>,
    /// What became of a formula that was read before, by its stored form.
    known: HashMap<String, Option<i32>>,
    lookup: HashMap<String, i32>,
    arrays: Vec<Array>,
    row: i32,
    col: i32,
}

/// The parts of a cell element.
#[derive(Default)]
struct RawCell {
    look: i32,
    kind: String,
    dynamic: bool,
    value: String,
    has_value: bool,
    formula: String,
    formula_kind: String,
    formula_ref: Option<Rect>,
    shared: Option<u32>,
    has_formula: bool,
}

impl RawCell {
    fn clear(&mut self) {
        self.look = 0;
        self.kind.clear();
        self.dynamic = false;
        self.value.clear();
        self.has_value = false;
        self.formula.clear();
        self.formula_kind.clear();
        self.formula_ref = None;
        self.shared = None;
        self.has_formula = false;
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Inside {
    Nothing,
    Value,
    Formula,
    Text,
}

impl CellReader<'_> {
    fn read(&mut self, text: &str) -> Result<(), String> {
        let mut reader = Reader::from_str(text);
        let mut raw = RawCell::default();
        let mut line: Vec<(i32, Cell)> = Vec::new();
        let mut inside = Inside::Nothing;
        let mut phonetic = false;
        loop {
            match reader.read_event().map_err(|_| damaged())? {
                Event::Start(e) => match local_name(e.name().as_ref()) {
                    "row" => self.start_row(&e)?,
                    "c" => {
                        raw.clear();
                        self.start_cell(&e, &mut raw)?;
                    }
                    "f" => {
                        read_formula(&e, &mut raw)?;
                        inside = Inside::Formula;
                    }
                    "v" => {
                        raw.has_value = true;
                        inside = Inside::Value;
                    }
                    "rPh" => phonetic = true,
                    "t" if !phonetic => {
                        raw.has_value = true;
                        inside = Inside::Text;
                    }
                    _ => {}
                },
                Event::Empty(e) => match local_name(e.name().as_ref()) {
                    "row" => self.start_row(&e)?,
                    "c" => {
                        raw.clear();
                        self.start_cell(&e, &mut raw)?;
                        self.end_cell(&mut raw, &mut line)?;
                    }
                    "f" => read_formula(&e, &mut raw)?,
                    _ => {}
                },
                Event::End(e) => match local_name(e.name().as_ref()) {
                    "row" => self.end_row(&mut line),
                    "c" => self.end_cell(&mut raw, &mut line)?,
                    "f" | "v" | "t" => inside = Inside::Nothing,
                    "rPh" => phonetic = false,
                    _ => {}
                },
                Event::Eof => break,
                event => match inside {
                    Inside::Nothing => {}
                    Inside::Value | Inside::Text => push_text(&mut raw.value, &event)?,
                    Inside::Formula => push_text(&mut raw.formula, &event)?,
                },
            }
        }
        self.end_row(&mut line);
        Ok(())
    }

    fn start_row(&mut self, e: &BytesStart<'_>) -> Result<(), String> {
        let mut row = self.row + 1;
        let mut entry = Row {
            r: 0,
            height: self
                .extra
                .default_height
                .unwrap_or(super::ops::DEFAULT_HEIGHT),
            custom_format: false,
            custom_height: false,
            s: 0,
            hidden: false,
        };
        let (mut level, mut closed) = (0u8, false);
        for attribute in e.attributes() {
            let attribute = attribute.map_err(|_| damaged())?;
            let value = attribute.value.trim();
            let on = value == "1" || value == "true";
            match attribute.key.as_ref() {
                "r" => row = value.parse().map_err(|_| damaged())?,
                "ht" => {
                    if let Ok(height) = value.parse::<f64>()
                        && (0.0..=409.5).contains(&height)
                    {
                        entry.height = height;
                    }
                }
                "customHeight" => entry.custom_height = on,
                "customFormat" => entry.custom_format = on,
                "hidden" => entry.hidden = on,
                "s" => entry.s = self.look(value),
                "outlineLevel" => level = value.parse().unwrap_or(0).min(7),
                "collapsed" => closed = on,
                _ => {}
            }
        }
        if !(1..=LAST_ROW).contains(&row) {
            return Err("a sheet has more rows than Excel allows".to_owned());
        }
        self.row = row;
        self.col = 0;
        self.arrays.retain(|a| a.rect.r2 >= row);
        entry.r = row;
        // A height that was worked out from the text is one the row really has.
        let default = self.extra.default_height;
        let height = default.unwrap_or(super::ops::DEFAULT_HEIGHT);
        entry.custom_height |= (entry.height - height).abs() > 0.01;
        entry.custom_format &= entry.s != 0;
        if entry.custom_height || entry.custom_format || entry.hidden {
            self.sheet.rows.push(entry);
        }
        if level > 0 || closed {
            self.extra.row_groups.insert(row, (level, closed));
        }
        Ok(())
    }

    fn look(&self, value: &str) -> i32 {
        let look = value.parse::<i32>().unwrap_or(0);
        if to_usize(look) < self.formats {
            look
        } else {
            0
        }
    }

    fn start_cell(&mut self, e: &BytesStart<'_>, raw: &mut RawCell) -> Result<(), String> {
        let mut place = None;
        for attribute in e.attributes() {
            let attribute = attribute.map_err(|_| damaged())?;
            let value = &attribute.value;
            match attribute.key.as_ref() {
                "r" => {
                    let cell = refs::parse_range(value).filter(|r| r.count() == 1);
                    place = Some(cell.ok_or_else(damaged)?);
                }
                "s" => raw.look = self.look(value),
                "t" => raw.kind.push_str(value),
                "cm" => raw.dynamic = value != "0",
                "vm" => drop(self.losses.insert("pictures and data types inside cells")),
                _ => {}
            }
        }
        match place {
            Some(cell) => (self.row, self.col) = (cell.r1, cell.c1),
            None => self.col += 1,
        }
        if self.row < 1 || self.col > LAST_COL {
            return Err(damaged());
        }
        Ok(())
    }

    fn end_row(&mut self, line: &mut Vec<(i32, Cell)>) {
        if line.is_empty() {
            return;
        }
        let row = self.row;
        let data = &mut self.sheet.sheet_data;
        let ordered = line.windows(2).all(|w| w[0].0 < w[1].0);
        if ordered && data.cells_in_row_between(row, 1, LAST_COL).next().is_none() {
            data.set_row(row, line.drain(..));
        } else {
            for (col, cell) in line.drain(..) {
                data.set_cell(row, col, cell);
            }
        }
    }

    fn end_cell(&mut self, raw: &mut RawCell, line: &mut Vec<(i32, Cell)>) -> Result<(), String> {
        let (row, col) = (self.row, self.col);
        let value = self.value(raw);
        let covering = self.arrays.iter().find(|a| a.rect.contains(row, col));
        if let Some(array) = covering.filter(|_| raw.formula.is_empty()) {
            // The result of a formula next to it. Calculating fills it in again.
            if array.dynamic {
                if raw.look != 0 {
                    line.push((col, Cell::EmptyCell { s: raw.look }));
                }
            } else {
                line.push((
                    col,
                    Cell::SpillCell {
                        s: raw.look,
                        a: (array.rect.r1, array.rect.c1),
                        v: value.spilled(),
                    },
                ));
            }
            return Ok(());
        }
        let formula = if raw.has_formula {
            self.formula(raw)?
        } else {
            None
        };
        let cell = match formula {
            Some(Formula::Idle(stored)) => {
                self.extra.idle.insert((row, col), Arc::from(stored));
                self.constant(value, raw.look)
            }
            Some(Formula::Plain(f)) => Cell::CellFormula {
                f,
                s: raw.look,
                v: value.calculated(),
            },
            Some(Formula::Array(f, rect, kind)) => {
                let r = match kind {
                    ArrayKind::Dynamic => (1, 1),
                    ArrayKind::Cse => (rect.cols(), rect.rows()),
                };
                Cell::ArrayFormula {
                    f,
                    s: raw.look,
                    r,
                    kind,
                    v: value.calculated(),
                }
            }
            None => self.constant(value, raw.look),
        };
        // An empty cell can hold a formula without a value, or not have the look of its row or column.
        if !matches!(cell, Cell::EmptyCell { s: 0 })
            || self.extra.idle.contains_key(&(row, col))
            || self.has_look_around()
        {
            line.push((col, cell));
        }
        Ok(())
    }

    /// Whether the row or column of the cell gives its cells a look.
    fn has_look_around(&self) -> bool {
        let row = self.sheet.rows.last();
        let mut cols = self.sheet.cols.iter();
        row.is_some_and(|r| r.r == self.row && r.custom_format)
            || cols.any(|c| c.style.is_some() && (c.min..=c.max).contains(&self.col))
    }

    fn constant(&mut self, value: RawValue, s: i32) -> Cell {
        match value {
            RawValue::Empty => Cell::EmptyCell { s },
            RawValue::Number(v) => Cell::NumberCell { v, s },
            RawValue::Bool(v) => Cell::BooleanCell { v, s },
            RawValue::Error(ei) => Cell::ErrorCell { ei, s },
            RawValue::Shared(si) => Cell::SharedString { si, s },
            RawValue::Text(text) => {
                self.strings.push(text);
                Cell::SharedString {
                    si: to_i32(self.strings.len() - 1),
                    s,
                }
            }
        }
    }

    fn value(&self, raw: &RawCell) -> RawValue {
        if !raw.has_value {
            return RawValue::Empty;
        }
        let text = raw.value.as_str();
        match raw.kind.as_str() {
            "s" => match text.trim().parse::<i32>() {
                Ok(si) if si >= 0 && to_usize(si) < self.strings.len() => {
                    if raw.has_formula {
                        RawValue::Text(self.strings[to_usize(si)].clone())
                    } else {
                        RawValue::Shared(si)
                    }
                }
                _ => RawValue::Empty,
            },
            "str" | "inlineStr" => RawValue::Text(unescape_text(text)),
            "b" => RawValue::Bool(matches!(text.trim(), "1" | "true")),
            "e" => RawValue::Error(input::read_error(text.trim()).unwrap_or(Error::VALUE)),
            "d" => match input::read(text.trim(), Conventions::default()) {
                Typed::Number { value, .. } => RawValue::Number(value),
                _ => RawValue::Text(text.to_owned()),
            },
            _ => match text.trim().parse::<f64>() {
                Ok(number) if number.is_finite() => RawValue::Number(number),
                _ => RawValue::Empty,
            },
        }
    }

    fn formula(&mut self, raw: &RawCell) -> Result<Option<Formula>, String> {
        let (row, col) = (self.row, self.col);
        match raw.formula_kind.as_str() {
            "dataTable" => {
                self.losses.insert("data tables of a what-if analysis");
                Ok(None)
            }
            "array" if !raw.formula.trim().is_empty() => {
                let rect = raw.formula_ref.unwrap_or(Rect::cell(row, col));
                if (rect.r1, rect.c1) != (row, col) || rect.count() > MAX_ARRAY {
                    return Err(damaged());
                }
                let name = &self.sheet.name;
                let text = raw.formula.trim();
                let stored = self.formulas.read(text, name, row, col, true);
                let Some(stored) = stored else {
                    let idle = refs::to_stored(text, row, col);
                    return Ok(Some(Formula::Idle(idle)));
                };
                let f = self.index_of(stored);
                let kind = if raw.dynamic {
                    ArrayKind::Dynamic
                } else {
                    self.extra.fixed_arrays = true;
                    ArrayKind::Cse
                };
                if rect.count() > 1 {
                    self.arrays.push(Array {
                        rect,
                        dynamic: raw.dynamic,
                    });
                }
                Ok(Some(Formula::Array(f, rect, kind)))
            }
            "shared" => {
                if let Some(si) = raw.shared
                    && !raw.formula.trim().is_empty()
                {
                    let text = raw.formula.trim().to_owned();
                    self.shared.insert(si, (text, row, col));
                }
                let known = raw.shared.and_then(|si| self.shared.get(&si)).cloned();
                match known {
                    Some((text, from_row, from_col)) => {
                        let stored = refs::to_stored(&text, from_row, from_col);
                        Ok(Some(self.plain(&text, stored, (from_row, from_col))))
                    }
                    None => Err(damaged()),
                }
            }
            _ if raw.formula.trim().is_empty() => Ok(None),
            _ => {
                let text = raw.formula.trim();
                let stored = refs::to_stored(text, row, col);
                Ok(Some(self.plain(text, stored, (row, col))))
            }
        }
    }

    /// Reads a formula that fills one cell. The same formula in another cell has the same stored
    /// form and is not read again.
    fn plain(&mut self, text: &str, stored: String, (row, col): (i32, i32)) -> Formula {
        if let Some(known) = self.known.get(&stored) {
            return match known {
                Some(f) => Formula::Plain(*f),
                None => Formula::Idle(stored),
            };
        }
        let name = &self.sheet.name;
        let read = self.formulas.read(text, name, row, col, false);
        let f = read.map(|read| self.index_of(read));
        self.known.insert(stored.clone(), f);
        match f {
            Some(f) => Formula::Plain(f),
            None => Formula::Idle(stored),
        }
    }

    fn index_of(&mut self, stored: String) -> i32 {
        if let Some(&f) = self.lookup.get(&stored) {
            return f;
        }
        let f = to_i32(self.sheet.shared_formulas.len());
        self.sheet.shared_formulas.push(stored.clone());
        self.lookup.insert(stored, f);
        f
    }
}

enum Formula {
    Plain(i32),
    Array(i32, Rect, ArrayKind),
    Idle(String),
}

enum RawValue {
    Empty,
    Number(f64),
    Bool(bool),
    Error(Error),
    Shared(i32),
    Text(String),
}

impl RawValue {
    fn calculated(self) -> FormulaValue {
        match self {
            Self::Empty | Self::Shared(_) => FormulaValue::Text(String::new()),
            Self::Number(v) => FormulaValue::Number(v),
            Self::Bool(v) => FormulaValue::Boolean(v),
            Self::Error(ei) => FormulaValue::new_error(ei, String::new(), String::new()),
            Self::Text(v) => FormulaValue::Text(v),
        }
    }

    fn spilled(self) -> SpillValue {
        match self {
            Self::Empty | Self::Shared(_) => SpillValue::Text(String::new()),
            Self::Number(v) => SpillValue::Number(v),
            Self::Bool(v) => SpillValue::Boolean(v),
            Self::Error(v) => SpillValue::Error(v),
            Self::Text(v) => SpillValue::Text(v),
        }
    }
}

fn read_formula(e: &BytesStart<'_>, raw: &mut RawCell) -> Result<(), String> {
    raw.has_formula = true;
    for attribute in e.attributes() {
        let attribute = attribute.map_err(|_| damaged())?;
        let value = unescape(&attribute.value).map_err(|_| damaged())?;
        match attribute.key.as_ref() {
            "t" => raw.formula_kind = value.into_owned(),
            "ref" => raw.formula_ref = refs::parse_range(&value),
            "si" => raw.shared = value.trim().parse().ok(),
            _ => {}
        }
    }
    Ok(())
}
