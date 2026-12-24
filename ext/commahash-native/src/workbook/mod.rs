//! Spreadsheet workbooks: opening and saving .xlsx files, calculating, editing with undo, charts and
//! PDF. IronCalc calculates; everything a file holds beyond that is kept by the modules here.

mod chart;
mod clip;
mod engine;
mod extras;
mod functions;
mod heights;
mod input;
mod open;
mod ops;
mod package;
mod pdf;
mod refs;
mod rows;
mod save;
mod style;
mod tables;
#[cfg(test)]
mod tests;
mod value;
mod view;
mod xml;

use std::borrow::Cow;
use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use ironcalc_base::types::{Cell, Color, Link};
use nsh_core::prelude::*;

use chart::{Chart, Sizes};
use clip::Part;
use engine::{Engine, to_i32, to_usize};
use heights::Heights;
use open::Original;
use ops::{Query, rect_of};
pub(crate) use pdf::measure_text as helvetica_width;
use refs::{Axis, LAST_COL, LAST_ROW, Rect, Shift};
use style::StyleChange;
use value::Value;
use view::Viewer;

pub use chart::NativeChartKind;
pub use view::{
    NativeBorderLine, NativeBorderStyle, NativeCellAlign, NativeCellBorders,
    NativeCellVerticalAlign,
};

/// The largest file that is opened, in bytes.
const MAX_FILE: u64 = 1 << 30;
/// The most cells one window has.
const MAX_WINDOW: u32 = 200_000;
/// The most matches a search returns, unless asked for fewer.
const MAX_MATCHES: u32 = 10_000;

/// A block of cells, from its first to its last row and column. Whole columns end at row 1048575,
/// whole rows at column 16383.
#[derive(Debug, Clone, Copy, PartialEq, Eq, JsObject)]
pub struct NativeCellRange {
    /// First row, counted from zero.
    pub row_start: u32,
    /// First column, counted from zero.
    pub col_start: u32,
    /// Last row; it is part of the block.
    pub row_end: u32,
    /// Last column; it is part of the block.
    pub col_end: u32,
}

/// A sheet of a workbook, in the order of the tabs.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct NativeWorkbookSheet {
    /// Stays the same when the sheet is renamed or moved.
    pub id: u32,
    /// The name on its tab.
    pub name: String,
    /// The color of its tab as `#RRGGBB`.
    pub color: Option<String>,
    /// Whether its tab is hidden.
    pub hidden: bool,
    /// Rows from the first to the last one in use.
    pub used_rows: u32,
    /// Columns from the first to the last one in use.
    pub used_cols: u32,
    /// Rows at the top that do not scroll.
    pub frozen_rows: u32,
    /// Columns on the left that do not scroll.
    pub frozen_cols: u32,
    /// Whether the lines between the cells are drawn.
    pub show_grid: bool,
}

/// How a cell looks when it is not a plain text in the usual font. What is left out is as usual.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct NativeCellLook {
    /// Row in the sheet, counted from zero.
    pub row: u32,
    /// Column in the sheet, counted from zero.
    pub col: u32,
    /// The side the text is on, worked out from the value if nobody chose one.
    pub align: NativeCellAlign,
    /// Whether the value is a number or a date.
    pub numeric: bool,
    /// Whether the value is an error such as `#DIV/0!`.
    pub error: bool,
    /// Heavy letters.
    pub bold: Option<bool>,
    /// Slanted letters.
    pub italic: Option<bool>,
    /// A line under the text.
    pub underline: Option<bool>,
    /// A line through the text.
    pub strike: Option<bool>,
    /// Text color as `#RRGGBB`.
    pub color: Option<String>,
    /// Background as `#RRGGBB`.
    pub background: Option<String>,
    /// Whether the text is at the top or in the middle. At the bottom if left out.
    pub vertical: Option<NativeCellVerticalAlign>,
    /// Whether long text goes on in the next line.
    pub wrap: Option<bool>,
    /// Size in points, if it is not that of the workbook.
    pub font_size: Option<u32>,
    /// Name of the font, if it is not that of the workbook.
    pub font_name: Option<String>,
    /// The lines around the cell.
    pub borders: Option<NativeCellBorders>,
    /// Whether the cell has a link.
    pub link: Option<bool>,
    /// Whether the cell has a comment.
    pub comment: Option<bool>,
}

/// The cells of a part of a sheet.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct NativeSheetWindow {
    /// The texts of the cells as they are shown, row by row.
    pub texts: Vec<Vec<String>>,
    /// The cells that do not look plain.
    pub looks: Vec<NativeCellLook>,
}

/// What a cell holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, PropEnum)]
pub enum NativeCellKind {
    /// Nothing.
    #[default]
    Empty,
    /// Text.
    Text,
    /// A number, a date or a time.
    Number,
    /// TRUE or FALSE.
    Boolean,
    /// An error such as `#DIV/0!`.
    Error,
}

/// Everything about one cell.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct NativeCell {
    /// The text to edit: the formula with its `=`, or the value as somebody would type it.
    pub input: String,
    /// The text the cell shows.
    pub text: String,
    /// What the value is.
    pub kind: NativeCellKind,
    /// Whether the value is calculated.
    pub formula: bool,
    /// For errors, what is wrong in a plain sentence.
    pub error: Option<String>,
    /// The number format, such as `#,##0.00`.
    pub number_format: String,
    /// Heavy letters.
    pub bold: bool,
    /// Slanted letters.
    pub italic: bool,
    /// A line under the text.
    pub underline: bool,
    /// A line through the text.
    pub strike: bool,
    /// Whether long text goes on in the next line.
    pub wrap: bool,
    /// The side the text is on.
    pub align: NativeCellAlign,
    /// Where the text is between top and bottom.
    pub vertical: NativeCellVerticalAlign,
    /// Text color as `#RRGGBB`, if it is not the usual one.
    pub color: Option<String>,
    /// Background as `#RRGGBB`.
    pub background: Option<String>,
    /// Name of the font.
    pub font_name: String,
    /// Size of the font in points.
    pub font_size: u32,
    /// The lines around the cell.
    pub borders: Option<NativeCellBorders>,
    /// Address the cell links to; one inside the workbook starts with `#`.
    pub link: Option<String>,
    /// The comment on the cell.
    pub comment: Option<String>,
    /// The merged block the cell belongs to.
    pub merged: Option<NativeCellRange>,
}

/// Something typed in a cell.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct NativeCellInput {
    /// Row, counted from zero.
    pub row: u32,
    /// Column, counted from zero.
    pub col: u32,
    /// The text as typed: a formula with `=`, a number, a date, a percentage or any text.
    pub input: String,
}

/// Rows or columns next to each other with the same size.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct NativeSizeSpan {
    /// The first one, counted from zero.
    pub first: u32,
    /// The last one; it is part of the span.
    pub last: u32,
    /// Width or height in pixels. Hidden ones have zero.
    pub size: f64,
}

/// The widths of the columns or the heights of the rows of a sheet, in pixels.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct NativeSizes {
    /// The size of all that are not in `spans`.
    pub usual: f64,
    /// Those with another size, in order.
    pub spans: Vec<NativeSizeSpan>,
}

/// Numbers about a selection for the status bar.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct NativeRangeSummary {
    /// Cells that are not empty.
    pub count: u32,
    /// Cells with a number.
    pub numbers: u32,
    /// The numbers added up.
    pub sum: f64,
    /// Their average, if there are any.
    pub average: Option<f64>,
    /// The smallest one.
    pub min: Option<f64>,
    /// The largest one.
    pub max: Option<f64>,
}

/// Where and how to search.
#[derive(Debug, Clone, PartialEq, Default, JsObject)]
pub struct NativeFindOptions {
    /// The id of the only sheet to search. All visible sheets if left out.
    pub sheet: Option<u32>,
    /// Whether capital letters matter.
    pub match_case: Option<bool>,
    /// Whether the whole cell has to be the text.
    pub whole_cell: Option<bool>,
    /// The most matches to return.
    pub limit: Option<u32>,
}

/// A cell a search found.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct NativeCellMatch {
    /// The id of its sheet.
    pub sheet: u32,
    /// Row, counted from zero.
    pub row: u32,
    /// Column, counted from zero.
    pub col: u32,
    /// The text the cell shows.
    pub text: String,
}

/// What a search found, sheet by sheet and row by row.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct NativeFindResult {
    /// The cells with the text.
    pub matches: Vec<NativeCellMatch>,
    /// Whether there are more than were returned.
    pub more: bool,
}

/// What replacing text everywhere did.
#[derive(Debug, Clone, Copy, PartialEq, Eq, JsObject)]
pub struct NativeReplaceResult {
    /// Cells that changed.
    pub changed: u32,
    /// Cells that have the text and stay as they are, as their formula would no longer work.
    pub skipped: u32,
}

