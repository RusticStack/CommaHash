//! What a workbook holds besides the cells and styles IronCalc knows: charts, names, comments, pictures
//! and every other piece of the opened file that goes back into the saved one.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use super::chart::Chart;
use super::package::Rel;
use super::refs::{self, Axis, Edit, Host, Rect, Shift, Stored};
use super::xml::{Element, Node};

/// A cell by row and column, 1-based.
pub(super) type Spot = (i32, i32);

/// The state besides the model. Cloning it is cheap, so every step of the history can hold one.
#[derive(Debug, Clone, Default)]
pub(super) struct Extras {
    sheets: Arc<BTreeMap<u32, Arc<SheetExtra>>>,
    pub(super) charts: Arc<Vec<Arc<Chart>>>,
    pub(super) names: Arc<Vec<Name>>,
    /// Parts that name cells: tables, pivot tables and charts that are only carried along.
    pub(super) docs: Arc<BTreeMap<String, Arc<Element>>>,
    /// What an edit made impossible to keep, in plain words.
    pub(super) lost: Arc<BTreeSet<&'static str>>,
}

/// A name for cells or a formula.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct Name {
    pub(super) name: String,
    /// The formula in A1 form, without `=`.
    pub(super) formula: String,
    /// The sheet it is limited to.
    pub(super) sheet: Option<u32>,
    /// The other attributes, such as `hidden` and `comment`.
    pub(super) attrs: Vec<(String, String)>,
}

/// What a sheet holds besides its cells.
#[derive(Debug, Clone, Default)]
pub(super) struct SheetExtra {
    /// The part it was read from.
    pub(super) part: Option<String>,
    /// The attributes of its root element.
    pub(super) root: Vec<(String, String)>,
    /// The elements of the sheet that nothing here reads, as they were.
    pub(super) kept: Vec<Element>,
    pub(super) rels: Vec<Rel>,
    /// The drawing without the charts that are edited here.
    pub(super) drawing: Option<Drawing>,
    pub(super) comments: Option<Part>,
    pub(super) threads: Option<Part>,
    /// The shapes of comments and form controls. Without it, those of comments are drawn anew.
    pub(super) vml: Option<Part>,
    /// Formulas the engine cannot calculate, in stored form. Their cells hold the last value.
    pub(super) idle: BTreeMap<Spot, Arc<str>>,
    /// Outline levels of rows and columns, and whether a group is closed at them.
    pub(super) row_groups: BTreeMap<i32, (u8, bool)>,
    pub(super) col_groups: Vec<(i32, i32, u8, bool)>,
    /// It may hold array formulas with a fixed range.
    pub(super) fixed_arrays: bool,
    /// Rows or columns were put in or taken out since the file was opened.
    pub(super) moved: bool,
    /// The default sizes in the units of the file, if it gives them.
    pub(super) default_width: Option<f64>,
    pub(super) default_height: Option<f64>,
}

#[derive(Debug, Clone)]
pub(super) struct Part {
    pub(super) name: String,
    pub(super) root: Element,
}

#[derive(Debug, Clone)]
pub(super) struct Drawing {
    pub(super) part: Part,
    pub(super) rels: Vec<Rel>,
}

