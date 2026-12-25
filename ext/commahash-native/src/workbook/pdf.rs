//! A sheet as PDF pages: values as they are shown, with widths, colors, lines and alignment.

use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::rc::Rc;

use ironcalc_base::types::Cell;

use super::chart::{self, Sizes};
use super::chart_pdf;
use super::engine::{Engine, to_usize};
use super::ops::rect_of;
use super::refs::{self, Axis, Rect};
use super::view::{
    Look, NativeBorderLine, NativeBorderStyle, NativeCellAlign, NativeCellVerticalAlign, Shown,
    Viewer,
};

/// A4 in points.
const PAPER: (f64, f64) = (595.28, 841.89);
const MAX_PAGES: usize = 5000;
/// Points in a pixel.
const PX: f64 = 0.75;
/// Space between a line and the text next to it, in points.
const PAD: f64 = 2.25;

pub(super) struct Setup {
    pub(super) landscape: bool,
    /// Makes all columns fit on the width of one page.
    pub(super) fit_width: bool,
    pub(super) margin_mm: f64,
    pub(super) grid: bool,
}

pub(super) struct Printed {
    pub(super) bytes: Vec<u8>,
    /// Characters the fonts of the PDF do not have, printed as question marks.
    pub(super) missing: usize,
}

/// Prints one sheet.
pub(super) fn print(engine: &Engine, index: usize, setup: &Setup) -> Result<Printed, String> {
    let (width, height) = if setup.landscape {
        (PAPER.1, PAPER.0)
    } else {
        PAPER
    };
    let margin = if setup.margin_mm.is_finite() {
        setup.margin_mm.clamp(0.0, 80.0) * 72.0 / 25.4
    } else {
        36.0
    };
    let room = (width - 2.0 * margin, height - 2.0 * margin);
    let mut printer = Printer {
        engine,
        index,
        viewer: Viewer::of(engine, index),
        grid: setup.grid,
        left: margin,
        top: height - margin,
        scale: 1.0,
        begun: HashSet::new(),
        charts: Vec::new(),
        missing: 0,
    };
    let mut streams = Vec::new();
    for area in printer.areas() {
        printer.print_area(area, room, setup.fit_width, &mut streams)?;
    }
    if streams.is_empty() {
        streams.push(String::new());
    }
    Ok(Printed {
        bytes: crate::export::pdf_from_streams(&streams, (width, height)),
        missing: printer.missing,
    })
}

/// A row or column on a page.
#[derive(Debug, Clone)]
struct Line {
    at: i32,
    start: f64,
    size: f64,
}

/// Divides rows or columns into pages. `kept` is what has to stay whole from a line on.
fn pages_of(lines: &[Line], room: f64, offset: f64, kept: impl Fn(&Line) -> f64) -> Vec<Vec<Line>> {
    let mut pages: Vec<Vec<Line>> = Vec::new();
    let mut used = f64::MAX;
    for line in lines {
        let whole = Some(kept(line)).filter(|size| *size <= room);
        let size = whole.unwrap_or(0.0).max(line.size);
        if used + size > room + 0.01 && used > 0.0 || pages.is_empty() {
            pages.push(Vec::new());
            used = 0.0;
        }
        if let Some(page) = pages.last_mut() {
            page.push(Line {
                start: offset + used,
                ..line.clone()
            });
        }
        used += line.size;
    }
    pages
}

/// A chart among the cells that are printed, from the first of them on.
struct PlacedChart {
    /// Its place among the charts of the workbook.
    chart: usize,
    x: f64,
    y: f64,
    /// The row it starts in, and how far below the start of that it ends.
    row: i32,
    reach: f64,
}

struct Printer<'a> {
    engine: &'a Engine,
    index: usize,
    viewer: Viewer<'a>,
    grid: bool,
    left: f64,
    top: f64,
    scale: f64,
    /// The merged blocks whose text is on a page already.
    begun: HashSet<Rect>,
    /// The charts of the block of cells that is printed.
    charts: Vec<PlacedChart>,
    missing: usize,
}