/// Cells of a sheet.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct NativeSheetRange {
    /// The id of the sheet.
    pub sheet: u32,
    /// The cells.
    pub range: NativeCellRange,
}

/// A function formulas can use.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct NativeFormulaFunction {
    /// Its name, such as `SUMIF`.
    pub name: String,
    /// Its arguments, such as `range, criterion, [sum_range]`. Those in brackets can be left out.
    pub arguments: String,
    /// What it does, for the common ones; otherwise empty.
    pub purpose: String,
}

/// Cells a formula names.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct NativeFormulaReference {
    /// Where the reference starts in the formula, as an index into the string.
    pub start: u32,
    /// Where it ends, not included.
    pub end: u32,
    /// The id of the sheet the cells are on.
    pub sheet: u32,
    /// The cells.
    pub range: NativeCellRange,
}

/// A name somebody gave to cells or to a formula.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct NativeDefinedName {
    /// The name.
    pub name: String,
    /// What it stands for, such as `Data!$A$1:$B$9`.
    pub formula: String,
    /// The id of the only sheet that knows it, or nothing if all do.
    pub sheet: Option<u32>,
}

/// A chart on a sheet.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct NativeChart {
    /// Tells it from the other charts of the workbook.
    pub id: u32,
    /// How it draws its numbers.
    pub kind: NativeChartKind,
    /// The title above it, or an empty text.
    pub title: String,
    /// The cells it shows, with their sheet, such as `Data!A1:C9`.
    pub range: String,
    /// Whether the first row or column of the cells names the series.
    pub has_header: bool,
    /// Whether the series are on top of each other.
    pub stacked: bool,
    /// Row of its top left corner, counted from zero.
    pub row: u32,
    /// Column of its top left corner, counted from zero.
    pub col: u32,
    /// Distance of the corner from the left side of that column, in pixels.
    pub offset_x: f64,
    /// Distance of the corner from the top of that row, in pixels.
    pub offset_y: f64,
    /// Width in pixels.
    pub width: f64,
    /// Height in pixels.
    pub height: f64,
}

/// What to set of a chart. What is left out stays, or is chosen for a new chart.
#[derive(Debug, Clone, PartialEq, Default, JsObject)]
pub struct NativeChartChange {
    /// How it draws its numbers.
    pub kind: Option<NativeChartKind>,
    /// The title above it. An empty text removes it.
    pub title: Option<String>,
    /// The cells to show, such as `A1:C9` or `Data!A1:C9`.
    pub range: Option<String>,
    /// Whether the first row or column of the cells names the series.
    pub has_header: Option<bool>,
    /// Whether every row is a series, instead of every column.
    pub by_rows: Option<bool>,
    /// Whether the series are on top of each other.
    pub stacked: Option<bool>,
    /// Row of its top left corner, counted from zero.
    pub row: Option<u32>,
    /// Column of its top left corner, counted from zero.
    pub col: Option<u32>,
    /// Distance of the corner from the left side of that column, in pixels.
    pub offset_x: Option<f64>,
    /// Distance of the corner from the top of that row, in pixels.
    pub offset_y: Option<f64>,
    /// Width in pixels.
    pub width: Option<f64>,
    /// Height in pixels.
    pub height: Option<f64>,
}

/// One line, set of bars or set of points of a chart.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct NativeChartSeries {
    /// Its name for the legend.
    pub name: String,
    /// Its numbers. Cells without one are `null`.
    pub values: Vec<Option<f64>>,
    /// For scatter charts, the horizontal positions.
    pub across: Option<Vec<Option<f64>>>,
}

/// What a chart shows.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct NativeChartData {
    /// The names under the bars or points.
    pub categories: Vec<String>,
    /// The series.
    pub series: Vec<NativeChartSeries>,
}

/// How to print a sheet. The paper is A4.
#[derive(Debug, Clone, PartialEq, Default, JsObject)]
pub struct NativePrintOptions {
    /// Whether the long side of the paper is at the top.
    pub landscape: Option<bool>,
    /// Whether all columns are made to fit on one page. They are if left out.
    pub fit_width: Option<bool>,
    /// The empty space around the page in millimetres; 15 if left out.
    pub margin_mm: Option<f64>,
    /// Whether the lines between the cells are printed.
    pub show_grid: Option<bool>,
}

/// What came of printing a sheet.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct NativePrintResult {
    /// Pages in the file.
    pub pages: u32,
    /// Size of the file in bytes.
    pub bytes: u64,
    /// Characters the fonts of the PDF do not have, such as Chinese ones; they became `?`.
    pub missing_characters: u32,
}

/// What a paste takes from the copied cells.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, PropEnum)]
pub enum NativePasteMode {
    /// Formulas, values and looks.
    #[default]
    All,
    /// Values only; formulas become their results.
    Values,
    /// Looks only.
    Looks,
}

fn row_of(row: u32) -> Result<i32, String> {
    let row = i32::try_from(row).unwrap_or(i32::MAX);
    if row >= LAST_ROW {
        return Err("this row is outside the sheet".to_owned());
    }
    Ok(row + 1)
}

fn col_of(col: u32) -> Result<i32, String> {
    let col = i32::try_from(col).unwrap_or(i32::MAX);
    if col >= LAST_COL {
        return Err("this column is outside the sheet".to_owned());
    }
    Ok(col + 1)
}

fn to_u32(number: i32) -> u32 {
    u32::try_from(number).unwrap_or(0)
}

fn count_of(number: usize) -> u32 {
    u32::try_from(number).unwrap_or(u32::MAX)
}

impl NativeCellRange {
    fn rect(self) -> Result<Rect, String> {
        let rows = (row_of(self.row_start)?, row_of(self.row_end)?);
        let cols = (col_of(self.col_start)?, col_of(self.col_end)?);
        Ok(Rect {
            r1: rows.0.min(rows.1),
            c1: cols.0.min(cols.1),
            r2: rows.0.max(rows.1),
            c2: cols.0.max(cols.1),
        })
    }

    fn from_rect(rect: Rect) -> Self {
        Self {
            row_start: to_u32(rect.r1 - 1),
            col_start: to_u32(rect.c1 - 1),
            row_end: to_u32(rect.r2 - 1),
            col_end: to_u32(rect.c2 - 1),
        }
    }
}

fn has_extension(path: &str, extension: &str) -> bool {
    let found = Path::new(path).extension();
    found.is_some_and(|e| e.eq_ignore_ascii_case(extension))
}

/// The name of a file without its folder and extension.
fn stem_of(path: &str) -> String {
    let stem = Path::new(path).file_stem();
    stem.map_or_else(String::new, |s| s.to_string_lossy().into_owned())
}

/// A sentence as an answer to somebody: it starts with a capital and ends with a period.
fn sentence(problem: String) -> String {
    let mut chars = problem.chars();
    let Some(first) = chars.next() else {
        return problem;
    };
    let end = if problem.ends_with(['.', '!', '?']) {
        ""
    } else {
        "."
    };
    format!("{}{}{end}", first.to_uppercase(), chars.as_str())
}

/// A spreadsheet workbook: sheets with cells, formulas, looks and charts. Rows and columns are
/// counted from zero, and a sheet is named by its `id`. Every method that changes something is one
/// step for `undo` and calculates all formulas again; if it fails, nothing has changed.
#[class]
pub struct Workbook {
    engine: Engine,
    original: Arc<Original>,
    path: Option<String>,
}

/// The text of a workbook, a line for each row with something in it. Search reads files with it.
pub(crate) fn text_of_file(path: &str) -> Result<String, String> {
    Ok(rows::to_text(&Workbook::open(path.to_owned())?.engine))
}

impl Workbook {
    fn started(engine: Engine, original: Original, path: Option<String>) -> Self {
        Self {
            engine,
            original: Arc::new(original),
            path,
        }
    }

    fn open(path: String) -> Result<Self, String> {
        let fail = |e: std::io::Error| match e.kind() {
            std::io::ErrorKind::NotFound => "the file is not there any more".to_owned(),
            std::io::ErrorKind::PermissionDenied => "the file cannot be read".to_owned(),
            _ => format!("the file could not be read: {e}"),
        };
        let size = std::fs::metadata(&path).map_err(fail)?.len();
        if size > MAX_FILE {
            return Err("this file is too large".to_owned());
        }
        let bytes = std::fs::read(&path).map_err(fail)?;
        let (engine, original) = with_room(move || open::open(&bytes))?;
        Ok(Self::started(engine, original, Some(path)))
    }

    /// Changes a sheet as one step. `rect` is what undoing it shows.
    fn edit<R>(
        &mut self,
        sheet: u32,
        rect: Rect,
        work: impl FnOnce(&mut Engine, usize) -> Result<R, String>,
    ) -> Result<R, String> {
        let index = self.engine.index_of(sheet).map_err(sentence)?;
        self.engine
            .change(|engine| {
                engine.focus = Some((sheet, rect));
                work(engine, index)
            })
            .map_err(sentence)
    }

