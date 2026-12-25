//! Charts on the pages of a PDF, as the app shows them. Lengths are in pixels from the top left corner of the chart.

use std::f64::consts::{FRAC_PI_2, TAU};
use std::fmt::Write as _;

use super::NativeChartKind;
use super::chart::{Chart, ChartValues};
use super::pdf::{measure_text, push_encoded, rgb};

/// Colors are for telling series apart: past this many they no longer do.
const COLORS: [&str; 8] = [
    "#3b63db", "#f47230", "#00b894", "#f2a600", "#ee7fac", "#008a17", "#6a4ce2", "#ec4647",
];
const INK: &str = "#18191d";
const MUTED: &str = "#687080";
const LINE: &str = "#e8eaef";
const PAPER: &str = "#ffffff";
/// The size of the names and numbers.
const SMALL: f64 = 10.5;
const PAD: f64 = 12.0;

/// Where a chart is on its page: its corner and the points in a pixel.
pub(super) struct Spot {
    pub(super) x: f64,
    pub(super) y: f64,
    pub(super) scale: f64,
}

/// Draws a chart. Gives how many of its letters the fonts of the PDF do not have.
pub(super) fn draw(chart: &Chart, values: &ChartValues, spot: Spot, out: &mut String) -> usize {
    let (width, height) = chart.size;
    let mut canvas = Canvas {
        spot,
        out,
        missing: 0,
    };
    canvas.rect((0.0, 0.0), (width, height), PAPER);
    let corners = [(0.0, 0.0), (width, 0.0), (width, height), (0.0, height)];
    canvas.line(&[corners.as_slice(), &corners[..1]].concat(), LINE, 1.0);

    let mut top = PAD;
    if !chart.title.is_empty() {
        let title = fitted(&chart.title, width - 2.0 * PAD, true, 13.0);
        canvas.text((PAD, top + 11.0), &title, Side::Left, Style::title());
        top += 24.0;
    }
    let shown: Vec<Series<'_>> = values
        .series
        .iter()
        .take(COLORS.len())
        .map(|(name, values, across)| Series {
            name,
            values,
            across,
        })
        .collect();
    let slices = slices_of(values);
    let is_pie = chart.kind == NativeChartKind::Pie;
    let names: Vec<&str> = if is_pie {
        slices.iter().map(|(name, _)| name.as_str()).collect()
    } else {
        shown.iter().map(|series| series.name).collect()
    };
    let left_out = values.series.len().saturating_sub(COLORS.len());
    let has_numbers = shown
        .iter()
        .any(|series| series.values.iter().any(Option::is_some));
    if !has_numbers || is_pie && slices.is_empty() {
        let text = format!("There are no numbers in {}", chart.range);
        let middle = (width / 2.0, height / 2.0);
        canvas.text(middle, &text, Side::Middle, Style::small());
        return canvas.missing;
    }
    let mut bottom = height - PAD;
    if names.len() > 1 {
        canvas.legend(&names, width, bottom);
        bottom -= 22.0;
    }
    if left_out > 0 && !is_pie {
        let text = format!("{left_out} more not drawn");
        let at = (width / 2.0, bottom);
        canvas.text(at, &text, Side::Middle, Style::small());
        bottom -= 16.0;
    }
    let mut plot = Plot {
        left: PAD,
        top: top + 4.0,
        right: width - PAD - 4.0,
        bottom,
    };
    match chart.kind {
        NativeChartKind::Pie => canvas.pie(&slices, &plot),
        NativeChartKind::Scatter => canvas.scatter(&shown, &mut plot),
        NativeChartKind::Bar => canvas.bars(&shown, &values.categories, chart.stacked, &mut plot),
        kind => canvas.upright(kind, &shown, &values.categories, chart.stacked, &mut plot),
    }
    canvas.missing
}

struct Series<'a> {
    name: &'a str,
    values: &'a [Option<f64>],
    /// The horizontal places of points.
    across: &'a [Option<f64>],
}

