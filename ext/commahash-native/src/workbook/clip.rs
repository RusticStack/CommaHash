//! Copying, cutting and pasting, inside the application with formulas and looks, and as text with
//! other ones; and filling cells from their neighbours.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use ironcalc_base::expressions::token::Error;
use ironcalc_base::formatter::dates::{date_to_serial_number, from_excel_date};
use ironcalc_base::types::{Cell, MergedCell, Style};

use super::engine::{Engine, Inherited, to_i32, to_usize};
use super::extras::Spot;
use super::input::Typed;
use super::ops::{Formulas, rect_of};
use super::refs::{Axis, Edit, Host, LAST_COL, LAST_ROW, Move, Rect, Stored};
use super::tables;
use super::value::{self, Value};

/// The most cells one copy or paste handles.
const MAX_CELLS: i64 = 2_000_000;

/// The cells last copied anywhere in the application.
static CLIP: Mutex<Option<Arc<Clip>>> = Mutex::new(None);
static NEXT_WORKBOOK: AtomicU64 = AtomicU64::new(1);

/// A number that tells this workbook from every other one that is open.
pub(super) fn workbook_number() -> u64 {
    NEXT_WORKBOOK.fetch_add(1, Ordering::Relaxed)
}

struct Clip {
    text: String,
    workbook: u64,
    sheet: u32,
    rect: Rect,
    /// The state of the workbook at that time, if the cells are to be moved.
    cut_at: Option<u32>,
    cells: Vec<ClipCell>,
    styles: HashMap<i32, Style>,
    merged: Vec<Rect>,
}

struct ClipCell {
    /// Its place in the copied block, from zero.
    row: i32,
    col: i32,
    look: i32,
    content: Content,
}

#[derive(Clone)]
enum Content {
    Empty,
    Number(f64),
    Text(String),
    Bool(bool),
    Error(Error),
    /// A formula in stored form, its value, and whether it is only kept, not calculated.
    Formula(String, Box<Content>, bool),
    /// What a formula in another copied cell filled in, and whether that one names sheets or tables.
    Filled(Box<Content>, bool),
}

/// What of the copied cells a paste takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Part {
    All,
    Values,
    Looks,
}

fn content_of(value: &Value<'_>) -> Content {
    match value {
        Value::Empty => Content::Empty,
        Value::Number(v) => Content::Number(*v),
        Value::Text(v) => Content::Text((*v).to_owned()),
        Value::Bool(v) => Content::Bool(*v),
        Value::Error(v) => Content::Error(v.clone()),
    }
}

/// Whether a formula names sheets or tables, which another workbook does not have.
fn names_others(formula: &str) -> bool {
    formula.contains('!') || tables::names_tables(formula)
}

/// The lines of clipboard text the way every application understands them.
fn normal_text(text: &str) -> String {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    text.strip_suffix('\n').unwrap_or(&text).to_owned()
}

impl Engine {
    /// The cells of a block that exist, for a copy.
    fn block_in_use(&self, index: usize, rect: Rect) -> Rect {
        // Whole rows and columns end with the last cell in use.
        let (rows, cols) = self.used(self.id(index));
        Rect {
            r2: if rect.all_rows() {
                rows.max(1)
            } else {
                rect.r2
            },
            c2: if rect.all_cols() {
                cols.max(1)
            } else {
                rect.c2
            },
            ..rect
        }
    }