    /// Changes cells of a sheet as one step that takes the heights of their rows along.
    fn edit_and_fit<R>(
        &mut self,
        sheet: u32,
        rect: Rect,
        work: impl FnOnce(&mut Engine, usize) -> Result<R, String>,
    ) -> Result<R, String> {
        self.edit(sheet, rect, |e, index| {
            let before = e.content_heights(index, rect);
            let done = work(e, index)?;
            e.fit_rows(index, rect, &before);
            Ok(done)
        })
    }

    fn index(&self, sheet: u32) -> Result<usize, String> {
        self.engine.index_of(sheet).map_err(sentence)
    }

    fn place(&self) -> Option<NativeSheetRange> {
        let (sheet, rect) = self.engine.focus?;
        self.engine.index_of(sheet).ok()?;
        Some(NativeSheetRange {
            sheet,
            range: NativeCellRange::from_rect(rect),
        })
    }

    fn sizes(&self, sheet: u32, axis: Axis) -> Result<NativeSizes, String> {
        let index = self.index(sheet)?;
        let sizes = Sizes::of(&self.engine, index, axis);
        let usual = sizes.default();
        let mut spans: Vec<NativeSizeSpan> = Vec::new();
        for &(first, last, size) in sizes.spans() {
            if (size - usual).abs() < 0.01 {
                continue;
            }
            match spans.last_mut() {
                Some(span) if span.last + 2 == to_u32(first) && span.size == size => {
                    span.last = to_u32(last - 1);
                }
                _ => spans.push(NativeSizeSpan {
                    first: to_u32(first - 1),
                    last: to_u32(last - 1),
                    size,
                }),
            }
        }
        Ok(NativeSizes { usual, spans })
    }

    fn shift(
        &mut self,
        sheet: u32,
        axis: Axis,
        at: u32,
        count: u32,
        insert: bool,
    ) -> Result<(), String> {
        let (at, last) = match axis {
            Axis::Row => (row_of(at)?, LAST_ROW),
            Axis::Col => (col_of(at)?, LAST_COL),
        };
        let count = i32::try_from(count).unwrap_or(i32::MAX);
        if count == 0 {
            return Ok(());
        }
        let count = count.min(last - at + 1);
        let lines = at..=at + count - 1;
        let rect = match axis {
            Axis::Row => Rect {
                r1: *lines.start(),
                r2: *lines.end(),
                c1: 1,
                c2: LAST_COL,
            },
            Axis::Col => Rect {
                c1: *lines.start(),
                c2: *lines.end(),
                r1: 1,
                r2: LAST_ROW,
            },
        };
        let shift = Shift {
            axis,
            at,
            count,
            insert,
        };
        self.edit(sheet, rect, |e, index| e.shift(index, shift))
    }

    fn chart_at(&self, id: u32) -> Result<usize, String> {
        let mut charts = self.engine.extras.charts.iter();
        charts
            .position(|c| c.id == id)
            .ok_or_else(|| "This chart is no longer in the workbook.".to_owned())
    }

    /// The cells a chart is asked to show, and the sheet they are on.
    fn chart_cells(engine: &Engine, own: usize, text: &str) -> Result<(usize, Rect), String> {
        let tokens = refs::find_refs(text.trim().trim_start_matches('='));
        let [token] = &tokens[..] else {
            return Err("name the cells of the chart like A1:C9".to_owned());
        };
        let rect = token.rect().filter(|_| !token.foreign);
        let rect =
            rect.ok_or_else(|| "the chart can only show cells of this workbook".to_owned())?;
        let index = match &token.sheet {
            Some(name) => engine
                .index_by_name(name)
                .ok_or_else(|| format!("there is no sheet named \"{name}\""))?,
            None => own,
        };
        Ok((index, rect))
    }

    /// Draws a chart anew from its cells.
    fn compose(
        engine: &Engine,
        chart: &mut Chart,
        (index, rect): (usize, Rect),
        by_rows: Option<bool>,
    ) -> Result<(), String> {
        let used = engine.clip(engine.id(index), rect).unwrap_or(rect);
        let by_rows = by_rows.unwrap_or(used.cols() > used.rows());
        let name = refs::quote_sheet(&engine.sheet(index).name);
        chart.range = format!("{name}!{}", rect.to_a1());
        chart.series = chart::series_of(engine, index, rect, chart.has_header, by_rows, chart.kind);
        chart.source = None;
        if chart.series.is_empty() {
            return Err("there is nothing in these cells to draw".to_owned());
        }
        Ok(())
    }

    fn place_chart(chart: &mut Chart, change: &NativeChartChange) -> Result<(), String> {
        let side = |given: Option<f64>, old: f64| match given {
            Some(px) if px.is_finite() => px.clamp(16.0, 10_000.0),
            _ => old,
        };
        let offset = |given: Option<f64>, old: f64| match given {
            Some(px) if px.is_finite() => px.clamp(0.0, 10_000.0),
            _ => old,
        };
        if let Some(row) = change.row {
            chart.at.0 = row_of(row)?;
        }
        if let Some(col) = change.col {
            chart.at.1 = col_of(col)?;
        }
        chart.offset = (
            offset(change.offset_x, chart.offset.0),
            offset(change.offset_y, chart.offset.1),
        );
        chart.size = (
            side(change.width, chart.size.0),
            side(change.height, chart.size.1),
        );
        Ok(())
    }

    /// The comment on a cell.
    fn comment(&self, sheet: u32, rect: Rect) -> Option<String> {
        let extra = self.engine.extras.sheet(sheet)?;
        let name = rect.to_a1();
        let here = |e: &&xml::Element| e.attr("ref") == Some(&name);
        // In a conversation the old comment only says that the program is too old to show it.
        if let Some(threads) = &extra.threads {
            let texts = threads.root.elements().filter(here);
            let texts = texts.filter_map(|c| Some(c.find("text")?.text()));
            let texts: Vec<String> = texts.collect();
            if !texts.is_empty() {
                return Some(texts.join("\n"));
            }
        }
        let list = extra.comments.as_ref()?.root.find("commentList")?;
        let comment = list.elements().find(here)?;
        let mut text = String::new();
        for part in comment.find("text")?.elements() {
            match part.local() {
                "t" => text.push_str(&part.text()),
                "r" => text.push_str(&part.find("t").map(xml::Element::text).unwrap_or_default()),
                _ => {}
            }
        }
        Some(text)
    }

    fn query(text: &str, options: &NativeFindOptions) -> Result<Query, String> {
        if text.is_empty() {
            return Err("There is no text to search for.".to_owned());
        }
        Ok(Query::new(
            text,
            options.match_case.unwrap_or(false),
            options.whole_cell.unwrap_or(false),
        ))
    }
}

/// Runs work on a thread with room for formulas nested as deep as files are allowed to nest them.
fn with_room<R: Send>(work: impl FnOnce() -> Result<R, String> + Send) -> Result<R, String> {
    let ran = std::thread::scope(|scope| {
        std::thread::Builder::new()
            .stack_size(64 << 20)
            .spawn_scoped(scope, work)
            .map(std::thread::ScopedJoinHandle::join)
    });
    match ran {
        Ok(Ok(result)) => result,
        Ok(Err(_)) => Err("the workbook could not be read".to_owned()),
        Err(e) => Err(format!("there is not enough memory: {e}")),
    }
}

#[class]
impl Workbook {
    // --- Files ------------------------------------------------------------------------------

    /// A new workbook with one empty sheet.
    pub async fn create_async() -> Result<Self, String> {
        blocking(|| Ok(Self::started(Engine::blank()?, Original::blank()?, None)))
            .await
            .map_err(|e| format!("The workbook could not be made: {e}"))?
            .map_err(sentence)
    }

    /// Opens an .xlsx or .xlsm file. Fails with a sentence to show if it is damaged, protected with a
    /// password or in another format.
    pub async fn from_file_async(path: String) -> Result<Self, String> {
        blocking(move || Self::open(path))
            .await
            .map_err(|e| format!("The workbook could not be opened: {e}"))?
            .map_err(sentence)
    }

    /// A workbook with one sheet that holds these rows. Numbers and dates become values; codes such
    /// as `007` and texts that start with `=` stay text.
    pub async fn from_rows_async(
        rows: Vec<Vec<String>>,
        name: Option<String>,
        day_first: Option<bool>,
    ) -> Result<Self, String> {
        blocking(move || {
            let lines = rows.iter().map(|row| row.iter().map(String::as_str));
            let name = name.unwrap_or_default();
            let engine = rows::from_rows(&name, lines, day_first.unwrap_or(false))?;
            Ok(Self::started(engine, Original::blank()?, None))
        })
        .await
        .map_err(|e| format!("The workbook could not be made: {e}"))?
        .map_err(sentence)
    }