/// A place on the page in points of the sheet, from its top left corner.
#[derive(Debug, Clone, Copy)]
struct Area {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

impl Printer<'_> {
    /// The cells to print: the print areas somebody chose, or everything in use.
    fn areas(&self) -> Vec<Rect> {
        let id = self.engine.id(self.index);
        let mut names = self.engine.extras.names.iter();
        let chosen = names
            .find(|n| n.name.eq_ignore_ascii_case("_xlnm.Print_Area") && n.sheet == Some(id))
            .map_or("", |n| n.formula.as_str());
        let chosen = refs::find_refs(chosen);
        let chosen = chosen.iter().filter_map(refs::RefToken::rect);
        let chosen: Vec<Rect> = chosen
            .filter_map(|rect| self.engine.clip(id, rect))
            .collect();
        if !chosen.is_empty() {
            return chosen;
        }
        let (rows, cols) = self.engine.used(id);
        let mut all = Rect {
            r1: 1,
            c1: 1,
            r2: rows.max(1),
            c2: cols.max(1),
        };
        // Charts often stand beside or below the cells in use.
        let down = Sizes::of(self.engine, self.index, Axis::Row);
        let across = Sizes::of(self.engine, self.index, Axis::Col);
        for chart in self.engine.extras.charts.iter().filter(|c| c.sheet == id) {
            let end = |sizes: &Sizes, at: i32, offset: f64, size: f64| {
                sizes.locate(sizes.start(at) + offset + size).0
            };
            all.r2 = all
                .r2
                .max(end(&down, chart.at.0, chart.offset.1, chart.size.1));
            all.c2 = all
                .c2
                .max(end(&across, chart.at.1, chart.offset.0, chart.size.0));
        }
        vec![all]
    }

    /// Where the charts that start in a block of cells are on it.
    fn place_charts(&mut self, rows: &[Line], columns: &[Line]) {
        let id = self.engine.id(self.index);
        let before = |lines: &[Line], at: i32| -> Option<f64> {
            let start = lines.iter().take_while(|line| line.at < at);
            lines.iter().find(|line| line.at >= at)?;
            Some(start.map(|line| line.size).sum())
        };
        let charts = self.engine.extras.charts.iter().enumerate();
        let charts = charts.filter(|(_, chart)| chart.sheet == id);
        self.charts = charts
            .filter_map(|(at, chart)| {
                let (row, col) = chart.at;
                if row < rows.first()?.at || col < columns.first()?.at {
                    return None;
                }
                Some(PlacedChart {
                    chart: at,
                    x: before(columns, col)? + chart.offset.0 * PX,
                    y: before(rows, row)? + chart.offset.1 * PX,
                    row: rows.iter().find(|line| line.at >= row)?.at,
                    reach: (chart.offset.1 + chart.size.1) * PX,
                })
            })
            .collect();
    }

    /// Draws the charts that a page has a part of. `origin` is how far it is from the first cell of the block to the
    /// page's, and `top` where the page's own rows start below the repeated ones.
    /// `last` is the last row of the page, and `done` are the charts that are on a page whole already.
    fn draw_charts(
        &mut self,
        origin: (f64, f64),
        top: f64,
        end: (f64, f64),
        last: i32,
        done: &mut HashSet<usize>,
        out: &mut String,
    ) {
        for placed in std::mem::take(&mut self.charts) {
            let chart = &self.engine.extras.charts[placed.chart];
            let (x, y) = (placed.x - origin.0, placed.y - origin.1);
            let (right, bottom) = (x + chart.size.0 * PX, y + chart.size.1 * PX);
            let is_here = x < end.0 && right > 0.0 && placed.row <= last && bottom > top;
            if is_here && !done.contains(&placed.chart) {
                if y >= top && bottom <= end.1 {
                    done.insert(placed.chart);
                }
                let _ = writeln!(
                    out,
                    "q {:.2} {:.2} {:.2} {:.2} re W n",
                    self.x(-1.0),
                    self.y(end.1 + 1.0),
                    (end.0 + 2.0) * self.scale,
                    (end.1 - top + 2.0) * self.scale
                );
                let spot = chart_pdf::Spot {
                    x: self.x(x),
                    y: self.y(y),
                    scale: PX * self.scale,
                };
                let values = chart::values_of(self.engine, chart);
                self.missing += chart_pdf::draw(chart, &values, spot, out);
                out.push_str("Q\n");
            }
            self.charts.push(placed);
        }
    }

