//! Writing a workbook: the cells and looks of the model, and around them every part of the opened
//! file that still has its place.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt::Write as _;

use ironcalc_base::expressions::parser::Node as Formula;
use ironcalc_base::expressions::parser::stringify::{
    to_excel_array_formula_string, to_excel_string,
};
use ironcalc_base::expressions::token::Error;
use ironcalc_base::expressions::types::CellReferenceRC;
use ironcalc_base::types::{
    Alignment, ArrayKind, Border, BorderItem, BorderStyle, Cell, CellXfs, Color, Fill, Font,
    FontScheme, HorizontalAlignment, Link, Row, SheetState, Styles, VerticalAlignment, Worksheet,
};

use super::chart::{SHEET_DRAWING_NS, Sizes};
use super::engine::{Engine, to_i32, to_usize};
use super::extras::SheetExtra;
use super::open::{FormulaReader, Original, style_list};
use super::ops::{self, rect_of};
use super::package::{OFFICE_RELS, Package, Rel, Rels};
use super::refs::{self, Axis, LAST_COL, Rect, Stored};
use super::style::{Origins, root_of};
use super::tables;
use super::value::{self, Value};
use super::xml::{Element, Node, XML_HEAD, push_escaped};

const MAIN_NS: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const RELS_NS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const TYPE: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml";

/// The parts of a sheet in the order the format asks for.
const SHEET_PARTS: [&str; 38] = [
    "sheetPr",
    "dimension",
    "sheetViews",
    "sheetFormatPr",
    "cols",
    "sheetData",
    "sheetCalcPr",
    "sheetProtection",
    "protectedRanges",
    "scenarios",
    "autoFilter",
    "sortState",
    "dataConsolidate",
    "customSheetViews",
    "mergeCells",
    "phoneticPr",
    "conditionalFormatting",
    "dataValidations",
    "hyperlinks",
    "printOptions",
    "pageMargins",
    "pageSetup",
    "headerFooter",
    "rowBreaks",
    "colBreaks",
    "customProperties",
    "cellWatches",
    "ignoredErrors",
    "smartTags",
    "drawing",
    "legacyDrawing",
    "legacyDrawingHF",
    "picture",
    "oleObjects",
    "controls",
    "webPublishItems",
    "tableParts",
    "extLst",
];

/// Parts of the workbook that are written anew or make no sense any more.
const REPLACED: [&str; 10] = [
    "worksheet",
    "sharedStrings",
    "styles",
    "calcChain",
    "vbaProject",
    "sheetMetadata",
    "revisionHeaders",
    "usernames",
    "richValueRel",
    "volatileDependencies",
];

impl Original {
    /// What stands around the cells of a workbook that was never a file.
    pub(super) fn blank() -> Result<Self, String> {
        let workbook = Element::new("workbook")
            .with("xmlns", MAIN_NS)
            .with("xmlns:r", RELS_NS)
            .child(Element::new("sheets"));
        Ok(Self {
            package: Package::default(),
            workbook_part: "xl/workbook.xml".to_owned(),
            workbook,
            rels: Vec::new(),
            styles_part: "xl/styles.xml".to_owned(),
            styles: super::open::plain_styles()?,
            rich: HashMap::new(),
            other_tabs: Vec::new(),
            has_macros: false,
            losses: BTreeSet::new(),
            unseen: BTreeSet::new(),
        })
    }
}

/// What saving under this name would drop, in plain words.
pub(super) fn losses(engine: &Engine, original: &Original, keep_macros: bool) -> Vec<&'static str> {
    let mut losses = original.losses.clone();
    losses.extend(engine.extras.lost.iter());
    if original.has_macros && !keep_macros {
        losses.insert("macros");
    }
    losses.into_iter().collect()
}

struct Writer<'a> {
    engine: &'a Engine,
    original: &'a Original,
    out: Package,
    /// Numbers of the shared strings in the new file by those in the model.
    strings: HashMap<i32, usize>,
    string_order: Vec<i32>,
    string_uses: usize,
    dynamic: bool,
    formulas: bool,
    /// The table columns of the sheet that is being written with their formulas.
    columns: Vec<ColumnFormula>,
    /// Formulas with names of values, read with those names.
    named: HashMap<(usize, i32), Option<Formula>>,
    reader: Option<FormulaReader>,
}

/// A formula all cells of a table column share.
struct ColumnFormula {
    cells: Rect,
    /// The form its cells store.
    stored: String,
    /// The formula with the names of columns, as Excel wrote it.
    text: String,
}

/// Writes the workbook as the bytes of an .xlsx or, with `keep_macros`, an .xlsm file.
pub(super) fn write(
    engine: &Engine,
    original: &Original,
    keep_macros: bool,
    active: Option<u32>,
) -> Result<Vec<u8>, String> {
    let mut writer = Writer {
        engine,
        original,
        out: Package::default(),
        strings: HashMap::new(),
        string_order: Vec::new(),
        string_uses: 0,
        dynamic: false,
        formulas: false,
        columns: Vec::new(),
        named: HashMap::new(),
        reader: None,
    };
    writer.workbook(keep_macros, active)?;
    writer.out.write()
}