    /// A workbook with one sheet that holds the rows of a CSV or TSV file.
    pub async fn from_csv_file_async(
        path: String,
        day_first: Option<bool>,
    ) -> Result<Self, String> {
        blocking(move || {
            let name = stem_of(&path);
            let csv = crate::csv::CsvSheet::from_file(path)?;
            let data = csv.data_ref();
            let cols = data.columns_slice().len();
            let titles = data.headers_slice();
            let rows = (0..=data.row_count_usize()).map(|row| {
                (0..cols).map(move |col| match row {
                    0 => titles.get(col).map_or("", String::as_str),
                    _ => data.cell_str(row - 1, col),
                })
            });
            let engine = rows::from_rows(&name, rows, day_first.unwrap_or(false))?;
            Ok(Self::started(engine, Original::blank()?, None))
        })
        .await
        .map_err(|e| format!("The file could not be opened: {e}"))?
        .map_err(sentence)
    }

    /// Saves the workbook as .xlsx or .xlsm and returns the size of the file. `active` is the id of
    /// the sheet to show when it is opened again. The old file stays until the new one is complete.
    pub async fn save_to_file_async(
        this: Instance<Self>,
        path: String,
        active: Option<u32>,
    ) -> Result<u64, String> {
        let macros = has_extension(&path, "xlsm");
        if !macros && !has_extension(&path, "xlsx") {
            return Err("A workbook is saved as .xlsx or .xlsm.".to_owned());
        }
        let (state, original) = this.with(|w| (w.engine.snapshot(), Arc::clone(&w.original)));
        blocking(move || {
            let bytes = with_room(move || {
                let engine = state.into_engine(false)?;
                save::write(&engine, &original, macros, active)
            })?;
            crate::export::write_bytes_to_file(&path, &bytes)
        })
        .await
        .map_err(|e| format!("The workbook could not be saved: {e}"))?
        .map_err(sentence)
    }

    /// Saves the values of one sheet as CSV, or with tabs if the name ends with .tsv, and returns the
    /// size of the file.
    pub async fn save_csv_async(
        this: Instance<Self>,
        path: String,
        sheet: u32,
    ) -> Result<u64, String> {
        let state = this.with(|w| w.index(sheet).map(|index| (w.engine.snapshot(), index)));
        let (state, index) = state?;
        blocking(move || {
            let engine = state.into_engine(false)?;
            let delimiter = if has_extension(&path, "tsv") {
                b'\t'
            } else {
                b','
            };
            let text = rows::to_csv(&engine, index, delimiter);
            crate::export::write_bytes_to_file(&path, text.as_bytes())
        })
        .await
        .map_err(|e| format!("The file could not be saved: {e}"))?
        .map_err(sentence)
    }

    /// Prints one sheet to a PDF file.
    pub async fn export_pdf_to_file_async(
        this: Instance<Self>,
        path: String,
        sheet: u32,
        options: Option<NativePrintOptions>,
    ) -> Result<NativePrintResult, String> {
        let state = this.with(|w| w.index(sheet).map(|index| (w.engine.snapshot(), index)));
        let (state, index) = state?;
        let options = options.unwrap_or_default();
        blocking(move || {
            let setup = pdf::Setup {
                landscape: options.landscape.unwrap_or(false),
                fit_width: options.fit_width.unwrap_or(true),
                margin_mm: options.margin_mm.unwrap_or(15.0),
                grid: options.show_grid.unwrap_or(false),
            };
            let printed = with_room(move || {
                let engine = state.into_engine(true)?;
                pdf::print(&engine, index, &setup)
            })?;
            let bytes = crate::export::write_bytes_to_file(&path, &printed.bytes)?;
            Ok(NativePrintResult {
                pages: count_of(printed.pages),
                bytes,
                missing_characters: count_of(printed.missing),
            })
        })
        .await
        .map_err(|e| format!("The PDF could not be made: {e}"))?
        .map_err(sentence)
    }

    /// What saving to `path` would drop, as plain names such as "macros". `path` is the opened file
    /// if left out. Empty if everything is kept.
    pub fn losses(&self, path: Option<String>) -> Vec<String> {
        let path = path.or_else(|| self.path.clone()).unwrap_or_default();
        let macros = has_extension(&path, "xlsm");
        let losses = save::losses(&self.engine, &self.original, macros);
        losses.into_iter().map(str::to_owned).collect()
    }

    /// What the opened file has that is not shown here but is kept when it is saved, as plain names
    /// such as "pictures".
    pub fn unseen(&self) -> Vec<String> {
        let mut unseen = self.original.unseen.clone();
        let sheets = self.engine.sheets().iter();
        let idle = sheets
            .filter_map(|s| self.engine.extras.sheet(s.sheet_id))
            .any(|e| !e.idle.is_empty());
        if idle {
            unseen.insert("formulas that cannot be calculated here and keep their last value");
        }
        unseen.into_iter().map(str::to_owned).collect()
    }

    // --- Sheets -----------------------------------------------------------------------------

    /// The sheets in the order of their tabs.
    pub fn sheets(&self) -> Vec<NativeWorkbookSheet> {
        let theme = &self.engine.model.workbook.theme;
        let sheets = self.engine.sheets().iter().map(|sheet| {
            let used = self.engine.used(sheet.sheet_id);
            NativeWorkbookSheet {
                id: sheet.sheet_id,
                name: sheet.name.clone(),
                color: Some(sheet.color.to_rgb(theme)).filter(|c| !c.is_empty()),
                hidden: !Engine::is_visible(sheet),
                used_rows: to_u32(used.0),
                used_cols: to_u32(used.1),
                frozen_rows: to_u32(sheet.frozen_rows),
                frozen_cols: to_u32(sheet.frozen_columns),
                show_grid: sheet.show_grid_lines,
            }
        });
        sheets.collect()
    }

    /// Adds an empty sheet and returns its id. It goes to the end, or to the position `at`.
    pub fn add_sheet(&mut self, name: Option<String>, at: Option<u32>) -> Result<u32, String> {
        let at = at.and_then(|at| usize::try_from(at).ok());
        self.engine
            .change(|e| {
                let id = e.add_sheet(name.as_deref(), at)?;
                e.focus = Some((id, Rect::cell(1, 1)));
                Ok(id)
            })
            .map_err(sentence)
    }

    /// Renames a sheet. Formulas that name it follow.
    pub fn rename_sheet(&mut self, sheet: u32, name: String) -> Result<(), String> {
        let name = name.trim().to_owned();
        self.edit(sheet, Rect::cell(1, 1), |e, index| {
            e.rename_sheet(index, &name)
        })
    }

    /// Deletes a sheet. The last visible one stays.
    pub fn delete_sheet(&mut self, sheet: u32) -> Result<(), String> {
        self.edit(sheet, Rect::cell(1, 1), |e, index| e.delete_sheet(index))
    }

    /// Copies a sheet to the place after it and returns the id of the copy.
    pub fn duplicate_sheet(&mut self, sheet: u32) -> Result<u32, String> {
        self.edit(sheet, Rect::cell(1, 1), |e, index| e.duplicate_sheet(index))
    }

    /// Moves a sheet to another position among the tabs, counted from zero.
    pub fn move_sheet(&mut self, sheet: u32, to: u32) -> Result<(), String> {
        let to = usize::try_from(to).unwrap_or(usize::MAX);
        self.edit(sheet, Rect::cell(1, 1), |e, index| {
            let to = to.min(e.sheets().len() - 1);
            if to != index {
                e.move_sheet(index, to);
            }
            Ok(())
        })
    }

    /// Colors the tab of a sheet with a color like `#1F4E79`, or takes the color away.
    pub fn set_sheet_color(&mut self, sheet: u32, color: Option<String>) -> Result<(), String> {
        let color = match color.filter(|c| !c.is_empty()) {
            Some(color) => Color::from_rgb(&color)
                .map_err(|_| format!("\"{color}\" is not a color like #1F4E79."))?,
            None => Color::None,
        };
        self.edit(sheet, Rect::cell(1, 1), |e, index| {
            e.set_sheet_color(index, color);
            Ok(())
        })
    }

    /// Hides a sheet or shows it again. One always stays visible.
    pub fn set_sheet_hidden(&mut self, sheet: u32, hidden: bool) -> Result<(), String> {
        self.edit(sheet, Rect::cell(1, 1), |e, index| {
            e.set_hidden(index, hidden)
        })
    }

    /// Draws the lines between the cells of a sheet, or not.
    pub fn set_show_grid(&mut self, sheet: u32, show: bool) -> Result<(), String> {
        self.edit(sheet, Rect::cell(1, 1), |e, index| {
            e.keep_shell(index, false);
            e.sheet_mut(index).show_grid_lines = show;
            Ok(())
        })
    }

    /// Keeps the first rows and columns in place while the others scroll. Zero lets them scroll.
    pub fn freeze(&mut self, sheet: u32, rows: u32, cols: u32) -> Result<(), String> {
        let line = |n: u32, last: i32| i32::try_from(n).unwrap_or(last).min(last - 1);
        let (rows, cols) = (line(rows, LAST_ROW), line(cols, LAST_COL));
        self.edit(sheet, Rect::cell(rows + 1, cols + 1), |e, index| {
            e.freeze(index, rows, cols);
            Ok(())
        })
    }

