//! Rows that are as high as what is in them, as Excel keeps them.

use std::collections::{BTreeMap, BTreeSet};

use ironcalc_base::types::Cell;

use super::chart::Sizes;
use super::engine::Engine;
use super::refs::{Axis, LAST_COL, Rect};
use super::view::Viewer;
use super::{ops, pdf};

/// The rows of a change after these keep their heights: measuring more would be felt while typing.
const MOST_ROWS: i32 = 2_000;

/// The highest a row can be, and what is above and below its lines, in pixels.
const HIGHEST: f64 = 546.0;
const SPACE: f64 = 2.0;

/// Heights of rows in pixels.
pub(super) type Heights = BTreeMap<i32, f64>;

impl Engine {
    fn usual_height(&self, index: usize) -> f64 {
        ops::height_to_px(self.default_height(index))
    }

    /// The heights that what is in the rows of a block asks for, where they are more than usual.
    pub(super) fn content_heights(&self, index: usize, rect: Rect) -> Heights {
        let sheet = self.sheet(index);
        let usual = self.usual_height(index);
        let widths = Sizes::of(self, index, Axis::Col);
        let mut viewer = Viewer::of(self, index);
        let mut heights = Heights::new();
        for row in rect.r1..=rect.r2.min(rect.r1.saturating_add(MOST_ROWS - 1)) {
            for (col, cell) in sheet.sheet_data.cells_in_row_between(row, 1, LAST_COL) {
                let look = viewer.look(row, col, Some(&cell));
                let mut lines = 1;
                if look.wrap && !matches!(&*cell, Cell::EmptyCell { .. }) {
                    let shown = viewer.show(row, col, Some(&cell));
                    lines = pdf::count_lines(&shown, widths.size(col));
                }
                let line = pdf::line_height(f64::from(look.font_size) * 96.0 / 72.0);
                let height = line.mul_add(f64::from(lines), SPACE).round().min(HIGHEST);
                // A merged block has the room of all its rows.
                if height > usual && sheet.merged_cell_containing(row, col).is_none() {
                    let highest = heights.entry(row).or_insert(height);
                    *highest = height.max(*highest);
                }
            }
        }
        heights
    }

    /// Lets the rows of a block follow a change of what is in them. `before` is what they asked for
    /// until then: a row with another height got it from somebody, and only grows.
    pub(super) fn fit_rows(&mut self, index: usize, rect: Rect, before: &Heights) {
        let after = self.content_heights(index, rect);
        let usual = self.usual_height(index);
        let sizes = Sizes::of(self, index, Axis::Row);
        let rows: BTreeSet<i32> = before.keys().chain(after.keys()).copied().collect();
        let changed: Vec<(i32, Option<f64>)> = rows
            .into_iter()
            .filter_map(|row| {
                let was = before.get(&row).copied().unwrap_or(usual);
                let now = after.get(&row).copied().unwrap_or(usual);
                let height = sizes.size(row);
                let is_hidden = height <= 0.0;
                let follows = (height - was).abs() < 1.0;
                let changes = (now - height).abs() >= 0.5 && (follows || now > height);
                (!is_hidden && changes).then_some((row, (now > usual).then_some(now)))
            })
            .collect();
        if !changed.is_empty() {
            self.set_heights(index, changed);
        }
    }
}