impl Writer<'_> {
    /// A name for a new part that no part of either file has.
    fn free_name(&self, before: &str, after: &str) -> String {
        let taken = |name: &str| self.out.has(name) || self.original.package.has(name);
        // The parts of the sheets were taken out of the package when it was read.
        let sheets = self.engine.sheets().iter();
        let parts: Vec<&str> = sheets
            .filter_map(|s| self.engine.extras.sheet(s.sheet_id)?.part.as_deref())
            .collect();
        let mut number = 1;
        loop {
            let name = format!("{before}{number}{after}");
            if !taken(&name) && !parts.contains(&name.as_str()) {
                return name;
            }
            number += 1;
        }
    }

    /// Copies a part with everything it leads to, in its present state if it names cells.
    fn carry(&mut self, part: &str) {
        self.out.copy_from(&self.original.package, part);
        for (name, root) in self.engine.extras.docs.iter() {
            if self.out.has(name) {
                self.out.put(name, root.to_part(), None);
            }
        }
    }

    fn workbook(&mut self, keep_macros: bool, active: Option<u32>) -> Result<(), String> {
        let original = self.original;
        let part = original.workbook_part.clone();
        let mut rels = Rels::default();
        for rel in &original.rels {
            let kind = rel.kind.rsplit('/').next().unwrap_or_default();
            let dropped = REPLACED.contains(&kind) || kind.starts_with("rdRichValue");
            if dropped && !(kind == "vbaProject" && keep_macros) {
                continue;
            }
            rels.keep(rel);
            if !rel.external {
                self.carry(&rel.target);
            }
        }

        let mut list = Element::new("sheets");
        let sheets = self.engine.sheets();
        for (index, sheet) in sheets.iter().enumerate() {
            let extra = self.engine.extras.sheet(sheet.sheet_id);
            let name = match extra.and_then(|e| e.part.clone()) {
                Some(name) => name,
                None => self.free_name("xl/worksheets/sheet", ".xml"),
            };
            let selected = match active {
                Some(id) => id == sheet.sheet_id,
                None => index == 0,
            };
            self.sheet(index, &name, selected)?;
            let id = rels.add("worksheet", &name);
            let mut entry = Element::new("sheet")
                .with("name", &sheet.name)
                .with("sheetId", sheet.sheet_id);
            if sheet.state != SheetState::Visible {
                entry.set("state", &sheet.state);
            }
            list = list.child(entry.with("r:id", id));
        }
        for (entry, _) in &original.other_tabs {
            let id = entry.attr_prefixed("id").unwrap_or_default().to_owned();
            let mut entry = entry.clone();
            entry.attrs.retain(|(n, _)| !n.contains(':'));
            list = list.child(entry.with("r:id", id));
        }

        self.styles(&mut rels);
        self.shared_strings(&mut rels);
        if self.dynamic {
            let name = "xl/metadata.xml";
            let kind = format!("{TYPE}.sheetMetadata+xml");
            self.out
                .put(name, dynamic_metadata().into_bytes(), Some(&kind));
            rels.add("sheetMetadata", name);
        }
        if !rels.list.iter().any(|r| r.is("theme")) && original.rels.is_empty() {
            let name = "xl/theme/theme1.xml";
            let kind = "application/vnd.openxmlformats-officedocument.theme+xml";
            self.out.put(name, theme().into_bytes(), Some(kind));
            rels.add("theme", name);
        }

        let root = self.workbook_root(list, active);
        let main = if keep_macros {
            "application/vnd.ms-excel.sheet.macroEnabled.main+xml".to_owned()
        } else {
            format!("{TYPE}.sheet.main+xml")
        };
        self.out.put(&part, root.to_part(), Some(&main));
        self.out.put_rels(&part, &rels.list);
        self.properties(&part);
        Ok(())
    }

    fn workbook_root(&self, list: Element, active: Option<u32>) -> Element {
        let original = &self.original.workbook;
        let mut root = Element::new("workbook");
        root.attrs = original
            .attrs
            .iter()
            .filter(|(n, _)| n != "conformance")
            .cloned()
            .collect();
        root.set("xmlns", MAIN_NS);
        root.set("xmlns:r", RELS_NS);
        let sheets = self.engine.sheets();
        let position = |id: u32| sheets.iter().position(|s| s.sheet_id == id);
        let visible = sheets.iter().position(Engine::is_visible).unwrap_or(0);
        let shown = active
            .and_then(position)
            .filter(|&at| Engine::is_visible(&sheets[at]));
        let shown = shown.unwrap_or(visible);

        let mut views = original
            .find("bookViews")
            .cloned()
            .unwrap_or_else(|| Element::new("bookViews").child(Element::new("workbookView")));
        for view in views.elements_mut() {
            view.unset("firstSheet");
            view.set("activeTab", shown);
        }

        let mut names = Element::new("definedNames");
        for name in self.engine.extras.names.iter() {
            let mut entry = Element::new("definedName").with("name", &name.name);
            if let Some(id) = name.sheet {
                let Some(at) = position(id) else {
                    continue;
                };
                entry.set("localSheetId", at);
            }
            entry.attrs.extend(name.attrs.iter().cloned());
            entry.set_text(&name.formula);
            names = names.child(entry);
        }

        let mut calc = original
            .find("calcPr")
            .cloned()
            .unwrap_or_else(|| Element::new("calcPr").with("calcId", 191_029));
        if self.formulas {
            // The numbers are right already, but Excel should see for itself.
            calc.set("fullCalcOnLoad", 1);
        }

        let order = [
            "fileVersion",
            "fileSharing",
            "workbookPr",
            "workbookProtection",
            "bookViews",
            "sheets",
            "functionGroups",
            "externalReferences",
            "definedNames",
            "calcPr",
            "oleSize",
            "pivotCaches",
            "smartTagPr",
            "smartTagTypes",
            "webPublishing",
            "fileRecoveryPr",
            "webPublishObjects",
            "extLst",
        ];
        for part in order {
            match part {
                "bookViews" => root = root.child(views.clone()),
                "sheets" => root = root.child(list.clone()),
                "definedNames" if names.children.is_empty() => {}
                "definedNames" => root = root.child(names.clone()),
                "calcPr" => root = root.child(calc.clone()),
                _ => {
                    for e in original.elements().filter(|e| e.local() == part) {
                        let mut e = e.clone();
                        if part == "workbookPr" {
                            // Dates count from 1900 since the file was read.
                            e.unset("date1904");
                        }
                        root = root.child(e);
                    }
                }
            }
        }
        root
    }

    /// The properties of the document: title, author and dates.
    fn properties(&mut self, workbook: &str) {
        let original = self.original;
        let mut rels = Rels::default();
        for rel in original.package.rels("") {
            if rel.is("officeDocument") || rel.kind.contains("digital-signature") {
                continue;
            }
            rels.keep(&rel);
            if !rel.external {
                self.carry(&rel.target);
            }
        }
        rels.add("officeDocument", workbook);
        let core = rels.list.iter().find(|r| r.is("core-properties"));
        let core = core.map(|r| r.target.clone());
        let core_xml = core
            .as_ref()
            .and_then(|name| self.out.part(name))
            .and_then(|data| super::xml::parse(data, false).ok());
        let now = now_utc();
        match (core, core_xml) {
            (Some(name), Some(mut root)) => {
                if let Some(modified) = root.find_mut("modified") {
                    modified.set_text(&now);
                }
                self.out.put(&name, root.to_part(), None);
            }
            (None, _) => {
                let stamp = |name: &str| {
                    let mut e = Element::new(name).with("xsi:type", "dcterms:W3CDTF");
                    e.set_text(&now);
                    e
                };
                let root = Element::new("cp:coreProperties")
                    .with(
                        "xmlns:cp",
                        "http://schemas.openxmlformats.org/package/2006/metadata/core-properties",
                    )
                    .with("xmlns:dcterms", "http://purl.org/dc/terms/")
                    .with("xmlns:xsi", "http://www.w3.org/2001/XMLSchema-instance")
                    .child(stamp("dcterms:created"))
                    .child(stamp("dcterms:modified"));
                let kind = "application/vnd.openxmlformats-package.core-properties+xml";
                self.out
                    .put("docProps/core.xml", root.to_part(), Some(kind));
                let rel = "http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties";
                rels.add_as(rel, "docProps/core.xml", false);
            }
            _ => {}
        }
        let app = rels.list.iter().find(|r| r.is("extended-properties"));
        if let Some(app) = app.map(|r| r.target.clone())
            && let Some(data) = self.out.part(&app)
            && let Ok(mut root) = super::xml::parse(data, false)
        {
            // The list of sheets is out of date; Excel makes a new one.
            let stale = |e: &Element| matches!(e.local(), "HeadingPairs" | "TitlesOfParts");
            root.children
                .retain(|n| !matches!(n, Node::Element(e) if stale(e)));
            self.out.put(&app, root.to_part(), None);
        }
        self.out.put_rels("", &rels.list);
    }

    // --- Sheets -----------------------------------------------------------------------------

    fn sheet(&mut self, index: usize, part: &str, selected: bool) -> Result<(), String> {
        let engine = self.engine;
        let sheet = engine.sheet(index);
        let none = SheetExtra::default();
        let extra = engine.extras.sheet(sheet.sheet_id).unwrap_or(&none);
        let mut rels = Rels::default();
        for rel in &extra.rels {
            rels.keep(rel);
        }

        let rank = |e: &Element| {
            let place = |name: &str| SHEET_PARTS.iter().position(|p| *p == name);
            place(e.local()).or_else(|| {
                // A choice between versions stands where its content would.
                let mut inner = None;
                e.walk(&mut |e| inner = inner.or_else(|| place(e.local())));
                inner
            })
        };
        let mut parts: Vec<(usize, Element)> = Vec::new();
        let place = |name: &str| SHEET_PARTS.iter().position(|p| *p == name).unwrap_or(0);
        for e in &extra.kept {
            if matches!(e.local(), "sheetPr" | "sheetViews" | "sheetFormatPr") {
                continue;
            }
            if e.local() == "legacyDrawing" && extra.vml.is_none() {
                continue;
            }
            parts.push((rank(e).unwrap_or(SHEET_PARTS.len()), e.clone()));
        }
        let kept = |name: &str| extra.kept.iter().find(|e| e.local() == name);
        if let Some(e) = sheet_properties(kept("sheetPr"), &sheet.color) {
            parts.push((place("sheetPr"), e));
        }
        let (rows, cols) = engine.used(sheet.sheet_id);
        let used = Rect {
            r1: 1,
            c1: 1,
            r2: rows.max(1),
            c2: cols.max(1),
        };
        let dimension = Element::new("dimension").with("ref", used.to_a1());
        parts.push((place("dimension"), dimension));
        let views = sheet_views(kept("sheetViews"), sheet, selected);
        parts.push((place("sheetViews"), views));
        parts.push((
            place("sheetFormatPr"),
            format_properties(kept("sheetFormatPr"), extra),
        ));
        if let Some(cols) = columns(sheet, extra) {
            parts.push((place("cols"), cols));
        }
        if !sheet.merged_cells.is_empty() {
            let mut list = Element::new("mergeCells").with("count", sheet.merged_cells.len());
            for merged in &sheet.merged_cells {
                let block = Element::new("mergeCell").with("ref", rect_of(merged).to_a1());
                list = list.child(block);
            }
            parts.push((place("mergeCells"), list));
        }
        if let Some(links) = links(sheet, &mut rels) {
            parts.push((place("hyperlinks"), links));
        }
        if let Some(id) = self.drawing(index, extra, &mut rels) {
            let e = Element::new("drawing").with("r:id", id);
            parts.push((place("drawing"), e));
        }
        let tables: Vec<&Rel> = extra
            .rels
            .iter()
            .filter(|r| r.is("table") && engine.extras.docs.contains_key(&r.target))
            .collect();
        if !tables.is_empty() {
            let mut list = Element::new("tableParts").with("count", tables.len());
            for table in tables {
                list = list.child(Element::new("tablePart").with("r:id", &table.id));
            }
            parts.push((place("tableParts"), list));
        }
        for rel in &extra.rels {
            if !rel.external {
                self.carry(&rel.target);
            }
        }
        self.comments(extra, &mut rels, &mut parts, place("legacyDrawing"));
        parts.sort_by_key(|(rank, _)| *rank);

        // The namespaces the kept elements were written with.
        let mut root = Element::new("worksheet");
        root.attrs.clone_from(&extra.root);
        root.set("xmlns", MAIN_NS);
        root.set("xmlns:r", RELS_NS);
        root.unset("xr:uid");
        let mut head = String::new();
        root.write(&mut head);
        let mut xml = String::with_capacity(64 * 1024);
        xml.push_str(XML_HEAD);
        xml.push_str(head.trim_end_matches("/>"));
        xml.push('>');
        let data = place("sheetData");
        for (rank, e) in &parts {
            if *rank < data {
                e.write(&mut xml);
            }
        }
        self.cells(index, extra, &mut xml)?;
        for (rank, e) in &parts {
            if *rank > data {
                e.write(&mut xml);
            }
        }
        xml.push_str("</worksheet>");
        let kind = format!("{TYPE}.worksheet+xml");
        self.out.put(part, xml.into_bytes(), Some(&kind));
        self.out.put_rels(part, &rels.list);
        Ok(())
    }

    fn cells(&mut self, index: usize, extra: &SheetExtra, xml: &mut String) -> Result<(), String> {
        let sheet = self.engine.sheet(index);
        self.columns = column_formulas(self.engine, index);
        let data = &sheet.sheet_data;
        let entries: HashMap<i32, &Row> = sheet.rows.iter().map(|r| (r.r, r)).collect();
        let mut rows: BTreeSet<i32> = data.rows().into_iter().collect();
        rows.extend(entries.keys());
        rows.extend(extra.row_groups.keys());
        if rows.is_empty() {
            xml.push_str("<sheetData/>");
            return Ok(());
        }
        xml.push_str("<sheetData>");
        for row in rows {
            let _ = write!(xml, "<row r=\"{row}\"");
            if let Some(entry) = entries.get(&row) {
                if entry.custom_format {
                    let _ = write!(xml, " s=\"{}\" customFormat=\"1\"", entry.s);
                }
                if entry.custom_height {
                    let _ = write!(xml, " ht=\"{}\" customHeight=\"1\"", entry.height);
                }
                if entry.hidden {
                    xml.push_str(" hidden=\"1\"");
                }
            }
            if let Some((level, closed)) = extra.row_groups.get(&row) {
                if *level > 0 {
                    let _ = write!(xml, " outlineLevel=\"{level}\"");
                }
                if *closed {
                    xml.push_str(" collapsed=\"1\"");
                }
            }
            let mut any = false;
            for (col, cell) in data.cells_in_row_between(row, 1, LAST_COL) {
                if !any {
                    xml.push('>');
                    any = true;
                }
                self.cell(index, extra, (row, col), &cell, xml);
            }
            xml.push_str(if any { "</row>" } else { "/>" });
        }
        xml.push_str("</sheetData>");
        Ok(())
    }

    fn cell(
        &mut self,
        index: usize,
        extra: &SheetExtra,
        (row, col): (i32, i32),
        cell: &Cell,
        xml: &mut String,
    ) {
        xml.push_str("<c r=\"");
        push_col(xml, col);
        let _ = write!(xml, "{row}\"");
        let look = cell.get_style();
        if look != 0 {
            let _ = write!(xml, " s=\"{look}\"");
        }
        let idle = extra.idle.get(&(row, col));
        if idle.is_some() {
            self.formulas = true;
        }
        let mut formula = String::new();
        if let Some(text) = idle {
            formula.push_str("<f>");
            push_escaped(&mut formula, &Stored::parse(text).to_a1(row, col), false);
            formula.push_str("</f>");
        }
        if let Some(f) = cell.get_formula() {
            self.formulas = true;
            let engine = self.engine;
            let sheet = engine.sheet(index);
            let list = &sheet.shared_formulas;
            let stored = list.get(to_usize(f)).map_or("", String::as_str);
            let parsed = engine.model.parsed_formulas.get(index);
            let mut node = parsed.and_then(|p| p.get(to_usize(f))).map(|p| &*p.0);
            if engine.shorthands.are_in(stored, sheet.sheet_id) {
                // The model has the formulas in place of their names.
                let reader = &mut self.reader;
                let named = self.named.entry((index, f)).or_insert_with(|| {
                    let reader = reader.get_or_insert_with(|| FormulaReader::of(engine));
                    let text = Stored::parse(stored).to_a1(row, col);
                    reader.node(&text, &sheet.name, row, col)
                });
                node = named.as_ref().or(node);
            }
            let context = CellReferenceRC {
                sheet: sheet.name.clone(),
                row,
                column: col,
            };
            match (cell, node) {
                (Cell::ArrayFormula { r, kind, .. }, Some(node)) => {
                    let block = Rect {
                        r1: row,
                        c1: col,
                        r2: row + r.1 - 1,
                        c2: col + r.0 - 1,
                    };
                    if *kind == ArrayKind::Dynamic {
                        self.dynamic = true;
                        xml.push_str(" cm=\"1\"");
                    }
                    let _ = write!(formula, "<f t=\"array\" ref=\"{}\">", block.to_a1());
                    let text = to_excel_array_formula_string(node, &context);
                    let text = tables::write_names(text, stored);
                    push_escaped(&mut formula, &text, false);
                }
                (_, Some(node)) => {
                    formula.push_str("<f>");
                    let mut columns = self.columns.iter();
                    let shared = columns.find(|c| c.cells.contains(row, col) && c.stored == stored);
                    let text = match shared {
                        Some(column) => column.text.clone(),
                        None => tables::write_names(to_excel_string(node, &context), stored),
                    };
                    push_escaped(&mut formula, &text, false);
                }
                _ => formula.push_str("<f>"),
            }
            formula.push_str("</f>");
        }

        let calculated = !formula.is_empty();
        let strings = &self.engine.model.workbook.shared_strings;
        let number = |xml: &mut String, formula: &str, v: f64| {
            let _ = write!(xml, ">{formula}<v>{v}</v></c>");
        };
        match value::value_of(cell, strings) {
            Value::Empty if calculated => {
                let _ = write!(xml, ">{formula}</c>");
            }
            Value::Empty => xml.push_str("/>"),
            Value::Number(v) if v.is_finite() => number(xml, &formula, v),
            Value::Number(_) => {
                let _ = write!(xml, " t=\"e\">{formula}<v>#NUM!</v></c>");
            }
            Value::Bool(v) => {
                let _ = write!(xml, " t=\"b\">{formula}<v>{}</v></c>", u8::from(v));
            }
            Value::Error(error) => {
                let _ = write!(xml, " t=\"e\">{formula}<v>{}</v></c>", known_error(&error));
            }
            Value::Text(text) => {
                if let Cell::SharedString { si, .. } = cell
                    && !calculated
                {
                    self.string_uses += 1;
                    let next = self.string_order.len();
                    let at = *self.strings.entry(*si).or_insert(next);
                    if at == next {
                        self.string_order.push(*si);
                    }
                    let _ = write!(xml, " t=\"s\"><v>{at}</v></c>");
                    return;
                }
                let _ = write!(xml, " t=\"str\">{formula}<v>");
                push_text(xml, text);
                xml.push_str("</v></c>");
            }
        }
    }

    /// Writes the drawing of a sheet with its charts and returns the id of the relationship.
    fn drawing(&mut self, index: usize, extra: &SheetExtra, rels: &mut Rels) -> Option<String> {
        let engine = self.engine;
        let id = engine.id(index);
        let charts: Vec<_> = engine
            .extras
            .charts
            .iter()
            .filter(|c| c.sheet == id)
            .collect();
        let kept = extra.drawing.as_ref();
        let pictures = kept.is_some_and(|d| d.part.root.elements().next().is_some());
        if charts.is_empty() && !pictures {
            return None;
        }
        let mut root = match kept {
            Some(drawing) => drawing.part.root.clone(),
            None => Element::new("xdr:wsDr")
                .with("xmlns:xdr", SHEET_DRAWING_NS)
                .with(
                    "xmlns:a",
                    "http://schemas.openxmlformats.org/drawingml/2006/main",
                ),
        };
        let name = kept.map(|d| d.part.name.clone());
        let name = match name.filter(|n| !n.is_empty()) {
            Some(name) => name,
            None => self.free_name("xl/drawings/drawing", ".xml"),
        };
        let mut own = Rels::default();
        for rel in kept.iter().flat_map(|d| &d.rels) {
            own.keep(rel);
            if !rel.external {
                self.carry(&rel.target);
            }
        }
        // Every shape of a drawing has its own number.
        let mut number = 0;
        let frames = charts
            .iter()
            .filter_map(|c| Some(&c.source.as_ref()?.frame));
        for shapes in std::iter::once(&root).chain(frames) {
            shapes.walk(&mut |e| {
                if e.local() == "cNvPr"
                    && let Some(id) = e.attr("id").and_then(|id| id.parse::<usize>().ok())
                {
                    number = number.max(id.min(1_000_000));
                }
            });
        }
        let cols = Sizes::of(engine, index, Axis::Col);
        let rows = Sizes::of(engine, index, Axis::Row);
        for chart in charts {
            number += 1;
            let mut xml = chart.part(engine);
            let source = chart.source.as_ref();
            let old = source.map(|s| &s.part).filter(|part| !self.out.has(part));
            let part = match old {
                Some(part) => part.clone(),
                None => self.free_name("xl/charts/chart", ".xml"),
            };
            let mut chart_rels = Vec::new();
            match source {
                // The first one with this source keeps the parts that belong to it.
                Some(source) if old.is_some() => {
                    for rel in &source.rels {
                        if !rel.external {
                            self.carry(&rel.target);
                        }
                        chart_rels.push(rel.clone());
                    }
                }
                Some(_) => xml.children.retain(|n| {
                    !matches!(n, Node::Element(e)
                        if matches!(e.local(), "externalData" | "userShapes"))
                }),
                None => {}
            }
            let kind = "application/vnd.openxmlformats-officedocument.drawingml.chart+xml";
            self.out.put(&part, xml.to_part(), Some(kind));
            self.out.put_rels(&part, &chart_rels);
            let rel = own.add("chart", &part);
            root = root.child(chart.anchor(&rel, number, &cols, &rows));
        }
        let kind = "application/vnd.openxmlformats-officedocument.drawing+xml";
        self.out.put(&name, root.to_part(), Some(kind));
        self.out.put_rels(&name, &own.list);
        Some(rels.add("drawing", &name))
    }

    /// Writes the comments of a sheet and the shapes Excel shows them in.
    fn comments(
        &mut self,
        extra: &SheetExtra,
        rels: &mut Rels,
        parts: &mut Vec<(usize, Element)>,
        place: usize,
    ) {
        if let Some(threads) = &extra.threads
            && !threads.name.is_empty()
        {
            self.out.put(&threads.name, threads.root.to_part(), None);
        }
        let mut notes = Vec::new();
        if let Some(comments) = &extra.comments {
            let name = if comments.name.is_empty() {
                let name = self.free_name("xl/comments", ".xml");
                rels.add("comments", &name);
                name
            } else {
                comments.name.clone()
            };
            let kind = format!("{TYPE}.comments+xml");
            self.out.put(&name, comments.root.to_part(), Some(&kind));
            if let Some(list) = comments.root.find("commentList") {
                let cells = list.elements().filter_map(|c| c.attr("ref"));
                notes.extend(cells.filter_map(refs::parse_range));
            }
        }
        if let Some(vml) = &extra.vml {
            self.out.put(&vml.name, vml.root.to_part(), None);
        } else if !notes.is_empty() {
            let stale: Vec<String> = rels
                .list
                .iter()
                .filter(|r| r.is("vmlDrawing"))
                .map(|r| r.id.clone())
                .collect();
            let header = extra.kept.iter().find(|e| e.local() == "legacyDrawingHF");
            let header = header.and_then(|e| e.attr_prefixed("id"));
            rels.list
                .retain(|r| !stale.contains(&r.id) || Some(r.id.as_str()) == header);
            let name = self.free_name("xl/drawings/vmlDrawing", ".vml");
            let kind = "application/vnd.openxmlformats-officedocument.vmlDrawing";
            self.out.set_default_type("vml", kind);
            self.out.put(&name, note_shapes(&notes).into_bytes(), None);
            let id = rels.add("vmlDrawing", &name);
            parts.push((place, Element::new("legacyDrawing").with("r:id", id)));
        }
    }

    // --- Styles and strings -----------------------------------------------------------------

    fn styles(&mut self, rels: &mut Rels) {
        let original = &self.original.styles;
        let styles = &self.engine.model.workbook.styles;
        let origins = &self.engine.origins;
        let mut root = original.clone();
        root.set("xmlns", MAIN_NS);

        let formats = style_list(&mut root, "numFmts");
        let have: Vec<i32> = formats
            .elements()
            .filter_map(|f| f.attr("numFmtId")?.parse().ok())
            .collect();
        for format in &styles.num_fmts {
            if !have.contains(&format.num_fmt_id) {
                let entry = Element::new("numFmt")
                    .with("numFmtId", format.num_fmt_id)
                    .with("formatCode", &format.format_code);
                formats.children.push(Node::Element(entry));
            }
        }
        append(&mut root, "fonts", styles.fonts.len(), |list, i| {
            font_element(list, styles, origins, i)
        });
        append(&mut root, "fills", styles.fills.len(), |_, i| {
            fill_element(&styles.fills[i])
        });
        append(&mut root, "borders", styles.borders.len(), |list, i| {
            border_element(list, styles, origins, i)
        });
        append(&mut root, "cellXfs", styles.cell_xfs.len(), |list, i| {
            format_element(list, styles, origins, i)
        });
        for list in ["numFmts", "fonts", "fills", "borders", "cellXfs"] {
            let list = style_list(&mut root, list);
            let count = list.elements().count();
            list.set("count", count);
        }
        // An empty list is not allowed.
        root.children.retain(
            |n| !matches!(n, Node::Element(e) if e.local() == "numFmts" && e.children.is_empty()),
        );
        let name = self.original.styles_part.clone();
        let kind = format!("{TYPE}.styles+xml");
        self.out.put(&name, root.to_part(), Some(&kind));
        rels.add("styles", &name);
    }

    fn shared_strings(&mut self, rels: &mut Rels) {
        if self.string_order.is_empty() {
            return;
        }
        let strings = &self.engine.model.workbook.shared_strings;
        let mut xml = String::from(XML_HEAD);
        let _ = write!(
            xml,
            "<sst xmlns=\"{MAIN_NS}\" count=\"{}\" uniqueCount=\"{}\">",
            self.string_uses,
            self.string_order.len()
        );
        for si in &self.string_order {
            if let Some(raw) = self.original.rich.get(si) {
                xml.push_str(raw);
                continue;
            }
            let text = strings.get(to_usize(*si)).map_or("", String::as_str);
            let edge = |c: Option<char>| c.is_some_and(char::is_whitespace);
            if edge(text.chars().next()) || edge(text.chars().next_back()) || text.contains('\n') {
                xml.push_str("<si><t xml:space=\"preserve\">");
            } else {
                xml.push_str("<si><t>");
            }
            push_text(&mut xml, text);
            xml.push_str("</t></si>");
        }
        xml.push_str("</sst>");
        let part = self.original.rels.iter().find(|r| r.is("sharedStrings"));
        let name = part.map_or("xl/sharedStrings.xml", |r| r.target.as_str());
        let kind = format!("{TYPE}.sharedStrings+xml");
        self.out.put(name, xml.into_bytes(), Some(&kind));
        rels.add("sharedStrings", name);
    }
}