    // --- Cells ------------------------------------------------------------------------------

    /// The font of cells nobody gave another one.
    #[getter]
    pub fn font_name(&self) -> String {
        self.engine.style(0).font.name
    }

    /// The size of that font in points.
    #[getter]
    pub fn font_size(&self) -> u32 {
        to_u32(self.engine.style(0).font.sz)
    }

    /// The cells of a part of a sheet: their texts, and the looks of those that are not plain.
    pub fn window(
        &self,
        sheet: u32,
        row_start: u32,
        row_count: u32,
        col_start: u32,
        col_count: u32,
    ) -> Result<NativeSheetWindow, String> {
        let index = self.index(sheet)?;
        let first = (row_of(row_start)?, col_of(col_start)?);
        let rows = row_count.min(to_u32(LAST_ROW) - row_start);
        let cols = col_count.min(to_u32(LAST_COL) - col_start);
        if u64::from(rows) * u64::from(cols) > u64::from(MAX_WINDOW) {
            return Err("This part of the sheet is too large to show at once.".to_owned());
        }
        let mut window = NativeSheetWindow {
            texts: Vec::with_capacity(to_usize(to_i32(rows as usize))),
            looks: Vec::new(),
        };
        if rows == 0 || cols == 0 {
            return Ok(window);
        }
        let area = Rect {
            r1: first.0,
            c1: first.1,
            r2: first.0 + i32::try_from(rows).unwrap_or(1) - 1,
            c2: first.1 + i32::try_from(cols).unwrap_or(1) - 1,
        };
        let comments = self
            .engine
            .extras
            .sheet(sheet)
            .and_then(|e| e.comments.as_ref());
        let comments = comments.and_then(|c| c.root.find("commentList"));
        let comments: Vec<Rect> = comments.map_or_else(Vec::new, |list| {
            let cells = list.elements().filter_map(|c| c.attr("ref"));
            let cells = cells.filter_map(refs::parse_range);
            cells.filter(|c| c.meets(&area)).collect()
        });
        let source = self.engine.sheet(index);
        let mut viewer = Viewer::of(&self.engine, index);
        let plain = viewer.plain();
        let empty = viewer.shows_empty_cells();
        for row in area.r1..=area.r2 {
            let mut texts = vec![String::new(); cols as usize];
            let mut cells = source
                .sheet_data
                .cells_in_row_between(row, area.c1, area.c2)
                .peekable();
            for (at, slot) in texts.iter_mut().enumerate() {
                let col = area.c1 + to_i32(at);
                let cell = cells.next_if(|(c, _)| *c == col).map(|(_, cell)| cell);
                let link = !source.links.is_empty() && source.links.contains_key(&(row, col));
                let comment = comments.iter().any(|c| c.contains(row, col));
                if cell.is_none() && !empty && !link && !comment {
                    continue;
                }
                let shown = viewer.show(row, col, cell.as_deref());
                let look = &shown.look;
                let differs = shown.numeric || shown.error || link || comment || **look != *plain;
                if differs {
                    let on = |flag: bool| flag.then_some(true);
                    window.looks.push(NativeCellLook {
                        row: to_u32(row - 1),
                        col: to_u32(col - 1),
                        align: shown.align,
                        numeric: shown.numeric,
                        error: shown.error,
                        bold: on(look.bold),
                        italic: on(look.italic),
                        underline: on(look.underline),
                        strike: on(look.strike),
                        color: shown.color.or_else(|| look.color.clone()),
                        background: look.background.clone(),
                        vertical: Some(look.vertical)
                            .filter(|v| *v != NativeCellVerticalAlign::Bottom),
                        wrap: on(look.wrap),
                        font_size: (look.font_size != plain.font_size)
                            .then(|| to_u32(look.font_size)),
                        font_name: (look.font_name != plain.font_name)
                            .then(|| look.font_name.clone()),
                        borders: look.borders.clone(),
                        link: on(link),
                        comment: on(comment),
                    });
                }
                *slot = shown.text;
            }
            window.texts.push(texts);
        }
        Ok(window)
    }

    /// Everything about one cell, for the formula bar and the toolbar.
    pub fn cell(&self, sheet: u32, row: u32, col: u32) -> Result<NativeCell, String> {
        let index = self.index(sheet)?;
        let (row, col) = (row_of(row)?, col_of(col)?);
        let source = self.engine.sheet(index);
        let cell = self.engine.cell(index, row, col);
        let shown = Viewer::of(&self.engine, index).show(row, col, cell.as_ref());
        let strings = &self.engine.model.workbook.shared_strings;
        let value = cell
            .as_ref()
            .map_or(Value::Empty, |c| value::value_of(c, strings));
        let formula = self.engine.formula_text(index, row, col).is_some();
        let look = shown.look;
        Ok(NativeCell {
            input: self.engine.input_of(index, row, col),
            text: shown.text,
            kind: match value {
                Value::Empty => NativeCellKind::Empty,
                Value::Text(_) => NativeCellKind::Text,
                Value::Number(_) => NativeCellKind::Number,
                Value::Bool(_) => NativeCellKind::Boolean,
                Value::Error(_) => NativeCellKind::Error,
            },
            formula,
            error: match &value {
                Value::Error(error) => Some(value::explain(error).to_owned()),
                _ => None,
            },
            number_format: look.format.clone(),
            bold: look.bold,
            italic: look.italic,
            underline: look.underline,
            strike: look.strike,
            wrap: look.wrap,
            align: shown.align,
            vertical: look.vertical,
            color: look.color.clone(),
            background: look.background.clone(),
            font_name: look.font_name.clone(),
            font_size: to_u32(look.font_size),
            borders: look.borders.clone(),
            link: source.links.get(&(row, col)).map(|link| match link {
                Link::External { target, .. } => target.clone(),
                Link::Internal { location, .. } => format!("#{location}"),
            }),
            comment: self.comment(sheet, Rect::cell(row, col)),
            merged: source
                .merged_cell_containing(row, col)
                .map(|m| NativeCellRange::from_rect(rect_of(m))),
        })
    }

    /// Enters text in a cell as if it was typed: a formula with `=`, a number, a percentage, an
    /// amount of money, a date, a time or any text. A `'` in front keeps it text.
    pub fn set_cell(
        &mut self,
        sheet: u32,
        row: u32,
        col: u32,
        input: String,
    ) -> Result<(), String> {
        let (row, col) = (row_of(row)?, col_of(col)?);
        self.edit_and_fit(sheet, Rect::cell(row, col), |e, index| {
            e.enter(index, &[(row, col, &input)])
        })
    }

    /// Enters text in many cells as one step.
    pub fn set_cells(&mut self, sheet: u32, cells: Vec<NativeCellInput>) -> Result<(), String> {
        let mut list = Vec::with_capacity(cells.len());
        let mut area: Option<Rect> = None;
        for cell in &cells {
            let (row, col) = (row_of(cell.row)?, col_of(cell.col)?);
            let rect = Rect::cell(row, col);
            area = Some(area.map_or(rect, |a| a.union(&rect)));
            list.push((row, col, cell.input.as_str()));
        }
        let Some(area) = area else {
            return Ok(());
        };
        self.edit_and_fit(sheet, area, |e, index| e.enter(index, &list))
    }

    /// Enters text typed for the cell `row`, `col` in every cell of a range as one step. A formula
    /// reads in each as if it was copied there.
    pub fn set_range(
        &mut self,
        sheet: u32,
        range: NativeCellRange,
        row: u32,
        col: u32,
        input: String,
    ) -> Result<(), String> {
        let rect = range.rect()?;
        let from = (row_of(row)?, col_of(col)?);
        self.edit_and_fit(sheet, rect, |e, index| {
            e.enter_all(index, rect, from, &input)
        })
    }

    /// Empties cells and keeps their looks.
    pub fn clear_range(&mut self, sheet: u32, range: NativeCellRange) -> Result<(), String> {
        let rect = range.rect()?;
        self.edit_and_fit(sheet, rect, |e, index| e.clear_contents(index, rect))
    }

    /// Makes cells look plain and keeps what is in them.
    pub fn clear_formats(&mut self, sheet: u32, range: NativeCellRange) -> Result<(), String> {
        let rect = range.rect()?;
        self.edit_and_fit(sheet, rect, |e, index| e.clear_formats(index, rect))
    }

    /// Links a cell to a web or mail address, or to cells of this workbook with `#Data!A1`. Nothing
    /// takes the link away.
    pub fn set_link(
        &mut self,
        sheet: u32,
        row: u32,
        col: u32,
        target: Option<String>,
    ) -> Result<(), String> {
        let (row, col) = (row_of(row)?, col_of(col)?);
        let target = target.filter(|t| !t.trim().is_empty());
        self.edit(sheet, Rect::cell(row, col), |e, index| {
            e.set_link(index, (row, col), target.as_deref().map(str::trim));
            Ok(())
        })
    }