impl Extras {
    pub(super) fn same(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.sheets, &other.sheets)
            && Arc::ptr_eq(&self.charts, &other.charts)
            && Arc::ptr_eq(&self.lost, &other.lost)
            && self.same_names(other)
    }

    /// Whether what formulas can name is the same: names and tables.
    pub(super) fn same_names(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.names, &other.names) && Arc::ptr_eq(&self.docs, &other.docs)
    }

    /// Whether the tables are the same.
    pub(super) fn same_tables(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.sheets, &other.sheets) && Arc::ptr_eq(&self.docs, &other.docs)
    }

    /// The parts of the tables of a sheet.
    pub(super) fn tables_on(&self, id: u32) -> Vec<String> {
        let rels = self.sheet(id).into_iter().flat_map(|s| &s.rels);
        let tables = rels.filter(|r| r.is("table"));
        tables.map(|r| r.target.clone()).collect()
    }

    /// The parts of all tables.
    pub(super) fn table_parts(&self) -> Vec<String> {
        let sheets = self.sheets.keys();
        sheets.flat_map(|id| self.tables_on(*id)).collect()
    }

    pub(super) fn sheet(&self, id: u32) -> Option<&SheetExtra> {
        self.sheets.get(&id).map(|s| &**s)
    }

    pub(super) fn sheet_mut(&mut self, id: u32) -> &mut SheetExtra {
        let sheets = Arc::make_mut(&mut self.sheets);
        Arc::make_mut(sheets.entry(id).or_default())
    }

    pub(super) fn remove_sheet(&mut self, id: u32) {
        Arc::make_mut(&mut self.sheets).remove(&id);
        if self.charts.iter().any(|c| c.sheet == id) {
            Arc::make_mut(&mut self.charts).retain(|c| c.sheet != id);
        }
        if self.names.iter().any(|n| n.sheet == Some(id)) {
            Arc::make_mut(&mut self.names).retain(|n| n.sheet != Some(id));
        }
    }

    pub(super) fn lose(&mut self, what: &'static str) {
        if !self.lost.contains(what) {
            Arc::make_mut(&mut self.lost).insert(what);
        }
    }

    /// Makes everything follow an edit. `own` gives the name a sheet had before it by its id.
    pub(super) fn follow(&mut self, edit: &Edit, own: &dyn Fn(u32) -> String) {
        let ids: Vec<u32> = self.sheets.keys().copied().collect();
        for id in ids {
            let name = own(id);
            let mut sheet = self.sheets[&id].as_ref().clone();
            if sheet.follow(edit, &name) {
                *self.sheet_mut(id) = sheet;
            }
        }
        let names: Vec<Name> = self
            .names
            .iter()
            .map(|name| Name {
                formula: edit
                    .formula(&name.formula, "")
                    .unwrap_or_else(|| name.formula.clone()),
                ..name.clone()
            })
            .collect();
        if names != *self.names {
            self.names = Arc::new(names);
        }
        let charts: Vec<Arc<Chart>> = self
            .charts
            .iter()
            .map(|chart| match chart.followed(edit, &own(chart.sheet)) {
                Some(changed) => Arc::new(changed),
                None => Arc::clone(chart),
            })
            .collect();
        let same = |(a, b): (&Arc<Chart>, &Arc<Chart>)| Arc::ptr_eq(a, b);
        if !charts.iter().zip(self.charts.iter()).all(same) {
            self.charts = Arc::new(charts);
        }
        let mut docs = BTreeMap::new();
        for (part, root) in self.docs.iter() {
            let mut changed = root.as_ref().clone();
            if follow_doc(&mut changed, edit) {
                docs.insert(part.clone(), Arc::new(changed));
            }
        }
        for id in self.sheets.keys() {
            let name = own(*id);
            for part in self.tables_on(*id) {
                let Some(root) = self.docs.get(&part) else {
                    continue;
                };
                let mut table = root.as_ref().clone();
                let mut moved = false;
                table.walk_mut(&mut |e| {
                    if matches!(e.local(), "calculatedColumnFormula" | "totalsRowFormula")
                        && let Some(text) = edit.formula(&e.text(), &name)
                    {
                        e.set_text(&text);
                        moved = true;
                    }
                });
                if moved {
                    docs.insert(part, Arc::new(table));
                }
            }
        }
        if !docs.is_empty() {
            Arc::make_mut(&mut self.docs).extend(docs);
        }
    }
}