    /// Copies cells and returns them as text for other applications.
    pub(super) fn copy(&self, index: usize, rect: Rect, cut: bool) -> Result<String, String> {
        let block = self.block_in_use(index, rect);
        if block.count() > MAX_CELLS {
            return Err("select fewer cells to copy".to_owned());
        }
        let sheet = self.sheet(index);
        let strings = &self.model.workbook.shared_strings;
        let idle = self.extras.sheet(sheet.sheet_id).map(|e| &e.idle);
        let mut text = String::new();
        let mut cells = Vec::new();
        let mut styles: HashMap<i32, Style> = HashMap::new();
        for row in block.r1..=block.r2 {
            if row > block.r1 {
                text.push('\n');
            }
            let mut at = block.c1;
            for (col, cell) in sheet
                .sheet_data
                .cells_in_row_between(row, block.c1, block.c2)
            {
                while at < col {
                    text.push('\t');
                    at += 1;
                }
                let look = cell.get_style();
                let style = styles.entry(look).or_insert_with(|| self.style(look));
                let value = value::value_of(&cell, strings);
                push_field(&mut text, &value::show(&value, &style.num_fmt));
                let mut content = content_of(&value);
                let formula = cell
                    .get_formula()
                    .and_then(|f| sheet.shared_formulas.get(to_usize(f)).cloned());
                if let Some(formula) = formula {
                    content = Content::Formula(formula, Box::new(content), false);
                } else if let Some(formula) = idle.and_then(|idle| idle.get(&(row, col))) {
                    content = Content::Formula(formula.to_string(), Box::new(content), true);
                } else if let Cell::SpillCell { a, .. } = &*cell
                    && block.contains(a.0, a.1)
                {
                    let from = sheet.sheet_data.cell(a.0, a.1);
                    let from = from.and_then(|from| from.get_formula());
                    let from = from.and_then(|f| sheet.shared_formulas.get(to_usize(f)));
                    let named = from.is_some_and(|formula| names_others(formula));
                    content = Content::Filled(Box::new(content), named);
                }
                cells.push(ClipCell {
                    row: row - rect.r1,
                    col: col - rect.c1,
                    look,
                    content,
                });
            }
            while at < block.c2 {
                text.push('\t');
                at += 1;
            }
        }
        // Pasting takes a last line break for the end of the row above it.
        if text.ends_with('\n') {
            text.push('\n');
        }
        let merged = sheet.merged_cells.iter().map(rect_of);
        let merged = merged.filter(|m| rect.encloses(m)).map(|m| Rect {
            r1: m.r1 - rect.r1,
            r2: m.r2 - rect.r1,
            c1: m.c1 - rect.c1,
            c2: m.c2 - rect.c1,
        });
        let clip = Clip {
            text: normal_text(&text),
            workbook: self.number,
            sheet: sheet.sheet_id,
            rect,
            cut_at: cut.then_some(self.revision),
            cells,
            styles,
            merged: merged.collect(),
        };
        *CLIP.lock().unwrap_or_else(PoisonError::into_inner) = Some(Arc::new(clip));
        Ok(text)
    }

    /// Pastes text from the clipboard at a block of cells and returns the cells it filled. If the
    /// text is that of the cells copied last, those are pasted, with their formulas and looks.
    pub(super) fn paste(
        &mut self,
        index: usize,
        target: Rect,
        text: &str,
        part: Part,
    ) -> Result<Rect, String> {
        let clip = CLIP
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
            .filter(|clip| clip.text == normal_text(text));
        let Some(clip) = clip else {
            return self.paste_text(index, target, text);
        };
        let cut = clip.cut_at == Some(self.revision) && clip.workbook == self.number;
        if cut
            && part == Part::All
            && let Ok(from) = self.index_of(clip.sheet)
        {
            let moved = self.move_block(from, clip.rect, index, (target.r1, target.c1))?;
            // The cells have moved, so pasting again copies nothing any more.
            *CLIP.lock().unwrap_or_else(PoisonError::into_inner) = None;
            return Ok(moved);
        }
        let blocks = tiles(target, clip.rect.rows(), clip.rect.cols())?;
        let count = to_i32(clip.cells.len()).max(1);
        if i64::from(count) * i64::from(to_i32(blocks.len())) > MAX_CELLS {
            return Err("select fewer cells to paste into".to_owned());
        }
        let whole = blocks
            .iter()
            .copied()
            .reduce(|a, b| a.union(&b))
            .unwrap_or(target);
        self.check_arrays(index, &whole)?;
        if part == Part::All {
            self.unmerge(index, whole);
        }
        if part != Part::Looks {
            self.drop_links(index, |spot| whole.contains(spot.0, spot.1));
        }
        let inherited = Inherited::of(self.sheet(index));
        for block in &blocks {
            self.paste_block(index, *block, &clip, part, &inherited)?;
        }
        if part == Part::All && !clip.merged.is_empty() {
            self.keep_shell(index, false);
            for block in &blocks {
                let merged = clip.merged.iter().map(|m| MergedCell {
                    row: m.r1 + block.r1,
                    column: m.c1 + block.c1,
                    width: m.cols(),
                    height: m.rows(),
                });
                self.sheet_mut(index).merged_cells.extend(merged);
            }
        }
        Ok(whole)
    }

