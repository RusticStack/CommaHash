//! The workbook in memory: IronCalc's model, what the file holds besides, and the history.
//!
//! Every change goes through [`Engine::change`]. It records what was there before, recalculates, and
//! puts everything back if the change fails half way. IronCalc has a history of its own in
//! `UserModel`, but undoing a deleted row there leaves `#REF!` in formulas, and its way of moving
//! rows reads every text again, which turns the text `007` into a number.

use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, OnceLock};

use ironcalc_base::Model;
use ironcalc_base::expressions::parser::static_analysis::StaticResult;
use ironcalc_base::expressions::parser::{Node, new_parser_english};
use ironcalc_base::expressions::types::CellReferenceRC;
use ironcalc_base::types::{
    ArrayKind, Cell, DefinedName, FormulaValue, SheetState, Style, Table, TableColumn, Workbook,
    Worksheet,
};

use super::early_dates;
use super::extras::{Extras, Spot, shift_pivot, shift_table};
use super::heights::Heights;
use super::input::Conventions;
use super::open::FormulaReader;
use super::refs::{self, LAST_COL, LAST_ROW, Rect, Stored};
use super::style::{self, Origins};
use super::tables::{self, Shorthands, Tables};
use super::xml::Element;

/// How far undo reaches: in steps, and in cells kept for them.
const MAX_STEPS: usize = 200;
const MAX_WEIGHT: usize = 6_000_000;

/// The most characters a cell and a formula hold, and how deep functions may nest.
pub(super) const MAX_TEXT: usize = 32_767;
const MAX_FORMULA: usize = 8192;
const MAX_NESTING: usize = 64;

/// What one change replaced. Applying it puts that back and returns what it replaced itself.
enum Patch {
    Cells {
        sheet: u32,
        cells: Vec<(i32, i32, Option<Cell>)>,
    },
    /// A sheet without its cells, and without its formulas unless `formulas` is set.
    Shell {
        sheet: Box<Worksheet>,
        formulas: bool,
    },
    /// The order of all sheets, and those that are not the current ones.
    Sheets {
        order: Vec<u32>,
        stored: Vec<Worksheet>,
    },
    Extras(Box<Extras>),
}

impl Patch {
    fn weight(&self) -> usize {
        match self {
            Self::Cells { cells, .. } => cells.len(),
            Self::Shell { sheet, .. } => sheet.shared_formulas.len() + sheet.rows.len(),
            Self::Sheets { stored, .. } => {
                let rows = stored.iter().map(|s| {
                    let rows = s.sheet_data.rows();
                    let widest = rows
                        .first()
                        .map_or(0, |&r| s.sheet_data.columns_in_row(r).len());
                    rows.len() * widest.max(1)
                });
                rows.sum()
            }
            Self::Extras(_) => 1,
        }
    }
}

/// The cells a change was about, for the interface to show.
pub(super) type Focus = Option<(u32, Rect)>;

struct Step {
    patches: Vec<Patch>,
    weight: usize,
    focus: Focus,
}

pub(super) struct Engine {
    pub(super) model: Model<'static>,
    pub(super) extras: Extras,
    pub(super) origins: Origins,
    /// Shared strings with more than plain text; typed text never becomes one of them.
    pub(super) rich: HashSet<i32>,
    /// Tells this workbook from every other one that is open.
    pub(super) number: u64,
    pub(super) conventions: Conventions,
    pub(super) revision: u32,
    pub(super) focus: Focus,
    /// Rows this change fits to what is in them, by sheet, and the heights that asked for before it.
    pub(super) fit: Option<(usize, Rect, Heights)>,
    /// Names of tabs that are carried along without being shown, such as chart sheets.
    pub(super) reserved: Vec<String>,
    /// Names of values and formulas, which the model does not know.
    pub(super) shorthands: Shorthands,
    /// Ids for the next sheet and chart. Ids of deleted ones stay unused.
    pub(super) next_id: u32,
    pub(super) next_chart: u32,
    undo: Vec<Step>,
    redo: Vec<Step>,
    patches: Vec<Patch>,
    rebuild: bool,
    strings: Option<HashMap<String, i32>>,
    formulas: HashMap<(u32, String), (i32, bool)>,
    used: HashMap<u32, (i32, i32)>,
}

/// The state of a workbook at one time.
pub(super) struct Snapshot {
    workbook: Workbook,
    extras: Extras,
    origins: Origins,
    used: HashMap<u32, (i32, i32)>,
}

impl Snapshot {
    /// The workbook again, with the values it had. Nothing is calculated, unless the rules for the
    /// looks of cells are needed.
    pub(super) fn into_engine(self, rules: bool) -> Result<Engine, String> {
        let mut engine = Engine {
            origins: self.origins,
            extras: self.extras,
            used: self.used,
            ..Engine::empty()?
        };
        engine.model.workbook = self.workbook;
        let sheets = &mut engine.model.workbook.worksheets;
        let rules = rules && sheets.iter().any(|s| !s.conditional_formatting.is_empty());
        if !rules {
            for sheet in sheets {
                sheet.conditional_formatting.clear();
            }
        }
        engine.rebuild_model()?;
        if rules {
            engine.clear_spills();
            engine.evaluate()?;
        }
        Ok(engine)
    }
}