impl SheetExtra {
    /// Makes the sheet, whose name was `own`, follow an edit. Returns whether anything changed.
    fn follow(&mut self, edit: &Edit, own: &str) -> bool {
        let shift = match edit {
            Edit::Shift { sheet, shift } if refs::same_sheet(sheet, own) => Some(*shift),
            _ => None,
        };
        let mut changed = false;
        for element in &mut self.kept {
            if let Some(shift) = shift {
                element.walk_mut(&mut |e| reanchor(e, shift));
            }
            element.walk_mut(&mut |e| changed |= follow_formulas(e, edit, own));
        }
        let mut idle = BTreeMap::new();
        for (&(row, col), text) in &self.idle {
            let Some((new_row, new_col)) = (match shift {
                Some(shift) => shift.cell(row, col),
                None => Some((row, col)),
            }) else {
                continue;
            };
            let host = |row, col| Host {
                sheet: own,
                row,
                col,
            };
            let stored = Stored::parse(text);
            let edited = stored.edited(edit, host(row, col), host(new_row, new_col));
            let text = edited.map_or_else(|| Arc::clone(text), Arc::from);
            idle.insert((new_row, new_col), text);
        }
        if idle != self.idle {
            self.idle = idle;
            changed = true;
        }
        let Some(shift) = shift else {
            return changed;
        };

        self.moved = true;
        self.kept.retain_mut(|e| shift_kept(e, shift));
        if let Some(drawing) = &mut self.drawing {
            for anchor in drawing.part.root.elements_mut() {
                shift_anchor(anchor, shift);
            }
        }
        for part in [&mut self.comments, &mut self.threads]
            .into_iter()
            .flatten()
        {
            shift_refs(&mut part.root, shift);
        }
        if let Some(vml) = &mut self.vml {
            move_notes(&mut vml.root, &|(row, col)| shift.cell(row, col));
        }
        if shift.axis == Axis::Row {
            let groups = std::mem::take(&mut self.row_groups);
            let moved = groups
                .into_iter()
                .filter_map(|(row, group)| Some((shift.index(row)?, group)));
            self.row_groups = moved.collect();
        } else {
            let groups = std::mem::take(&mut self.col_groups);
            let moved = groups.into_iter().filter_map(|(a, b, level, closed)| {
                let (a, b) = shift.span(a, b)?;
                Some((a, b, level, closed))
            });
            self.col_groups = moved.collect();
        }
        true
    }
}

impl SheetExtra {
    /// What a copy of the sheet takes along, and whether something could not be copied. Tables,
    /// pivot tables and controls have names and numbers that only one sheet may use.
    pub(super) fn copied(&self, edit: &Edit) -> (Self, bool) {
        let mut copy = self.clone();
        let mut left_out = false;
        copy.part = None;
        copy.threads = None;
        copy.vml = None;
        copy.kept.retain(|e| {
            // These can be in a choice between versions.
            let controls = e.any(&|e| matches!(e.local(), "controls" | "oleObjects"));
            left_out |= controls;
            let single = matches!(
                e.local(),
                "tableParts" | "legacyDrawing" | "legacyDrawingHF" | "customProperties"
            );
            !controls && !single
        });
        for e in &mut copy.kept {
            if e.local() == "extLst" {
                e.children.retain(|node| match node {
                    Node::Element(ext) => {
                        !ext.any(&|e| matches!(e.local(), "slicerList" | "timelineRefs" | "slicer"))
                    }
                    Node::Text(_) => false,
                });
            }
        }
        copy.kept
            .retain(|e| e.local() != "extLst" || e.elements().next().is_some());
        copy.rels
            .retain(|r| r.is("printerSettings") || r.is("image"));
        if let Some(comments) = &mut copy.comments {
            comments.name.clear();
        }
        if let Some(drawing) = &mut copy.drawing {
            drawing.part.name.clear();
            drawing.part.root.children.retain(|node| match node {
                Node::Element(anchor) => {
                    // Controls have a shape here too, with a `compatExt`.
                    let single = anchor.any(&|e| matches!(e.local(), "graphicFrame" | "compatExt"));
                    left_out |= single;
                    !single
                }
                Node::Text(_) => false,
            });
        }
        for element in &mut copy.kept {
            element.walk_mut(&mut |e| {
                follow_formulas(e, edit, "");
            });
        }
        (copy, left_out)
    }