    fn paste_block(
        &mut self,
        index: usize,
        block: Rect,
        clip: &Clip,
        part: Part,
        inherited: &Inherited,
    ) -> Result<(), String> {
        let id = self.id(index);
        let same = clip.workbook == self.number;
        let mut looks: HashMap<i32, i32> = HashMap::new();
        let mut filled: HashMap<i32, Vec<i32>> = HashMap::new();
        for from in &clip.cells {
            let (row, col) = (block.r1 + from.row, block.c1 + from.col);
            filled.entry(row).or_default().push(col);
            if self.covered_by(index, row, col).is_some() {
                continue;
            }
            let look = match looks.get(&from.look) {
                _ if part == Part::Values => self.look_from(index, row, col, inherited),
                Some(&look) => look,
                None => {
                    let look = match clip.styles.get(&from.look) {
                        Some(style) if !same => self.restyle(0, |s| *s = style.clone()),
                        _ => from.look,
                    };
                    looks.insert(from.look, look);
                    look
                }
            };
            if part == Part::Looks {
                self.set_look(index, (row, col), look, inherited);
                continue;
            }
            // A formula of another workbook only makes sense if its sheets and tables are here too.
            let content = match &from.content {
                Content::Formula(formula, value, _)
                    if part == Part::Values || !same && names_others(formula) =>
                {
                    value.as_ref().clone()
                }
                Content::Filled(value, named) if part == Part::Values || !same && *named => {
                    value.as_ref().clone()
                }
                // The formula fills it again, if nothing is in the way.
                Content::Filled(..) => Content::Empty,
                content => content.clone(),
            };
            match content {
                Content::Formula(formula, value, idle) if idle => {
                    let cell = self.cell_of(&value, look);
                    self.put(index, row, col, Some(cell));
                    let idle = &mut self.extras.sheet_mut(id).idle;
                    idle.insert((row, col), Arc::from(formula));
                }
                Content::Formula(formula, ..) => {
                    let formula = Stored::parse(&formula).to_a1(row, col);
                    self.put_formula(index, (row, col), &formula, look, false)?;
                }
                Content::Empty if look == inherited.look(row, col) => {
                    self.put(index, row, col, None);
                }
                content => {
                    let cell = self.cell_of(&content, look);
                    self.put(index, row, col, Some(cell));
                }
            }
        }
        // Cells that were empty in the copy empty their targets.
        let Some(used) = self.clip(id, block) else {
            return Ok(());
        };
        let gone: Vec<Spot> = {
            let data = &self.sheet(index).sheet_data;
            let rows = used.r1..=used.r2;
            rows.flat_map(|row| {
                let cols = data.cells_in_row_between(row, used.c1, used.c2);
                let kept = filled.get(&row);
                cols.filter(move |(col, _)| !kept.is_some_and(|k| k.binary_search(col).is_ok()))
                    .map(move |(col, _)| (row, col))
            })
            .collect()
        };
        for (row, col) in gone {
            match part {
                Part::All => self.put(index, row, col, None),
                Part::Values => {
                    let look = self.look_from(index, row, col, inherited);
                    let cell = Self::empty_cell(look, row, col, inherited);
                    self.put(index, row, col, cell);
                }
                Part::Looks => self.set_look(index, (row, col), 0, inherited),
            }
        }
        Ok(())
    }

    fn cell_of(&mut self, content: &Content, s: i32) -> Cell {
        match content {
            Content::Number(v) => Cell::NumberCell { v: *v, s },
            Content::Text(text) => self.text_cell(text, s),
            Content::Bool(v) => Cell::BooleanCell { v: *v, s },
            Content::Error(ei) => Cell::ErrorCell { ei: ei.clone(), s },
            Content::Empty | Content::Formula(..) | Content::Filled(..) => Cell::EmptyCell { s },
        }
    }

    fn set_look(&mut self, index: usize, (row, col): Spot, look: i32, inherited: &Inherited) {
        let cell = match self.cell(index, row, col) {
            None | Some(Cell::EmptyCell { .. }) => {
                (look != inherited.look(row, col)).then_some(Cell::EmptyCell { s: look })
            }
            Some(mut cell) => {
                cell.set_style(look);
                Some(cell)
            }
        };
        self.put(index, row, col, cell);
    }