/// A new workbook with one sheet, in the time zone of this computer: `NOW()` and `TODAY()` go by it.
pub(super) fn blank_model() -> Result<Model<'static>, String> {
    static ZONE: OnceLock<String> = OnceLock::new();
    let zone = ZONE.get_or_init(|| {
        let zone = iana_time_zone::get_timezone().unwrap_or_default();
        let known = Model::new_empty("Workbook", "en", &zone, "en").is_ok();
        if known { zone } else { "UTC".to_owned() }
    });
    Model::new_empty("Workbook", "en", zone, "en")
}

/// Runs work of IronCalc that must not take the application down.
fn guarded<R>(work: impl FnOnce() -> R) -> Result<R, String> {
    catch_unwind(AssertUnwindSafe(work))
        .map_err(|_| "this could not be calculated; nothing was changed".to_owned())
}

/// A count as an `i32`, at most `i32::MAX`.
pub(super) fn to_i32(n: usize) -> i32 {
    i32::try_from(n).unwrap_or(i32::MAX)
}

pub(super) fn to_usize(n: i32) -> usize {
    usize::try_from(n).unwrap_or(0)
}

impl Engine {
    /// A workbook with one empty sheet, in the font spreadsheets are used to.
    pub(super) fn blank() -> Result<Self, String> {
        let mut workbook = blank_model()?.workbook;
        for font in &mut workbook.styles.fonts {
            "Calibri".clone_into(&mut font.name);
            font.sz = 11;
        }
        Self::new(workbook, Extras::default(), HashSet::new())
    }

    pub(super) fn new(
        workbook: Workbook,
        extras: Extras,
        rich: HashSet<i32>,
    ) -> Result<Self, String> {
        let mut engine = Self {
            extras,
            rich,
            ..Self::empty()?
        };
        engine.model.workbook = workbook;
        let ids = engine.sheets().iter().map(|s| s.sheet_id);
        engine.next_id = ids.max().unwrap_or(0).saturating_add(1);
        let charts = engine.extras.charts.iter().map(|c| c.id);
        engine.next_chart = charts.max().unwrap_or(0);
        engine.refresh()?;
        Ok(engine)
    }

    fn empty() -> Result<Self, String> {
        Ok(Self {
            model: blank_model()?,
            extras: Extras::default(),
            origins: Origins::default(),
            rich: HashSet::new(),
            number: super::clip::workbook_number(),
            conventions: Conventions::default(),
            revision: 0,
            focus: None,
            fit: None,
            reserved: Vec::new(),
            shorthands: Shorthands::default(),
            next_id: 1,
            next_chart: 0,
            undo: Vec::new(),
            redo: Vec::new(),
            patches: Vec::new(),
            rebuild: false,
            strings: None,
            formulas: HashMap::new(),
            used: HashMap::new(),
        })
    }

    /// Everything needed to write the workbook on another thread.
    pub(super) fn snapshot(&self) -> Snapshot {
        Snapshot {
            workbook: self.model.workbook.clone(),
            extras: self.extras.clone(),
            origins: self.origins.clone(),
            used: self.used.clone(),
        }
    }

    pub(super) fn sheets(&self) -> &[Worksheet] {
        &self.model.workbook.worksheets
    }

    pub(super) fn sheet(&self, index: usize) -> &Worksheet {
        &self.model.workbook.worksheets[index]
    }

    pub(super) fn sheet_mut(&mut self, index: usize) -> &mut Worksheet {
        &mut self.model.workbook.worksheets[index]
    }

    /// The position of a sheet by its id.
    pub(super) fn index_of(&self, id: u32) -> Result<usize, String> {
        let mut sheets = self.sheets().iter();
        sheets
            .position(|s| s.sheet_id == id)
            .ok_or_else(|| "this sheet is no longer in the workbook".to_owned())
    }

    pub(super) fn index_by_name(&self, name: &str) -> Option<usize> {
        let mut sheets = self.sheets().iter();
        sheets.position(|s| refs::same_sheet(&s.name, name))
    }

    pub(super) fn id(&self, index: usize) -> u32 {
        self.sheet(index).sheet_id
    }

    /// The last row and column with anything in it, or zero.
    pub(super) fn used(&self, id: u32) -> (i32, i32) {
        self.used.get(&id).copied().unwrap_or((0, 0))
    }

    /// The part of a block that can hold cells.
    pub(super) fn clip(&self, id: u32, rect: Rect) -> Option<Rect> {
        let (rows, cols) = self.used(id);
        let clipped = Rect {
            r2: rect.r2.min(rows),
            c2: rect.c2.min(cols),
            ..rect
        };
        (clipped.r1 <= clipped.r2 && clipped.c1 <= clipped.c2).then_some(clipped)
    }

    // --- Changes and history ---------------------------------------------------------------