/// The place for the bars, lines or points, with what is written beside it outside.
struct Plot {
    left: f64,
    top: f64,
    right: f64,
    bottom: f64,
}

impl Plot {
    fn width(&self) -> f64 {
        (self.right - self.left).max(1.0)
    }

    fn height(&self) -> f64 {
        (self.bottom - self.top).max(1.0)
    }
}

#[derive(Clone, Copy)]
enum Side {
    Left,
    Middle,
    Right,
}

#[derive(Clone, Copy)]
struct Style {
    size: f64,
    is_bold: bool,
    color: &'static str,
}

impl Style {
    fn title() -> Self {
        Self {
            size: 13.0,
            is_bold: true,
            color: INK,
        }
    }

    fn small() -> Self {
        Self {
            size: SMALL,
            is_bold: false,
            color: MUTED,
        }
    }
}

/// An axis with round numbers on it.
struct Scale {
    ticks: Vec<f64>,
    from: f64,
    to: f64,
}

impl Scale {
    /// From `from` to `to`, with about so many numbers.
    fn new(values: &[f64], count: f64, from_zero: bool, (from, to): (f64, f64)) -> Self {
        Self {
            ticks: ticks(values, count.max(2.0).floor(), from_zero),
            from,
            to,
        }
    }

    fn at(&self, value: f64) -> f64 {
        let (low, high) = (self.ticks[0], self.ticks[self.ticks.len() - 1]);
        self.from + (value - low) / (high - low) * (self.to - self.from)
    }

    fn labels(&self) -> Vec<(f64, String)> {
        let largest = self
            .ticks
            .iter()
            .fold(0.0, |most: f64, v| most.max(v.abs()));
        let ticks = self.ticks.iter();
        ticks
            .map(|v| (*v, number(*v, largest >= 10_000.0)))
            .collect()
    }
}

struct Canvas<'a> {
    spot: Spot,
    out: &'a mut String,
    missing: usize,
}