    /// Enters text from another application, one cell for every field.
    fn paste_text(&mut self, index: usize, target: Rect, text: &str) -> Result<Rect, String> {
        let rows = crate::csv::parse_clipboard_text(&normal_text(text));
        let height = to_i32(rows.len()).max(1);
        let width = to_i32(rows.iter().map(Vec::len).max().unwrap_or(1)).max(1);
        if i64::from(height) * i64::from(width) > MAX_CELLS {
            return Err("this is too much to paste at once".to_owned());
        }
        let blocks = tiles(target, height, width)?;
        let count = i64::from(height) * i64::from(width) * i64::from(to_i32(blocks.len()));
        if count > MAX_CELLS {
            return Err("select fewer cells to paste into".to_owned());
        }
        for block in &blocks {
            let mut cells = Vec::new();
            for (row, fields) in (block.r1..).zip(&rows) {
                for col in block.c1..=block.c2 {
                    if self.covered_by(index, row, col).is_some() {
                        continue;
                    }
                    let field = fields.get(to_usize(col - block.c1));
                    cells.push((row, col, field.map_or("", String::as_str)));
                }
            }
            self.enter_pasted(index, &cells)?;
        }
        let whole = blocks.into_iter().reduce(|a, b| a.union(&b));
        Ok(whole.unwrap_or(target))
    }

    /// Enters pasted fields. One that looks like a formula but is none stays as text.
    fn enter_pasted(&mut self, index: usize, cells: &[(i32, i32, &str)]) -> Result<(), String> {
        for &(row, col, field) in cells {
            let formula = field.trim_start().starts_with('=');
            if formula && !self.reads_as_formula(index, (row, col), field) {
                let inherited = Inherited::of(self.sheet(index));
                let look = self.look_from(index, row, col, &inherited);
                let typed = Typed::Text {
                    text: field.to_owned(),
                    quoted: true,
                };
                self.put_typed(index, (row, col), typed, look, &inherited)?;
                continue;
            }
            self.enter(index, &[(row, col, field)])?;
        }
        Ok(())
    }