    /// Moves comments with the cells they are on.
    pub(super) fn move_comments(&mut self, new_spot: &dyn Fn(Spot) -> Spot) {
        if let Some(vml) = &mut self.vml {
            move_notes(&mut vml.root, &|spot| Some(new_spot(spot)));
        }
        for part in [&mut self.comments, &mut self.threads]
            .into_iter()
            .flatten()
        {
            part.root.walk_mut(&mut |e| {
                let cell = e.attr("ref").and_then(refs::parse_range);
                if let Some(cell) = cell {
                    let (row, col) = new_spot((cell.r1, cell.c1));
                    e.set("ref", Rect::cell(row, col).to_a1());
                }
            });
            // Readers expect comments from top to bottom.
            if let Some(list) = part.root.find_mut("commentList") {
                list.children.sort_by_key(|node| match node {
                    Node::Element(e) => e
                        .attr("ref")
                        .and_then(refs::parse_range)
                        .map_or((0, 0), |r| (r.r1, r.c1)),
                    Node::Text(_) => (0, 0),
                });
            }
        }
    }
}

/// Moves the shapes of comments with their cells, and removes those whose cells are gone.
fn move_notes(root: &mut Element, new_spot: &dyn Fn(Spot) -> Option<Spot>) {
    root.children.retain_mut(|node| {
        let Node::Element(shape) = node else {
            return true;
        };
        let Some(data) = shape.find_mut("ClientData") else {
            return true;
        };
        if data.attr("ObjectType") != Some("Note") {
            return true;
        }
        let place = |data: &Element, name: &str| -> Option<i32> {
            data.find(name)?.text().trim().parse().ok()
        };
        let (Some(row), Some(col)) = (place(data, "Row"), place(data, "Column")) else {
            return true;
        };
        let Some((new_row, new_col)) = new_spot((row + 1, col + 1)) else {
            return false;
        };
        let (down, right) = (new_row - 1 - row, new_col - 1 - col);
        for (name, value) in [("Row", new_row - 1), ("Column", new_col - 1)] {
            if let Some(slot) = data.find_mut(name) {
                slot.set_text(&value.to_string());
            }
        }
        if let Some(anchor) = data.find_mut("Anchor") {
            // Column, offset, row and offset of the first corner, then of the second.
            let text = anchor.text();
            let numbers = text.split(',').enumerate().map(|(at, n)| {
                let n: i32 = n.trim().parse().unwrap_or(0);
                let moved = match at % 4 {
                    0 => (n + right).max(0),
                    2 => (n + down).max(0),
                    _ => n,
                };
                moved.to_string()
            });
            let moved: Vec<String> = numbers.collect();
            anchor.set_text(&moved.join(", "));
        }
        true
    });
}

/// Moves a table with the rows or columns of its sheet, or returns `None` if it cannot stay a table.
pub(super) fn shift_table(table: &Element, shift: Shift) -> Option<Element> {
    let mut table = table.clone();
    let rect = refs::parse_range(table.attr("ref")?)?;
    let flag = |table: &Element, name: &str, usual: bool| {
        table.attr(name).map_or(usual, |value| value != "0")
    };
    let moved = shift.rect(rect)?;
    if shift.axis == Axis::Row {
        let header = flag(&table, "headerRowCount", true);
        if header && shift.index(rect.r1).is_none() {
            return None;
        }
        if flag(&table, "totalsRowCount", false) && shift.index(rect.r2).is_none() {
            table.unset("totalsRowCount");
        }
        // A table keeps at least one row under its header.
        if moved.rows() < 1 + i32::from(header) {
            return None;
        }
    } else {
        let columns = table.find_mut("tableColumns")?;
        let ids = columns
            .elements()
            .filter_map(|c| c.attr("id")?.parse().ok());
        let mut next = ids.max().unwrap_or(0u32) + 1;
        let mut list = Vec::new();
        let old = std::mem::take(&mut columns.children);
        let mut old = old.into_iter().filter(|n| matches!(n, Node::Element(_)));
        for col in rect.c1..=rect.c2 {
            if shift.insert && col == shift.at && col > rect.c1 {
                for _ in 0..shift.count {
                    // The name is taken from the header cell when the file is written.
                    let column = Element::new("tableColumn")
                        .with("id", next)
                        .with("name", format!("Column{next}"));
                    list.push(Node::Element(column));
                    next += 1;
                }
            }
            let column = old.next()?;
            if shift.index(col).is_some() {
                list.push(column);
            }
        }
        columns.children = list;
        let count = columns.elements().count();
        columns.set("count", count);
        // Sorting names its columns by position.
        table
            .children
            .retain(|n| !matches!(n, Node::Element(e) if e.local() == "sortState"));
    }
    table.set("ref", moved.to_a1());
    for name in ["autoFilter", "sortState"] {
        if let Some(part) = table.find_mut(name) {
            shift_kept(part, shift);
        }
    }
    Some(table)
}

