//! What a person does to a workbook: typing, clearing, formatting, inserting, sorting and moving
//! sheets. Rows and columns are 1-based here; every function is one step of the history.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use ironcalc_base::types::{
    Cell, Col, Color, Link, MergedCell, Row, SheetData, SheetState, Worksheet,
};

use super::engine::{Engine, Inherited, MAX_TEXT, to_i32, to_usize};
use super::extras::{Name, Spot};
use super::input::{self, NumberKind, Typed};
use super::refs::{self, Axis, Edit, Host, LAST_COL, LAST_ROW, Rect, Shift, Stored};
use super::style::{Place, StyleChange};
use super::value::{self, Value};

/// The most cells one change may touch one by one.
const MAX_TOUCHED: i64 = 2_000_000;
/// The most whole rows one change may give a look or a height, unless it is all of them.
pub(super) const MAX_ROWS: i32 = 100_000;

/// The size of a column or row nobody changed, in the units of the file format.
pub(super) const DEFAULT_WIDTH: f64 = 9.140_625;
pub(super) const DEFAULT_HEIGHT: f64 = 15.0;

/// Pixels of a width in characters, and back, for the usual font.
pub(super) fn width_to_px(width: f64) -> f64 {
    (width * 7.0).round()
}

pub(super) fn px_to_width(px: f64) -> f64 {
    px / 7.0
}

pub(super) fn height_to_px(points: f64) -> f64 {
    (points * 96.0 / 72.0).round()
}

pub(super) fn px_to_height(px: f64) -> f64 {
    px * 72.0 / 96.0
}

/// Whether text is an address a click should open.
fn as_link(text: &str) -> Option<String> {
    if text.contains(char::is_whitespace) || text.len() > 2000 {
        return None;
    }
    let lower = text.to_lowercase();
    let address = |scheme: &str| {
        lower
            .strip_prefix(scheme)
            .is_some_and(|rest| !rest.is_empty())
    };
    if address("http://") || address("https://") || address("mailto:") {
        Some(text.to_owned())
    } else if address("www.") {
        Some(format!("https://{text}"))
    } else {
        None
    }
}

impl Engine {
    // --- Typing -----------------------------------------------------------------------------

    /// Enters typed text in cells.
    pub(super) fn enter(&mut self, index: usize, cells: &[(i32, i32, &str)]) -> Result<(), String> {
        let inherited = Inherited::of(self.sheet(index));
        let mut cells = cells.iter();
        cells
            .try_for_each(|&(row, col, typed)| self.enter_one(index, (row, col), typed, &inherited))
    }

    /// Enters text typed for the cell `from` in every cell of a block. A formula reads in each as if
    /// it was copied there.
    pub(super) fn enter_all(
        &mut self,
        index: usize,
        rect: Rect,
        from: Spot,
        typed: &str,
    ) -> Result<(), String> {
        if rect.count() > MAX_TOUCHED {
            return Err("select fewer cells to fill".to_owned());
        }
        let inherited = Inherited::of(self.sheet(index));
        for row in rect.r1..=rect.r2 {
            for col in rect.c1..=rect.c2 {
                if self.covered_by(index, row, col).is_some() {
                    continue;
                }
                if typed.starts_with('=') {
                    let formula = refs::translate(typed, row - from.0, col - from.1);
                    self.enter_one(index, (row, col), &formula, &inherited)?;
                } else {
                    self.enter_one(index, (row, col), typed, &inherited)?;
                }
            }
        }
        Ok(())
    }

    /// Enters typed text in a cell. If that fails, the cell may have lost what it had.
    fn enter_one(
        &mut self,
        index: usize,
        (row, col): Spot,
        typed: &str,
        inherited: &Inherited,
    ) -> Result<(), String> {
        if typed.chars().count() > MAX_TEXT {
            return Err("a cell holds at most 32,767 characters".to_owned());
        }
        self.check_arrays(index, &Rect::cell(row, col))?;
        if self.covered_by(index, row, col).is_some() {
            return Err("this cell is hidden in a merged cell".to_owned());
        }
        let look = self.look_from(index, row, col, inherited);
        let as_text = self.style(look).num_fmt == "@";
        let typed = match typed {
            "" => Typed::Empty,
            text if as_text => Typed::Text {
                text: text.strip_prefix('\'').unwrap_or(text).to_owned(),
                quoted: false,
            },
            text => input::read(text, self.conventions),
        };
        self.put_typed(index, (row, col), typed, look, inherited)
    }

    pub(super) fn look_from(&self, index: usize, row: i32, col: i32, from: &Inherited) -> i32 {
        match self.sheet(index).sheet_data.cell(row, col) {
            Some(cell) => cell.get_style(),
            None => from.look(row, col),
        }
    }

    /// An empty cell with a look, or nothing if the row or column gives it that look already.
    pub(super) fn empty_cell(look: i32, row: i32, col: i32, from: &Inherited) -> Option<Cell> {
        (look != from.look(row, col)).then_some(Cell::EmptyCell { s: look })
    }

    /// Puts what was typed in a cell with the look `look`.
    pub(super) fn put_typed(
        &mut self,
        index: usize,
        (row, col): Spot,
        typed: Typed,
        look: i32,
        inherited: &Inherited,
    ) -> Result<(), String> {
        let linked = self.sheet(index).links.contains_key(&(row, col));
        let mut link = None;
        let quoted = matches!(typed, Typed::Text { quoted: true, .. });
        let look = if self.style(look).quote_prefix == quoted {
            look
        } else {
            self.restyle(look, |s| s.quote_prefix = quoted)
        };
        match typed {
            Typed::Empty => {
                let cell = Self::empty_cell(look, row, col, inherited);
                if cell.is_some() || self.sheet(index).sheet_data.cell(row, col).is_some() {
                    self.put(index, row, col, cell);
                }
            }
            Typed::Formula(formula) => {
                self.put_formula(index, (row, col), &formula, look, true)?;
            }
            Typed::Number {
                value,
                format,
                kind,
            } => {
                let shown = self.style(look).num_fmt;
                let general = shown.eq_ignore_ascii_case("general");
                let same_sort = match kind {
                    NumberKind::Plain => !general,
                    NumberKind::Percent => shown.contains('%'),
                    NumberKind::Money => value::is_money(&shown),
                    NumberKind::Moment => value::is_moment(&shown),
                };
                // In a cell for percentages, 5 means 5%.
                let small = kind == NumberKind::Plain && shown.contains('%') && value.abs() >= 1.0;
                let value = if small { value / 100.0 } else { value };
                let look = match format {
                    Some(format) if !same_sort => self.restyle(look, |s| s.num_fmt = format),
                    _ => look,
                };
                self.put(
                    index,
                    row,
                    col,
                    Some(Cell::NumberCell { v: value, s: look }),
                );
            }
            Typed::Bool(v) => {
                self.put(index, row, col, Some(Cell::BooleanCell { v, s: look }));
            }
            Typed::Error(ei) => {
                self.put(index, row, col, Some(Cell::ErrorCell { ei, s: look }));
            }
            Typed::Text { text, .. } => {
                let look = if text.contains('\n') {
                    self.restyle(look, |s| {
                        let mut alignment = s.alignment.take().unwrap_or_default();
                        alignment.wrap_text = true;
                        s.alignment = Some(alignment);
                    })
                } else {
                    look
                };
                link = as_link(&text);
                let cell = self.text_cell(&text, look);
                self.put(index, row, col, Some(cell));
            }
        }
        if linked || link.is_some() {
            self.keep_shell(index, false);
            let links = &mut self.sheet_mut(index).links;
            links.remove(&(row, col));
            if let Some(target) = link {
                let tooltip = None;
                links.insert((row, col), Link::External { target, tooltip });
            }
        }
        Ok(())
    }