    /// Whether `1/2/2026` is the first of February when it is typed. It is the second of January
    /// otherwise.
    #[getter]
    pub fn day_first(&self) -> bool {
        self.engine.day_first
    }

    /// Sets how dates are typed.
    #[setter]
    pub fn set_day_first(&mut self, day_first: bool) {
        self.engine.day_first = day_first;
    }

    // --- Rows and columns -------------------------------------------------------------------

    /// Puts empty rows in before the row `at`. Formulas, charts and merged cells follow.
    pub fn insert_rows(&mut self, sheet: u32, at: u32, count: u32) -> Result<(), String> {
        self.shift(sheet, Axis::Row, at, count, true)
    }

    /// Deletes rows.
    pub fn delete_rows(&mut self, sheet: u32, at: u32, count: u32) -> Result<(), String> {
        self.shift(sheet, Axis::Row, at, count, false)
    }

    /// Puts empty columns in before the column `at`.
    pub fn insert_columns(&mut self, sheet: u32, at: u32, count: u32) -> Result<(), String> {
        self.shift(sheet, Axis::Col, at, count, true)
    }

    /// Deletes columns.
    pub fn delete_columns(&mut self, sheet: u32, at: u32, count: u32) -> Result<(), String> {
        self.shift(sheet, Axis::Col, at, count, false)
    }

    /// The widths of the columns.
    pub fn column_widths(&self, sheet: u32) -> Result<NativeSizes, String> {
        self.sizes(sheet, Axis::Col)
    }

    /// The heights of the rows.
    pub fn row_heights(&self, sheet: u32) -> Result<NativeSizes, String> {
        self.sizes(sheet, Axis::Row)
    }

    /// Sets the width in pixels of the columns from `first` to `last`. Zero hides them, nothing
    /// gives them the usual width again.
    pub fn set_column_width(
        &mut self,
        sheet: u32,
        first: u32,
        last: u32,
        width: Option<f64>,
    ) -> Result<(), String> {
        let (first, last) = (col_of(first.min(last))?, col_of(first.max(last))?);
        let width = width
            .filter(|w| w.is_finite())
            .map(|w| w.clamp(0.0, 1785.0));
        let rect = Rect {
            r1: 1,
            c1: first,
            r2: LAST_ROW,
            c2: last,
        };
        self.edit(sheet, rect, |e, index| {
            e.set_widths(index, first, last, width);
            Ok(())
        })
    }

    /// Sets the height in pixels of the rows from `first` to `last`. Zero hides them, nothing gives
    /// them the height of what is in them again.
    pub fn set_row_height(
        &mut self,
        sheet: u32,
        first: u32,
        last: u32,
        height: Option<f64>,
    ) -> Result<(), String> {
        let (first, last) = (row_of(first.min(last))?, row_of(first.max(last))?);
        if last - first >= 100_000 {
            return Err("Select fewer rows to change their height.".to_owned());
        }
        let height = height
            .filter(|h| h.is_finite())
            .map(|h| h.clamp(0.0, 546.0));
        let rect = Rect {
            r1: first,
            c1: 1,
            r2: last,
            c2: LAST_COL,
        };
        self.edit(sheet, rect, |e, index| {
            e.set_heights(index, (first..=last).map(|row| (row, height)));
            if height.is_none() {
                e.fit_rows(index, rect, &Heights::new());
            }
            Ok(())
        })
    }

    /// Makes the columns from `first` to `last` as wide as what is in them.
    pub fn fit_columns(&mut self, sheet: u32, first: u32, last: u32) -> Result<(), String> {
        let (first, last) = (col_of(first.min(last))?, col_of(first.max(last))?);
        let index = self.index(sheet)?;
        let rect = Rect {
            r1: 1,
            c1: first,
            r2: LAST_ROW,
            c2: last,
        };
        let mut widths: std::collections::BTreeMap<i32, f64> = std::collections::BTreeMap::new();
        if let Some(area) = self.engine.clip(sheet, rect) {
            let source = self.engine.sheet(index);
            let mut viewer = Viewer::of(&self.engine, index);
            // More rows than this take long and seldom change anything.
            for row in area.r1..=area.r2.min(area.r1 + 20_000) {
                for (col, cell) in source
                    .sheet_data
                    .cells_in_row_between(row, area.c1, area.c2)
                {
                    let merged = source.merged_cell_containing(row, col);
                    if matches!(&*cell, Cell::EmptyCell { .. }) || merged.is_some() {
                        continue;
                    }
                    let shown = viewer.show(row, col, Some(&cell));
                    let size = f64::from(shown.look.font_size) * 96.0 / 72.0;
                    let lines = shown.text.split('\n');
                    let wide = lines.map(|l| pdf::measure_text(l, shown.look.bold, size));
                    let wide = wide.fold(0.0, f64::max) + 12.0;
                    let width = widths.entry(col).or_default();
                    *width = width.max(wide.ceil());
                }
            }
        }
        self.edit(sheet, rect, |e, index| {
            for (col, width) in widths {
                e.set_widths(index, col, col, Some(width.clamp(24.0, 800.0)));
            }
            Ok(())
        })
    }

    /// The merged blocks of a sheet.
    pub fn merged(&self, sheet: u32) -> Result<Vec<NativeCellRange>, String> {
        let merged = &self.engine.sheet(self.index(sheet)?).merged_cells;
        let ranges = merged
            .iter()
            .map(|m| NativeCellRange::from_rect(rect_of(m)));
        Ok(ranges.collect())
    }

    /// Joins cells into one that holds the first content in its middle. Returns how many others were
    /// dropped.
    pub fn merge(&mut self, sheet: u32, range: NativeCellRange) -> Result<u32, String> {
        let rect = range.rect()?;
        let center = StyleChange::parse("alignment.horizontal", "center").map_err(sentence)?;
        self.edit(sheet, rect, |e, index| {
            let dropped = e.merge(index, rect)?;
            e.set_style(index, rect, &center)?;
            Ok(dropped)
        })
    }

    /// Splits the merged blocks a range touches.
    pub fn unmerge(&mut self, sheet: u32, range: NativeCellRange) -> Result<(), String> {
        let rect = range.rect()?;
        self.edit(sheet, rect, |e, index| {
            e.unmerge(index, rect);
            Ok(())
        })
    }

    // --- Looks ------------------------------------------------------------------------------

    /// Sets one property of the look of cells. Paths and values:
    /// `font.b`, `font.i`, `font.u`, `font.strike`, `alignment.wrapText`: `true` or `false`;
    /// `font.name`: a name; `font.size`: points;
    /// `font.color`, `fill.color`: `#RRGGBB`, or an empty text for none;
    /// `alignment.horizontal`: `general`, `left`, `center` or `right`;
    /// `alignment.vertical`: `top`, `center` or `bottom`;
    /// `numFmt`: `general`, `number`, `integer`, `currency`, `eur`, `gbp`, `percent`, `date`,
    /// `isoDate`, `time`, `dateTime`, `scientific`, `text`, or a format like `0.000`;
    /// `border.all`, `border.outer`, `border.top`, `border.right`, `border.bottom`, `border.left`:
    /// `none`, or `thin` or `medium` with a color, as in `thin #1F4E79`.
    pub fn set_style(
        &mut self,
        sheet: u32,
        range: NativeCellRange,
        path: String,
        value: String,
    ) -> Result<(), String> {
        let rect = range.rect()?;
        let change = StyleChange::parse(&path, &value).map_err(sentence)?;
        // What a text needs more or less room with.
        if ["font.size", "font.b", "font.name", "alignment.wrapText"].contains(&path.as_str()) {
            return self.edit_and_fit(sheet, rect, |e, index| e.set_style(index, rect, &change));
        }
        self.edit(sheet, rect, |e, index| e.set_style(index, rect, &change))
    }

    /// Turns `font.b`, `font.i`, `font.u`, `font.strike` or `alignment.wrapText` on, or off if the
    /// first cell has it. Returns whether it is on now.
    pub fn toggle_style(
        &mut self,
        sheet: u32,
        range: NativeCellRange,
        path: String,
    ) -> Result<bool, String> {
        let rect = range.rect()?;
        let index = self.index(sheet)?;
        let style = self.engine.style(self.engine.look(index, rect.r1, rect.c1));
        let on = match path.as_str() {
            "font.b" => style.font.b,
            "font.i" => style.font.i,
            "font.u" => style.font.u,
            "font.strike" => style.font.strike,
            "alignment.wrapText" => style.alignment.is_some_and(|a| a.wrap_text),
            _ => return Err(format!("\"{path}\" cannot be turned on and off.")),
        };
        self.set_style(sheet, range, path, (!on).to_string())?;
        Ok(!on)
    }