    /// Prints a block of cells on pages of its own.
    fn print_area(
        &mut self,
        area: Rect,
        room: (f64, f64),
        fit_width: bool,
        pages: &mut Vec<String>,
    ) -> Result<(), String> {
        let widths = Sizes::of(self.engine, self.index, Axis::Col);
        let columns: Vec<Line> = (area.c1..=area.c2)
            .map(|at| Line {
                at,
                start: 0.0,
                size: widths.size(at) * PX,
            })
            .filter(|c| c.size > 0.0)
            .collect();
        let total: f64 = columns.iter().map(|c| c.size).sum();
        self.scale = if fit_width && total > room.0 {
            (room.0 / total).max(0.1)
        } else {
            1.0
        };
        let room = (room.0 / self.scale, room.1 / self.scale);
        let bands = pages_of(&columns, room.0, 0.0, |_| 0.0);
        let rows = self.rows(area, &columns);
        self.place_charts(&rows, &columns);
        // Frozen rows are the titles of every page.
        let frozen = self.engine.sheet(self.index).frozen_rows;
        let titles: Vec<Line> = rows.iter().filter(|r| r.at <= frozen).cloned().collect();
        let title_height: f64 = titles.iter().map(|r| r.size).sum();
        let (titles, title_height) = if title_height > room.1 / 3.0 {
            (Vec::new(), 0.0)
        } else {
            (titles, title_height)
        };
        let starts = |lines: &[Line]| -> HashMap<i32, f64> {
            let start = lines.iter().scan(0.0, |end, line| {
                *end += line.size;
                Some((line.at, *end - line.size))
            });
            start.collect()
        };
        let (row_starts, column_starts) = (starts(&rows), starts(&columns));
        let body: Vec<Line> = rows.into_iter().skip(titles.len()).collect();
        let charts = &self.charts;
        let kept = |line: &Line| {
            let here = charts.iter().filter(|chart| chart.row == line.at);
            here.map(|chart| chart.reach).fold(0.0, f64::max)
        };
        let mut sheets = pages_of(&body, room.1 - title_height, title_height, kept);
        if sheets.is_empty() {
            sheets.push(Vec::new());
        }
        if pages.len() + sheets.len() * bands.len().max(1) > MAX_PAGES {
            return Err(format!("this would take more than {MAX_PAGES} pages"));
        }
        let titles = pages_of(&titles, f64::MAX, 0.0, |_| 0.0);
        let titles = titles.into_iter().next().unwrap_or_default();
        for band in &bands {
            let mut done = HashSet::new();
            for (at, body) in sheets.iter().enumerate() {
                let rows: Vec<Line> = titles.iter().chain(body).cloned().collect();
                let mut page = self.page(&rows, band);
                let origin = |line: Option<&Line>, starts: &HashMap<i32, f64>| {
                    line.map_or(0.0, |line| starts[&line.at] - line.start)
                };
                let origin = (
                    origin(band.first(), &column_starts),
                    origin(body.first(), &row_starts),
                );
                let top = if at == 0 { 0.0 } else { title_height };
                let end = |lines: &[Line]| lines.last().map_or(0.0, |line| line.start + line.size);
                // A chart can end below the last row that fits.
                let end = (end(band), room.1);
                let last = rows.last().map_or(0, |row| row.at);
                self.draw_charts(origin, top, end, last, &mut done, &mut page);
                pages.push(page);
            }
        }
        Ok(())
    }

    /// The rows with their heights. A row nobody gave a height grows with its text.
    fn rows(&mut self, area: Rect, columns: &[Line]) -> Vec<Line> {
        let heights = Sizes::of(self.engine, self.index, Axis::Row);
        let widths: HashMap<i32, f64> = columns.iter().map(|c| (c.at, c.size)).collect();
        let usual = heights.default();
        let mut rows = Vec::new();
        for at in area.r1..=area.r2 {
            let mut size = heights.size(at) * PX;
            if size <= 0.0 {
                continue;
            }
            if (heights.size(at) - usual).abs() < f64::EPSILON {
                size = size.max(self.height_of(at, area, &widths));
            }
            rows.push(Line {
                at,
                start: 0.0,
                size,
            });
        }
        rows
    }