impl Canvas<'_> {
    fn point(&self, (x, y): (f64, f64)) -> (f64, f64) {
        let Spot {
            x: left,
            y: top,
            scale,
        } = self.spot;
        (left + x * scale, top - y * scale)
    }

    fn path(&mut self, points: &[(f64, f64)]) {
        for (at, point) in points.iter().enumerate() {
            let (x, y) = self.point(*point);
            let sign = if at == 0 { "m" } else { "l" };
            let _ = write!(self.out, "{x:.2} {y:.2} {sign} ");
        }
    }

    fn line(&mut self, points: &[(f64, f64)], color: &str, width: f64) {
        if points.len() < 2 {
            return;
        }
        let width = width * self.spot.scale;
        let _ = write!(self.out, "{} RG {width:.2} w [] 0 d 1 j ", rgb(color));
        self.path(points);
        self.out.push_str("S 0 j\n");
    }

    fn polygon(&mut self, points: &[(f64, f64)], color: &str) {
        let _ = write!(self.out, "{} rg ", rgb(color));
        self.path(points);
        self.out.push_str("h f\n");
    }

    fn rect(&mut self, (left, top): (f64, f64), (right, bottom): (f64, f64), color: &str) {
        self.polygon(
            &[(left, top), (right, top), (right, bottom), (left, bottom)],
            color,
        );
    }

    /// A part of a circle: angles go clockwise from the top.
    fn slice(&mut self, center: (f64, f64), radius: f64, (from, to): (f64, f64), color: &str) {
        let at = |angle: f64, radius: f64| {
            (
                center.0 + radius * angle.sin(),
                center.1 - radius * angle.cos(),
            )
        };
        // Short enough steps look round at any size.
        let steps = ((to - from) / TAU * 180.0).ceil().max(2.0);
        let count = steps as u32;
        let is_whole = to - from > TAU - 1e-6;
        let arc = (0..=count).map(|i| at(from + (to - from) * f64::from(i) / steps, radius));
        let points: Vec<(f64, f64)> = (!is_whole)
            .then_some(center)
            .into_iter()
            .chain(arc)
            .collect();
        self.polygon(&points, color);
        if !is_whole {
            self.line(&[points.as_slice(), &points[..1]].concat(), PAPER, 1.5);
        }
    }

    fn dot(&mut self, center: (f64, f64), radius: f64, color: &str) {
        self.slice(center, radius + 1.2, (0.0, TAU), PAPER);
        self.slice(center, radius, (0.0, TAU), color);
    }

    /// Writes a text whose letters stand on a line. `side` is what of it is at the place.
    fn text(&mut self, (x, y): (f64, f64), text: &str, side: Side, style: Style) {
        let width = measure_text(text, style.is_bold, style.size);
        let x = match side {
            Side::Left => x,
            Side::Middle => x - width / 2.0,
            Side::Right => x - width,
        };
        let (x, y) = self.point((x, y));
        let _ = write!(
            self.out,
            "BT /{} {:.2} Tf {} rg {x:.2} {y:.2} Td (",
            if style.is_bold { "F2" } else { "F1" },
            style.size * self.spot.scale,
            rgb(style.color)
        );
        self.missing += push_encoded(text, self.out);
        self.out.push_str(") Tj ET\n");
    }

    /// The names of the colors in one line, each cut to its share of it if they do not all fit.
    fn legend(&mut self, names: &[&str], width: f64, bottom: f64) {
        const SWATCH: f64 = 7.0;
        const GAP: f64 = 14.0;
        let room = width - 2.0 * PAD + GAP;
        let lengths = names.iter().map(|name| measure_text(name, false, SMALL));
        let all: f64 = lengths.map(|length| length + SWATCH + 4.0 + GAP).sum();
        let share = if all <= room {
            room
        } else {
            room / names.len() as f64 - SWATCH - GAP - 4.0
        };
        let names = names.iter();
        let names: Vec<String> = names
            .map(|name| fitted(name, share.max(8.0), false, SMALL))
            .collect();
        let wide = |name: &String| SWATCH + 4.0 + measure_text(name, false, SMALL);
        let total: f64 = names.iter().map(wide).sum::<f64>() + GAP * (names.len() - 1) as f64;
        let mut x = ((width - total) / 2.0).max(PAD);
        for (name, color) in names.iter().zip(COLORS) {
            self.rect(
                (x, bottom - 8.0),
                (x + SWATCH, bottom - 8.0 + SWATCH),
                color,
            );
            let at = (x + SWATCH + 4.0, bottom - 1.0);
            self.text(at, name, Side::Left, Style::small());
            x += wide(name) + GAP;
        }
    }

    /// The numbers of an upright axis, with a line across the plot at each. The plot gets narrower for them.
    fn numbers_beside(&mut self, scale: &Scale, plot: &mut Plot) {
        let labels = scale.labels();
        let widths = labels
            .iter()
            .map(|(_, text)| measure_text(text, false, SMALL));
        plot.left += widths.fold(0.0, f64::max) + 8.0;
        for (value, text) in labels {
            let y = scale.at(value);
            self.line(&[(plot.left, y), (plot.right, y)], LINE, 1.0);
            let at = (plot.left - 8.0, y + SMALL * 0.36);
            self.text(at, &text, Side::Right, Style::small());
        }
    }

    /// The numbers of a lying axis, with a line up the plot at each.
    fn numbers_below(&mut self, scale: &Scale, plot: &Plot) {
        for (value, text) in scale.labels() {
            let x = scale.at(value);
            self.line(&[(x, plot.top), (x, plot.bottom)], LINE, 1.0);
            let at = (x, plot.bottom + 15.0);
            self.text(at, &text, Side::Middle, Style::small());
        }
    }

    /// Columns, lines and areas.
    fn upright(
        &mut self,
        kind: NativeChartKind,
        series: &[Series<'_>],
        categories: &[String],
        stacked: bool,
        plot: &mut Plot,
    ) {
        plot.bottom -= 20.0;
        let is_line = kind == NativeChartKind::Line;
        let reached = reached(series, stacked);
        let count = plot.height() / 60.0;
        let scale = Scale::new(&reached, count, !is_line, (plot.bottom, plot.top));
        self.numbers_beside(&scale, plot);
        let rows = rows_of(series, categories);
        let has_bands = kind == NativeChartKind::Column;
        let band = plot.width() / rows.max(1) as f64;
        let place = |row: usize| {
            if has_bands {
                plot.left + band * (row as f64 + 0.5)
            } else if rows < 2 {
                plot.left
            } else {
                plot.left + plot.width() * row as f64 / (rows - 1) as f64
            }
        };
        if has_bands {
            let bars = bars_of(series, rows, stacked, band);
            for bar in bars {
                let x = place(bar.row) + bar.offset;
                let (one, other) = (scale.at(bar.from), scale.at(bar.to));
                let corner = (x, one.min(other));
                self.rect(corner, (x + bar.size, one.max(other)), COLORS[bar.series]);
            }
            let zero = scale.at(0.0);
            self.line(&[(plot.left, zero), (plot.right, zero)], "#a4a9b3", 1.0);
        } else {
            let value = |at: usize, row: usize| series[at].values.get(row).copied().flatten();
            let below = |at: usize, row: usize| -> f64 {
                let before = (0..at).filter(|_| stacked);
                before.filter_map(|at| value(at, row)).sum()
            };
            // A line has a gap where there is no number; in a stack that counts as none.
            let runs = |at: usize| -> Vec<Vec<(usize, f64)>> {
                let mut runs = vec![Vec::new()];
                for row in 0..rows {
                    match value(at, row).or(stacked.then_some(0.0)) {
                        Some(value) => {
                            if let Some(run) = runs.last_mut() {
                                run.push((row, below(at, row) + value));
                            }
                        }
                        None => runs.push(Vec::new()),
                    }
                }
                runs.retain(|run| !run.is_empty());
                runs
            };
            if kind == NativeChartKind::Area {
                for (at, color) in (0..series.len()).zip(COLORS) {
                    for run in runs(at) {
                        let top = run.iter().map(|(row, y)| (place(*row), scale.at(*y)));
                        let under = run.iter().rev();
                        let under = under.map(|(row, _)| (place(*row), scale.at(below(at, *row))));
                        let points: Vec<(f64, f64)> = top.chain(under).collect();
                        self.polygon(&points, &washed(color));
                    }
                }
            }
            for (at, color) in (0..series.len()).zip(COLORS) {
                for run in runs(at) {
                    let points = run.iter().map(|(row, y)| (place(*row), scale.at(*y)));
                    let points: Vec<(f64, f64)> = points.collect();
                    if let [only] = points[..] {
                        self.dot(only, 2.5, color);
                    }
                    self.line(&points, color, 2.0);
                }
            }
        }
        let step = rows
            .div_ceil((plot.width() / 70.0).max(2.0) as usize)
            .max(1);
        for row in (0..rows).step_by(step) {
            let name = short(&category(categories, row));
            let half = measure_text(&name, false, SMALL) / 2.0;
            let most = (plot.right + 4.0 - half).max(plot.left);
            let x = place(row).clamp(plot.left.min(most), most);
            self.text((x, plot.bottom + 15.0), &name, Side::Middle, Style::small());
        }
    }

    /// Bars from left to right, the first at the top.
    fn bars(
        &mut self,
        series: &[Series<'_>],
        categories: &[String],
        stacked: bool,
        plot: &mut Plot,
    ) {
        plot.bottom -= 20.0;
        let rows = rows_of(series, categories);
        let step = rows
            .div_ceil((plot.height() / 24.0).max(2.0) as usize)
            .max(1);
        let names: Vec<(usize, String)> = (0..rows)
            .step_by(step)
            .map(|row| (row, short(&category(categories, row))))
            .collect();
        let widths = names
            .iter()
            .map(|(_, name)| measure_text(name, false, SMALL));
        plot.left += widths.fold(0.0, f64::max) + 8.0;
        let reached = reached(series, stacked);
        let count = plot.width() / 90.0;
        let scale = Scale::new(&reached, count, true, (plot.left, plot.right));
        self.numbers_below(&scale, plot);
        let band = plot.height() / rows.max(1) as f64;
        let place = |row: usize| plot.top + band * (row as f64 + 0.5);
        for bar in bars_of(series, rows, stacked, band) {
            let y = place(bar.row) + bar.offset;
            let (one, other) = (scale.at(bar.from), scale.at(bar.to));
            let end = (one.max(other), y + bar.size);
            self.rect((one.min(other), y), end, COLORS[bar.series]);
        }
        let zero = scale.at(0.0);
        self.line(&[(zero, plot.top), (zero, plot.bottom)], "#a4a9b3", 1.0);
        for (row, name) in names {
            let at = (plot.left - 8.0, place(row) + SMALL * 0.36);
            self.text(at, &name, Side::Right, Style::small());
        }
    }

    fn pie(&mut self, slices: &[(String, f64)], plot: &Plot) {
        let radius = plot.width().min(plot.height()) / 2.0;
        let center = (
            f64::midpoint(plot.left, plot.right),
            f64::midpoint(plot.top, plot.bottom),
        );
        let total: f64 = slices.iter().map(|(_, value)| value).sum();
        let mut from = 0.0;
        for ((_, value), color) in slices.iter().zip(COLORS) {
            let to = from + value / total * TAU;
            self.slice(center, radius, (from, to), color);
            // Paper has no pointer to ask with: large enough slices say their share.
            if to - from > FRAC_PI_2 / 5.0 && radius > 40.0 {
                let middle = f64::midpoint(from, to);
                let away = radius * 0.68;
                let at = (
                    center.0 + away * middle.sin(),
                    center.1 - away * middle.cos() + SMALL * 0.36,
                );
                let share = (value / total * 1000.0).round() / 10.0;
                let share = format!("{share}%");
                let style = Style {
                    color: PAPER,
                    is_bold: true,
                    ..Style::small()
                };
                self.text(at, &share, Side::Middle, style);
            }
            from = to;
        }
    }

    fn scatter(&mut self, series: &[Series<'_>], plot: &mut Plot) {
        plot.bottom -= 20.0;
        let points: Vec<(usize, f64, f64)> = series
            .iter()
            .enumerate()
            .flat_map(|(at, series)| {
                let rows = series.values.iter().enumerate();
                rows.filter_map(move |(row, y)| {
                    let x = if series.across.iter().all(Option::is_none) {
                        Some(row as f64 + 1.0)
                    } else {
                        series.across.get(row).copied().flatten()
                    };
                    Some((at, x?, (*y)?))
                })
            })
            .collect();
        let (xs, ys): (Vec<f64>, Vec<f64>) = points.iter().map(|(_, x, y)| (*x, *y)).unzip();
        let ends = (plot.bottom, plot.top);
        let up = Scale::new(&ys, plot.height() / 60.0, false, ends);
        self.numbers_beside(&up, plot);
        let ends = (plot.left, plot.right);
        let across = Scale::new(&xs, plot.width() / 90.0, false, ends);
        self.numbers_below(&across, plot);
        for (at, x, y) in points {
            self.dot((across.at(x), up.at(y)), 3.5, COLORS[at]);
        }
    }
}

/// A column or bar: where it goes from and to, and how it lies in the place of its category.
struct Bar {
    series: usize,
    row: usize,
    from: f64,
    to: f64,
    offset: f64,
    size: f64,
}

fn bars_of(series: &[Series<'_>], rows: usize, stacked: bool, band: f64) -> Vec<Bar> {
    let count = if stacked { 1.0 } else { series.len() as f64 };
    let group = (band * 0.7).min(24.0 * series.len() as f64 + 8.0);
    let each = group / count;
    let mut bars = Vec::new();
    for row in 0..rows {
        // What goes up and what goes down are stacks of their own.
        let (mut up, mut down) = (0.0, 0.0);
        for (at, one) in series.iter().enumerate() {
            let Some(value) = one.values.get(row).copied().flatten() else {
                continue;
            };
            let from = match (stacked, value >= 0.0) {
                (false, _) => 0.0,
                (true, true) => up,
                (true, false) => down,
            };
            let to = from + value;
            if value >= 0.0 {
                up = to;
            } else {
                down = to;
            }
            let place = if stacked { 0.0 } else { at as f64 };
            bars.push(Bar {
                series: at,
                row,
                from,
                to,
                offset: each * place - group / 2.0 + each * 0.05,
                size: (each * 0.9).max(0.5),
            });
        }
    }
    bars
}

fn rows_of(series: &[Series<'_>], categories: &[String]) -> usize {
    let values = series.iter().map(|series| series.values.len());
    values.chain([categories.len()]).max().unwrap_or(0)
}

fn category(categories: &[String], row: usize) -> String {
    let name = categories.get(row).cloned();
    name.unwrap_or_else(|| (row + 1).to_string())
}

/// All the values an axis has to reach: with stacked series, their sums.
fn reached(series: &[Series<'_>], stacked: bool) -> Vec<f64> {
    let all = series.iter().flat_map(|one| one.values.iter().flatten());
    if !stacked {
        return all.copied().collect();
    }
    let rows = rows_of(series, &[]);
    let sum = |row: usize, up: bool| -> f64 {
        let values = series
            .iter()
            .filter_map(|one| one.values.get(row).copied()?);
        values.filter(|value| (*value > 0.0) == up).sum()
    };
    (0..rows)
        .flat_map(|row| [sum(row, true), sum(row, false)])
        .collect()
}

/// The parts of a pie: the small ones past the last color together.
fn slices_of(values: &ChartValues) -> Vec<(String, f64)> {
    let first = values.series.first();
    let numbers = first.map_or(&[][..], |(_, numbers, _)| numbers);
    let rows = numbers.iter().enumerate();
    let mut slices: Vec<(String, f64)> = rows
        .filter_map(|(row, value)| {
            let value = value.filter(|value| *value > 0.0)?;
            Some((category(&values.categories, row), value))
        })
        .collect();
    if slices.len() > COLORS.len() {
        let rest: f64 = slices
            .drain(COLORS.len() - 1..)
            .map(|(_, value)| value)
            .sum();
        slices.push(("Other".to_owned(), rest));
    }
    slices
}

/// The round values an axis is labelled with, from below the smallest value to above the largest.
fn ticks(values: &[f64], count: f64, from_zero: bool) -> Vec<f64> {
    let start = if from_zero {
        (0.0, 0.0)
    } else {
        (f64::INFINITY, f64::NEG_INFINITY)
    };
    let (low, high) = values
        .iter()
        .fold(start, |(low, high), v| (low.min(*v), high.max(*v)));
    if values.is_empty() || !low.is_finite() || !high.is_finite() {
        return vec![0.0, 1.0];
    }
    let span = [high - low, high.abs(), 1.0]
        .into_iter()
        .find(|span| *span > 0.0);
    let rough = span.unwrap_or(1.0) / count;
    let power = 10_f64.powf(rough.log10().floor());
    let factors = [1.0, 2.0, 5.0, 10.0];
    let factor = factors.into_iter().find(|factor| factor * power >= rough);
    let step = factor.unwrap_or(10.0) * power;
    let first = (low / step).floor();
    let last = (high / step).ceil().max(first + 1.0);
    let steps = (last - first).min(1000.0) as u32;
    (0..=steps)
        .map(|i| super::value::rounded((first + f64::from(i)) * step))
        .collect()
}

/// A number on an axis: `1,234.5`, or `12K` on one with large ones.
fn number(value: f64, compact: bool) -> String {
    if compact {
        for (size, letter) in [(1e9, 'B'), (1e6, 'M'), (1e3, 'K')] {
            if value.abs() >= size {
                let short = format!("{:.2}", value / size);
                let short = short.trim_end_matches('0').trim_end_matches('.');
                return format!("{short}{letter}");
            }
        }
    }
    let text = super::value::plain_number(value);
    let (whole, decimals) = text.split_once('.').unwrap_or((&text, ""));
    let (sign, digits) = whole
        .strip_prefix('-')
        .map_or(("", whole), |rest| ("-", rest));
    if !digits.bytes().all(|b| b.is_ascii_digit()) {
        return text;
    }
    let mut out = String::from(sign);
    for (at, digit) in digits.chars().enumerate() {
        if at > 0 && (digits.len() - at).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    if !decimals.is_empty() {
        out.push('.');
        out.push_str(decimals);
    }
    out
}

fn short(text: &str) -> String {
    if text.chars().count() <= 14 {
        return text.to_owned();
    }
    let start: String = text.chars().take(13).collect();
    format!("{}…", start.trim_end())
}

/// A text cut to a width.
fn fitted(text: &str, room: f64, is_bold: bool, size: f64) -> String {
    let mut text = text.replace(['\n', '\r'], " ");
    if measure_text(&text, is_bold, size) <= room {
        return text;
    }
    while text.pop().is_some() {
        let cut = format!("{}…", text.trim_end());
        if measure_text(&cut, is_bold, size) <= room {
            return cut;
        }
    }
    text
}

/// A color as it is when little of it lies on paper.
fn washed(color: &str) -> String {
    let part = |at: usize| {
        let value = color.get(at..at + 2);
        let value = value.and_then(|digits| u8::from_str_radix(digits, 16).ok());
        let value = f64::from(value.unwrap_or(0));
        (255.0 - (255.0 - value) * 0.15).round() as u8
    };
    format!("#{:02x}{:02x}{:02x}", part(1), part(3), part(5))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn axes_have_round_numbers() {
        assert_eq!(
            ticks(&[3.0, 97.0], 5.0, true),
            [0.0, 20.0, 40.0, 60.0, 80.0, 100.0]
        );
        assert_eq!(ticks(&[-3.0, 4.0], 4.0, false), [-4.0, -2.0, 0.0, 2.0, 4.0]);
        assert_eq!(ticks(&[0.1, 0.3], 3.0, true), [0.0, 0.1, 0.2, 0.3]);
        assert_eq!(ticks(&[5.0], 2.0, false), [5.0, 10.0]);
        assert_eq!(ticks(&[0.0], 2.0, true), [0.0, 0.5]);
        assert_eq!(ticks(&[], 4.0, true), [0.0, 1.0]);
        for (value, compact, shown) in [
            (1_234_567.5, false, "1,234,567.5"),
            (-1000.0, false, "-1,000"),
            (12_000.0, true, "12K"),
            (2_500_000.0, true, "2.5M"),
            (0.0, true, "0"),
        ] {
            assert_eq!(number(value, compact), shown);
        }
    }

    #[test]
    fn names_and_colors_are_cut_and_mixed() {
        assert_eq!(short("A name that is long"), "A name that i…");
        assert_eq!(washed("#000000"), "#d9d9d9");
        assert!(measure_text(&fitted("A long title", 40.0, true, 13.0), true, 13.0) <= 40.0);
    }
}