    // --- Copying, filling and sorting -------------------------------------------------------

    /// Copies cells and returns them as text with tabs, for the clipboard of the system. The formulas
    /// and looks are remembered; `paste` uses them if it gets the same text. With `cut` the first
    /// paste moves the cells, and formulas that name them follow.
    pub fn copy(
        &self,
        sheet: u32,
        range: NativeCellRange,
        cut: Option<bool>,
    ) -> Result<String, String> {
        let index = self.index(sheet)?;
        let rect = range.rect()?;
        self.engine
            .copy(index, rect, cut.unwrap_or(false))
            .map_err(sentence)
    }

    /// Pastes the text of the clipboard at the first cell of `target`, repeated if it fits several
    /// times, and returns the cells that were filled.
    pub fn paste(
        &mut self,
        sheet: u32,
        target: NativeCellRange,
        text: String,
        mode: Option<NativePasteMode>,
    ) -> Result<NativeCellRange, String> {
        let rect = target.rect()?;
        let part = match mode.unwrap_or_default() {
            NativePasteMode::All => Part::All,
            NativePasteMode::Values => Part::Values,
            NativePasteMode::Looks => Part::Looks,
        };
        let filled = self.edit(sheet, rect, |e, index| {
            let filled = e.paste(index, rect, &text, part)?;
            e.fit_rows(index, filled, &Heights::new());
            e.focus = Some((sheet, filled));
            Ok(filled)
        })?;
        Ok(NativeCellRange::from_rect(filled))
    }

    /// Copies the first row of a range down over the others; a single row takes the row above it.
    pub fn fill_down(&mut self, sheet: u32, range: NativeCellRange) -> Result<(), String> {
        let rect = range.rect()?;
        self.edit(sheet, rect, |e, index| {
            e.fill_from_edge(index, rect, Axis::Row)
        })
    }

    /// Copies the first column of a range over the others; a single column takes the one before it.
    pub fn fill_right(&mut self, sheet: u32, range: NativeCellRange) -> Result<(), String> {
        let rect = range.rect()?;
        self.edit(sheet, rect, |e, index| {
            e.fill_from_edge(index, rect, Axis::Col)
        })
    }

    /// Continues the cells of `source` over `target`, which contains them, as dragging the corner of
    /// a selection does. Numbers, dates, names of months and texts like `Item 1` go on counting;
    /// with `copy` they repeat.
    pub fn fill(
        &mut self,
        sheet: u32,
        source: NativeCellRange,
        target: NativeCellRange,
        copy: Option<bool>,
    ) -> Result<(), String> {
        let (source, target) = (source.rect()?, target.rect()?);
        self.edit(sheet, target, |e, index| {
            e.fill(index, source, target, copy.unwrap_or(false))
        })
    }

    /// Sorts the rows of a range by the column `col` of the sheet. The first row stays if it is a
    /// header.
    pub fn sort_range(
        &mut self,
        sheet: u32,
        range: NativeCellRange,
        col: u32,
        ascending: bool,
        has_header: bool,
    ) -> Result<(), String> {
        let rect = range.rect()?;
        let col = col_of(col)?;
        self.edit(sheet, rect, |e, index| {
            e.sort(index, rect, col, ascending, has_header)
        })
    }

    // --- Searching --------------------------------------------------------------------------

    /// Where a line that the search of all files found is: a line is a row with something in it, counted from 1
    /// through the sheets that show. The range is one cell, that has the text if it can.
    pub fn place_of_line(&self, line: u32, text: String) -> Option<NativeSheetRange> {
        let line = usize::try_from(line).ok()?;
        let (index, row, col) = rows::place_of_line(&self.engine, line, &text)?;
        let rect = Rect {
            r1: row,
            r2: row,
            c1: col,
            c2: col,
        };
        Some(NativeSheetRange {
            sheet: self.engine.id(index),
            range: NativeCellRange::from_rect(rect),
        })
    }