/// Moves a pivot table with its sheet, or returns `None` if its cells are gone.
pub(super) fn shift_pivot(pivot: &Element, shift: Shift) -> Option<Element> {
    let mut pivot = pivot.clone();
    let location = pivot.find_mut("location")?;
    let rect = refs::parse_range(location.attr("ref")?)?;
    location.set("ref", shift.rect(rect)?.to_a1());
    Some(pivot)
}

/// Whether the text of an element is a formula: rules of a sheet, sparklines and chart ranges.
fn holds_formula(e: &Element) -> bool {
    matches!(e.local(), "formula" | "formula1" | "formula2" | "f")
}

/// Rewrites the formula an element holds as text, if it is of a kind that does.
fn follow_formulas(e: &mut Element, edit: &Edit, own: &str) -> bool {
    if holds_formula(e) {
        let text = e.text();
        if let Some(changed) = edit.formula(&text, own) {
            e.set_text(&changed);
            return true;
        }
    }
    if e.local() == "cfvo"
        && e.attr("type") == Some("formula")
        && let Some(changed) = e.attr("val").and_then(|v| edit.formula(v, own))
    {
        e.set("val", changed);
        return true;
    }
    false
}

/// Moves a list of blocks and returns it, or `None` if none is left.
fn shift_sqref(text: &str, shift: Shift) -> Option<String> {
    let Some(rects) = refs::parse_sqref(text) else {
        return Some(text.to_owned());
    };
    let moved: Vec<String> = rects
        .into_iter()
        .filter_map(|rect| shift.rect(rect))
        .map(Rect::to_a1)
        .collect();
    (!moved.is_empty()).then(|| moved.join(" "))
}

/// The top left cell of all blocks of a list, which its relative formulas are written for.
fn corner_of(sqref: &str) -> Option<Spot> {
    let rects = refs::parse_sqref(sqref)?;
    let all = rects.into_iter().reduce(|a, b| a.union(&b))?;
    Some((all.r1, all.c1))
}

/// Moves an element of a sheet with its rows or columns. Returns `false` if its cells are gone. The
/// references in its formulas have followed already.
fn shift_kept(e: &mut Element, shift: Shift) -> bool {
    if e.local() == "autoFilter"
        && shift.axis == Axis::Col
        && let Some(rect) = e.attr("ref").and_then(refs::parse_range)
        && shift.rect(rect).is_some_and(|r| r.cols() != rect.cols())
    {
        // Filters name their columns by position.
        e.children.clear();
    }
    // Extensions name their cells in an element of their own.
    let list = e.find("sqref").map(Element::text);
    if let Some(list) = list {
        let Some(moved) = shift_sqref(&list, shift) else {
            return false;
        };
        if let Some(sqref) = e.find_mut("sqref") {
            sqref.set_text(&moved);
        }
    }
    for name in ["sqref", "ref", "activeCell", "topLeftCell"] {
        let Some(list) = e.attr(name).map(str::to_owned) else {
            continue;
        };
        match shift_sqref(&list, shift) {
            Some(moved) => e.set(name, moved),
            None if matches!(name, "activeCell" | "topLeftCell") => e.unset(name),
            None => return false,
        }
    }
    let breaks = match e.local() {
        "rowBreaks" => Some(Axis::Row),
        "colBreaks" => Some(Axis::Col),
        _ => None,
    };
    if breaks == Some(shift.axis) {
        for brk in e.elements_mut() {
            // A break stands after the row or column it names.
            let at = brk.attr("id").and_then(|id| id.parse::<i32>().ok());
            if let Some(at) = at {
                let moved = shift.index(at + 1).unwrap_or(shift.at) - 1;
                brk.set("id", moved.max(1));
            }
        }
        return true;
    }
    if matches!(e.local(), "inputCells" | "cellWatch")
        && let Some(cell) = e.attr("r").map(str::to_owned)
    {
        let Some(moved) = shift_sqref(&cell, shift) else {
            return false;
        };
        e.set("r", moved);
    }

    let had = e.elements().count();
    e.children.retain_mut(|node| match node {
        Node::Element(child) => shift_kept(child, shift),
        Node::Text(_) => true,
    });
    let left = e.elements().count();
    if left < had {
        if e.attr("count").is_some() {
            e.set("count", left);
        }
        // Lists that may not be empty.
        let lists = [
            "dataValidations",
            "conditionalFormattings",
            "sparklineGroups",
            "sparklineGroup",
            "sparklines",
            "protectedRanges",
            "ignoredErrors",
            "cellWatches",
            "ext",
            "extLst",
            "scenario",
            "scenarios",
        ];
        return !lists.contains(&e.local()) || e.elements().any(|c| c.local() != "extLst");
    }
    true
}