    /// The text to edit in a cell: its formula, or its value as somebody would type it.
    pub(super) fn input_of(&self, index: usize, row: i32, col: i32) -> String {
        if let Some(formula) = self.formula_text(index, row, col) {
            return format!("={formula}");
        }
        let Some(cell) = self.cell(index, row, col) else {
            return String::new();
        };
        let style = self.style(cell.get_style());
        let value = value::value_of(&cell, &self.model.workbook.shared_strings);
        value::typed_text(&value, &style.num_fmt, style.quote_prefix, self.conventions)
    }

    /// Puts a link on a cell, or takes it away.
    pub(super) fn set_link(&mut self, index: usize, (row, col): Spot, target: Option<&str>) {
        self.keep_shell(index, false);
        let links = &mut self.sheet_mut(index).links;
        links.remove(&(row, col));
        let Some(target) = target else {
            return;
        };
        let tooltip = None;
        let link = match target.strip_prefix('#') {
            Some(location) => Link::Internal {
                location: location.to_owned(),
                tooltip,
            },
            None => Link::External {
                target: target.to_owned(),
                tooltip,
            },
        };
        links.insert((row, col), link);
    }

    // --- Clearing and formatting ------------------------------------------------------------

    /// Empties cells and keeps their looks.
    pub(super) fn clear_contents(&mut self, index: usize, rect: Rect) -> Result<(), String> {
        self.check_arrays(index, &rect)?;
        let id = self.id(index);
        if let Some(rect) = self.clip(id, rect) {
            let inherited = Inherited::of(self.sheet(index));
            for (row, col, look) in self.looks_in(index, rect) {
                let cell = Self::empty_cell(look, row, col, &inherited);
                self.put(index, row, col, cell);
            }
        }
        self.drop_links(index, |spot| rect.contains(spot.0, spot.1));
        Ok(())
    }

    /// Takes the links of these cells away.
    pub(super) fn drop_links(&mut self, index: usize, gone: impl Fn(&Spot) -> bool) {
        if self.sheet(index).links.keys().any(&gone) {
            self.keep_shell(index, false);
            self.sheet_mut(index).links.retain(|spot, _| !gone(spot));
        }
    }

    /// The cells that exist in a block, with their looks.
    fn looks_in(&self, index: usize, rect: Rect) -> Vec<(i32, i32, i32)> {
        let data = &self.sheet(index).sheet_data;
        let rows = data.rows().into_iter();
        let rows = rows.filter(|r| (rect.r1..=rect.r2).contains(r));
        let cells = rows.flat_map(|row| {
            let cells = data.cells_in_row_between(row, rect.c1, rect.c2);
            cells.map(move |(col, cell)| (row, col, cell.get_style()))
        });
        cells.collect()
    }

    /// Gives cells the plain look again.
    pub(super) fn clear_formats(&mut self, index: usize, rect: Rect) -> Result<(), String> {
        self.format(index, rect, false, |_, _| 0)
    }

    /// Changes one property of the look of cells.
    pub(super) fn set_style(
        &mut self,
        index: usize,
        rect: Rect,
        change: &StyleChange,
    ) -> Result<(), String> {
        let mut known: HashMap<(i32, Place), i32> = HashMap::new();
        self.format(index, rect, change.is_border(), |engine, (look, place)| {
            if let Some(&made) = known.get(&(look, place)) {
                return made;
            }
            let made = engine.restyle(look, |s| change.apply(s, place));
            known.insert((look, place), made);
            made
        })?;
        if let StyleChange::Border(..) = change {
            self.clear_shared_sides(index, rect, change);
        }
        Ok(())
    }

    /// Takes away the line a neighbour of the block draws on their common side, so that removing the
    /// lines of a cell removes all that can be seen of them.
    fn clear_shared_sides(&mut self, index: usize, rect: Rect, change: &StyleChange) {
        let StyleChange::Border(lines, None) = change else {
            return;
        };
        use super::style::Lines;
        let inherited = Inherited::of(self.sheet(index));
        let sides = [
            (Lines::Left, 0, -1),
            (Lines::Right, 0, 1),
            (Lines::Top, -1, 0),
            (Lines::Bottom, 1, 0),
        ];
        for (side, down, right) in sides {
            if !matches!(lines, Lines::All | Lines::Outer) && *lines != side {
                continue;
            }
            let strip = Rect {
                r1: if down > 0 { rect.r2 } else { rect.r1 } + down,
                r2: if down < 0 { rect.r1 } else { rect.r2 } + down,
                c1: if right > 0 { rect.c2 } else { rect.c1 } + right,
                c2: if right < 0 { rect.c1 } else { rect.c2 } + right,
            };
            if strip.r1 < 1 || strip.c1 < 1 {
                continue;
            }
            for (row, col, look) in self.looks_in(index, strip) {
                let made = self.restyle(look, |s| match side {
                    Lines::Left => s.border.right = None,
                    Lines::Right => s.border.left = None,
                    Lines::Top => s.border.bottom = None,
                    _ => s.border.top = None,
                });
                if made != look {
                    self.restyle_cell(index, (row, col), made, &inherited);
                }
            }
        }
    }

    fn restyle_cell(&mut self, index: usize, (row, col): Spot, look: i32, from: &Inherited) {
        let cell = match self.cell(index, row, col) {
            Some(Cell::EmptyCell { .. }) | None => Self::empty_cell(look, row, col, from),
            Some(mut cell) => {
                cell.set_style(look);
                Some(cell)
            }
        };
        self.put(index, row, col, cell);
    }