fn push_col(xml: &mut String, col: i32) {
    if col <= 26 {
        xml.push(char::from(b'A' + u8::try_from(col - 1).unwrap_or(0)));
    } else {
        xml.push_str(&refs::col_name(col));
    }
}

/// Appends the text of a cell. Characters XML cannot hold are written as `_x0007_`.
fn push_text(xml: &mut String, text: &str) {
    let special = |c: char| c < ' ' && !matches!(c, '\n' | '\t');
    if !text.contains(special) && !text.contains("_x") {
        push_escaped(xml, text, false);
        return;
    }
    let mut safe = String::with_capacity(text.len() + 16);
    for (at, c) in text.char_indices() {
        let code = |rest: &str| {
            let bytes = rest.as_bytes();
            bytes.len() >= 7
                && bytes[1] == b'x'
                && bytes[2..6].iter().all(u8::is_ascii_hexdigit)
                && bytes[6] == b'_'
        };
        if special(c) {
            let _ = write!(safe, "_x{:04X}_", u32::from(c));
        } else if c == '_' && code(&text[at..]) {
            safe.push_str("_x005F_");
        } else {
            safe.push(c);
        }
    }
    push_escaped(xml, &safe, false);
}

/// The name of an error that Excel knows.
fn known_error(error: &Error) -> &'static str {
    match error {
        Error::REF => "#REF!",
        Error::NAME | Error::NIMPL => "#NAME?",
        Error::DIV => "#DIV/0!",
        Error::NA => "#N/A",
        Error::NUM => "#NUM!",
        Error::NULL => "#NULL!",
        Error::VALUE | Error::ERROR | Error::SPILL | Error::CALC | Error::CIRC => "#VALUE!",
    }
}