    /// Finds text in what cells show and in what was typed in them.
    pub fn find(
        &self,
        query: String,
        options: Option<NativeFindOptions>,
    ) -> Result<NativeFindResult, String> {
        let options = options.unwrap_or_default();
        let wanted = Self::query(&query, &options)?;
        let limit = options.limit.unwrap_or(1000).min(MAX_MATCHES);
        let limit = usize::try_from(limit).unwrap_or(0);
        let only = options.sheet.map(|id| self.index(id)).transpose()?;
        let mut result = NativeFindResult {
            matches: Vec::new(),
            more: false,
        };
        let strings = &self.engine.model.workbook.shared_strings;
        for (index, sheet) in self.engine.sheets().iter().enumerate() {
            let wanted_here = match only {
                Some(only) => only == index,
                None => Engine::is_visible(sheet),
            };
            if !wanted_here {
                continue;
            }
            let engine = &self.engine;
            let cells: Vec<_> = sheet.sheet_data.cells().collect();
            let search = |cells: &[(i32, i32, Cow<'_, Cell>)]| {
                let mut formats = HashMap::new();
                let mut found = Vec::new();
                for (row, col, cell) in cells {
                    let value = value::value_of(cell, strings);
                    let text = match value {
                        Value::Empty => continue,
                        Value::Text(text) if wanted.is_in(text) => text.to_owned(),
                        _ => {
                            let look = cell.get_style();
                            let format = formats
                                .entry(look)
                                .or_insert_with(|| engine.style(look).num_fmt);
                            let is_text = matches!(value, Value::Text(_));
                            let text = value::show(&value, format);
                            let typed = || {
                                if cell.get_formula().is_some() {
                                    engine.input_of(index, *row, *col)
                                } else if is_text {
                                    String::new()
                                } else {
                                    value::typed_text(&value, format, false, engine.day_first)
                                }
                            };
                            if (is_text || !wanted.is_in(&text)) && !wanted.is_in(&typed()) {
                                continue;
                            }
                            text
                        }
                    };
                    found.push((*row, *col, text));
                }
                found
            };
            // Making the text of a number takes a while, so large sheets are searched in parts.
            let threads = std::thread::available_parallelism().map_or(1, usize::from);
            let part = cells.len().div_ceil(threads.min(8)).max(20_000);
            let parts: Result<Vec<_>, _> = std::thread::scope(|scope| {
                let parts = cells.chunks(part).map(|part| scope.spawn(|| search(part)));
                let parts: Vec<_> = parts.collect();
                parts.into_iter().map(|part| part.join()).collect()
            });
            let parts = parts.map_err(|_| "The sheet could not be searched.".to_owned())?;
            let mut found: Vec<(i32, i32, String)> = parts.into_iter().flatten().collect();
            found.sort_by_key(|(row, col, _)| (*row, *col));
            for (row, col, text) in found {
                if result.matches.len() >= limit {
                    result.more = true;
                    return Ok(result);
                }
                result.matches.push(NativeCellMatch {
                    sheet: sheet.sheet_id,
                    row: to_u32(row - 1),
                    col: to_u32(col - 1),
                    text,
                });
            }
        }
        Ok(result)
    }

    /// Replaces text in what was typed in one cell. Returns whether the cell had it.
    pub fn replace(
        &mut self,
        sheet: u32,
        row: u32,
        col: u32,
        query: String,
        replacement: String,
        options: Option<NativeFindOptions>,
    ) -> Result<bool, String> {
        let wanted = Self::query(&query, &options.unwrap_or_default())?;
        let (row, col) = (row_of(row)?, col_of(col)?);
        self.edit(sheet, Rect::cell(row, col), |e, index| {
            e.replace_in(index, (row, col), &wanted, &replacement)
        })
    }

    /// Replaces text in all cells, in formulas too, as one step.
    pub fn replace_all(
        &mut self,
        query: String,
        replacement: String,
        options: Option<NativeFindOptions>,
    ) -> Result<NativeReplaceResult, String> {
        let options = options.unwrap_or_default();
        let wanted = Self::query(&query, &options)?;
        let only = options.sheet.map(|id| self.index(id)).transpose()?;
        self.engine
            .change(|e| {
                let (changed, skipped) = e.replace_all(only, &wanted, &replacement);
                Ok(NativeReplaceResult { changed, skipped })
            })
            .map_err(sentence)
    }

    // --- History ----------------------------------------------------------------------------

    /// Changes with every change, also with `undo` and `redo`.
    #[getter]
    pub fn revision(&self) -> u32 {
        self.engine.revision
    }

    /// Whether there is something to undo.
    #[getter]
    pub fn can_undo(&self) -> bool {
        self.engine.can_undo()
    }

    /// Whether there is something to redo.
    #[getter]
    pub fn can_redo(&self) -> bool {
        self.engine.can_redo()
    }

    /// Takes the last change back and returns the cells it was about, to show them. Nothing is
    /// returned if they are gone, as the cells of a new sheet are, or if all sheets had changed.
    pub fn undo(&mut self) -> Result<Option<NativeSheetRange>, String> {
        let done = self.engine.undo().map_err(sentence)?;
        Ok(self.place().filter(|_| done))
    }

    /// Makes the last undone change again and returns the cells it is about.
    pub fn redo(&mut self) -> Result<Option<NativeSheetRange>, String> {
        let done = self.engine.redo().map_err(sentence)?;
        Ok(self.place().filter(|_| done))
    }

    // --- Numbers and formulas ---------------------------------------------------------------

    /// Counts and adds up the cells of a range, for the status bar.
    pub fn summary(
        &self,
        sheet: u32,
        range: NativeCellRange,
    ) -> Result<NativeRangeSummary, String> {
        let index = self.index(sheet)?;
        let mut summary = NativeRangeSummary {
            count: 0,
            numbers: 0,
            sum: 0.0,
            average: None,
            min: None,
            max: None,
        };
        let Some(area) = self.engine.clip(sheet, range.rect()?) else {
            return Ok(summary);
        };
        let data = &self.engine.sheet(index).sheet_data;
        let strings = &self.engine.model.workbook.shared_strings;
        for row in area.r1..=area.r2 {
            for (_, cell) in data.cells_in_row_between(row, area.c1, area.c2) {
                match value::value_of(&cell, strings) {
                    Value::Empty | Value::Text("") => {}
                    Value::Number(number) => {
                        summary.count += 1;
                        summary.numbers += 1;
                        summary.sum += number;
                        summary.min = Some(summary.min.map_or(number, |m| m.min(number)));
                        summary.max = Some(summary.max.map_or(number, |m| m.max(number)));
                    }
                    _ => summary.count += 1,
                }
            }
        }
        if summary.numbers > 0 {
            summary.average = Some(value::rounded(summary.sum / f64::from(summary.numbers)));
        }
        summary.sum = value::rounded(summary.sum);
        Ok(summary)
    }

    /// The functions formulas can use, in alphabetical order.
    pub fn formula_help() -> Vec<NativeFormulaFunction> {
        let functions = functions::all().into_iter();
        let functions = functions.map(|f| NativeFormulaFunction {
            name: f.name.to_owned(),
            arguments: f.arguments.to_owned(),
            purpose: f.purpose.to_owned(),
        });
        functions.collect()
    }

    /// The cells a formula names, for coloring them while it is typed in the cell at `row` and
    /// `col`.
    pub fn references(
        &self,
        sheet: u32,
        row: u32,
        col: u32,
        formula: String,
    ) -> Result<Vec<NativeFormulaReference>, String> {
        let index = self.index(sheet)?;
        if !formula.starts_with('=') {
            return Ok(Vec::new());
        }
        let position = |byte: usize| count_of(refs::utf16_position(&formula, byte));
        let mut found = Vec::new();
        for token in refs::find_refs(&formula) {
            let rect = token.rect().filter(|_| !token.foreign);
            found.push((token.start, token.end, token.sheet, rect));
        }
        let host = refs::Host {
            sheet: &self.engine.sheet(index).name,
            row: row_of(row)?,
            col: col_of(col)?,
        };
        let tables = &self.engine.model.workbook.tables;
        for (token, (name, rect)) in tables::cells_of(&formula, tables, host) {
            found.push((token.start, token.end, Some(name), Some(rect)));
        }
        found.sort_by_key(|(start, ..)| *start);
        let references = found.into_iter().filter_map(|(start, end, name, rect)| {
            let id = match &name {
                Some(name) => self.engine.id(self.engine.index_by_name(name)?),
                None => sheet,
            };
            Some(NativeFormulaReference {
                start: position(start),
                end: position(end),
                sheet: id,
                range: NativeCellRange::from_rect(rect?),
            })
        });
        Ok(references.collect())
    }

    /// The names formulas can use for cells.
    pub fn names(&self) -> Vec<NativeDefinedName> {
        let names = self.engine.extras.names.iter();
        let names = names.filter(|n| !n.name.starts_with('_'));
        let names = names.map(|n| NativeDefinedName {
            name: n.name.clone(),
            formula: n.formula.clone(),
            sheet: n.sheet,
        });
        names.collect()
    }

    // --- Charts -----------------------------------------------------------------------------

    /// The charts on a sheet, the last one on top.
    pub fn charts(&self, sheet: u32) -> Result<Vec<NativeChart>, String> {
        self.index(sheet)?;
        let charts = self.engine.extras.charts.iter();
        let charts = charts.filter(|c| c.sheet == sheet).map(|c| NativeChart {
            id: c.id,
            kind: c.kind,
            title: c.title.clone(),
            range: c.range.clone(),
            has_header: c.has_header,
            stacked: c.stacked,
            row: to_u32(c.at.0 - 1),
            col: to_u32(c.at.1 - 1),
            offset_x: c.offset.0,
            offset_y: c.offset.1,
            width: c.size.0,
            height: c.size.1,
        });
        Ok(charts.collect())
    }

    /// Adds a chart of the cells in `chart.range` and returns its id.
    pub fn add_chart(&mut self, sheet: u32, chart: NativeChartChange) -> Result<u32, String> {
        self.edit(sheet, Rect::cell(1, 1), |e, index| {
            let range = chart
                .range
                .as_deref()
                .ok_or_else(|| "name the cells of the chart like A1:C9".to_owned())?;
            let cells = Self::chart_cells(e, index, range)?;
            let mut new = Chart {
                id: e.free_chart_id(),
                sheet,
                kind: chart.kind.unwrap_or_default(),
                stacked: chart.stacked.unwrap_or(false),
                title: chart.title.clone().unwrap_or_default(),
                series: Vec::new(),
                range: String::new(),
                has_header: chart.has_header.unwrap_or(true),
                at: (cells.1.r1, (cells.1.c2 + 2).min(LAST_COL)),
                offset: (0.0, 0.0),
                size: (480.0, 288.0),
                source: None,
            };
            Self::place_chart(&mut new, &chart)?;
            Self::compose(e, &mut new, cells, chart.by_rows)?;
            e.focus = Some((sheet, Rect::cell(new.at.0, new.at.1)));
            let id = new.id;
            Arc::make_mut(&mut e.extras.charts).push(Arc::new(new));
            Ok(id)
        })
    }

    /// Changes a chart. Another kind, range or header draws it anew, in the usual colors; everything
    /// else keeps the look it has in the file.
    pub fn update_chart(&mut self, id: u32, change: NativeChartChange) -> Result<(), String> {
        let at = self.chart_at(id)?;
        let old = Arc::clone(&self.engine.extras.charts[at]);
        self.edit(old.sheet, Rect::cell(old.at.0, old.at.1), |e, index| {
            let mut new = old.as_ref().clone();
            Self::place_chart(&mut new, &change)?;
            if let Some(title) = &change.title
                && *title != new.title
            {
                new.set_title(title);
            }
            new.stacked = change.stacked.unwrap_or(old.stacked);
            new.kind = change.kind.unwrap_or(old.kind);
            new.has_header = change.has_header.unwrap_or(old.has_header);
            let alone = |kind| matches!(kind, NativeChartKind::Pie | NativeChartKind::Scatter);
            let other_sort = new.kind != old.kind && (alone(new.kind) || alone(old.kind));
            let anew = change.range.as_ref().is_some_and(|r| *r != old.range)
                || new.has_header != old.has_header
                || change.by_rows.is_some()
                || other_sort;
            if anew {
                let range = change.range.as_deref().unwrap_or(&old.range);
                let cells = Self::chart_cells(e, index, range)?;
                let by_rows = change.by_rows.or_else(|| {
                    let same = change.range.is_none();
                    same.then(|| old.is_by_rows())
                });
                Self::compose(e, &mut new, cells, by_rows)?;
            } else if (new.kind, new.stacked) != (old.kind, old.stacked) {
                new.source = None;
            }
            if new != *old {
                Arc::make_mut(&mut e.extras.charts)[at] = Arc::new(new);
            }
            Ok(())
        })
    }

    /// Removes a chart.
    pub fn delete_chart(&mut self, id: u32) -> Result<(), String> {
        let at = self.chart_at(id)?;
        let chart = Arc::clone(&self.engine.extras.charts[at]);
        self.edit(chart.sheet, Rect::cell(chart.at.0, chart.at.1), |e, _| {
            Arc::make_mut(&mut e.extras.charts).remove(at);
            Ok(())
        })
    }

    /// The numbers and names a chart draws now.
    pub fn chart_data(&self, id: u32) -> Result<NativeChartData, String> {
        let chart = &self.engine.extras.charts[self.chart_at(id)?];
        let values = chart::values_of(&self.engine, chart);
        let scatter = chart.kind == NativeChartKind::Scatter;
        let series = values
            .series
            .into_iter()
            .map(|(name, values, across)| NativeChartSeries {
                name,
                values,
                across: Some(across).filter(|a| scatter && !a.is_empty()),
            });
        Ok(NativeChartData {
            categories: values.categories,
            series: series.collect(),
        })
    }
}