    /// Gives every cell of a block the look `change` makes of its old one. Whole rows and columns
    /// get it as such, so that cells filled in later have it too.
    fn format(
        &mut self,
        index: usize,
        rect: Rect,
        by_place: bool,
        mut change: impl FnMut(&mut Self, (i32, Place)) -> i32,
    ) -> Result<(), String> {
        let place = |row: i32, col: i32| Place {
            left: by_place && col == rect.c1,
            right: by_place && col == rect.c2,
            top: by_place && row == rect.r1,
            bottom: by_place && row == rect.r2,
        };
        let inherited = Inherited::of(self.sheet(index));
        if rect.all_rows() || rect.all_cols() {
            for (row, col, look) in self.looks_in(index, rect) {
                let made = change(self, (look, place(row, col)));
                if let Some(mut cell) = self.cell(index, row, col) {
                    cell.set_style(made);
                    self.put(index, row, col, Some(cell));
                }
            }
            self.keep_shell(index, false);
            if rect.all_rows() {
                self.format_cols(index, rect, |engine, look, col| {
                    change(engine, (look, place(2, col)))
                });
                // A row with a look of its own hides that of the column.
                let rows: Vec<(i32, i32)> = self
                    .sheet(index)
                    .rows
                    .iter()
                    .filter(|r| r.custom_format)
                    .map(|r| (r.r, r.s))
                    .collect();
                if rect.all_cols() {
                    for row in &mut self.sheet_mut(index).rows {
                        row.custom_format = false;
                        row.s = 0;
                    }
                } else if to_i32(rows.len()).saturating_mul(rect.cols()) < 1_000_000 {
                    for (row, look) in rows {
                        for col in rect.c1..=rect.c2 {
                            if self.sheet(index).sheet_data.cell(row, col).is_none() {
                                let made = change(self, (look, place(row, col)));
                                let cell = Cell::EmptyCell { s: made };
                                self.put(index, row, col, Some(cell));
                            }
                        }
                    }
                }
            } else {
                return self.format_rows(index, rect, &inherited, |engine, look, (row, col)| {
                    change(engine, (look, place(row, col)))
                });
            }
            return Ok(());
        }
        if rect.count() > MAX_TOUCHED {
            return Err("select fewer cells, or whole rows or columns".to_owned());
        }
        for row in rect.r1..=rect.r2 {
            for col in rect.c1..=rect.c2 {
                let look = self.look_from(index, row, col, &inherited);
                let made = change(self, (look, place(row, col)));
                if made != look {
                    self.restyle_cell(index, (row, col), made, &inherited);
                }
            }
        }
        Ok(())
    }

    /// Gives whole rows a look. Where a column has a look of its own, the cell keeps what it has of
    /// that.
    fn format_rows(
        &mut self,
        index: usize,
        rect: Rect,
        inherited: &Inherited,
        mut change: impl FnMut(&mut Self, i32, Spot) -> i32,
    ) -> Result<(), String> {
        // Most columns look like the last one, also where somebody gave all of them a look.
        let usual = inherited.col(LAST_COL);
        let special = (1..LAST_COL).map(|col| (col, inherited.col(col)));
        let special: Vec<(i32, i32)> = special.filter(|(_, look)| *look != usual).collect();
        let crossings = i64::from(rect.rows()) * i64::from(to_i32(special.len()));
        if rect.rows() > MAX_ROWS || crossings > MAX_TOUCHED {
            return Err("select fewer rows".to_owned());
        }
        let mut looks = Vec::new();
        for row in rect.r1..=rect.r2 {
            let own = inherited.row(row);
            let made = change(self, own.unwrap_or(usual), (row, 2));
            looks.push((row, made));
            if own.is_some() {
                continue;
            }
            for &(col, look) in &special {
                if self.sheet(index).sheet_data.cell(row, col).is_some() {
                    continue;
                }
                let s = change(self, look, (row, col));
                let taken_over = if made == 0 { look } else { made };
                if s != taken_over {
                    self.put(index, row, col, Some(Cell::EmptyCell { s }));
                }
            }
        }
        self.set_row_looks(index, looks);
        Ok(())
    }

    /// Gives rows a look of their own, or with 0 none.
    pub(super) fn set_row_looks(&mut self, index: usize, looks: Vec<(i32, i32)>) {
        self.change_rows(index, looks, |row, look| {
            row.s = look;
            row.custom_format = look != 0;
        });
    }

    pub(super) fn format_cols(
        &mut self,
        index: usize,
        rect: Rect,
        mut change: impl FnMut(&mut Self, i32, i32) -> i32,
    ) {
        let default = self.default_width(index);
        let pieces = split_cols(&self.sheet(index).cols, rect.c1, rect.c2, default);
        let mut cols = Vec::with_capacity(pieces.len());
        for mut piece in pieces {
            if (rect.c1..=rect.c2).contains(&piece.min) {
                let look = piece.style.unwrap_or(0);
                // The two outer columns have sides of their own.
                let edges = [rect.c1, rect.c2].map(|edge| (piece.min..=piece.max).contains(&edge));
                let first = change(self, look, piece.min);
                let last = change(self, look, piece.max);
                let middle = change(self, look, piece.min + i32::from(piece.max - piece.min > 1));
                if edges != [false, false] && (first, last) != (middle, middle) {
                    let (min, max) = (piece.min, piece.max);
                    let part = |min: i32, max: i32, s: i32| Col {
                        min,
                        max,
                        style: Some(s),
                        ..piece.clone()
                    };
                    cols.push(part(min, min, first));
                    if max - min > 1 {
                        cols.push(part(min + 1, max - 1, middle));
                    }
                    if max > min {
                        cols.push(part(max, max, last));
                    }
                    continue;
                }
                piece.style = Some(middle);
            }
            cols.push(piece);
        }
        self.sheet_mut(index).cols = cols;
    }

    // --- Sizes ------------------------------------------------------------------------------

    pub(super) fn default_width(&self, index: usize) -> f64 {
        let extra = self.extras.sheet(self.id(index));
        extra.and_then(|e| e.default_width).unwrap_or(DEFAULT_WIDTH)
    }

    pub(super) fn default_height(&self, index: usize) -> f64 {
        let extra = self.extras.sheet(self.id(index));
        extra
            .and_then(|e| e.default_height)
            .unwrap_or(DEFAULT_HEIGHT)
    }

    /// Changes the entries of rows in the list of rows that differ, added if they are new.
    fn change_rows<T>(
        &mut self,
        index: usize,
        changes: impl IntoIterator<Item = (i32, T)>,
        change: impl Fn(&mut Row, T),
    ) {
        let height = self.default_height(index);
        let rows = &mut self.sheet_mut(index).rows;
        let have = rows.iter().enumerate().map(|(at, r)| (r.r, at));
        let have: HashMap<i32, usize> = have.collect();
        for (number, to) in changes {
            let at = have.get(&number).copied().unwrap_or_else(|| {
                rows.push(Row {
                    r: number,
                    height,
                    custom_format: false,
                    custom_height: false,
                    s: 0,
                    hidden: false,
                });
                rows.len() - 1
            });
            change(&mut rows[at], to);
        }
    }