fn color_element(name: &str, color: &Color) -> Option<Element> {
    match color {
        Color::None => None,
        Color::Rgb(rgb) => {
            let digits = rgb.trim_start_matches('#').to_uppercase();
            Some(Element::new(name).with("rgb", format!("FF{digits}")))
        }
        Color::Theme(theme, tint) => {
            let mut e = Element::new(name).with("theme", theme);
            if *tint != 0.0 {
                e.set("tint", tint);
            }
            Some(e)
        }
    }
}

fn sheet_properties(kept: Option<&Element>, color: &Color) -> Option<Element> {
    let mut e = kept.cloned().unwrap_or_else(|| Element::new("sheetPr"));
    let known = |e: &Element| e.attr("rgb").is_some() || e.attr("theme").is_some();
    let old = e.find("tabColor").map(known);
    let new = color_element("tabColor", color);
    // A color of a kind that is not read here stays.
    if new.is_some() || old == Some(true) {
        e.children
            .retain(|n| !matches!(n, Node::Element(e) if e.local() == "tabColor"));
    }
    if let Some(color) = new {
        e.children.insert(0, Node::Element(color));
    }
    (!e.children.is_empty() || !e.attrs.is_empty()).then_some(e)
}

fn sheet_views(kept: Option<&Element>, sheet: &Worksheet, selected: bool) -> Element {
    let mut views = kept.cloned().unwrap_or_else(|| {
        Element::new("sheetViews").child(Element::new("sheetView").with("workbookViewId", 0))
    });
    for view in views.elements_mut().filter(|e| e.local() == "sheetView") {
        if selected {
            view.set("tabSelected", 1);
        } else {
            view.unset("tabSelected");
        }
        if sheet.show_grid_lines {
            view.unset("showGridLines");
        } else {
            view.set("showGridLines", 0);
        }
        let pane = view.find("pane");
        let lines = |name: &str| -> i32 {
            let value = pane.and_then(|p| p.attr(name));
            value.and_then(|v| v.parse().ok()).unwrap_or(0)
        };
        let frozen = pane.is_some_and(|p| p.attr("state").is_some_and(|s| s.starts_with("frozen")));
        let now = (sheet.frozen_rows, sheet.frozen_columns);
        let was = (lines("ySplit"), lines("xSplit"));
        if now == was && frozen || now == (0, 0) && !frozen {
            continue;
        }
        view.children.retain(
            |n| !matches!(n, Node::Element(e) if matches!(e.local(), "pane" | "selection")),
        );
        if now == (0, 0) {
            continue;
        }
        let corner = Rect::cell(now.0 + 1, now.1 + 1).to_a1();
        let active = match now {
            (0, _) => "topRight",
            (_, 0) => "bottomLeft",
            _ => "bottomRight",
        };
        let mut pane = Element::new("pane");
        for (name, lines) in [("xSplit", now.1), ("ySplit", now.0)] {
            if lines > 0 {
                pane.set(name, lines);
            }
        }
        let pane = pane
            .with("topLeftCell", &corner)
            .with("activePane", active)
            .with("state", "frozen");
        let selection = Element::new("selection")
            .with("pane", active)
            .with("activeCell", &corner)
            .with("sqref", &corner);
        view.children.insert(0, Node::Element(selection));
        view.children.insert(0, Node::Element(pane));
    }
    views
}