    /// Makes a change that can be undone as one step. If it fails, nothing has changed.
    pub(super) fn change<R>(
        &mut self,
        work: impl FnOnce(&mut Self) -> Result<R, String>,
    ) -> Result<R, String> {
        self.patches.clear();
        self.formulas.clear();
        self.rebuild = false;
        self.focus = None;
        self.fit = None;
        let before = self.extras.clone();
        let done = guarded(|| {
            self.clear_spills();
            let result = work(self)?;
            self.settle(&before)?;
            Ok(result)
        });
        match done {
            Ok(Ok(result)) => {
                let mut patches = std::mem::take(&mut self.patches);
                if !self.extras.same(&before) {
                    patches.push(Patch::Extras(Box::new(before)));
                }
                if !patches.is_empty() {
                    let step = Step {
                        weight: patches.iter().map(Patch::weight).sum(),
                        patches,
                        focus: self.focus,
                    };
                    self.undo.push(step);
                    self.redo.clear();
                    self.trim_history();
                    self.revision = self.revision.wrapping_add(1);
                }
                Ok(result)
            }
            Ok(Err(problem)) | Err(problem) => {
                self.extras = before;
                self.rebuild = true;
                for patch in std::mem::take(&mut self.patches).into_iter().rev() {
                    self.apply(patch);
                }
                let restored = guarded(|| {
                    self.clear_spills();
                    self.rebuild_model()?;
                    self.evaluate()
                });
                restored??;
                self.measure();
                Err(problem)
            }
        }
    }

    /// Brings the model in line with what was changed directly, and recalculates.
    fn settle(&mut self, before: &Extras) -> Result<(), String> {
        self.name_table_columns();
        self.follow_tables(before);
        if self.rebuild || !self.extras.same_names(before) {
            self.rebuild_model()?;
        }
        self.evaluate()?;
        // What formulas show is known only now.
        if let Some((index, rect, before)) = self.fit.take() {
            self.fit_rows(index, rect, &before);
        }
        self.measure();
        Ok(())
    }

    fn trim_history(&mut self) {
        let mut weight: usize = self.undo.iter().map(|s| s.weight).sum();
        let mut drop = self.undo.len().saturating_sub(MAX_STEPS);
        for step in &self.undo[..drop] {
            weight -= step.weight;
        }
        while weight > MAX_WEIGHT && drop + 1 < self.undo.len() {
            weight -= self.undo[drop].weight;
            drop += 1;
        }
        self.undo.drain(..drop);
    }

    pub(super) fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    #[cfg(test)]
    pub(super) fn undo_count(&self) -> usize {
        self.undo.len()
    }

    pub(super) fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// Takes back the last change and returns whether there was one.
    pub(super) fn undo(&mut self) -> Result<bool, String> {
        let Some(step) = self.undo.pop() else {
            return Ok(false);
        };
        let back = self.play(step)?;
        self.redo.push(back);
        Ok(true)
    }

    pub(super) fn redo(&mut self) -> Result<bool, String> {
        let Some(step) = self.redo.pop() else {
            return Ok(false);
        };
        let back = self.play(step)?;
        self.undo.push(back);
        Ok(true)
    }

    fn play(&mut self, step: Step) -> Result<Step, String> {
        self.rebuild = false;
        self.clear_spills();
        let mut patches = Vec::with_capacity(step.patches.len());
        for patch in step.patches.into_iter().rev() {
            patches.push(self.apply(patch));
        }
        if self.rebuild {
            self.rebuild_model()?;
        }
        self.evaluate()?;
        self.measure();
        self.focus = step.focus;
        self.revision = self.revision.wrapping_add(1);
        Ok(Step {
            patches,
            weight: step.weight,
            focus: step.focus,
        })
    }

    fn apply(&mut self, patch: Patch) -> Patch {
        match patch {
            Patch::Cells { sheet, cells } => {
                let mut back = Vec::with_capacity(cells.len());
                if let Ok(index) = self.index_of(sheet) {
                    let data = &mut self.sheet_mut(index).sheet_data;
                    for (row, col, cell) in cells.into_iter().rev() {
                        let now = match cell {
                            Some(cell) => data.set_cell(row, col, cell),
                            None => data.remove_cell(row, col),
                        };
                        back.push((row, col, now));
                    }
                }
                Patch::Cells { sheet, cells: back }
            }
            Patch::Shell {
                mut sheet,
                formulas,
            } => {
                if let Ok(index) = self.index_of(sheet.sheet_id) {
                    let now = self.sheet_mut(index);
                    std::mem::swap(&mut now.sheet_data, &mut sheet.sheet_data);
                    if !formulas {
                        std::mem::swap(&mut now.shared_formulas, &mut sheet.shared_formulas);
                    }
                    std::mem::swap(now, &mut sheet);
                }
                self.rebuild |= formulas;
                Patch::Shell { sheet, formulas }
            }
            Patch::Sheets { order, stored } => {
                self.rebuild = true;
                let sheets = std::mem::take(&mut self.model.workbook.worksheets);
                let old_order = sheets.iter().map(|s| s.sheet_id).collect();
                let by_id = |list: Vec<Worksheet>| -> BTreeMap<u32, Worksheet> {
                    list.into_iter().map(|s| (s.sheet_id, s)).collect()
                };
                let mut now = by_id(sheets);
                let mut stored = by_id(stored);
                let mut back = Vec::new();
                for id in order {
                    let sheet = match stored.remove(&id) {
                        Some(sheet) => {
                            back.extend(now.remove(&id));
                            Some(sheet)
                        }
                        None => now.remove(&id),
                    };
                    self.model.workbook.worksheets.extend(sheet);
                }
                back.extend(now.into_values());
                Patch::Sheets {
                    order: old_order,
                    stored: back,
                }
            }
            Patch::Extras(extras) => {
                self.rebuild |= !self.extras.same_names(&extras);
                Patch::Extras(Box::new(std::mem::replace(&mut self.extras, *extras)))
            }
        }
    }