    fn height_of(&mut self, row: i32, area: Rect, widths: &HashMap<i32, f64>) -> f64 {
        let engine = self.engine;
        let sheet = engine.sheet(self.index);
        let mut height: f64 = 0.0;
        for (col, cell) in sheet.sheet_data.cells_in_row_between(row, area.c1, area.c2) {
            if matches!(&*cell, Cell::EmptyCell { .. }) {
                continue;
            }
            let look = self.viewer.look(row, col, Some(&cell));
            let size = f64::from(look.font_size);
            let mut lines = 1;
            if look.wrap && sheet.merged_cell_containing(row, col).is_none() {
                let shown = self.viewer.show(row, col, Some(&cell));
                let width = widths.get(&col).copied().unwrap_or(0.0) - 2.0 * PAD;
                lines = wrap(&shown.text, width, Face::of(&look), size).len();
            }
            height = height.max(line_height(size) * f64::from(i32::try_from(lines).unwrap_or(1)));
        }
        // Rows end where Excel lets them.
        height.min(409.5)
    }

    fn page(&mut self, rows: &[Line], columns: &[Line]) -> String {
        let engine = self.engine;
        let sheet = engine.sheet(self.index);
        let mut out = String::new();
        let (Some(first_row), Some(last_row)) = (rows.first(), rows.last()) else {
            return out;
        };
        let (Some(first_col), Some(last_col)) = (columns.first(), columns.last()) else {
            return out;
        };
        let page = Rect {
            r1: first_row.at,
            c1: first_col.at,
            r2: last_row.at,
            c2: last_col.at,
        };
        let merged = sheet.merged_cells.iter().map(rect_of);
        let merged: Vec<Rect> = merged.filter(|m| m.meets(&page)).collect();

        if self.grid {
            self.draw_grid(rows, columns, &mut out);
        }
        // Colors first, then lines, then texts, which can reach over the next cells.
        let mut lines = String::new();
        let mut texts = String::new();
        let empty = self.viewer.shows_empty_cells();
        for row in rows {
            let across: Vec<&Rect> = merged
                .iter()
                .filter(|m| (m.r1..=m.r2).contains(&row.at))
                .collect();
            let cells = sheet
                .sheet_data
                .cells_in_row_between(row.at, page.c1, page.c2);
            let cells: HashMap<i32, _> = cells.collect();
            let filled = |col: i32| {
                cells
                    .get(&col)
                    .is_some_and(|c| !matches!(&**c, Cell::EmptyCell { .. }))
            };
            for (at, column) in columns.iter().enumerate() {
                let cell = cells.get(&column.at);
                let block = across.iter().find(|m| m.contains(row.at, column.at));
                if cell.is_none() && !empty && block.is_none() {
                    continue;
                }
                let mut shown = self.viewer.show(row.at, column.at, cell.map(|c| &**c));
                let mut area = Area {
                    x: column.start,
                    y: row.start,
                    width: column.size,
                    height: row.size,
                };
                if let Some(block) = block {
                    if let Some(borders) = &shown.look.borders {
                        self.draw_lines(
                            area,
                            borders,
                            Some((block, row.at, column.at)),
                            &mut lines,
                        );
                    }
                    let inside =
                        |line: &&Line, first: i32, last: i32| (first..=last).contains(&line.at);
                    let top = rows.iter().find(|r| inside(r, block.r1, block.r2));
                    let left = columns.iter().find(|c| inside(c, block.c1, block.c2));
                    if top.map(|r| r.at) != Some(row.at) || left.map(|c| c.at) != Some(column.at) {
                        continue;
                    }
                    // The first cell, which has the content, can be hidden or on an earlier page.
                    let is_first = (block.r1, block.c1) == (row.at, column.at);
                    if !is_first {
                        let first = sheet.sheet_data.cell(block.r1, block.c1);
                        shown = self.viewer.show(block.r1, block.c1, first.as_deref());
                    }
                    if !self.begun.insert(**block) && !is_first {
                        shown.text.clear();
                    }
                    let across = columns.iter().filter(|c| inside(c, block.c1, block.c2));
                    area.width = across.map(|c| c.size).sum();
                    let down = rows.iter().filter(|r| inside(r, block.r1, block.r2));
                    area.height = down.map(|r| r.size).sum();
                    let white = "#FFFFFF".to_owned();
                    let color = shown.look.background.as_ref().unwrap_or(&white);
                    self.fill(area, color, &mut out);
                } else {
                    if let Some(color) = &shown.look.background {
                        self.fill(area, color, &mut out);
                    }
                    if let Some(borders) = &shown.look.borders {
                        self.draw_lines(area, borders, None, &mut lines);
                    }
                }
                if shown.text.is_empty() {
                    continue;
                }
                // How far the text can reach over empty cells on both sides.
                let free =
                    |c: &&Line| !filled(c.at) && !across.iter().any(|m| m.contains(row.at, c.at));
                let reach = |lines: &mut dyn Iterator<Item = &Line>| -> f64 {
                    lines.take_while(free).map(|c| c.size).sum()
                };
                let (before, after) = if block.is_some() || shown.numeric || shown.look.wrap {
                    (0.0, 0.0)
                } else {
                    (
                        reach(&mut columns[..at].iter().rev()),
                        reach(&mut columns[at + 1..].iter()),
                    )
                };
                self.write(area, &shown, (before, after), &mut texts);
            }
        }
        out.push_str(&lines);
        out.push_str(&texts);
        out
    }