    /// Moves cells somewhere else. Formulas that read them follow, and theirs stay the same.
    fn move_block(
        &mut self,
        from: usize,
        rect: Rect,
        to: usize,
        (row, col): Spot,
    ) -> Result<Rect, String> {
        let target = Rect {
            r1: row,
            c1: col,
            r2: row + rect.rows() - 1,
            c2: col + rect.cols() - 1,
        };
        if target.r2 > LAST_ROW || target.c2 > LAST_COL {
            return Err("the cells do not fit here".to_owned());
        }
        if from == to && target == rect {
            return Ok(target);
        }
        self.check_arrays(from, &rect)?;
        self.check_arrays(to, &target)?;
        let (from_id, to_id) = (self.id(from), self.id(to));
        let (from_name, to_name) = (self.sheet(from).name.clone(), self.sheet(to).name.clone());
        let edit = Edit::Move(Move {
            from_sheet: from_name.clone(),
            from: rect,
            to_sheet: to_name.clone(),
            rows: target.r1 - rect.r1,
            cols: target.c1 - rect.c1,
        });
        let goes = |(row, col): Spot| (row - rect.r1 + target.r1, col - rect.c1 + target.c1);
        let inside = |spot: &Spot| rect.contains(spot.0, spot.1);

        // Take everything out first: the two blocks may overlap.
        let mut cells = Vec::new();
        if let Some(block) = self.clip(from_id, rect) {
            for row in block.r1..=block.r2 {
                let data = &self.sheet(from).sheet_data;
                let line = data.cells_in_row_between(row, block.c1, block.c2);
                cells.extend(line.map(|(col, cell)| ((row, col), cell.into_owned())));
            }
        }
        let texts = self.sheet(from).shared_formulas.clone();
        let idle: Vec<(Spot, Arc<str>)> = self.extras.sheet(from_id).map_or_else(Vec::new, |e| {
            let kept = e.idle.iter().filter(|(spot, _)| inside(spot));
            kept.map(|(spot, text)| (*spot, Arc::clone(text))).collect()
        });
        let merged = self.sheet(from).merged_cells.iter().map(rect_of);
        let merged: Vec<Rect> = merged.filter(|m| rect.encloses(m)).collect();
        let links = self.sheet(from).links.iter().filter(|(s, _)| inside(s));
        let links: Vec<_> = links.map(|(s, link)| (*s, link.clone())).collect();

        for ((row, col), _) in &cells {
            self.put(from, *row, *col, None);
        }
        if let Some(block) = self.clip(to_id, target) {
            for row in block.r1..=block.r2 {
                let data = &self.sheet(to).sheet_data;
                let line = data.cells_in_row_between(row, block.c1, block.c2);
                let cols: Vec<i32> = line.map(|(col, _)| col).collect();
                for col in cols {
                    self.put(to, row, col, None);
                }
            }
        }
        self.unmerge(from, rect);
        self.unmerge(to, target);
        self.drop_links(to, |spot| target.contains(spot.0, spot.1));
        for index in 0..self.sheets().len() {
            self.follow_in_cells(index, &edit);
        }

        let mut formulas = Formulas::of(self.sheet(to));
        let follow = |text: &str, spot: Spot| -> String {
            let new = goes(spot);
            let old_host = Host {
                sheet: &from_name,
                row: spot.0,
                col: spot.1,
            };
            let new_host = Host {
                sheet: &to_name,
                row: new.0,
                col: new.1,
            };
            let edited = Stored::parse(text).edited(&edit, old_host, new_host);
            edited.unwrap_or_else(|| text.to_owned())
        };
        for (spot, mut cell) in cells {
            match &mut cell {
                Cell::CellFormula { f, .. } | Cell::ArrayFormula { f, .. } => {
                    let text = texts.get(to_usize(*f)).map_or("", String::as_str);
                    *f = formulas.index_of(follow(text, spot));
                }
                Cell::SpillCell { a, .. } => *a = goes(*a),
                _ => {}
            }
            let (row, col) = goes(spot);
            self.put(to, row, col, Some(cell));
        }
        self.sheet_mut(to).shared_formulas = formulas.list;
        self.rebuild_later();
        for (spot, text) in idle {
            let text = follow(&text, spot);
            let kept = &mut self.extras.sheet_mut(to_id).idle;
            kept.insert(goes(spot), Arc::from(text));
        }
        if !links.is_empty() {
            self.keep_shell(from, false);
            self.sheet_mut(from).links.retain(|s, _| !inside(s));
        }
        if !links.is_empty() || !merged.is_empty() {
            self.keep_shell(to, false);
            let sheet = self.sheet_mut(to);
            for (spot, link) in links {
                sheet.links.insert(goes(spot), link);
            }
            sheet.merged_cells.extend(merged.iter().map(|m| {
                let (row, column) = goes((m.r1, m.c1));
                MergedCell {
                    row,
                    column,
                    width: m.cols(),
                    height: m.rows(),
                }
            }));
        }
        self.follow_extras(&edit);
        Ok(target)
    }

    // --- Filling ----------------------------------------------------------------------------

    /// Copies the first row of a block down over the rest, or its first column to the right. A block
    /// of one row or column takes the cells before it.
    pub(super) fn fill_from_edge(
        &mut self,
        index: usize,
        rect: Rect,
        axis: Axis,
    ) -> Result<(), String> {
        let single = match axis {
            Axis::Row => rect.rows() == 1,
            Axis::Col => rect.cols() == 1,
        };
        let mut source = rect;
        let mut target = rect;
        match axis {
            Axis::Row => {
                source.r1 -= i32::from(single);
                source.r2 = source.r1;
                target.r1 = source.r1;
            }
            Axis::Col => {
                source.c1 -= i32::from(single);
                source.c2 = source.c1;
                target.c1 = source.c1;
            }
        }
        if source.r1 < 1 || source.c1 < 1 {
            return Ok(());
        }
        self.fill(index, source, target, true)
    }