    /// Puts a cell in a sheet, or takes it out, and remembers what was there.
    pub(super) fn put(&mut self, index: usize, row: i32, col: i32, cell: Option<Cell>) {
        let data = &mut self.sheet_mut(index).sheet_data;
        let old = match cell {
            Some(cell) => data.set_cell(row, col, cell),
            None => data.remove_cell(row, col),
        };
        self.record(index, row, col, old);
    }

    fn record(&mut self, index: usize, row: i32, col: i32, old: Option<Cell>) {
        let id = self.id(index);
        match self.patches.last_mut() {
            Some(Patch::Cells { sheet, cells }) if *sheet == id => cells.push((row, col, old)),
            _ => self.patches.push(Patch::Cells {
                sheet: id,
                cells: vec![(row, col, old)],
            }),
        }
        let idle = self.extras.sheet(id).map(|s| &s.idle);
        if idle.is_some_and(|idle| idle.contains_key(&(row, col))) {
            self.extras.sheet_mut(id).idle.remove(&(row, col));
        }
    }

    /// Remembers everything of a sheet but its cells, before that is changed. `formulas` says
    /// whether the list of its formulas or its name will change too.
    pub(super) fn keep_shell(&mut self, index: usize, formulas: bool) {
        self.rebuild |= formulas;
        let sheet = self.sheet_mut(index);
        let data = std::mem::take(&mut sheet.sheet_data);
        let list = (!formulas).then(|| std::mem::take(&mut sheet.shared_formulas));
        let copy = Box::new(sheet.clone());
        sheet.sheet_data = data;
        if let Some(list) = list {
            sheet.shared_formulas = list;
        }
        self.patches.push(Patch::Shell {
            sheet: copy,
            formulas,
        });
    }

    /// Remembers the order of the sheets, and `stored`, the old state of sheets that were replaced
    /// or taken out. Called when the sheets are already changed.
    pub(super) fn keep_sheets(&mut self, order: Vec<u32>, stored: Vec<Worksheet>) {
        self.rebuild = true;
        self.patches.push(Patch::Sheets { order, stored });
    }

    /// Makes the model read all formulas again at the end of this change.
    pub(super) fn rebuild_later(&mut self) {
        self.rebuild = true;
    }

    /// Moves the tables of a sheet with its rows or columns.
    pub(super) fn shift_tables(&mut self, id: u32, shift: refs::Shift) {
        let Some(extra) = self.extras.sheet(id) else {
            return;
        };
        let tables = extra
            .rels
            .iter()
            .filter(|r| r.is("table") || r.is("pivotTable"));
        let parts: Vec<String> = tables.map(|r| r.target.clone()).collect();
        for part in parts {
            let Some(table) = self.extras.docs.get(&part) else {
                continue;
            };
            let moved = if table.local() == "pivotTableDefinition" {
                shift_pivot(table, shift)
            } else {
                shift_table(table, shift)
            };
            let docs = Arc::make_mut(&mut self.extras.docs);
            match moved {
                Some(table) => {
                    docs.insert(part, Arc::new(table));
                }
                None => {
                    docs.remove(&part);
                    let extra = self.extras.sheet_mut(id);
                    extra.rels.retain(|r| r.target != part);
                }
            }
        }
    }

    // --- The model --------------------------------------------------------------------------

    /// Reads all formulas again after sheets, names or formulas were changed directly.
    fn rebuild_model(&mut self) -> Result<(), String> {
        self.rebuild = false;
        self.formulas.clear();
        let mut workbook = std::mem::replace(&mut self.model, blank_model()?).workbook;
        workbook.tables = self.model_tables(&workbook);
        workbook.defined_names = self.model_names(&workbook.tables);
        // The model would run the rules over every cell they cover, a whole sheet even.
        let sheets = workbook.worksheets.iter_mut();
        let rules: Vec<_> = sheets
            .map(|s| std::mem::take(&mut s.conditional_formatting))
            .collect();
        self.shorthands = Shorthands::of(&self.extras.names, &workbook.tables);
        let tables = &workbook.tables;
        let mut texts = Vec::new();
        for (at, sheet) in workbook.worksheets.iter_mut().enumerate() {
            let plain = |text: &String| {
                tables::plain_stored(text, tables, &self.shorthands, sheet.sheet_id)
            };
            let list = &sheet.shared_formulas;
            let plain: Vec<Option<String>> = list.iter().map(plain).collect();
            if plain.iter().any(Option::is_some) {
                let own = list.iter().zip(plain);
                let own = own.map(|(text, plain)| plain.unwrap_or_else(|| text.clone()));
                let list = own.collect();
                texts.push((at, std::mem::replace(&mut sheet.shared_formulas, list)));
            }
        }
        self.model = Model::from_workbook(workbook, "en")?;
        let sheets = &mut self.model.workbook.worksheets;
        for (sheet, rules) in sheets.iter_mut().zip(rules) {
            sheet.conditional_formatting = rules;
        }
        for (at, list) in texts {
            sheets[at].shared_formulas = list;
        }
        Ok(())
    }