    fn x(&self, x: f64) -> f64 {
        self.left + x * self.scale
    }

    fn y(&self, y: f64) -> f64 {
        self.top - y * self.scale
    }

    fn draw_grid(&self, rows: &[Line], columns: &[Line], out: &mut String) {
        let end = |lines: &[Line]| lines.last().map_or(0.0, |l| l.start + l.size);
        let (width, height) = (end(columns), end(rows));
        out.push_str("0.85 G 0.4 w\n");
        let mut line = |from: (f64, f64), to: (f64, f64)| {
            let _ = writeln!(
                out,
                "{:.2} {:.2} m {:.2} {:.2} l S",
                self.x(from.0),
                self.y(from.1),
                self.x(to.0),
                self.y(to.1)
            );
        };
        line((0.0, 0.0), (0.0, height));
        line((0.0, 0.0), (width, 0.0));
        for column in columns {
            let x = column.start + column.size;
            line((x, 0.0), (x, height));
        }
        for row in rows {
            let y = row.start + row.size;
            line((0.0, y), (width, y));
        }
    }

    fn fill(&self, area: Area, color: &str, out: &mut String) {
        let _ = writeln!(
            out,
            "{} rg {:.2} {:.2} {:.2} {:.2} re f",
            rgb(color),
            self.x(area.x),
            self.y(area.y + area.height),
            area.width * self.scale,
            area.height * self.scale
        );
    }

    /// Draws the lines around a cell; those inside a merged block are left out.
    fn draw_lines(
        &self,
        area: Area,
        borders: &super::view::NativeCellBorders,
        block: Option<(&Rect, i32, i32)>,
        out: &mut String,
    ) {
        let (left, top) = (area.x, area.y);
        let (right, bottom) = (area.x + area.width, area.y + area.height);
        let at_edge = |edge: fn(&Rect, i32, i32) -> bool| {
            block.is_none_or(|(block, row, col)| edge(block, row, col))
        };
        let sides = [
            (
                &borders.top,
                (left, top),
                (right, top),
                at_edge(|b, r, _| b.r1 == r),
            ),
            (
                &borders.bottom,
                (left, bottom),
                (right, bottom),
                at_edge(|b, r, _| b.r2 == r),
            ),
            (
                &borders.left,
                (left, top),
                (left, bottom),
                at_edge(|b, _, c| b.c1 == c),
            ),
            (
                &borders.right,
                (right, top),
                (right, bottom),
                at_edge(|b, _, c| b.c2 == c),
            ),
        ];
        for (line, from, to, shown) in sides {
            if let Some(line) = line.as_ref().filter(|_| shown) {
                self.draw_line(line, from, to, out);
            }
        }
    }