    /// Continues the cells of `source` over `target`, which holds it at one end. Numbers, dates,
    /// month names and numbered texts go on counting unless `copy` is set.
    pub(super) fn fill(
        &mut self,
        index: usize,
        source: Rect,
        target: Rect,
        copy: bool,
    ) -> Result<(), String> {
        let down = source.c1 == target.c1 && source.c2 == target.c2;
        let across = source.r1 == target.r1 && source.r2 == target.r2;
        if !target.encloses(&source) || !(down || across) {
            return Err("cells are filled in one direction only".to_owned());
        }
        // Whole rows and columns end with the last cell in use.
        let whole = if down {
            source.all_cols()
        } else {
            source.all_rows()
        };
        let source = self.block_in_use(index, source);
        let used = self.used(self.id(index));
        let target = Rect {
            r2: if target.all_rows() {
                used.0.max(source.r2)
            } else {
                target.r2
            },
            c2: if target.all_cols() {
                used.1.max(source.c2)
            } else {
                target.c2
            },
            ..target
        };
        if target.count() > MAX_CELLS {
            return Err("select fewer cells to fill".to_owned());
        }
        self.check_arrays(index, &target)?;
        let axis = if down { Axis::Row } else { Axis::Col };
        let (lines, first, last, from, to) = match axis {
            Axis::Row => (
                source.c1..=source.c2,
                source.r1,
                source.r2,
                target.r1,
                target.r2,
            ),
            Axis::Col => (
                source.r1..=source.r2,
                source.c1,
                source.c2,
                target.c1,
                target.c2,
            ),
        };
        let spot = |line: i32, at: i32| match axis {
            Axis::Row => (at, line),
            Axis::Col => (line, at),
        };
        let origin = |at: i32| (at - first).rem_euclid(last - first + 1);
        let filled = (from..first).chain(last + 1..=to);
        if whole {
            let inherited = Inherited::of(self.sheet(index));
            self.keep_shell(index, false);
            match axis {
                Axis::Row => {
                    let look = |row: i32| inherited.row(row).unwrap_or(0);
                    let looks = filled.clone().map(|at| (at, look(first + origin(at))));
                    let looks = looks.filter(|&(at, new)| new != look(at)).collect();
                    self.set_row_looks(index, looks);
                }
                Axis::Col => {
                    for at in filled.clone() {
                        let col = Rect {
                            r1: 1,
                            c1: at,
                            r2: LAST_ROW,
                            c2: at,
                        };
                        let look = inherited.col(first + origin(at));
                        self.format_cols(index, col, |_, _, _| look);
                    }
                }
            }
        }
        self.drop_links(index, |spot| {
            target.contains(spot.0, spot.1) && !source.contains(spot.0, spot.1)
        });
        let id = self.id(index);
        let inherited = Inherited::of(self.sheet(index));
        for line in lines {
            let mut cells = Vec::new();
            let mut idle = Vec::new();
            for at in first..=last {
                let (row, col) = spot(line, at);
                cells.push(self.cell(index, row, col).unwrap_or(Cell::EmptyCell {
                    s: inherited.look(row, col),
                }));
                let kept = self.extras.sheet(id).and_then(|e| e.idle.get(&(row, col)));
                idle.push(kept.map(Arc::clone));
            }
            let series = if copy || idle.iter().any(Option::is_some) {
                Series::Copy
            } else {
                self.series_in(&cells)
            };
            for at in filled.clone() {
                let (row, col) = spot(line, at);
                if self.covered_by(index, row, col).is_some() {
                    continue;
                }
                let origin = to_usize(origin(at));
                let cell = match series.value(at - first) {
                    Some(content) => self.cell_of(&content, cells[origin].get_style()),
                    None => cells[origin].clone(),
                };
                let plain = match &cell {
                    Cell::EmptyCell { s } => *s == inherited.look(row, col),
                    _ => false,
                };
                self.put(index, row, col, (!plain).then_some(cell));
                if let Some(text) = &idle[origin] {
                    let kept = &mut self.extras.sheet_mut(id).idle;
                    kept.insert((row, col), Arc::clone(text));
                }
            }
        }
        Ok(())
    }

    /// Finds how a line of cells goes on.
    fn series_in(&self, cells: &[Cell]) -> Series {
        let strings = &self.model.workbook.shared_strings;
        if cells.iter().any(Cell::has_formula) {
            return Series::Copy;
        }
        let values: Vec<Value<'_>> = cells.iter().map(|c| value::value_of(c, strings)).collect();
        let numbers: Option<Vec<f64>> = values
            .iter()
            .map(|v| match v {
                Value::Number(n) => Some(*n),
                _ => None,
            })
            .collect();
        if let Some(numbers) = numbers {
            let format = self.style(cells[0].get_style()).num_fmt;
            let whole_days = numbers.iter().all(|n| n.fract() == 0.0 && *n >= 1.0);
            if value::is_moment(&format) && whole_days {
                if let Some(series) = month_series(&numbers) {
                    return series;
                }
                if let [day] = numbers[..] {
                    return Series::Line {
                        start: day,
                        step: 1.0,
                    };
                }
            }
            return line_through(&numbers).unwrap_or(Series::Copy);
        }
        let texts: Option<Vec<&str>> = values
            .iter()
            .map(|v| match v {
                Value::Text(text) => Some(*text),
                _ => None,
            })
            .collect();
        texts.and_then(|t| text_series(&t)).unwrap_or(Series::Copy)
    }
}