    fn model_names(&self, tables: &Tables) -> Vec<DefinedName> {
        let names = self.extras.names.iter();
        let names = names.filter(|name| !name.name.starts_with("_xlnm."));
        names
            .filter_map(|name| {
                Some(DefinedName {
                    name: name.name.clone(),
                    formula: tables::flatten(&name.formula, tables)?,
                    sheet_id: name.sheet,
                })
            })
            .collect()
    }

    fn model_tables(&self, workbook: &Workbook) -> HashMap<String, Table> {
        let mut tables = HashMap::new();
        for sheet in &workbook.worksheets {
            let Some(extra) = self.extras.sheet(sheet.sheet_id) else {
                continue;
            };
            for rel in extra.rels.iter().filter(|r| r.is("table")) {
                let doc = self.extras.docs.get(&rel.target);
                if let Some(table) = doc.and_then(|d| table_of(d, &sheet.name)) {
                    tables.insert(table.name.clone(), table);
                }
            }
        }
        tables
    }

    /// Calculates every formula. Conditional formats run over every cell they cover, so they are
    /// kept to the cells in use while they do.
    fn evaluate(&mut self) -> Result<(), String> {
        let mut full = Vec::new();
        for (at, sheet) in self.model.workbook.worksheets.iter_mut().enumerate() {
            if sheet.conditional_formatting.is_empty() {
                continue;
            }
            let (rows, cols) = used_of(sheet);
            let list = sheet.conditional_formatting.clone();
            for format in &mut sheet.conditional_formatting {
                let rects = refs::parse_sqref(&format.range).unwrap_or_default();
                let clipped = rects.into_iter().map(|rect| {
                    let r2 = rect.r2.min(rows.max(rect.r1));
                    let c2 = rect.c2.min(cols.max(rect.c1));
                    Rect { r2, c2, ..rect }.to_a1()
                });
                format.range = clipped.collect::<Vec<_>>().join(" ");
            }
            full.push((at, list));
        }
        let dates = early_dates::adapt(&mut self.model);
        let done = guarded(|| self.model.evaluate());
        early_dates::restore(&mut self.model, dates);
        for (at, list) in full {
            self.model.workbook.worksheets[at].conditional_formatting = list;
        }
        done
    }

    /// Reads, calculates and measures everything after cells were put in directly.
    pub(super) fn refresh(&mut self) -> Result<(), String> {
        self.rebuild_model()?;
        self.evaluate()?;
        self.measure();
        Ok(())
    }

    fn measure(&mut self) {
        let sheets = self.model.workbook.worksheets.iter();
        self.used = sheets.map(|s| (s.sheet_id, used_of(s))).collect();
    }

    /// Empties the cells that formulas filled beyond their own, so that a change sees only what was
    /// put in by somebody. Calculating fills them again.
    fn clear_spills(&mut self) {
        for index in 0..self.sheets().len() {
            let formulas = self.model.parsed_formulas.get(index);
            let spills = |(_, result): &(_, StaticResult)| !matches!(result, StaticResult::Scalar);
            if !formulas.is_some_and(|f| f.iter().any(spills)) {
                continue;
            }
            let mut anchors = Vec::new();
            let mut filled = Vec::new();
            let mut fixed = HashSet::new();
            for (row, col, cell) in self.sheet(index).sheet_data.cells() {
                match &*cell {
                    Cell::ArrayFormula {
                        kind: ArrayKind::Dynamic,
                        ..
                    } => anchors.push((row, col)),
                    Cell::ArrayFormula { .. } => {
                        fixed.insert((row, col));
                    }
                    Cell::SpillCell { s, a, .. } => filled.push((row, col, *s, *a)),
                    _ => {}
                }
            }
            let data = &mut self.sheet_mut(index).sheet_data;
            for (row, col) in anchors {
                if let Some(Cell::ArrayFormula { r, v, .. }) = data.cell_mut(row, col) {
                    *r = (1, 1);
                    *v = FormulaValue::Unevaluated;
                }
            }
            for (row, col, s, anchor) in filled {
                if fixed.contains(&anchor) {
                    continue;
                }
                if s == 0 {
                    data.remove_cell(row, col);
                } else {
                    data.set_cell(row, col, Cell::EmptyCell { s });
                }
            }
        }
    }

    // --- Cells ------------------------------------------------------------------------------

    pub(super) fn cell(&self, index: usize, row: i32, col: i32) -> Option<Cell> {
        let cell = self.sheet(index).sheet_data.cell(row, col)?;
        Some(cell.into_owned())
    }

    /// The look of a cell, its own or that of its row or column.
    pub(super) fn look(&self, index: usize, row: i32, col: i32) -> i32 {
        let sheet = self.sheet(index);
        match sheet.sheet_data.cell(row, col) {
            Some(cell) => cell.get_style(),
            None => Inherited::of(sheet).look(row, col),
        }
    }