    fn draw_line(
        &self,
        line: &NativeBorderLine,
        from: (f64, f64),
        to: (f64, f64),
        out: &mut String,
    ) {
        let (width, dash) = match line.style {
            NativeBorderStyle::Thin | NativeBorderStyle::Double => (0.6, "[] 0 d"),
            NativeBorderStyle::Medium => (1.2, "[] 0 d"),
            NativeBorderStyle::Thick => (1.9, "[] 0 d"),
            NativeBorderStyle::Dotted => (0.6, "[1 1.5] 0 d"),
            NativeBorderStyle::Dashed => (0.8, "[3 2] 0 d"),
        };
        let offsets: &[f64] = if line.style == NativeBorderStyle::Double {
            &[-0.8, 0.8]
        } else {
            &[0.0]
        };
        let upright = (from.0 - to.0).abs() < f64::EPSILON;
        for offset in offsets {
            let (dx, dy) = if upright {
                (*offset, 0.0)
            } else {
                (0.0, *offset)
            };
            let _ = writeln!(
                out,
                "{} RG {:.2} w {dash} {:.2} {:.2} m {:.2} {:.2} l S",
                rgb(&line.color),
                width * self.scale,
                self.x(from.0) + dx * self.scale,
                self.y(from.1) + dy * self.scale,
                self.x(to.0) + dx * self.scale,
                self.y(to.1) + dy * self.scale,
            );
        }
    }

    /// Writes the text of a cell. `reach` is the empty space before and after it.
    fn write(&mut self, area: Area, shown: &Shown, reach: (f64, f64), out: &mut String) {
        let look = &shown.look;
        let face = Face::of(look);
        let size = f64::from(look.font_size);
        let room = area.width - 2.0 * PAD;
        let lines = if look.wrap {
            wrap(&shown.text, room, face, size)
        } else {
            let text = shown.text.replace(['\n', '\r'], " ");
            if shown.numeric {
                vec![fitting(text, room + PAD, face, size)]
            } else {
                vec![text]
            }
        };
        let step = line_height(size);
        let mut tall = 0.0;
        for _ in &lines {
            tall += step;
        }
        let mut y = match look.vertical {
            NativeCellVerticalAlign::Top => area.y + 1.0,
            NativeCellVerticalAlign::Center => area.y + (area.height - tall) / 2.0,
            NativeCellVerticalAlign::Bottom => area.y + area.height - tall - 0.5,
        };
        // A text taller than its cell starts at the top.
        if tall > area.height {
            y = area.y;
        }
        let color = shown.color.as_ref().or(look.color.as_ref());
        let color = rgb(color.map_or("#000000", String::as_str));
        for line in lines {
            let width = measure(&line, face, size);
            let x = match shown.align {
                NativeCellAlign::Left => area.x + PAD,
                NativeCellAlign::Center => area.x + (area.width - width) / 2.0,
                NativeCellAlign::Right => area.x + area.width - PAD - width,
            };
            let from = area.x - reach.0;
            let to = area.x + area.width + reach.1;
            let clipped = x < from || x + width > to || tall > area.height;
            // Something that does not fit starts at its first letter.
            let x = if x < from && shown.align != NativeCellAlign::Right {
                area.x + PAD
            } else {
                x
            };
            let base = y + step * 0.5 + size * 0.36;
            if clipped {
                let _ = write!(
                    out,
                    "q {:.2} {:.2} {:.2} {:.2} re W n ",
                    self.x(from),
                    self.y(area.y + area.height),
                    (to - from) * self.scale,
                    area.height * self.scale
                );
            }
            let _ = write!(
                out,
                "BT /{} {:.2} Tf {color} rg {:.2} {:.2} Td (",
                face.tag(),
                size * self.scale,
                self.x(x),
                self.y(base)
            );
            self.missing += push_encoded(&line, out);
            out.push_str(") Tj ET");
            for (on, height) in [(look.underline, -0.12), (look.strike, 0.26)] {
                if on {
                    let height = self.y(base - size * height);
                    let _ = write!(
                        out,
                        " {color} RG {:.2} w [] 0 d {:.2} {height:.2} m {:.2} {height:.2} l S",
                        size * 0.06 * self.scale,
                        self.x(x),
                        self.x(x + width)
                    );
                }
            }
            out.push_str(if clipped { " Q\n" } else { "\n" });
            y += step;
        }
    }
}

/// Writes a text as the fonts of the PDF have it. Gives how many of its letters they do not have.
pub(super) fn push_encoded(text: &str, out: &mut String) -> usize {
    let mut missing = 0;
    for c in text.chars() {
        match code_of(c) {
            Some(code @ (b'(' | b')' | b'\\')) => {
                out.push('\\');
                out.push(char::from(code));
            }
            Some(code @ b' '..=b'~') => out.push(char::from(code)),
            Some(code) => {
                let _ = write!(out, "\\{code:03o}");
            }
            None => {
                missing += 1;
                out.push('?');
            }
        }
    }
    missing
}