fn format_properties(kept: Option<&Element>, extra: &SheetExtra) -> Element {
    let mut e = kept.cloned().unwrap_or_else(|| {
        Element::new("sheetFormatPr").with("defaultRowHeight", ops::DEFAULT_HEIGHT)
    });
    let rows = extra.row_groups.values().map(|g| g.0).max().unwrap_or(0);
    let cols = extra.col_groups.iter().map(|g| g.2).max().unwrap_or(0);
    for (name, level) in [("outlineLevelRow", rows), ("outlineLevelCol", cols)] {
        if level > 0 {
            e.set(name, level);
        } else {
            e.unset(name);
        }
    }
    e
}

/// The list of columns, cut where a group starts or ends.
fn columns(sheet: &Worksheet, extra: &SheetExtra) -> Option<Element> {
    let mut cuts = BTreeSet::new();
    let spans = sheet.cols.iter().map(|c| (c.min, c.max));
    for (min, max) in spans.chain(extra.col_groups.iter().map(|g| (g.0, g.1))) {
        cuts.insert(min);
        cuts.insert(max + 1);
    }
    let cuts: Vec<i32> = cuts.into_iter().collect();
    let mut sorted: Vec<_> = sheet.cols.iter().collect();
    sorted.sort_by_key(|c| c.min);
    let mut list = Element::new("cols");
    for pair in cuts.windows(2) {
        let (min, max) = (pair[0], pair[1] - 1);
        let at = sorted.partition_point(|c| c.max < min);
        let col = sorted.get(at).filter(|c| c.min <= min);
        let group = extra.col_groups.iter().find(|g| (g.0..=g.1).contains(&min));
        if col.is_none() && group.is_none() {
            continue;
        }
        let default = extra.default_width.unwrap_or(ops::DEFAULT_WIDTH);
        let mut e = Element::new("col").with("min", min).with("max", max);
        e.set("width", col.map_or(default, |c| c.width));
        if let Some(style) = col.and_then(|c| c.style).filter(|s| *s != 0) {
            e.set("style", style);
        }
        if col.is_some_and(|c| c.hidden) {
            e.set("hidden", 1);
        }
        if col.is_some_and(|c| c.custom_width) {
            e.set("customWidth", 1);
        }
        if let Some((_, _, level, closed)) = group {
            if *level > 0 {
                e.set("outlineLevel", level);
            }
            if *closed {
                e.set("collapsed", 1);
            }
        }
        list = list.child(e);
    }
    (!list.children.is_empty()).then_some(list)
}