    pub(super) fn style(&self, look: i32) -> Style {
        style::style_of(&self.model.workbook.styles, look)
    }

    pub(super) fn restyle(&mut self, look: i32, change: impl FnOnce(&mut Style)) -> i32 {
        let styles = &mut self.model.workbook.styles;
        style::restyle(styles, &mut self.origins, look, change)
    }

    /// The index of a text among the shared strings, added if it is new.
    pub(super) fn text_index(&mut self, text: &str) -> i32 {
        let list = &mut self.model.workbook.shared_strings;
        let rich = &self.rich;
        let strings = self.strings.get_or_insert_with(|| {
            let numbered = (0i32..).zip(list.iter());
            let plain = numbered.filter(|(i, _)| !rich.contains(i));
            plain.map(|(i, s)| (s.clone(), i)).collect()
        });
        if let Some(&index) = strings.get(text) {
            return index;
        }
        let index = to_i32(list.len());
        list.push(text.to_owned());
        strings.insert(text.to_owned(), index);
        index
    }

    pub(super) fn text_cell(&mut self, text: &str, s: i32) -> Cell {
        Cell::SharedString {
            si: self.text_index(text),
            s,
        }
    }

    /// Whether text that starts with `=` can be entered as a formula in this cell.
    pub(super) fn reads_as_formula(&mut self, index: usize, (row, col): Spot, text: &str) -> bool {
        let formula = text.trim().trim_start_matches('=').trim();
        if formula.is_empty() || check_formula(formula).is_err() {
            return false;
        }
        let names = self.sheets().iter().map(|s| s.name.clone()).collect();
        let tables = self.model.workbook.tables.clone();
        let defined = self.model.workbook.get_defined_names_with_scope();
        let mut parser = new_parser_english(names, defined, tables);
        let context = CellReferenceRC {
            sheet: self.sheet(index).name.clone(),
            row,
            column: col,
        };
        // The model adds a bracket that was forgotten at the end.
        !has_mistake(&parser.parse(formula, &context))
            || !has_mistake(&parser.parse(&format!("{formula})"), &context))
    }

    /// Enters a formula, given without its `=`, in a cell with the look `look`. With `suggest` a
    /// plain look takes over the number format of what the formula adds up.
    pub(super) fn put_formula(
        &mut self,
        index: usize,
        (row, col): Spot,
        formula: &str,
        look: i32,
        suggest: bool,
    ) -> Result<(), String> {
        check_formula(formula)?;
        let host = refs::Host {
            sheet: &self.sheet(index).name,
            row,
            col,
        };
        let formula = tables::prepare(formula, &self.model.workbook.tables, host)?;
        let id = self.id(index);
        let key = (id, refs::to_stored(&formula, row, col));
        let takes_format = suggest && self.style(look).num_fmt.eq_ignore_ascii_case("general");
        // The same formula suggests another format where the cells it names have another one.
        if !takes_format && let Some(&(f, spills)) = self.formulas.get(&key) {
            self.put(index, row, col, Some(formula_cell(f, spills, look)));
            return Ok(());
        }

        let shortened = self.shorthands.are_in(&formula, id);
        let tables = &self.model.workbook.tables;
        let plain = shortened
            .then(|| tables::plain_stored(&key.1, tables, &self.shorthands, id))
            .flatten();
        let entry = match plain {
            Some(plain) => Cow::Owned(Stored::parse(&plain).to_a1(row, col)),
            None => Cow::Borrowed(&*formula),
        };

        let old = self.cell(index, row, col);
        // The look goes in first: the format the formula suggests is worked out from it.
        let data = &mut self.sheet_mut(index).sheet_data;
        data.set_cell(row, col, Cell::EmptyCell { s: look });
        self.record(index, row, col, old);
        let sheet = u32::try_from(index).unwrap_or(u32::MAX);
        let entered = self
            .model
            .set_user_input(sheet, row, col, format!("={entry}"));
        entered?;
        let Some(cell) = self.cell(index, row, col) else {
            return Err("the formula could not be entered".to_owned());
        };
        let mut f = cell.get_formula().unwrap_or(-1);
        let parsed = usize::try_from(f)
            .ok()
            .and_then(|f| self.model.parsed_formulas.get(index)?.get(f));
        let Some((node, result)) = parsed else {
            return Err("the formula could not be entered".to_owned());
        };
        if has_mistake(node) {
            return Err("there is a mistake in this formula".to_owned());
        }
        if let Some(name) = missing_sheet(node) {
            return Err(format!("there is no sheet named \"{name}\""));
        }
        let spills = matches!(cell, Cell::ArrayFormula { .. });
        let list = &self.sheet(index).shared_formulas;
        let plain = list.get(to_usize(f)).cloned().unwrap_or_default();
        let named = if shortened {
            let mut reader = FormulaReader::of(self);
            let read = reader.read(&formula, &self.sheet(index).name, row, col, true);
            read.unwrap_or_else(|| plain.clone())
        } else {
            tables::keep_names(plain.clone(), &formula)
        };
        if named != plain {
            // The same formula, stored with the names it was typed with.
            let result = match result {
                StaticResult::Scalar => StaticResult::Scalar,
                StaticResult::Array(rows, cols) => StaticResult::Array(*rows, *cols),
                StaticResult::Range(rows, cols) => StaticResult::Range(*rows, *cols),
                StaticResult::Unknown => StaticResult::Unknown,
            };
            let parsed = (Arc::clone(node), result);
            match list.iter().position(|text| *text == named) {
                Some(at) => {
                    f = to_i32(at);
                    self.model.parsed_formulas[index][at] = parsed;
                }
                None => {
                    f = to_i32(list.len());
                    self.model.parsed_formulas[index].push(parsed);
                    self.sheet_mut(index).shared_formulas.push(named);
                }
            }
        }

        let look = if takes_format {
            let suggested = self.style(cell.get_style()).num_fmt;
            self.restyle(look, |s| s.num_fmt = suggested)
        } else {
            look
        };
        let data = &mut self.sheet_mut(index).sheet_data;
        data.set_cell(row, col, formula_cell(f, spills, look));
        self.formulas.insert(key, (f, spills));
        Ok(())
    }