pub(super) fn line_height(size: f64) -> f64 {
    size * 1.22
}

/// How many lines a text takes in a cell that is so many pixels wide.
pub(super) fn count_lines(shown: &Shown, width: f64) -> u32 {
    let look = &shown.look;
    let room = width.mul_add(PX, -2.0 * PAD);
    let lines = wrap(&shown.text, room, Face::of(look), f64::from(look.font_size));
    u32::try_from(lines.len()).unwrap_or(u32::MAX)
}

/// `#RRGGBB` as the three numbers of a PDF.
pub(super) fn rgb(color: &str) -> String {
    let part = |at: usize| {
        let digits = color.get(at..at + 2).unwrap_or("00");
        f64::from(u8::from_str_radix(digits, 16).unwrap_or(0)) / 255.0
    };
    format!("{:.3} {:.3} {:.3}", part(1), part(3), part(5))
}

/// One of the fonts every PDF reader has.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Face {
    Plain,
    Bold,
    Slanted,
    Fixed,
    FixedBold,
}

impl Face {
    fn of(look: &Rc<Look>) -> Self {
        let name = look.font_name.to_ascii_lowercase();
        let fixed = ["courier", "consolas", "mono", "menlo"];
        match (
            fixed.iter().any(|f| name.contains(f)),
            look.bold,
            look.italic,
        ) {
            (true, false, _) => Self::Fixed,
            (true, true, _) => Self::FixedBold,
            (false, true, _) => Self::Bold,
            (false, false, true) => Self::Slanted,
            (false, false, false) => Self::Plain,
        }
    }

    fn tag(self) -> &'static str {
        match self {
            Self::Plain => "F1",
            Self::Bold => "F2",
            Self::Slanted => "F3",
            Self::Fixed => "F4",
            Self::FixedBold => "F5",
        }
    }
}

/// The byte a character has in the encoding of the fonts.
fn code_of(c: char) -> Option<u8> {
    match c {
        '\t' => Some(b' '),
        // Thin spaces between the digits of large numbers.
        '\u{2009}' | '\u{202F}' => Some(0xA0),
        '\u{2212}' => Some(b'-'),
        _ => crate::textio::windows_1252_code(c),
    }
}

/// Widths of the characters from space to tilde in thousandths of the size of the font.
const PLAIN: [u16; 95] = [
    278, 278, 355, 556, 556, 889, 667, 191, 333, 333, 389, 584, 278, 333, 278, 278, 556, 556, 556,
    556, 556, 556, 556, 556, 556, 556, 278, 278, 584, 584, 584, 556, 1015, 667, 667, 722, 722, 667,
    611, 778, 722, 278, 500, 667, 556, 833, 722, 778, 667, 778, 722, 667, 611, 722, 667, 944, 667,
    667, 611, 278, 278, 278, 469, 556, 333, 556, 556, 500, 556, 556, 278, 556, 556, 222, 222, 500,
    222, 833, 556, 556, 556, 556, 333, 500, 278, 556, 500, 722, 500, 500, 500, 334, 260, 334, 584,
];
const BOLD: [u16; 95] = [
    278, 333, 474, 556, 556, 889, 722, 238, 333, 333, 389, 584, 278, 333, 278, 278, 556, 556, 556,
    556, 556, 556, 556, 556, 556, 556, 333, 333, 584, 584, 584, 611, 975, 722, 722, 722, 722, 667,
    611, 778, 722, 278, 556, 722, 611, 833, 722, 778, 667, 778, 722, 667, 611, 722, 667, 944, 667,
    667, 611, 333, 278, 333, 584, 556, 333, 556, 611, 556, 611, 556, 333, 611, 611, 278, 278, 556,
    278, 889, 611, 611, 611, 611, 389, 556, 333, 611, 556, 778, 556, 556, 500, 389, 280, 389, 584,
];

/// The width of a text in points.
pub(crate) fn measure_text(text: &str, bold: bool, size: f64) -> f64 {
    measure(text, if bold { Face::Bold } else { Face::Plain }, size)
}

fn measure(text: &str, face: Face, size: f64) -> f64 {
    let units: u32 = text.chars().map(|c| u32::from(unit(c, face))).sum();
    f64::from(units) * size / 1000.0
}