    /// Sets the width of columns, or with `None` the usual one. Zero hides them.
    pub(super) fn set_widths(&mut self, index: usize, first: i32, last: i32, px: Option<f64>) {
        self.keep_shell(index, false);
        let default = self.default_width(index);
        let mut cols = split_cols(&self.sheet(index).cols, first, last, default);
        for col in &mut cols {
            if col.min < first || col.max > last {
                continue;
            }
            col.hidden = px == Some(0.0);
            match px {
                Some(px) if px > 0.0 => {
                    col.width = px_to_width(px);
                    col.custom_width = true;
                }
                Some(_) => {}
                None => {
                    col.width = default;
                    col.custom_width = false;
                }
            }
        }
        self.sheet_mut(index).cols = cols;
    }

    /// Sets the heights of rows, or with `None` the usual one. Zero hides them.
    pub(super) fn set_heights(
        &mut self,
        index: usize,
        heights: impl IntoIterator<Item = (i32, Option<f64>)>,
    ) {
        self.keep_shell(index, false);
        let default = self.default_height(index);
        self.change_rows(index, heights, |row, px| {
            row.hidden = px == Some(0.0);
            match px {
                Some(px) if px > 0.0 => {
                    row.height = px_to_height(px);
                    row.custom_height = true;
                }
                Some(_) => {}
                None => {
                    row.height = default;
                    row.custom_height = false;
                }
            }
        });
    }

    pub(super) fn freeze(&mut self, index: usize, rows: i32, cols: i32) {
        self.keep_shell(index, false);
        let sheet = self.sheet_mut(index);
        sheet.frozen_rows = rows;
        sheet.frozen_columns = cols;
    }

    // --- Merged cells -----------------------------------------------------------------------

    /// Joins cells into one and returns how many contents were dropped: only the first is kept.
    pub(super) fn merge(&mut self, index: usize, rect: Rect) -> Result<u32, String> {
        if rect.count() < 2 {
            return Err("select more than one cell to merge".to_owned());
        }
        self.check_arrays(index, &rect)?;
        let blocks: Vec<Rect> = self.sheet(index).merged_cells.iter().map(rect_of).collect();
        if blocks.iter().any(|b| b.meets(&rect) && !rect.encloses(b)) {
            return Err("the selection cuts through a merged cell".to_owned());
        }
        let mut dropped = 0;
        let inherited = Inherited::of(self.sheet(index));
        if let Some(inside) = self.clip(self.id(index), rect) {
            let mut kept = false;
            for (row, col, look) in self.looks_in(index, inside) {
                let Some(cell) = self.cell(index, row, col) else {
                    continue;
                };
                if matches!(cell, Cell::EmptyCell { .. }) {
                    continue;
                }
                if kept {
                    dropped += 1;
                } else {
                    kept = true;
                    if (row, col) == (rect.r1, rect.c1) {
                        continue;
                    }
                    let formula = self.formula_text(index, row, col);
                    match formula {
                        Some(f) => self.put_formula(index, (rect.r1, rect.c1), &f, look, false)?,
                        None => self.put(index, rect.r1, rect.c1, Some(cell)),
                    }
                }
                let empty = Self::empty_cell(look, row, col, &inherited);
                self.put(index, row, col, empty);
            }
        }
        self.keep_shell(index, false);
        let sheet = self.sheet_mut(index);
        sheet.merged_cells.retain(|m| !rect_of(m).meets(&rect));
        sheet.merged_cells.push(MergedCell {
            row: rect.r1,
            column: rect.c1,
            width: rect.cols(),
            height: rect.rows(),
        });
        let inside = |s: &Spot| rect.contains(s.0, s.1) && *s != (rect.r1, rect.c1);
        sheet.links.retain(|spot, _| !inside(spot));
        Ok(dropped)
    }

    /// Splits every merged cell a block touches.
    pub(super) fn unmerge(&mut self, index: usize, rect: Rect) {
        let merged = &self.sheet(index).merged_cells;
        if merged.iter().any(|m| rect_of(m).meets(&rect)) {
            self.keep_shell(index, false);
            let merged = &mut self.sheet_mut(index).merged_cells;
            merged.retain(|m| !rect_of(m).meets(&rect));
        }
    }

    // --- Rows and columns -------------------------------------------------------------------

    /// Puts rows or columns in, or takes them out. Everything that names cells follows.
    pub(super) fn shift(&mut self, index: usize, shift: Shift) -> Result<(), String> {
        let id = self.id(index);
        let used = self.used(id);
        let (used, last) = match shift.axis {
            Axis::Row => (used.0, LAST_ROW),
            Axis::Col => (used.1, LAST_COL),
        };
        let valid = shift.count >= 1 && shift.at >= 1 && shift.at <= last - shift.count + 1;
        if !valid {
            return Err("these rows or columns are outside the sheet".to_owned());
        }
        if shift.insert && shift.at <= used && used + shift.count > last {
            return Err("there is no room: cells at the end of the sheet would be lost".to_owned());
        }
        self.check_arrays_across(index, shift)?;

        let own = self.sheet(index).name.clone();
        let edit = Edit::Shift {
            sheet: own.clone(),
            shift,
        };
        for other in 0..self.sheets().len() {
            if other != index {
                self.follow_in_cells(other, &edit);
            }
        }

        let old = self.sheet(index).clone_without_cells();
        let mut formulas = Formulas::of(self.sheet(index));
        let host = |row, col| Host {
            sheet: &own,
            row,
            col,
        };
        let mut data = SheetData::new();
        let old_data = &self.sheet(index).sheet_data;
        for row in old_data.rows() {
            let new_row = match shift.axis {
                Axis::Row => shift.index(row),
                Axis::Col => Some(row),
            };
            let Some(new_row) = new_row else {
                continue;
            };
            let cells = old_data
                .cells_in_row(row)
                .into_iter()
                .filter_map(|(col, cell)| {
                    let (_, new_col) = shift.cell(row, col)?;
                    let mut cell = cell.into_owned();
                    match &mut cell {
                        Cell::CellFormula { f, .. } | Cell::ArrayFormula { f, .. } => {
                            *f = formulas.follow(*f, &edit, host(row, col), host(new_row, new_col));
                        }
                        Cell::SpillCell { a, .. } => *a = shift.cell(a.0, a.1).unwrap_or(*a),
                        _ => {}
                    }
                    Some((new_col, cell))
                });
            let cells: Vec<(i32, Cell)> = cells.collect();
            if !cells.is_empty() {
                data.set_row(new_row, cells);
            }
        }
        if shift.insert && shift.at > 1 {
            fill_new_lines(&mut data, shift);
        }

        let order = self.sheets().iter().map(|s| s.sheet_id).collect();
        let sheet = self.sheet_mut(index);
        let mut stored = old;
        stored.sheet_data = std::mem::replace(&mut sheet.sheet_data, data);
        sheet.shared_formulas = formulas.list;
        shift_layout(sheet, &edit, shift);
        self.keep_sheets(order, vec![stored]);
        self.follow_extras(&edit);
        self.shift_tables(id, shift);
        Ok(())
    }