    /// The formula of a cell in A1 form without its `=`, whether it is calculated or not.
    pub(super) fn formula_text(&self, index: usize, row: i32, col: i32) -> Option<String> {
        let sheet = self.sheet(index);
        let f = sheet.sheet_data.cell(row, col)?.get_formula();
        if let Some(f) = f {
            let stored = sheet.shared_formulas.get(to_usize(f))?;
            return Some(Stored::parse(stored).to_a1(row, col));
        }
        let extra = self.extras.sheet(sheet.sheet_id)?;
        let text = extra.idle.get(&(row, col))?;
        Some(Stored::parse(text).to_a1(row, col))
    }

    /// The array formulas of a sheet that fill a fixed block.
    fn fixed_arrays(&self, index: usize) -> Vec<Rect> {
        let sheet = self.sheet(index);
        let extra = self.extras.sheet(sheet.sheet_id);
        if !extra.is_some_and(|e| e.fixed_arrays) {
            return Vec::new();
        }
        let cells = sheet.sheet_data.cells();
        let blocks = cells.filter_map(|(row, col, cell)| match &*cell {
            Cell::ArrayFormula {
                r: (cols, rows),
                kind: ArrayKind::Cse,
                ..
            } if *cols > 1 || *rows > 1 => Some(Rect {
                r1: row,
                c1: col,
                r2: row + rows - 1,
                c2: col + cols - 1,
            }),
            _ => None,
        });
        blocks.collect()
    }

    /// Fails if a change to these cells would break an array formula apart.
    pub(super) fn check_arrays(&self, index: usize, rect: &Rect) -> Result<(), String> {
        let arrays = self.fixed_arrays(index);
        if arrays.iter().any(|a| a.meets(rect) && !rect.encloses(a)) {
            return Err("these cells are part of an array formula".to_owned());
        }
        Ok(())
    }

    /// Fails if a line put in between or taken out would break an array formula apart.
    pub(super) fn check_arrays_across(
        &self,
        index: usize,
        shift: refs::Shift,
    ) -> Result<(), String> {
        for array in self.fixed_arrays(index) {
            let moved = shift.rect(array);
            if moved.is_some_and(|m| m.count() != array.count()) {
                return Err("this would change part of an array formula".to_owned());
            }
        }
        Ok(())
    }

    /// The top left cell of the merged block a cell is hidden in, if it is.
    pub(super) fn covered_by(&self, index: usize, row: i32, col: i32) -> Option<Spot> {
        let merged = self.sheet(index).merged_cell_containing(row, col)?;
        let anchor = (merged.row, merged.column);
        (anchor != (row, col)).then_some(anchor)
    }

    pub(super) fn is_visible(sheet: &Worksheet) -> bool {
        sheet.state == SheetState::Visible
    }
}

/// A formula cell that is still to be calculated.
pub(super) fn formula_cell(f: i32, spills: bool, s: i32) -> Cell {
    if spills {
        Cell::ArrayFormula {
            f,
            s,
            r: (1, 1),
            kind: ArrayKind::Dynamic,
            v: FormulaValue::Unevaluated,
        }
    } else {
        Cell::CellFormula {
            f,
            s,
            v: FormulaValue::Unevaluated,
        }
    }
}

/// Fails if a formula is longer or nests deeper than the file format allows, or needs another file.
fn check_formula(formula: &str) -> Result<(), String> {
    if formula.chars().count() > MAX_FORMULA {
        return Err("this formula is too long".to_owned());
    }
    if nesting(formula) > MAX_NESTING {
        return Err("this formula nests too deep".to_owned());
    }
    if refs::find_refs(formula).iter().any(|r| r.foreign) {
        return Err(
            "formulas cannot read other workbooks, or several sheets with one reference".to_owned(),
        );
    }
    Ok(())
}

/// How deep the brackets of a formula nest, and how many signs stand in a row.
pub(super) fn nesting(formula: &str) -> usize {
    let mut quote = None;
    let (mut depth, mut deepest) = (0usize, 0);
    let mut signs = 0usize;
    for c in formula.chars() {
        if let Some(q) = quote {
            if c == q {
                quote = None;
            }
            continue;
        }
        signs = match c {
            '-' | '+' | '@' => signs + 1,
            ' ' => signs,
            _ => 0,
        };
        match c {
            '"' | '\'' => quote = Some(c),
            '(' | '{' => depth += 1,
            ')' | '}' => depth = depth.saturating_sub(1),
            _ => {}
        }
        deepest = deepest.max(depth).max(signs);
    }
    deepest
}