fn unit(c: char, face: Face) -> u16 {
    if matches!(face, Face::Fixed | Face::FixedBold) {
        return 600;
    }
    let widths = if face == Face::Bold { &BOLD } else { &PLAIN };
    // Letters with accents are as wide as those without.
    let base = match c {
        ' '..='~' => c,
        '\u{A0}' | '\u{2009}' | '\u{202F}' => ' ',
        'À'..='Å' => 'A',
        'Ç' => 'C',
        'È'..='Ë' => 'E',
        'Ì'..='Ï' => 'I',
        'Ñ' | 'Ð' => 'N',
        'Ò'..='Ö' | 'Ø' => 'O',
        'Ù'..='Ü' => 'U',
        'Ý' | 'Þ' => 'P',
        'à'..='å' => 'a',
        'ç' => 'c',
        'è'..='ë' => 'e',
        'ì'..='ï' => 'i',
        'ñ' | 'ò'..='ö' | 'ø' | 'ð' | 'þ' => 'o',
        'ù'..='ü' => 'u',
        'ý' | 'ÿ' => 'y',
        '×' | '÷' | '±' | '¬' | '\u{2212}' => '+',
        'Æ' | 'Œ' | '—' | '…' | '™' | '‰' => return 1000,
        'æ' | 'œ' => return 889,
        '°' | 'ª' | 'º' | '•' => return 380,
        '‘' | '’' | '‚' | '´' | '·' => return 278,
        _ => '0',
    };
    let at = to_usize(i32::try_from(u32::from(base)).unwrap_or(32) - 32);
    widths.get(at).copied().unwrap_or(556)
}

/// A number that fits its cell: with fewer decimals if it has many, or as signs that it does not.
fn fitting(text: String, room: f64, face: Face, size: f64) -> String {
    if measure(&text, face, size) <= room {
        return text;
    }
    if let Ok(number) = text.parse::<f64>()
        && let Some((_, decimals)) = text.split_once('.')
    {
        for digits in (0..decimals.len()).rev() {
            let shorter = format!("{number:.digits$}");
            if measure(&shorter, face, size) <= room {
                return shorter;
            }
        }
    }
    let sign = measure("#", face, size).max(0.1);
    let mut signs = String::from("#");
    while measure(&signs, face, size) + sign <= room {
        signs.push('#');
    }
    signs
}

/// Breaks a text into lines at spaces, and inside words that are too long.
fn wrap(text: &str, room: f64, face: Face, size: f64) -> Vec<String> {
    let room = room.max(size);
    let mut lines = Vec::new();
    for paragraph in text.split('\n') {
        let mut line = String::new();
        let mut used = 0.0;
        for word in paragraph.trim_end_matches('\r').split_inclusive(' ') {
            let width = measure(word.trim_end(), face, size);
            if used + width > room && !line.is_empty() {
                lines.push(std::mem::take(&mut line).trim_end().to_owned());
                used = 0.0;
            }
            if width <= room {
                line.push_str(word);
                used += measure(word, face, size);
                continue;
            }
            for c in word.chars() {
                let width = f64::from(unit(c, face)) * size / 1000.0;
                if used + width > room && !line.is_empty() {
                    lines.push(std::mem::take(&mut line));
                    used = 0.0;
                }
                line.push(c);
                used += width;
            }
        }
        lines.push(line.trim_end().to_owned());
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_wraps_and_numbers_fit() {
        let lines = wrap("one two three\nfour", 40.0, Face::Plain, 11.0);
        assert_eq!(lines, ["one two", "three", "four"]);
        let long = wrap("abcdefghijkl", 20.0, Face::Plain, 10.0);
        assert!(
            long.len() > 2 && long.concat() == "abcdefghijkl",
            "{long:?}"
        );
        assert_eq!(
            fitting("0.333333333".to_owned(), 30.0, Face::Plain, 11.0),
            "0.333"
        );
        assert_eq!(
            fitting("1,234,567.00".to_owned(), 20.0, Face::Plain, 11.0),
            "###"
        );
    }

    #[test]
    fn characters_have_their_codes() {
        for (c, code) in [('€', 0x80), ('ã', 0xE3), ('–', 0x96), ('A', 0x41)] {
            assert_eq!(code_of(c), Some(code), "{c}");
        }
        assert_eq!(code_of('销'), None);
    }
}