/// The blocks a paste of `height` by `width` cells fills: one, or as many as fit the selection
/// exactly.
fn tiles(target: Rect, height: i32, width: i32) -> Result<Vec<Rect>, String> {
    let fits = |selected: i32, size: i32| selected > size && selected % size == 0;
    let down = if fits(target.rows(), height) {
        target.rows() / height
    } else {
        1
    };
    let across = if fits(target.cols(), width) {
        target.cols() / width
    } else {
        1
    };
    // The other side may not fit, and then the selection says nothing.
    let (down, across) = match (target.rows() % height == 0, target.cols() % width == 0) {
        (true, true) => (down, across),
        _ => (1, 1),
    };
    if i64::from(down) * i64::from(across) > MAX_CELLS {
        return Err("select fewer cells to paste into".to_owned());
    }
    if target.r1 + height * down - 1 > LAST_ROW || target.c1 + width * across - 1 > LAST_COL {
        return Err("the cells do not fit here".to_owned());
    }
    let mut blocks = Vec::new();
    for y in 0..down {
        for x in 0..across {
            let (r1, c1) = (target.r1 + y * height, target.c1 + x * width);
            blocks.push(Rect {
                r1,
                c1,
                r2: r1 + height - 1,
                c2: c1 + width - 1,
            });
        }
    }
    Ok(blocks)
}

/// Appends a field of tab separated text, in quotes if it needs them.
fn push_field(out: &mut String, field: &str) {
    if field.contains(['\t', '\n', '\r', '"']) {
        out.push('"');
        out.push_str(&field.replace('"', "\"\""));
        out.push('"');
    } else {
        out.push_str(field);
    }
}

/// How a line of cells goes on. Places count from the first cell of the source.
enum Series {
    Copy,
    Line {
        start: f64,
        step: f64,
    },
    /// The same day of every nth month.
    Months {
        day: u32,
        month: i32,
        step: i32,
    },
    /// Text with a number at the end, of at least `width` digits.
    Numbered {
        stem: String,
        start: i64,
        step: i64,
        width: usize,
    },
    /// Names that come round again, such as months.
    Names {
        list: &'static [&'static str],
        start: i32,
        step: i32,
        short: bool,
        case: Case,
    },
}

#[derive(Clone, Copy)]
enum Case {
    Lower,
    Title,
    Upper,
}

const MONTH_NAMES: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];
const DAY_NAMES: [&str; 7] = [
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
    "Sunday",
];

impl Series {
    fn value(&self, place: i32) -> Option<Content> {
        match self {
            Self::Copy => None,
            Self::Line { start, step } => {
                let value = start + step * f64::from(place);
                // 0.1, 0.2 goes on with 0.3, not 0.30000000000000004.
                Some(Content::Number(value::rounded(value)))
            }
            Self::Months { day, month, step } => {
                let month = month + step * place;
                let year = month.div_euclid(12);
                let month = u32::try_from(month.rem_euclid(12) + 1).unwrap_or(1);
                // The last day of a shorter month stands in for a day it does not have.
                let days = (28..=*day).rev().chain([*day]);
                let mut days = days.filter_map(|d| date_to_serial_number(d, month, year).ok());
                Some(Content::Number(f64::from(days.next()?)))
            }
            Self::Numbered {
                stem,
                start,
                step,
                width,
            } => {
                let number = (start + step * i64::from(place)).unsigned_abs();
                Some(Content::Text(format!("{stem}{number:0width$}")))
            }
            Self::Names {
                list,
                start,
                step,
                short,
                case,
            } => {
                let at = (start + step * place).rem_euclid(to_i32(list.len()));
                let name = list[to_usize(at)];
                let name = if *short { &name[..3] } else { name };
                Some(Content::Text(match case {
                    Case::Lower => name.to_lowercase(),
                    Case::Title => name.to_owned(),
                    Case::Upper => name.to_uppercase(),
                }))
            }
        }
    }
}