/// Whether a part of a formula could not be read.
pub(super) fn has_mistake(node: &Node) -> bool {
    any_node(node, &|n| matches!(n, Node::ParseErrorKind { .. }))
}

/// The name of a sheet a formula reads that is not there.
fn missing_sheet(node: &Node) -> Option<String> {
    let found = std::cell::RefCell::new(None);
    any_node(node, &|n| {
        let (Node::WrongReferenceKind { sheet_name, .. } | Node::WrongRangeKind { sheet_name, .. }) =
            n
        else {
            return false;
        };
        found.borrow_mut().clone_from(sheet_name);
        sheet_name.is_some()
    });
    found.into_inner()
}

/// Whether a formula or a part of it satisfies `test`.
pub(super) fn any_node(node: &Node, test: &dyn Fn(&Node) -> bool) -> bool {
    let any = |n: &Node| any_node(n, test);
    test(node)
        || match node {
            Node::OpRangeKind { left, right }
            | Node::OpConcatenateKind { left, right }
            | Node::OpSumKind { left, right, .. }
            | Node::OpProductKind { left, right, .. }
            | Node::OpPowerKind { left, right }
            | Node::CompareKind { left, right, .. } => any(left) || any(right),
            Node::FunctionKind { args, .. } | Node::NamedFunctionKind { args, .. } => {
                args.iter().any(any)
            }
            Node::LambdaDefKind { body, .. } => any(body),
            Node::LambdaCallKind { lambda, args } => any(lambda) || args.iter().any(any),
            Node::ImplicitIntersection { child, .. } | Node::SpillRangeOperator { child } => {
                any(child)
            }
            Node::UnaryKind { right, .. } => any(right),
            _ => false,
        }
}

/// The last row and column of a sheet that hold a cell.
fn used_of(sheet: &Worksheet) -> (i32, i32) {
    let rows = sheet.sheet_data.rows();
    let mut last = 0;
    for &row in &rows {
        let beyond = sheet
            .sheet_data
            .cells_in_row_between(row, last + 1, LAST_COL);
        if let Some((col, _)) = beyond.last() {
            last = col;
        }
    }
    (rows.last().copied().unwrap_or(0), last)
}

/// The looks cells take from their row or column.
pub(super) struct Inherited {
    rows: HashMap<i32, i32>,
    cols: Vec<(i32, i32, i32)>,
}

impl Inherited {
    pub(super) fn of(sheet: &Worksheet) -> Self {
        let rows = sheet.rows.iter().filter(|r| r.custom_format);
        let cols = sheet.cols.iter();
        Self {
            rows: rows.map(|r| (r.r, r.s)).collect(),
            cols: cols
                .filter_map(|c| Some((c.min, c.max, c.style?)))
                .collect(),
        }
    }

    pub(super) fn look(&self, row: i32, col: i32) -> i32 {
        self.row(row).unwrap_or_else(|| self.col(col))
    }

    /// The look of a row, if it has one of its own.
    pub(super) fn row(&self, row: i32) -> Option<i32> {
        self.rows.get(&row).copied()
    }

    pub(super) fn col(&self, col: i32) -> i32 {
        let mut cols = self.cols.iter();
        cols.find(|(min, max, _)| (*min..=*max).contains(&col))
            .map_or(0, |(_, _, s)| *s)
    }
}

/// What IronCalc needs to know of a table, if its part makes sense.
pub(super) fn table_of(doc: &Element, sheet: &str) -> Option<Table> {
    let number = |e: &Element, name: &str| e.attr(name).and_then(|v| v.parse::<u32>().ok());
    let reference = doc.attr("ref")?;
    let rect = refs::parse_range(reference)?;
    if rect.r2 > LAST_ROW || rect.count() < 1 {
        return None;
    }
    let name = doc.attr("displayName").or_else(|| doc.attr("name"))?;
    let columns = doc.find("tableColumns")?.elements();
    let columns: Vec<TableColumn> = columns
        .map(|c| TableColumn {
            id: number(c, "id").unwrap_or(0),
            name: tables::shown_column(c.attr("name").unwrap_or_default()),
            ..TableColumn::default()
        })
        .collect();
    if to_i32(columns.len()) != rect.cols() {
        return None;
    }
    Some(Table {
        name: name.to_owned(),
        display_name: name.to_owned(),
        sheet_name: sheet.to_owned(),
        reference: format!(
            "{}:{}",
            Rect::cell(rect.r1, rect.c1).to_a1(),
            Rect::cell(rect.r2, rect.c2).to_a1()
        ),
        totals_row_count: number(doc, "totalsRowCount").unwrap_or(0).min(1),
        header_row_count: number(doc, "headerRowCount").unwrap_or(1).min(1),
        header_row_dxf_id: None,
        data_dxf_id: None,
        totals_row_dxf_id: None,
        columns,
        style_info: ironcalc_base::types::TableStyleInfo::default(),
        has_filters: false,
    })
}