fn links(sheet: &Worksheet, rels: &mut Rels) -> Option<Element> {
    if sheet.links.is_empty() {
        return None;
    }
    let sorted: BTreeMap<_, _> = sheet.links.iter().collect();
    let mut list = Element::new("hyperlinks");
    let mut known: HashMap<&str, String> = HashMap::new();
    let kind = format!("{OFFICE_RELS}/hyperlink");
    for ((row, col), link) in sorted {
        let mut e = Element::new("hyperlink").with("ref", Rect::cell(*row, *col).to_a1());
        let tooltip = match link {
            Link::External { target, tooltip } => {
                let (address, place) = match target.split_once('#') {
                    Some((address, place)) if !address.is_empty() => (address, Some(place)),
                    _ => (target.as_str(), None),
                };
                let id = known.entry(address).or_insert_with(|| {
                    // Spaces and quotes have no place in an address.
                    let address = address.replace(' ', "%20").replace('"', "%22");
                    rels.add_as(&kind, &address, true)
                });
                e.set("r:id", id);
                if let Some(place) = place {
                    e.set("location", place);
                }
                tooltip
            }
            Link::Internal { location, tooltip } => {
                e.set("location", location);
                tooltip
            }
        };
        if let Some(tooltip) = tooltip {
            e.set("tooltip", tooltip);
        }
        list = list.child(e);
    }
    Some(list)
}

// --- Elements of the style sheet ------------------------------------------------------------

/// Adds the entries of a list that the opened file did not have.
fn append(
    root: &mut Element,
    name: &str,
    count: usize,
    make: impl Fn(&[Element], usize) -> Element,
) {
    let list = style_list(root, name);
    let old: Vec<Element> = list.elements().cloned().collect();
    for i in old.len()..count {
        list.children.push(Node::Element(make(&old, i)));
    }
}

/// The entry of the opened file that a new one was made from.
fn base<'a>(
    list: &'a [Element],
    origins: &HashMap<i32, i32>,
    i: usize,
) -> Option<(usize, &'a Element)> {
    let root = to_usize(root_of(origins, to_i32(i)));
    list.get(root).map(|e| (root, e))
}