/// The line through two numbers or closest to more of them. One number is only repeated.
fn line_through(numbers: &[f64]) -> Option<Series> {
    if numbers.len() < 2 {
        return None;
    }
    let count = f64::from(to_i32(numbers.len()));
    let places = (0..to_i32(numbers.len())).map(f64::from);
    let middle = (count - 1.0) / 2.0;
    let mean = numbers.iter().sum::<f64>() / count;
    let mut above = 0.0;
    let mut below = 0.0;
    for (place, number) in places.zip(numbers) {
        above += (place - middle) * (number - mean);
        below += (place - middle) * (place - middle);
    }
    let step = above / below;
    Some(Series::Line {
        start: mean - step * middle,
        step,
    })
}

/// Dates that are whole months apart.
fn month_series(days: &[f64]) -> Option<Series> {
    if days.len() < 2 {
        return None;
    }
    let mut parts = Vec::new();
    for day in days {
        let text = from_excel_date(format!("{day}").parse().ok()?).ok()?;
        // Year, month and day as in 2026-01-31.
        let text = text.to_string();
        let mut pieces = text.split('-');
        let year: i32 = pieces.next()?.parse().ok()?;
        let month: i32 = pieces.next()?.parse().ok()?;
        let day: u32 = pieces.next()?.parse().ok()?;
        parts.push((year * 12 + month - 1, day));
    }
    let step = parts[1].0 - parts[0].0;
    let even = parts.windows(2).all(|p| p[1].0 - p[0].0 == step);
    let day = parts.iter().map(|p| p.1).max()?;
    let same_day = parts.iter().all(|p| p.1 == day || day > 28 && p.1 >= 28);
    (step != 0 && even && same_day).then_some(Series::Months {
        day,
        month: parts[0].0,
        step,
    })
}

fn text_series(texts: &[&str]) -> Option<Series> {
    let first = *texts.first()?;
    for list in [&MONTH_NAMES[..], &DAY_NAMES[..]] {
        let place = |text: &str| -> Option<(i32, bool)> {
            let full = list.iter().position(|n| n.eq_ignore_ascii_case(text));
            let short = || {
                list.iter()
                    .position(|n| text.len() == 3 && n[..3].eq_ignore_ascii_case(text))
            };
            match full {
                Some(at) => Some((to_i32(at), text.len() == 3)),
                None => Some((to_i32(short()?), true)),
            }
        };
        let places: Option<Vec<(i32, bool)>> = texts.iter().map(|t| place(t)).collect();
        let Some(places) = places else {
            continue;
        };
        let step = places.get(1).map_or(1, |second| second.0 - places[0].0);
        let length = to_i32(list.len());
        let even = |p: &[(i32, bool)]| (p[1].0 - p[0].0 - step).rem_euclid(length) == 0;
        if !places.windows(2).all(even) {
            return None;
        }
        let mut letters = first.chars();
        let case = match (
            letters.next()?.is_uppercase(),
            letters.next()?.is_uppercase(),
        ) {
            (false, _) => Case::Lower,
            (true, false) => Case::Title,
            (true, true) => Case::Upper,
        };
        return Some(Series::Names {
            list,
            start: places[0].0,
            step,
            short: places.iter().all(|p| p.1),
            case,
        });
    }

    let split = |text: &str| -> Option<(String, i64, usize)> {
        let digits = text.bytes().rev().take_while(u8::is_ascii_digit).count();
        if digits == 0 || digits > 15 {
            return None;
        }
        let (stem, number) = text.split_at(text.len() - digits);
        let width = if number.starts_with('0') { digits } else { 1 };
        Some((stem.to_owned(), number.parse().ok()?, width))
    };
    let parts: Option<Vec<_>> = texts.iter().map(|t| split(t)).collect();
    let parts = parts?;
    let (stem, start, width) = parts.first()?.clone();
    let step = parts.get(1).map_or(1, |second| second.1 - start);
    let even = parts.windows(2).all(|p| p[1].1 - p[0].1 == step);
    let same = parts.iter().all(|p| p.0 == stem);
    (even && same).then_some(Series::Numbered {
        stem,
        start,
        step,
        width,
    })
}