/// Rewrites the relative formulas of a rule whose top left cell is about to be taken out: they are
/// written for that cell, and another one takes its place.
fn reanchor(e: &mut Element, shift: Shift) {
    let inner = e.find("sqref").map(Element::text);
    let Some(list) = inner.or_else(|| e.attr("sqref").map(str::to_owned)) else {
        return;
    };
    let after = shift_sqref(&list, shift);
    let (Some(old), Some(new)) = (corner_of(&list), after.as_deref().and_then(corner_of)) else {
        return;
    };
    if shift.insert || shift.cell(old.0, old.1).is_some() {
        return;
    }
    let steps = match shift.axis {
        Axis::Row => (new.0 + shift.count - old.0, 0),
        Axis::Col => (0, new.1 + shift.count - old.1),
    };
    e.walk_mut(&mut |e| {
        if holds_formula(e) {
            let moved = refs::translate(&e.text(), steps.0, steps.1);
            e.set_text(&moved);
        }
    });
}

/// Moves the cells named by `ref` attributes, such as those of comments, and removes the elements
/// whose cells are gone.
fn shift_refs(e: &mut Element, shift: Shift) {
    e.children.retain_mut(|node| {
        let Node::Element(child) = node else {
            return true;
        };
        if let Some(cell) = child.attr("ref").map(str::to_owned) {
            match shift_sqref(&cell, shift) {
                Some(moved) => child.set("ref", moved),
                None => return false,
            }
        }
        shift_refs(child, shift);
        true
    });
}

/// Moves a picture or shape with the cells under it.
fn shift_anchor(anchor: &mut Element, shift: Shift) {
    if anchor.attr("editAs") == Some("absolute") {
        return;
    }
    if anchor.local() == "AlternateContent" {
        anchor.walk_mut(&mut |e| {
            if matches!(e.local(), "twoCellAnchor" | "oneCellAnchor") {
                shift_anchor(e, shift);
            }
        });
        return;
    }
    let tag = match shift.axis {
        Axis::Row => "row",
        Axis::Col => "col",
    };
    let keeps_size = anchor.attr("editAs") == Some("oneCell");
    let place = |anchor: &Element, end: &str| -> Option<i32> {
        anchor.path(&[end, tag])?.text().trim().parse().ok()
    };
    let (Some(from), to) = (place(anchor, "from"), place(anchor, "to")) else {
        return;
    };
    let new_from = shift.index(from + 1).unwrap_or(shift.at) - 1;
    let new_to = to.map(|to| {
        if keeps_size {
            to + new_from - from
        } else {
            (shift.index(to + 1).unwrap_or(shift.at) - 1).max(new_from)
        }
    });
    for (end, value) in [("from", Some(new_from)), ("to", new_to)] {
        let slot = anchor.find_mut(end).and_then(|e| e.find_mut(tag));
        if let (Some(slot), Some(value)) = (slot, value) {
            slot.set_text(&value.max(0).to_string());
        }
    }
}