    /// Rewrites the formulas in the cells and conditional formats of a sheet whose own cells stay
    /// where they are.
    pub(super) fn follow_in_cells(&mut self, index: usize, edit: &Edit) {
        if let Some(formats) = follow_formats(self.sheet(index), edit) {
            self.keep_shell(index, false);
            self.sheet_mut(index).conditional_formatting = formats;
        }
        let sheet = self.sheet(index);
        if sheet.shared_formulas.is_empty() {
            return;
        }
        let own = sheet.name.clone();
        let mut formulas = Formulas::of(sheet);
        if !formulas.concerned(edit, &own) {
            return;
        }
        let mut changed = Vec::new();
        for (row, col, cell) in sheet.sheet_data.cells() {
            let Some(f) = cell.get_formula() else {
                continue;
            };
            let host = Host {
                sheet: &own,
                row,
                col,
            };
            let new = formulas.follow(f, edit, host, host);
            if new != f {
                let mut cell = cell.into_owned();
                set_formula(&mut cell, new);
                changed.push((row, col, cell));
            }
        }
        if changed.is_empty() {
            return;
        }
        // The list only grows, so older steps of the history can still use it.
        self.sheet_mut(index).shared_formulas = formulas.list;
        self.rebuild_later();
        for (row, col, cell) in changed {
            self.put(index, row, col, Some(cell));
        }
    }

    pub(super) fn follow_extras(&mut self, edit: &Edit) {
        let names: HashMap<u32, String> = self
            .sheets()
            .iter()
            .map(|s| (s.sheet_id, s.name.clone()))
            .collect();
        let own = |id: u32| names.get(&id).cloned().unwrap_or_default();
        self.extras.follow(edit, &own);
    }

    // --- Sheets -----------------------------------------------------------------------------

    /// Checks a name for a sheet; `own` may keep it.
    fn check_name(&self, name: &str, own: Option<u32>) -> Result<(), String> {
        let bad = |c: char| matches!(c, '\\' | '/' | '*' | '?' | ':' | '[' | ']') || c.is_control();
        if name.trim().is_empty() {
            return Err("a sheet needs a name".to_owned());
        }
        if name.encode_utf16().count() > 31 {
            return Err("the name of a sheet has at most 31 characters".to_owned());
        }
        if name.contains(bad) || name.starts_with('\'') || name.ends_with('\'') {
            return Err(
                "the name of a sheet cannot have \\ / * ? : [ ] or an apostrophe at an end"
                    .to_owned(),
            );
        }
        if name.eq_ignore_ascii_case("history") {
            return Err("Excel reserves the name \"History\"".to_owned());
        }
        let taken = self
            .sheets()
            .iter()
            .any(|s| Some(s.sheet_id) != own && refs::same_sheet(&s.name, name));
        if taken || self.reserved.iter().any(|n| refs::same_sheet(n, name)) {
            return Err(format!("there is already a sheet named \"{name}\""));
        }
        Ok(())
    }

    fn free_id(&self) -> u32 {
        // Ids of deleted sheets stay unused: the history may bring those back.
        self.next_id
    }

    fn free_name(&self, base: &str, mut number: u32, style: fn(&str, u32) -> String) -> String {
        loop {
            let mut stem = base.to_owned();
            loop {
                let name = style(&stem, number);
                if name.encode_utf16().count() <= 31 {
                    if self.check_name(&name, None).is_ok() {
                        return name;
                    }
                    break;
                }
                stem.pop();
            }
            number += 1;
        }
    }

    /// Adds an empty sheet and returns its id.
    pub(super) fn add_sheet(
        &mut self,
        name: Option<&str>,
        at: Option<usize>,
    ) -> Result<u32, String> {
        let name = match name {
            Some(name) => {
                self.check_name(name, None)?;
                name.to_owned()
            }
            None => self.free_name("Sheet", 1, |stem, n| format!("{stem}{n}")),
        };
        let id = self.free_id();
        let mut sheet = ironcalc_base::Model::new_empty("x", "en", "UTC", "en")?
            .workbook
            .worksheets
            .swap_remove(0);
        sheet.name = name;
        sheet.sheet_id = id;
        self.insert_sheet(sheet, at);
        Ok(id)
    }

    fn insert_sheet(&mut self, sheet: Worksheet, at: Option<usize>) {
        self.next_id = self.next_id.max(sheet.sheet_id.saturating_add(1));
        let order = self.sheets().iter().map(|s| s.sheet_id).collect();
        let at = at.unwrap_or(usize::MAX).min(self.sheets().len());
        self.model.workbook.worksheets.insert(at, sheet);
        self.keep_sheets(order, Vec::new());
    }

    pub(super) fn rename_sheet(&mut self, index: usize, name: &str) -> Result<(), String> {
        let id = self.id(index);
        self.check_name(name, Some(id))?;
        let from = self.sheet(index).name.clone();
        if from == name {
            return Ok(());
        }
        let edit = Edit::Rename {
            from,
            to: name.to_owned(),
        };
        self.follow_in_lists(&edit, Some(index));
        self.sheet_mut(index).name = name.to_owned();
        self.follow_extras(&edit);
        Ok(())
    }

    /// Rewrites formulas for an edit that means the same for every cell: the lists of formulas
    /// change, the cells do not. `always` is a sheet to remember in any case.
    fn follow_in_lists(&mut self, edit: &Edit, always: Option<usize>) {
        for index in 0..self.sheets().len() {
            let sheet = self.sheet(index);
            let host = Host {
                sheet: &sheet.name,
                row: 1,
                col: 1,
            };
            let edited = |text: &String| Stored::parse(text).edited(edit, host, host);
            let list: Vec<Option<String>> = sheet.shared_formulas.iter().map(edited).collect();
            let changed = list.iter().any(Option::is_some);
            let formats = follow_formats(sheet, edit);
            if !changed && formats.is_none() && always != Some(index) {
                continue;
            }
            self.keep_shell(index, true);
            let sheet = self.sheet_mut(index);
            for (slot, text) in sheet.shared_formulas.iter_mut().zip(list) {
                if let Some(text) = text {
                    *slot = text;
                }
            }
            if let Some(formats) = formats {
                sheet.conditional_formatting = formats;
            }
        }
    }