const FONT_PARTS: [&str; 15] = [
    "b",
    "i",
    "strike",
    "condense",
    "extend",
    "outline",
    "shadow",
    "u",
    "vertAlign",
    "sz",
    "color",
    "name",
    "family",
    "charset",
    "scheme",
];

fn font_element(list: &[Element], styles: &Styles, origins: &Origins, i: usize) -> Element {
    let font = &styles.fonts[i];
    let from = base(list, &origins.fonts, i);
    let old = from.and_then(|(at, _)| styles.fonts.get(at));
    let mut e = from.map_or_else(|| Element::new("font"), |(_, e)| e.clone());
    let mut set = |name: &str, changed: bool, new: Option<Element>| {
        if changed {
            e.children
                .retain(|n| !matches!(n, Node::Element(e) if e.local() == name));
            e.children.extend(new.map(Node::Element));
        }
    };
    let changed = |same: fn(&Font, &Font) -> bool| old.is_none_or(|old| !same(old, font));
    let flag = |name: &str, on: bool| on.then(|| Element::new(name));
    set("b", changed(|a, b| a.b == b.b), flag("b", font.b));
    set("i", changed(|a, b| a.i == b.i), flag("i", font.i));
    set(
        "strike",
        changed(|a, b| a.strike == b.strike),
        flag("strike", font.strike),
    );
    set("u", changed(|a, b| a.u == b.u), flag("u", font.u));
    let val = |name: &str, value: String| Some(Element::new(name).with("val", value));
    set(
        "sz",
        changed(|a, b| a.sz == b.sz),
        val("sz", font.sz.to_string()),
    );
    set(
        "color",
        changed(|a, b| a.color == b.color),
        color_element("color", &font.color),
    );
    let renamed = changed(|a, b| a.name == b.name);
    set("name", renamed, val("name", font.name.clone()));
    set("family", renamed, val("family", font.family.to_string()));
    set("charset", renamed, None);
    let scheme = match font.scheme {
        FontScheme::None => None,
        _ => val("scheme", font.scheme.to_string()),
    };
    // Only a font of the theme has a scheme, and new fonts have a name of their own.
    set("scheme", renamed, scheme.filter(|_| old.is_some()));
    e.children.sort_by_key(|n| match n {
        Node::Element(e) => FONT_PARTS.iter().position(|p| *p == e.local()),
        Node::Text(_) => None,
    });
    e
}

fn fill_element(fill: &Fill) -> Element {
    let pattern = match color_element("fgColor", &fill.color) {
        Some(color) => Element::new("patternFill")
            .with("patternType", "solid")
            .child(color)
            .child(Element::new("bgColor").with("indexed", 64)),
        None => Element::new("patternFill").with("patternType", "none"),
    };
    Element::new("fill").child(pattern)
}

fn line_name(style: &BorderStyle) -> &'static str {
    match style {
        BorderStyle::Thin => "thin",
        BorderStyle::Medium => "medium",
        BorderStyle::Thick => "thick",
        BorderStyle::Double => "double",
        BorderStyle::Dotted => "dotted",
        BorderStyle::SlantDashDot => "slantDashDot",
        BorderStyle::MediumDashed => "mediumDashed",
        BorderStyle::MediumDashDotDot => "mediumDashDotDot",
        BorderStyle::MediumDashDot => "mediumDashDot",
    }
}

fn border_element(list: &[Element], styles: &Styles, origins: &Origins, i: usize) -> Element {
    let border = &styles.borders[i];
    let from = base(list, &origins.borders, i);
    let plain = Border::default();
    let old = from.and_then(|(at, _)| styles.borders.get(at));
    let old = old.unwrap_or(&plain);
    let mut e = from.map_or_else(|| Element::new("border"), |(_, e)| e.clone());
    let sides: [(&str, &Option<BorderItem>, &Option<BorderItem>); 5] = [
        ("left", &old.left, &border.left),
        ("right", &old.right, &border.right),
        ("top", &old.top, &border.top),
        ("bottom", &old.bottom, &border.bottom),
        ("diagonal", &old.diagonal, &border.diagonal),
    ];
    for (name, old, new) in sides {
        let mut side = Element::new(name);
        if let Some(item) = new {
            side.set("style", line_name(&item.style));
            let color = color_element("color", &item.color);
            let color = color.unwrap_or_else(|| Element::new("color").with("auto", 1));
            side = side.child(color);
        }
        match e.find_mut(name) {
            Some(slot) if old != new => *slot = side,
            Some(_) => {}
            None => {
                // Sides have a fixed order, and all come before the inner lines of tables.
                let order = ["start", "end", "left", "right", "top", "bottom", "diagonal"];
                let rank = |n: &str| order.iter().position(|o| *o == n).unwrap_or(9);
                let at = e
                    .children
                    .iter()
                    .position(|n| matches!(n, Node::Element(e) if rank(e.local()) > rank(name)));
                let at = at.unwrap_or(e.children.len());
                e.children.insert(at, Node::Element(side));
            }
        }
    }
    e
}

fn format_element(list: &[Element], styles: &Styles, origins: &Origins, i: usize) -> Element {
    let xf = &styles.cell_xfs[i];
    let from = base(list, &origins.formats, i);
    let old = from.and_then(|(at, _)| styles.cell_xfs.get(at));
    let mut e = from.map_or_else(|| Element::new("xf"), |(_, e)| e.clone());
    e.set("numFmtId", xf.num_fmt_id);
    e.set("fontId", xf.font_id);
    e.set("fillId", xf.fill_id);
    e.set("borderId", xf.border_id);
    e.set("xfId", xf.xf_id);
    let plain = CellXfs::default();
    let old = old.unwrap_or(&plain);
    let mut apply = |name: &str, changed: bool| {
        if changed {
            e.set(name, 1);
        }
    };
    apply("applyNumberFormat", old.num_fmt_id != xf.num_fmt_id);
    apply("applyFont", old.font_id != xf.font_id);
    apply("applyFill", old.fill_id != xf.fill_id);
    apply("applyBorder", old.border_id != xf.border_id);
    apply("applyAlignment", old.alignment != xf.alignment);
    if xf.quote_prefix {
        e.set("quotePrefix", 1);
    } else {
        e.unset("quotePrefix");
    }
    if old.alignment != xf.alignment {
        let new = xf.alignment.clone().unwrap_or_default();
        let mut alignment = e
            .find("alignment")
            .cloned()
            .unwrap_or_else(|| Element::new("alignment"));
        let usual = Alignment::default();
        let mut set = |name: &str, value: Option<String>| match value {
            Some(value) => alignment.set(name, value),
            None => alignment.unset(name),
        };
        let horizontal = new.horizontal != HorizontalAlignment::General;
        set("horizontal", horizontal.then(|| new.horizontal.to_string()));
        let vertical = new.vertical != VerticalAlignment::Bottom;
        set("vertical", vertical.then(|| new.vertical.to_string()));
        let wrap = new.wrap_text != usual.wrap_text;
        set("wrapText", wrap.then(|| "1".to_owned()));
        e.children
            .retain(|n| !matches!(n, Node::Element(e) if e.local() == "alignment"));
        if !alignment.attrs.is_empty() {
            e.children.insert(0, Node::Element(alignment));
        }
    }
    e
}

// --- Tables, notes and fixed parts ----------------------------------------------------------