/// Makes a part that names cells follow an edit. Tables are handled by the sheet they are on.
fn follow_doc(root: &mut Element, edit: &Edit) -> bool {
    let mut changed = false;
    match root.local() {
        "pivotCacheDefinition" => {
            let source = root
                .find_mut("cacheSource")
                .and_then(|s| s.find_mut("worksheetSource"));
            let Some(source) = source else {
                return false;
            };
            let (Some(sheet), Some(cells)) = (source.attr("sheet"), source.attr("ref")) else {
                return false;
            };
            let whole = format!("{}!{cells}", refs::quote_sheet(sheet));
            let Some(moved) = edit.formula(&whole, "") else {
                return false;
            };
            // A source that is gone stays as it was: the pivot table then keeps its last values.
            let token = refs::find_refs(&moved).into_iter().next();
            if let Some((sheet, rect)) = token.and_then(|t| Some((t.sheet.clone()?, t.rect()?))) {
                source.set("sheet", sheet);
                source.set("ref", rect.to_a1());
                changed = true;
            }
        }
        "chartSpace" => root.walk_mut(&mut |e| changed |= follow_formulas(e, edit, "")),
        _ => {}
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::super::xml;
    use super::*;

    fn rows(at: i32, count: i32, insert: bool) -> (Shift, Edit) {
        let shift = Shift {
            axis: Axis::Row,
            at,
            count,
            insert,
        };
        let sheet = "S".to_owned();
        (shift, Edit::Shift { sheet, shift })
    }

    fn after(xml: &str, (shift, edit): &(Shift, Edit)) -> Option<String> {
        let mut e = xml::parse(xml.as_bytes(), false).unwrap();
        e.walk_mut(&mut |e| reanchor(e, *shift));
        e.walk_mut(&mut |e| {
            follow_formulas(e, edit, "S");
        });
        shift_kept(&mut e, *shift).then(|| {
            let mut out = String::new();
            e.write(&mut out);
            out
        })
    }

    #[test]
    fn rules_move_with_their_cells() {
        let rule = "<conditionalFormatting sqref=\"A2:A9 C2\"><cfRule><formula>A2&gt;$B$2</formula></cfRule></conditionalFormatting>";
        let down = after(rule, &rows(1, 3, true)).unwrap();
        assert!(down.contains("sqref=\"A5:A12 C5\""), "{down}");
        assert!(down.contains("A5&gt;$B$5"), "{down}");
        // The first cell goes: the rule is now written for the second.
        let cut = after(rule, &rows(2, 1, false)).unwrap();
        assert!(cut.contains("sqref=\"A2:A8\""), "{cut}");
        assert!(cut.contains("A2&gt;#REF!"), "{cut}");
        assert_eq!(after(rule, &rows(1, 20, false)), None);
    }

    #[test]
    fn a_filter_ends_when_the_number_of_its_columns_changes() {
        let column = |at: i32| {
            let shift = Shift {
                axis: Axis::Col,
                at,
                count: 1,
                insert: true,
            };
            let sheet = "S".to_owned();
            (shift, Edit::Shift { sheet, shift })
        };
        let filter = "<autoFilter ref=\"B1:D9\"><filterColumn colId=\"1\"/></autoFilter>";
        let moved = "<autoFilter ref=\"C1:E9\"><filterColumn colId=\"1\"/></autoFilter>";
        assert_eq!(after(filter, &column(1)).as_deref(), Some(moved));
        let wider = "<autoFilter ref=\"B1:E9\"/>";
        assert_eq!(after(filter, &column(3)).as_deref(), Some(wider));
    }

    #[test]
    fn an_empty_list_goes_and_a_shorter_one_counts_right() {
        let list = "<dataValidations count=\"2\"><dataValidation sqref=\"A1\"/><dataValidation sqref=\"A5\"/></dataValidations>";
        let one = after(list, &rows(1, 1, false)).unwrap();
        assert!(
            one.contains("count=\"1\"") && one.contains("sqref=\"A4\""),
            "{one}"
        );
        assert_eq!(after(list, &rows(1, 9, false)), None);
    }
}