    pub(super) fn delete_sheet(&mut self, index: usize) -> Result<(), String> {
        let id = self.id(index);
        let mut others = self.sheets().iter().filter(|s| s.sheet_id != id);
        if !others.any(Self::is_visible) {
            return Err("a workbook needs at least one sheet that can be seen".to_owned());
        }
        let edit = Edit::Remove {
            sheet: self.sheet(index).name.clone(),
        };
        self.follow_in_lists(&edit, None);
        let order = self.sheets().iter().map(|s| s.sheet_id).collect();
        let sheet = self.model.workbook.worksheets.remove(index);
        self.keep_sheets(order, vec![sheet]);
        self.extras.remove_sheet(id);
        self.follow_extras(&edit);
        Ok(())
    }

    pub(super) fn move_sheet(&mut self, index: usize, to: usize) {
        let order = self.sheets().iter().map(|s| s.sheet_id).collect();
        let sheets = &mut self.model.workbook.worksheets;
        let sheet = sheets.remove(index);
        sheets.insert(to.min(sheets.len()), sheet);
        self.keep_sheets(order, Vec::new());
    }

    /// Copies a sheet with its charts, pictures and names, and returns the id of the copy.
    pub(super) fn duplicate_sheet(&mut self, index: usize) -> Result<u32, String> {
        let source = self.sheet(index);
        let (from, from_id) = (source.name.clone(), source.sheet_id);
        let id = self.free_id();
        let name = self.free_name(&from, 2, |stem, n| format!("{stem} ({n})"));
        let edit = Edit::Rename {
            from,
            to: name.clone(),
        };
        let mut copy = self.sheet(index).clone();
        copy.name = name;
        copy.sheet_id = id;
        copy.state = SheetState::Visible;
        let host = Host {
            sheet: "",
            row: 1,
            col: 1,
        };
        for text in &mut copy.shared_formulas {
            if let Some(changed) = Stored::parse(text).edited(&edit, host, host) {
                *text = changed;
            }
        }
        if let Some(formats) = follow_formats(&copy, &edit) {
            copy.conditional_formatting = formats;
        }
        self.insert_sheet(copy, Some(index + 1));

        if let Some(extra) = self.extras.sheet(from_id) {
            let (copy, left_out) = extra.copied(&edit);
            *self.extras.sheet_mut(id) = copy;
            if left_out {
                self.extras
                    .lose("form controls and unusual charts of a copied sheet");
            }
        }
        let local = self
            .extras
            .names
            .iter()
            .filter(|n| n.sheet == Some(from_id));
        let names: Vec<Name> = local
            .map(|n| Name {
                formula: edit.formula(&n.formula, "").unwrap_or(n.formula.clone()),
                sheet: Some(id),
                ..n.clone()
            })
            .collect();
        if !names.is_empty() {
            Arc::make_mut(&mut self.extras.names).extend(names);
        }
        let mut charts = Vec::new();
        for chart in self.extras.charts.iter().filter(|c| c.sheet == from_id) {
            let mut copy = chart
                .followed(&edit, "")
                .unwrap_or_else(|| chart.as_ref().clone());
            copy.sheet = id;
            charts.push(copy);
        }
        for mut chart in charts {
            chart.id = self.free_chart_id();
            Arc::make_mut(&mut self.extras.charts).push(Arc::new(chart));
        }
        Ok(id)
    }

    pub(super) fn free_chart_id(&mut self) -> u32 {
        self.next_chart = self.next_chart.saturating_add(1);
        self.next_chart
    }

    pub(super) fn set_sheet_color(&mut self, index: usize, color: Color) {
        self.keep_shell(index, false);
        self.sheet_mut(index).color = color;
    }

    pub(super) fn set_hidden(&mut self, index: usize, hidden: bool) -> Result<(), String> {
        let id = self.id(index);
        let mut others = self.sheets().iter().filter(|s| s.sheet_id != id);
        if hidden && !others.any(Self::is_visible) {
            return Err("a workbook needs at least one sheet that can be seen".to_owned());
        }
        self.keep_shell(index, false);
        self.sheet_mut(index).state = if hidden {
            SheetState::Hidden
        } else {
            SheetState::Visible
        };
        Ok(())
    }

    // --- Sorting and searching --------------------------------------------------------------

    /// The cells of a column in the rows of a block, to sort them by. Those that a formula in another
    /// cell filled are left out: they do not belong to their row.
    pub(super) fn sort_keys(&self, index: usize, rect: Rect, by: i32) -> HashMap<i32, Cell> {
        let rows = self.clip(self.id(index), rect).into_iter();
        let rows = rows.flat_map(|rect| rect.r1..=rect.r2);
        let cells = rows.filter_map(|row| Some((row, self.cell(index, row, by)?)));
        cells
            .filter(|(_, cell)| !matches!(cell, Cell::SpillCell { .. }))
            .collect()
    }

    /// Sorts the rows of a block by the cells `keys` has for them. They are read before the change
    /// starts, as formulas that can fill other cells have no value while it runs.
    pub(super) fn sort(
        &mut self,
        index: usize,
        rect: Rect,
        keys: &HashMap<i32, Cell>,
        ascending: bool,
        has_header: bool,
    ) -> Result<(), String> {
        let id = self.id(index);
        let Some(mut rect) = self.clip(id, rect) else {
            return Ok(());
        };
        rect.r1 += i32::from(has_header);
        if rect.r1 >= rect.r2 {
            return Ok(());
        }
        let merged = &self.sheet(index).merged_cells;
        if merged.iter().any(|m| rect_of(m).meets(&rect)) {
            return Err("cells that are merged cannot be sorted".to_owned());
        }
        self.check_arrays(index, &rect)?;

        let sheet = self.sheet(index);
        let strings = &self.model.workbook.shared_strings;
        let values: Vec<Value<'_>> = (rect.r1..=rect.r2)
            .map(|row| {
                keys.get(&row)
                    .map_or(Value::Empty, |c| value::value_of(c, strings))
            })
            .collect();
        let mut order: Vec<usize> = (0..values.len()).collect();
        order.sort_by(|&a, &b| {
            let (a, b) = (&values[a], &values[b]);
            match (a == &Value::Empty, b == &Value::Empty) {
                (false, false) if ascending => value::compare(a, b),
                (false, false) => value::compare(b, a),
                (a, b) => a.cmp(&b),
            }
        });
        if order.iter().enumerate().all(|(to, from)| to == *from) {
            return Ok(());
        }

        // Where every row goes, as rows of the sheet.
        let to_row = |at: usize| rect.r1 + to_i32(at);
        let mut goes: HashMap<i32, i32> = HashMap::new();
        let mut moved = Vec::new();
        for (to, &from) in order.iter().enumerate() {
            goes.insert(to_row(from), to_row(to));
            if to == from {
                continue;
            }
            let cells = sheet
                .sheet_data
                .cells_in_row_between(to_row(from), rect.c1, rect.c2);
            let cells: HashMap<i32, Cell> = cells.map(|(c, cell)| (c, cell.into_owned())).collect();
            moved.push((to_row(to), cells));
        }
        let extra = self.extras.sheet(id).cloned();
        for (row, mut cells) in moved {
            for col in rect.c1..=rect.c2 {
                let cell = cells.remove(&col);
                if cell.is_some() || self.sheet(index).sheet_data.cell(row, col).is_some() {
                    self.put(index, row, col, cell);
                }
            }
        }
        let inside = |s: &Spot| rect.contains(s.0, s.1);
        let new_spot = |s: Spot| match goes.get(&s.0) {
            Some(&row) if inside(&s) => (row, s.1),
            _ => s,
        };
        if self.sheet(index).links.keys().any(inside) {
            self.keep_shell(index, false);
            let links = std::mem::take(&mut self.sheet_mut(index).links);
            let links = links.into_iter().map(|(spot, link)| (new_spot(spot), link));
            self.sheet_mut(index).links = links.collect();
        }
        if let Some(extra) = extra {
            if extra.idle.keys().any(inside) {
                let idle: BTreeMap<_, _> = extra
                    .idle
                    .iter()
                    .map(|(&spot, text)| (new_spot(spot), Arc::clone(text)))
                    .collect();
                self.extras.sheet_mut(id).idle = idle;
            }
            if extra.comments.is_some() || extra.threads.is_some() {
                self.extras.sheet_mut(id).move_comments(&new_spot);
            }
        }
        Ok(())
    }