fn column_formulas(engine: &Engine, index: usize) -> Vec<ColumnFormula> {
    let columns = engine.column_formulas(index);
    if columns.is_empty() {
        return Vec::new();
    }
    let mut reader = FormulaReader::of(engine);
    let name = &engine.sheet(index).name;
    let columns = columns.into_iter().filter_map(|(cells, text)| {
        Some(ColumnFormula {
            cells,
            stored: reader.read(&text, name, cells.r1, cells.c1, false)?,
            text,
        })
    });
    columns.collect()
}

/// The hidden shapes Excel shows comments in.
fn note_shapes(notes: &[Rect]) -> String {
    let mut xml = String::from(
        "<xml xmlns:v=\"urn:schemas-microsoft-com:vml\" \
         xmlns:o=\"urn:schemas-microsoft-com:office:office\" \
         xmlns:x=\"urn:schemas-microsoft-com:office:excel\">\
         <v:shapetype id=\"_x0000_t202\" coordsize=\"21600,21600\" o:spt=\"202\" \
         path=\"m,l,21600r21600,l21600,xe\"><v:stroke joinstyle=\"miter\"/>\
         <v:path gradientshapeok=\"t\" o:connecttype=\"rect\"/></v:shapetype>",
    );
    for (at, cell) in notes.iter().enumerate() {
        let (row, col) = (cell.r1 - 1, cell.c1 - 1);
        let _ = write!(
            xml,
            "<v:shape id=\"_x0000_s{}\" type=\"#_x0000_t202\" \
             style=\"position:absolute;width:144px;height:79px;z-index:{};visibility:hidden\" \
             fillcolor=\"#ffffe1\" o:insetmode=\"auto\"><v:fill color2=\"#ffffe1\"/>\
             <v:shadow color=\"black\" obscured=\"t\"/><v:path o:connecttype=\"none\"/>\
             <v:textbox style=\"mso-direction-alt:auto\"/><x:ClientData ObjectType=\"Note\">\
             <x:MoveWithCells/><x:SizeWithCells/>\
             <x:Anchor>{}, 15, {}, 2, {}, 15, {}, 1</x:Anchor><x:AutoFill>False</x:AutoFill>\
             <x:Row>{row}</x:Row><x:Column>{col}</x:Column></x:ClientData></v:shape>",
            1025 + at,
            at + 1,
            col + 1,
            (row - 1).max(0),
            col + 3,
            (row - 1).max(0) + 4,
        );
    }
    xml.push_str("</xml>");
    xml
}

/// The part that tells Excel which formulas may fill the cells next to them.
fn dynamic_metadata() -> String {
    format!(
        "{XML_HEAD}<metadata xmlns=\"{MAIN_NS}\" \
         xmlns:xda=\"http://schemas.microsoft.com/office/spreadsheetml/2017/dynamicarray\">\
         <metadataTypes count=\"1\"><metadataType name=\"XLDAPR\" minSupportedVersion=\"120000\" \
         copy=\"1\" pasteAll=\"1\" pasteValues=\"1\" merge=\"1\" splitFirst=\"1\" rowColShift=\"1\" \
         clearFormats=\"1\" clearComments=\"1\" assign=\"1\" coerce=\"1\" cellMeta=\"1\"/>\
         </metadataTypes><futureMetadata name=\"XLDAPR\" count=\"1\"><bk><extLst>\
         <ext uri=\"{{bdbb8cdc-fa1e-496e-a857-3c3f30c029c3}}\">\
         <xda:dynamicArrayProperties fDynamic=\"1\" fCollapsed=\"0\"/></ext></extLst></bk>\
         </futureMetadata><cellMetadata count=\"1\"><bk><rc t=\"1\" v=\"0\"/></bk></cellMetadata>\
         </metadata>"
    )
}

/// The colors and fonts of a new workbook, those of Office.
fn theme() -> String {
    let colors = [
        ("dk1", "000000"),
        ("lt1", "FFFFFF"),
        ("dk2", "44546A"),
        ("lt2", "E7E6E6"),
        ("accent1", "4472C4"),
        ("accent2", "ED7D31"),
        ("accent3", "A5A5A5"),
        ("accent4", "FFC000"),
        ("accent5", "5B9BD5"),
        ("accent6", "70AD47"),
        ("hlink", "0563C1"),
        ("folHlink", "954F72"),
    ];
    let mut scheme = String::new();
    for (name, rgb) in colors {
        let _ = write!(scheme, "<a:{name}><a:srgbClr val=\"{rgb}\"/></a:{name}>");
    }
    let font = |kind: &str, name: &str| {
        format!(
            "<a:{kind}><a:latin typeface=\"{name}\"/><a:ea typeface=\"\"/><a:cs typeface=\"\"/></a:{kind}>"
        )
    };
    let fill = "<a:solidFill><a:schemeClr val=\"phClr\"/></a:solidFill>";
    let line = format!("<a:ln w=\"9525\">{fill}</a:ln>");
    let effect = "<a:effectStyle><a:effectLst/></a:effectStyle>";
    format!(
        "{XML_HEAD}<a:theme xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" \
         name=\"Office\"><a:themeElements><a:clrScheme name=\"Office\">{scheme}</a:clrScheme>\
         <a:fontScheme name=\"Office\">{}{}</a:fontScheme><a:fmtScheme name=\"Office\">\
         <a:fillStyleLst>{fill}{fill}{fill}</a:fillStyleLst>\
         <a:lnStyleLst>{line}{line}{line}</a:lnStyleLst>\
         <a:effectStyleLst>{effect}{effect}{effect}</a:effectStyleLst>\
         <a:bgFillStyleLst>{fill}{fill}{fill}</a:bgFillStyleLst></a:fmtScheme>\
         </a:themeElements></a:theme>",
        font("majorFont", "Calibri Light"),
        font("minorFont", "Calibri"),
    )
}

/// The time now as `2026-01-31T14:30:00Z`.
fn now_utc() -> String {
    let since = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    let seconds = since.map_or(0, |d| d.as_secs());
    let (days, rest) = (seconds / 86_400, seconds % 86_400);
    // Days are counted from the first of March, so that a leap day comes last.
    let z = days + 719_468;
    let era = z / 146_097;
    let day = z % 146_097;
    let year_of_era = (day - day / 1460 + day / 36_524 - day / 146_096) / 365;
    let day_of_year = day - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month = (5 * day_of_year + 2) / 153;
    let date = day_of_year - (153 * month + 2) / 5 + 1;
    let month = if month < 10 { month + 3 } else { month - 9 };
    let year = year_of_era + era * 400 + u64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{date:02}T{:02}:{:02}:{:02}Z",
        rest / 3600,
        rest / 60 % 60,
        rest % 60
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_xml_cannot_hold_is_written_in_code() {
        let mut out = String::new();
        push_text(&mut out, "a\u{7}b_x000D_<");
        assert_eq!(out, "a_x0007_b_x005F_x000D_&lt;");
    }

    #[test]
    fn the_time_is_a_time() {
        let now = now_utc();
        assert_eq!(now.len(), 20);
        assert!(("2026-01-01".."2100").contains(&now.as_str()), "{now}");
    }
}