    /// Replaces text in the cells of the sheets that show, in formulas too. Returns how many cells
    /// changed, and how many stayed as they were because their formula would not work any more.
    pub(super) fn replace_all(&mut self, query: &Query, replacement: &str) -> (u32, u32) {
        let (mut changed, mut skipped) = (0, 0);
        for index in 0..self.sheets().len() {
            if !Self::is_visible(self.sheet(index)) {
                continue;
            }
            let id = self.id(index);
            let spots: Vec<Spot> = {
                let cells = self.sheet(index).sheet_data.cells();
                let filled = cells.filter(|(_, _, cell)| {
                    !matches!(&**cell, Cell::EmptyCell { .. } | Cell::SpillCell { .. })
                });
                filled.map(|(row, col, _)| (row, col)).collect()
            };
            let inherited = Inherited::of(self.sheet(index));
            for (row, col) in spots {
                let input = self.input_of(index, row, col);
                let Some(new) = query.replace(&input, replacement) else {
                    continue;
                };
                let old = self.cell(index, row, col);
                let idle = self.extras.sheet(id).and_then(|e| e.idle.get(&(row, col)));
                let idle = idle.map(Arc::clone);
                if self.enter_one(index, (row, col), &new, &inherited).is_ok() {
                    changed += 1;
                    continue;
                }
                skipped += 1;
                self.put(index, row, col, old);
                if let Some(text) = idle {
                    self.extras.sheet_mut(id).idle.insert((row, col), text);
                }
            }
        }
        (changed, skipped)
    }

    /// Replaces text in one cell and returns whether it had it.
    pub(super) fn replace_in(
        &mut self,
        index: usize,
        (row, col): Spot,
        query: &Query,
        replacement: &str,
    ) -> Result<bool, String> {
        let input = self.input_of(index, row, col);
        let Some(changed) = query.replace(&input, replacement) else {
            return Ok(false);
        };
        self.enter(index, &[(row, col, &changed)])?;
        Ok(true)
    }
}

/// What to look for in cells.
#[derive(Debug, Clone)]
pub(super) struct Query {
    chars: Vec<char>,
}

/// A letter without the difference between capital and small ones.
fn fold(c: char) -> char {
    c.to_lowercase().next().unwrap_or(c)
}

impl Query {
    pub(super) fn new(text: &str) -> Self {
        Self {
            chars: text.chars().map(fold).collect(),
        }
    }

    /// The length in bytes of a match at the start of `text`.
    fn at_start(&self, text: &str) -> Option<usize> {
        let mut chars = text.char_indices();
        for &wanted in &self.chars {
            let (_, c) = chars.next()?;
            if fold(c) != wanted {
                return None;
            }
        }
        Some(chars.next().map_or(text.len(), |(at, _)| at))
    }

    pub(super) fn is_in(&self, text: &str) -> bool {
        if self.chars.is_empty() {
            return false;
        }
        text.char_indices()
            .any(|(at, _)| self.at_start(&text[at..]).is_some())
    }

    fn replace(&self, text: &str, with: &str) -> Option<String> {
        if !self.is_in(text) {
            return None;
        }
        let mut out = String::with_capacity(text.len());
        let mut rest = text;
        while let Some(c) = rest.chars().next() {
            if let Some(len) = self.at_start(rest) {
                out.push_str(with);
                rest = &rest[len..];
            } else {
                out.push(c);
                rest = &rest[c.len_utf8()..];
            }
        }
        (out != text).then_some(out)
    }
}

pub(super) fn rect_of(merged: &MergedCell) -> Rect {
    Rect {
        r1: merged.row,
        c1: merged.column,
        r2: merged.last_row(),
        c2: merged.last_column(),
    }
}

pub(super) fn set_formula(cell: &mut Cell, new: i32) {
    if let Cell::CellFormula { f, .. } | Cell::ArrayFormula { f, .. } = cell {
        *f = new;
    }
}

/// The list of formulas of a sheet while they follow an edit.
pub(super) struct Formulas {
    stored: Vec<Stored>,
    pub(super) list: Vec<String>,
    lookup: HashMap<String, i32>,
}

impl Formulas {
    pub(super) fn of(sheet: &Worksheet) -> Self {
        let list = sheet.shared_formulas.clone();
        Self {
            stored: list.iter().map(|text| Stored::parse(text)).collect(),
            lookup: list.iter().cloned().zip(0..).collect(),
            list,
        }
    }

    /// Whether any formula names cells of the sheet an edit is about.
    pub(super) fn concerned(&self, edit: &Edit, own: &str) -> bool {
        let sheet = match edit {
            Edit::Shift { sheet, .. } | Edit::Remove { sheet } => sheet,
            Edit::Rename { from, .. } => from,
            Edit::Move(moved) => &moved.from_sheet,
        };
        self.stored.iter().any(|s| s.names(sheet, own))
    }

    /// The index of a text, added if it is new.
    pub(super) fn index_of(&mut self, text: String) -> i32 {
        if let Some(&index) = self.lookup.get(&text) {
            return index;
        }
        let index = to_i32(self.list.len());
        self.list.push(text.clone());
        self.lookup.insert(text, index);
        index
    }

    /// The formula a cell has after an edit that took it from `old` to `new`.
    pub(super) fn follow(&mut self, f: i32, edit: &Edit, old: Host<'_>, new: Host<'_>) -> i32 {
        let edited = self
            .stored
            .get(to_usize(f))
            .and_then(|s| s.edited(edit, old, new));
        match edited {
            Some(text) => self.index_of(text),
            None => f,
        }
    }
}

trait WithoutCells {
    fn clone_without_cells(&self) -> Self;
}

impl WithoutCells for Worksheet {
    fn clone_without_cells(&self) -> Self {
        Self {
            dimension: self.dimension.clone(),
            cols: self.cols.clone(),
            rows: self.rows.clone(),
            name: self.name.clone(),
            sheet_data: SheetData::new(),
            shared_formulas: self.shared_formulas.clone(),
            sheet_id: self.sheet_id,
            state: self.state.clone(),
            color: self.color.clone(),
            merged_cells: self.merged_cells.clone(),
            comments: self.comments.clone(),
            frozen_rows: self.frozen_rows,
            frozen_columns: self.frozen_columns,
            show_grid_lines: self.show_grid_lines,
            conditional_formatting: self.conditional_formatting.clone(),
            links: self.links.clone(),
        }
    }
}

/// The columns as a list without gaps from `first` to `last`, cut so that no entry crosses either.
fn split_cols(cols: &[Col], first: i32, last: i32, default: f64) -> Vec<Col> {
    let mut sorted = cols.to_vec();
    sorted.sort_by_key(|c| c.min);
    let mut out: Vec<Col> = Vec::with_capacity(sorted.len() + 3);
    let mut next = first;
    let gap = |min: i32, max: i32| Col {
        min,
        max,
        width: default,
        custom_width: false,
        hidden: false,
        style: None,
    };
    for col in sorted {
        if next <= last && col.min > next && col.min > first {
            out.push(gap(next, (col.min - 1).min(last)));
        }
        let mut min = col.min;
        for cut in [first, last + 1] {
            if min < cut && cut <= col.max {
                out.push(Col {
                    min,
                    max: cut - 1,
                    ..col.clone()
                });
                min = cut;
            }
        }
        next = next.max(col.max + 1);
        out.push(Col { min, ..col });
    }
    if next <= last {
        out.push(gap(next, last));
    }
    out.sort_by_key(|c| c.min);
    out
}

/// Gives new lines the looks of the line before them, as spreadsheets do.
fn fill_new_lines(data: &mut SheetData, shift: Shift) {
    let from = shift.at - 1;
    let new = shift.at..shift.at + shift.count.min(1000);
    match shift.axis {
        Axis::Row => {
            let cells = data.cells_in_row(from);
            let looks = cells.iter().map(|(col, cell)| (*col, cell.get_style()));
            let looks: Vec<(i32, Cell)> = looks
                .filter(|(_, s)| *s != 0)
                .map(|(col, s)| (col, Cell::EmptyCell { s }))
                .collect();
            if !looks.is_empty() {
                for row in new {
                    data.set_row(row, looks.iter().cloned());
                }
            }
        }
        Axis::Col => {
            for row in data.rows() {
                let look = data.cell(row, from).map_or(0, |c| c.get_style());
                if look != 0 {
                    for col in new.clone() {
                        data.set_cell(row, col, Cell::EmptyCell { s: look });
                    }
                }
            }
        }
    }
}

/// Moves what a sheet knows about its rows, columns and blocks of cells.
fn shift_layout(sheet: &mut Worksheet, edit: &Edit, shift: Shift) {
    let frozen = match shift.axis {
        Axis::Row => &mut sheet.frozen_rows,
        Axis::Col => &mut sheet.frozen_columns,
    };
    if shift.at <= *frozen {
        *frozen = if shift.insert {
            *frozen + shift.count
        } else {
            *frozen - shift.count.min(*frozen - shift.at + 1)
        };
    }
    match shift.axis {
        Axis::Row => {
            sheet.rows.retain_mut(|row| match shift.index(row.r) {
                Some(r) => {
                    row.r = r;
                    true
                }
                None => false,
            });
        }
        Axis::Col => {
            sheet.cols.retain_mut(|col| {
                // New columns look like the one before them, unless that is hidden.
                let grows = shift.insert && !col.hidden && col.max + 1 == shift.at;
                let max = if grows { col.max + 1 } else { col.max };
                let span = if grows {
                    Some((col.min, (max + shift.count - 1).min(LAST_COL)))
                } else {
                    shift.span(col.min, max)
                };
                match span {
                    Some((min, max)) => {
                        (col.min, col.max) = (min, max);
                        true
                    }
                    None => false,
                }
            });
        }
    }
    sheet.merged_cells.retain_mut(|merged| {
        let Some(rect) = shift.rect(rect_of(merged)) else {
            return false;
        };
        *merged = MergedCell {
            row: rect.r1,
            column: rect.c1,
            width: rect.cols(),
            height: rect.rows(),
        };
        rect.count() > 1
    });
    let links = std::mem::take(&mut sheet.links);
    let links = links.into_iter();
    sheet.links = links
        .filter_map(|((row, col), link)| Some((shift.cell(row, col)?, link)))
        .collect();
    if let Some(formats) = follow_formats(sheet, edit) {
        sheet.conditional_formatting = formats;
    }
    sheet.conditional_formatting.retain_mut(|format| {
        let rects = refs::parse_sqref(&format.range).unwrap_or_default();
        let rects = rects.into_iter().filter_map(|r| shift.rect(r));
        let moved: Vec<String> = rects.map(Rect::to_a1).collect();
        format.range = moved.join(" ");
        !moved.is_empty()
    });
}

/// The conditional formats of a sheet with their formulas after an edit, if any changes.
fn follow_formats(
    sheet: &Worksheet,
    edit: &Edit,
) -> Option<Vec<ironcalc_base::cf_types::ConditionalFormatting>> {
    use ironcalc_base::cf_types::CfRule;
    let mut formats = sheet.conditional_formatting.clone();
    let mut changed = false;
    for format in &mut formats {
        let mut follow = |text: &mut String| {
            if let Some(new) = edit.formula(text, &sheet.name) {
                *text = new;
                changed = true;
            }
        };
        match &mut format.cf_rule {
            CfRule::Formula { formula, .. } => follow(formula),
            CfRule::CellIs {
                formula, formula2, ..
            } => {
                follow(formula);
                if let Some(formula) = formula2 {
                    follow(formula);
                }
            }
            _ => {}
        }
    }
    changed.then_some(formats)
}
