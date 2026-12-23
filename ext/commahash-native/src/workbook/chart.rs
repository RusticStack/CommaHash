//! Charts: what they show, their parts in the file, and the numbers behind them.

use std::sync::Arc;

use nsh_core::prelude::*;

use super::engine::{Engine, to_i32};
use super::extras::Spot;
use super::ops;
use super::package::Rel;
use super::refs::{self, Axis, Edit, LAST_COL, LAST_ROW, Rect};
use super::value::{self, Value};
use super::xml::{Element, Node};

/// The most points of a series that are read or written.
const MAX_POINTS: i64 = 32_000;

/// Units of drawings in a pixel.
const EMU: f64 = 9525.0;

const CHART_NS: &str = "http://schemas.openxmlformats.org/drawingml/2006/chart";
const DRAWING_NS: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";
const RELS_NS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
pub(super) const SHEET_DRAWING_NS: &str =
    "http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing";

/// How a chart draws its numbers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, PropEnum)]
pub enum NativeChartKind {
    /// Upright bars.
    #[default]
    Column,
    /// Bars from left to right.
    Bar,
    Line,
    /// Lines with the space under them filled.
    Area,
    /// One series as parts of a whole.
    Pie,
    /// Points, with the first column as their horizontal position.
    Scatter,
}

/// The name of a series: a cell, or fixed text.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum SeriesName {
    Cell(String),
    Text(String),
}

/// One line, set of bars or set of points. References are formulas in A1 form without `=`.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Series {
    pub(super) name: Option<SeriesName>,
    pub(super) categories: Option<String>,
    pub(super) values: String,
}

/// The parts a chart was read from.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Source {
    pub(super) part: String,
    pub(super) xml: Element,
    /// The anchor in the drawing.
    pub(super) frame: Element,
    pub(super) rels: Vec<Rel>,
}

#[derive(Debug, Clone, PartialEq)]
pub(super) struct Chart {
    pub(super) id: u32,
    /// The id of the sheet it is on.
    pub(super) sheet: u32,
    pub(super) kind: NativeChartKind,
    pub(super) stacked: bool,
    pub(super) title: String,
    pub(super) series: Vec<Series>,
    /// The block of cells it was made from, or that holds everything it shows.
    pub(super) range: String,
    pub(super) has_header: bool,
    /// Its top left cell, 1-based, the distance from it and its size in pixels.
    pub(super) at: Spot,
    pub(super) offset: (f64, f64),
    pub(super) size: (f64, f64),
    /// What it was read from, as long as that still draws the same chart.
    pub(super) source: Option<Arc<Source>>,
}

impl Chart {
    /// The chart after an edit, or `None` if nothing changes. `own` is the name of its sheet.
    pub(super) fn followed(&self, edit: &Edit, own: &str) -> Option<Self> {
        let mut chart = self.clone();
        let follow = |text: &mut String| {
            if let Some(new) = edit.formula(text, own) {
                *text = new;
            }
        };
        follow(&mut chart.range);
        for series in &mut chart.series {
            follow(&mut series.values);
            if let Some(categories) = &mut series.categories {
                follow(categories);
            }
            if let Some(SeriesName::Cell(cell)) = &mut series.name {
                follow(cell);
            }
        }
        if let Edit::Shift { sheet, shift } = edit
            && refs::same_sheet(sheet, own)
        {
            match shift.axis {
                Axis::Row => chart.at.0 = shift.index(chart.at.0).unwrap_or(shift.at),
                Axis::Col => chart.at.1 = shift.index(chart.at.1).unwrap_or(shift.at),
            }
        }
        if chart.series != self.series
            && let Some(source) = &self.source
        {
            let mut source = source.as_ref().clone();
            source.xml.walk_mut(&mut |e| {
                if e.local() == "f"
                    && let Some(new) = edit.formula(&e.text(), own)
                {
                    e.set_text(&new);
                }
            });
            chart.source = Some(Arc::new(source));
        }
        (chart != *self).then_some(chart)
    }
}

impl Chart {
    /// Whether every row of its cells is a series.
    pub(super) fn is_by_rows(&self) -> bool {
        let values = self.series.first().and_then(|s| block_of(&s.values));
        values.is_some_and(|(_, rect)| rect.rows() == 1 && rect.cols() > 1)
    }

    /// Gives the chart another title and leaves the rest of its look alone.
    pub(super) fn set_title(&mut self, text: &str) {
        text.clone_into(&mut self.title);
        let Some(source) = &self.source else {
            return;
        };
        let mut source = source.as_ref().clone();
        if let Some(chart) = source.xml.find_mut("chart") {
            let gone = |n: &Node| matches!(n, Node::Element(e) if matches!(e.local(), "title" | "autoTitleDeleted"));
            chart.children.retain(|n| !gone(n));
            let spaces = |e: Element| e.with("xmlns:c", CHART_NS).with("xmlns:a", DRAWING_NS);
            let deleted = if text.is_empty() { "1" } else { "0" };
            let deleted = Element::new("c:autoTitleDeleted").with("val", deleted);
            chart.children.insert(0, Node::Element(spaces(deleted)));
            if !text.is_empty() {
                chart.children.insert(0, Node::Element(spaces(title(text))));
            }
        }
        self.source = Some(Arc::new(source));
    }
}

/// Reads a chart part, or `None` if it shows something that is not drawn here.
pub(super) fn read(xml: &Element) -> Option<Chart> {
    let chart = xml.find("chart")?;
    let plot = chart.find("plotArea")?;
    let mut groups = plot.elements().filter(|e| e.local().ends_with("Chart"));
    let group = groups.next()?;
    if groups.next().is_some() {
        return None;
    }
    let value = |e: &Element, name: &str| -> Option<String> {
        Some(e.find(name)?.attr("val").unwrap_or_default().to_owned())
    };
    let kind = match group.local() {
        "barChart" if value(group, "barDir").as_deref() == Some("bar") => NativeChartKind::Bar,
        "barChart" => NativeChartKind::Column,
        "lineChart" => NativeChartKind::Line,
        "areaChart" => NativeChartKind::Area,
        "pieChart" => NativeChartKind::Pie,
        "scatterChart" => NativeChartKind::Scatter,
        _ => return None,
    };
    let stacked = match value(group, "grouping").as_deref() {
        Some("percentStacked") => return None,
        Some("stacked") => true,
        _ => false,
    };
    let formula = |e: Option<&Element>| -> Option<String> {
        let data = e?.elements().next()?;
        let text = data.find("f")?.text();
        let text = text.trim();
        // One block of cells on one sheet; anything else is only carried along.
        let refs = refs::find_refs(text);
        let whole = refs.len() == 1 && refs[0].start == 0 && refs[0].end == text.len();
        (whole && !refs[0].foreign && refs[0].sheet.is_some()).then(|| text.to_owned())
    };
    let (categories, values) = if kind == NativeChartKind::Scatter {
        ("xVal", "yVal")
    } else {
        ("cat", "val")
    };
    let mut series = Vec::new();
    for ser in group.elements().filter(|e| e.local() == "ser") {
        let name = ser.find("tx").and_then(|tx| match formula(Some(tx)) {
            Some(cell) => Some(SeriesName::Cell(cell)),
            None => Some(SeriesName::Text(tx.find("v")?.text())),
        });
        let named = ser.find(categories);
        let cells = formula(named);
        if named.is_some() && cells.is_none() {
            return None;
        }
        series.push(Series {
            name,
            categories: cells,
            values: formula(ser.find(values))?,
        });
    }
    if series.is_empty() {
        return None;
    }

    let mut title = String::new();
    if let Some(e) = chart.find("title") {
        e.walk(&mut |e| {
            if e.local() == "t" || e.local() == "v" {
                title.push_str(&e.text());
            }
        });
    }
    let mut all: Option<(String, Rect)> = None;
    let mut same = true;
    let cells = series.iter().flat_map(|s| {
        let name = match &s.name {
            Some(SeriesName::Cell(cell)) => Some(cell),
            _ => None,
        };
        [Some(&s.values), s.categories.as_ref(), name]
    });
    for text in cells.flatten() {
        let Some((sheet, rect)) = block_of(text) else {
            continue;
        };
        all = Some(match all {
            None => (sheet, rect),
            Some((first, whole)) => {
                same &= refs::same_sheet(&first, &sheet);
                (first, whole.union(&rect))
            }
        });
    }
    let (sheet, rect) = all.filter(|_| same)?;
    Some(Chart {
        id: 0,
        sheet: 0,
        kind,
        stacked,
        title,
        has_header: series
            .iter()
            .any(|s| matches!(s.name, Some(SeriesName::Cell(_)))),
        series,
        range: format!("{}!{}", refs::quote_sheet(&sheet), rect.to_a1()),
        at: (1, 1),
        offset: (0.0, 0.0),
        size: (480.0, 288.0),
        source: None,
    })
}

/// The sheet and the cells a reference names.
pub(super) fn block_of(text: &str) -> Option<(String, Rect)> {
    let token = refs::find_refs(text).into_iter().next()?;
    Some((token.sheet.clone()?, token.rect()?))
}

/// Sizes of the columns or rows of a sheet in pixels, to turn positions into cells and back.
pub(super) struct Sizes {
    default: f64,
    last: i32,
    /// Stretches with another size, in order.
    spans: Vec<(i32, i32, f64)>,
}

impl Sizes {
    pub(super) fn of(engine: &Engine, index: usize, axis: Axis) -> Self {
        let sheet = engine.sheet(index);
        let mut spans: Vec<(i32, i32, f64)> = match axis {
            Axis::Col => {
                let cols = sheet.cols.iter();
                cols.filter(|c| c.custom_width || c.hidden)
                    .map(|c| {
                        let px = if c.hidden {
                            0.0
                        } else {
                            ops::width_to_px(c.width)
                        };
                        (c.min, c.max, px)
                    })
                    .collect()
            }
            Axis::Row => {
                let rows = sheet.rows.iter();
                rows.filter(|r| r.custom_height || r.hidden)
                    .map(|r| {
                        let px = if r.hidden {
                            0.0
                        } else {
                            ops::height_to_px(r.height)
                        };
                        (r.r, r.r, px)
                    })
                    .collect()
            }
        };
        spans.sort_by_key(|s| s.0);
        let (default, last) = match axis {
            Axis::Col => (ops::width_to_px(engine.default_width(index)), LAST_COL),
            Axis::Row => (ops::height_to_px(engine.default_height(index)), LAST_ROW),
        };
        Self {
            default,
            last,
            spans,
        }
    }

    pub(super) fn default(&self) -> f64 {
        self.default
    }

    pub(super) fn spans(&self) -> &[(i32, i32, f64)] {
        &self.spans
    }

    pub(super) fn size(&self, i: i32) -> f64 {
        let at = self.spans.partition_point(|s| s.1 < i);
        match self.spans.get(at) {
            Some((first, _, px)) if *first <= i => *px,
            _ => self.default,
        }
    }

    /// The distance of a row or column from the start of the sheet.
    pub(super) fn start(&self, i: i32) -> f64 {
        let mut total = f64::from(i - 1) * self.default;
        for &(first, last, px) in &self.spans {
            if first >= i {
                break;
            }
            total += f64::from(last.min(i - 1) - first + 1) * (px - self.default);
        }
        total
    }

    /// The row or column at a distance from the start, and how far into it that is.
    pub(super) fn locate(&self, px: f64) -> (i32, f64) {
        let (mut low, mut high) = (1, self.last);
        while low < high {
            let middle = low + (high - low + 1) / 2;
            if self.start(middle) <= px {
                low = middle;
            } else {
                high = middle - 1;
            }
        }
        (low, (px - self.start(low)).max(0.0).min(self.size(low)))
    }
}

/// The cell a picture starts in, the distance from its corner and the size.
pub(super) type Place = (Spot, (f64, f64), (f64, f64));

/// Reads where an anchor puts its picture.
pub(super) fn read_anchor(anchor: &Element, cols: &Sizes, rows: &Sizes) -> Option<Place> {
    let number = |e: &Element, path: &[&str]| -> Option<f64> {
        let value: f64 = e.path(path)?.text().trim().parse().ok()?;
        value.is_finite().then_some(value)
    };
    let corner = |name: &str| -> Option<(i32, i32, f64, f64)> {
        let end = anchor.find(name)?;
        let cell = |tag: &str, last: i32| -> Option<i32> {
            let i: i32 = end.find(tag)?.text().trim().parse().ok()?;
            Some(i.clamp(0, last - 1) + 1)
        };
        let off = |tag: &str| number(end, &[tag]).unwrap_or(0.0) / EMU;
        Some((
            cell("row", LAST_ROW)?,
            cell("col", LAST_COL)?,
            off("rowOff"),
            off("colOff"),
        ))
    };
    let (row, col, down, right) = corner("from")?;
    let size = if let Some((to_row, to_col, to_down, to_right)) = corner("to") {
        let width = cols.start(to_col) + to_right - cols.start(col) - right;
        let height = rows.start(to_row) + to_down - rows.start(row) - down;
        (width, height)
    } else {
        let ext = anchor.find("ext")?;
        let side = |name: &str| ext.attr(name)?.parse::<f64>().ok();
        (side("cx")? / EMU, side("cy")? / EMU)
    };
    let clamp = |px: f64| px.round().clamp(16.0, 10_000.0);
    let size = (clamp(size.0), clamp(size.1));
    Some(((row, col), (right.max(0.0), down.max(0.0)), size))
}

fn emu(px: f64) -> String {
    format!("{:.0}", px * EMU)
}

fn anchor_corner(name: &str, (row, col): Spot, (right, down): (f64, f64)) -> Element {
    Element::new(name)
        .text_child("xdr:col", col - 1)
        .text_child("xdr:colOff", emu(right))
        .text_child("xdr:row", row - 1)
        .text_child("xdr:rowOff", emu(down))
}

impl Chart {
    /// The anchor of the chart in the drawing of its sheet. `rel` is the id of its part there and
    /// `number` tells it from the other shapes.
    pub(super) fn anchor(&self, rel: &str, number: usize, cols: &Sizes, rows: &Sizes) -> Element {
        let (down, right) = (self.offset.1, self.offset.0);
        let to = || {
            let (col, right) = cols.locate(cols.start(self.at.1) + right + self.size.0);
            let (row, down) = rows.locate(rows.start(self.at.0) + down + self.size.1);
            ((row, col), (right, down))
        };
        if let Some(source) = &self.source {
            let mut anchor = source.frame.clone();
            // The prefix of the drawing may be another one.
            let prefix = anchor.name.split_once(':').map(|(p, _)| p.to_owned());
            let rename = |e: Element| {
                let mut e = e;
                e.walk_mut(&mut |e| {
                    let local = e.local().to_owned();
                    e.name = match &prefix {
                        Some(prefix) => format!("{prefix}:{local}"),
                        None => local,
                    };
                });
                e
            };
            for (name, corner) in [("from", Some((self.at, self.offset))), ("to", Some(to()))] {
                if let (Some(slot), Some((cell, offset))) = (anchor.find_mut(name), corner) {
                    *slot = rename(anchor_corner(name, cell, offset));
                }
            }
            if let Some(ext) = anchor.find_mut("ext") {
                ext.set("cx", emu(self.size.0));
                ext.set("cy", emu(self.size.1));
            }
            anchor.walk_mut(&mut |e| {
                if e.local() == "chart"
                    && let Some(id) = e.attrs.iter_mut().find(|(n, _)| n.ends_with(":id"))
                {
                    rel.clone_into(&mut id.1);
                }
            });
            return anchor;
        }
        let zero = || {
            Element::new("xdr:xfrm")
                .child(Element::new("a:off").with("x", 0).with("y", 0))
                .child(Element::new("a:ext").with("cx", 0).with("cy", 0))
        };
        let properties = Element::new("xdr:nvGraphicFramePr")
            .child(
                Element::new("xdr:cNvPr")
                    .with("id", number + 1)
                    .with("name", format!("Chart {number}")),
            )
            .child(Element::new("xdr:cNvGraphicFramePr"));
        let graphic = Element::new("a:graphic").child(
            Element::new("a:graphicData").with("uri", CHART_NS).child(
                Element::new("c:chart")
                    .with("xmlns:c", CHART_NS)
                    .with("xmlns:r", RELS_NS)
                    .with("r:id", rel),
            ),
        );
        let (to_cell, to_offset) = to();
        Element::new("xdr:twoCellAnchor")
            .with("xmlns:xdr", SHEET_DRAWING_NS)
            .with("xmlns:a", DRAWING_NS)
            .with("editAs", "oneCell")
            .child(anchor_corner("xdr:from", self.at, self.offset))
            .child(anchor_corner("xdr:to", to_cell, to_offset))
            .child(
                Element::new("xdr:graphicFrame")
                    .with("macro", "")
                    .child(properties)
                    .child(zero())
                    .child(graphic),
            )
            .child(Element::new("xdr:clientData"))
    }

    /// The part that draws the chart.
    pub(super) fn part(&self, engine: &Engine) -> Element {
        if let Some(source) = &self.source {
            let mut xml = source.xml.clone();
            xml.walk_mut(&mut |e| refresh_cache(e, engine));
            return xml;
        }
        self.drawn(engine)
    }

    fn drawn(&self, engine: &Engine) -> Element {
        let val = |name: &str, value: &str| Element::new(name).with("val", value);
        let scatter = self.kind == NativeChartKind::Scatter;
        let pie = self.kind == NativeChartKind::Pie;
        let bars = matches!(self.kind, NativeChartKind::Column | NativeChartKind::Bar);
        let mut group = Element::new(match self.kind {
            NativeChartKind::Column | NativeChartKind::Bar => "c:barChart",
            NativeChartKind::Line => "c:lineChart",
            NativeChartKind::Area => "c:areaChart",
            NativeChartKind::Pie => "c:pieChart",
            NativeChartKind::Scatter => "c:scatterChart",
        });
        if bars {
            let side = if self.kind == NativeChartKind::Bar {
                "bar"
            } else {
                "col"
            };
            group = group.child(val("c:barDir", side));
        }
        if scatter {
            group = group.child(val("c:scatterStyle", "lineMarker"));
        } else if !pie {
            let grouping = match (self.stacked, bars) {
                (true, _) => "stacked",
                (false, true) => "clustered",
                (false, false) => "standard",
            };
            group = group.child(val("c:grouping", grouping));
        }
        group = group.child(val("c:varyColors", if pie { "1" } else { "0" }));

        // The colors of the theme, in its order.
        for (at, series) in self.series.iter().enumerate() {
            let accent = format!("accent{}", at % 6 + 1);
            let fill = || {
                Element::new("a:solidFill").child(Element::new("a:schemeClr").with("val", &accent))
            };
            let mut ser = Element::new("c:ser")
                .child(val("c:idx", &at.to_string()))
                .child(val("c:order", &at.to_string()));
            match &series.name {
                Some(SeriesName::Cell(cell)) => {
                    ser = ser.child(Element::new("c:tx").child(text_ref(engine, cell)));
                }
                Some(SeriesName::Text(text)) => {
                    ser = ser.child(Element::new("c:tx").text_child("c:v", text));
                }
                None => {}
            }
            let line = Element::new("a:ln")
                .with("w", 28_575)
                .with("cap", "rnd")
                .child(fill());
            match self.kind {
                NativeChartKind::Line => {
                    ser = ser
                        .child(Element::new("c:spPr").child(line.child(Element::new("a:round"))))
                        .child(Element::new("c:marker").child(val("c:symbol", "none")));
                }
                NativeChartKind::Scatter => {
                    let none = Element::new("a:ln")
                        .with("w", 19_050)
                        .child(Element::new("a:noFill"));
                    let marker = Element::new("c:marker")
                        .child(val("c:symbol", "circle"))
                        .child(val("c:size", "6"))
                        .child(Element::new("c:spPr").child(fill()));
                    ser = ser.child(Element::new("c:spPr").child(none)).child(marker);
                }
                NativeChartKind::Pie => {}
                _ => ser = ser.child(Element::new("c:spPr").child(fill())),
            }
            if bars {
                ser = ser.child(val("c:invertIfNegative", "0"));
            }
            let (categories, values) = if scatter {
                ("c:xVal", "c:yVal")
            } else {
                ("c:cat", "c:val")
            };
            if let Some(cells) = &series.categories {
                let data = if all_numbers(engine, cells) {
                    number_ref(engine, cells)
                } else {
                    text_ref(engine, cells)
                };
                ser = ser.child(Element::new(categories).child(data));
            }
            ser = ser.child(Element::new(values).child(number_ref(engine, &series.values)));
            if matches!(self.kind, NativeChartKind::Line | NativeChartKind::Scatter) {
                ser = ser.child(val("c:smooth", "0"));
            }
            group = group.child(ser);
        }

        if bars {
            group = group.child(val("c:gapWidth", if self.stacked { "80" } else { "120" }));
            if self.stacked {
                group = group.child(val("c:overlap", "100"));
            }
        }
        if self.kind == NativeChartKind::Line {
            group = group.child(val("c:marker", "1"));
        }
        let mut plot = Element::new("c:plotArea").child(Element::new("c:layout"));
        if pie {
            plot = plot.child(group.child(val("c:firstSliceAng", "0")));
        } else {
            let (first, second) = ("500000001", "500000002");
            group = group
                .child(val("c:axId", first))
                .child(val("c:axId", second));
            plot = plot.child(group);
            let sideways = self.kind == NativeChartKind::Bar;
            let (first_side, second_side) = if sideways { ("l", "b") } else { ("b", "l") };
            plot = plot
                .child(axis(!scatter, first, second, first_side, bars))
                .child(axis(false, second, first, second_side, bars));
        }

        let mut chart = Element::new("c:chart");
        if !self.title.is_empty() {
            chart = chart.child(title(&self.title));
        }
        chart = chart
            .child(val(
                "c:autoTitleDeleted",
                if self.title.is_empty() { "1" } else { "0" },
            ))
            .child(plot);
        if pie || self.series.len() > 1 {
            chart = chart.child(
                Element::new("c:legend")
                    .child(val("c:legendPos", if pie { "r" } else { "b" }))
                    .child(val("c:overlay", "0")),
            );
        }
        chart = chart
            .child(val("c:plotVisOnly", "1"))
            .child(val("c:dispBlanksAs", "gap"));
        Element::new("c:chartSpace")
            .with("xmlns:c", CHART_NS)
            .with("xmlns:a", DRAWING_NS)
            .with("xmlns:r", RELS_NS)
            .child(val("c:roundedCorners", "0"))
            .child(chart)
    }
}

fn axis(names: bool, id: &str, other: &str, side: &str, bars: bool) -> Element {
    let val = |name: &str, value: &str| Element::new(name).with("val", value);
    let grey = |shade: &str| {
        let color = Element::new("a:schemeClr")
            .with("val", "tx1")
            .child(Element::new("a:lumMod").with("val", shade))
            .child(Element::new("a:lumOff").with("val", 100_000 - shade.parse().unwrap_or(0)));
        let line = Element::new("a:ln")
            .with("w", 9525)
            .child(Element::new("a:solidFill").child(color));
        Element::new("c:spPr").child(line)
    };
    let mut axis = Element::new(if names { "c:catAx" } else { "c:valAx" })
        .child(val("c:axId", id))
        .child(Element::new("c:scaling").child(val("c:orientation", "minMax")))
        .child(val("c:delete", "0"))
        .child(val("c:axPos", side));
    if !names && side != "b" || !names && bars {
        axis = axis.child(Element::new("c:majorGridlines").child(grey("15000")));
    }
    axis = axis
        .child(
            Element::new("c:numFmt")
                .with("formatCode", "General")
                .with("sourceLinked", "1"),
        )
        .child(val("c:majorTickMark", "none"))
        .child(val("c:minorTickMark", "none"))
        .child(val("c:tickLblPos", "nextTo"))
        .child(grey("25000"))
        .child(val("c:crossAx", other))
        .child(val("c:crosses", "autoZero"));
    if names {
        axis.child(val("c:auto", "1"))
            .child(val("c:lblAlgn", "ctr"))
            .child(val("c:lblOffset", "100"))
            .child(val("c:noMultiLvlLbl", "0"))
    } else {
        axis.child(val(
            "c:crossBetween",
            if bars { "between" } else { "midCat" },
        ))
    }
}

fn title(text: &str) -> Element {
    let run = Element::new("a:r")
        .child(Element::new("a:rPr").with("lang", "en-US"))
        .text_child("a:t", text);
    let paragraph = Element::new("a:p")
        .child(Element::new("a:pPr").child(Element::new("a:defRPr").with("sz", 1400).with("b", 0)))
        .child(run);
    let rich = Element::new("c:rich")
        .child(Element::new("a:bodyPr"))
        .child(Element::new("a:lstStyle"))
        .child(paragraph);
    Element::new("c:title")
        .child(Element::new("c:tx").child(rich))
        .child(Element::new("c:overlay").with("val", "0"))
}

/// The cells a reference of a chart names, limited to what can be shown.
fn cells_of(engine: &Engine, text: &str) -> Option<(usize, Rect)> {
    let (sheet, rect) = block_of(text)?;
    let index = engine.index_by_name(&sheet)?;
    let used = engine.used(engine.id(index));
    // Whole columns end with the last cell in use.
    let mut rect = Rect {
        r2: if rect.all_rows() {
            used.0.max(1)
        } else {
            rect.r2
        },
        c2: if rect.all_cols() {
            used.1.max(1)
        } else {
            rect.c2
        },
        ..rect
    };
    if rect.count() > MAX_POINTS {
        if rect.cols() == 1 {
            rect.r2 = rect.r1 + to_i32(usize::try_from(MAX_POINTS).unwrap_or(1)) - 1;
        } else if rect.rows() > 1 {
            return None;
        }
    }
    Some((index, rect))
}

/// Calls `visit` with the value and number format of every cell a reference names.
fn each_value(engine: &Engine, text: &str, visit: &mut dyn FnMut(&Value<'_>, i32)) {
    let Some((index, rect)) = cells_of(engine, text) else {
        return;
    };
    let strings = &engine.model.workbook.shared_strings;
    for row in rect.r1..=rect.r2 {
        for col in rect.c1..=rect.c2 {
            match engine.sheet(index).sheet_data.cell(row, col) {
                Some(cell) => visit(&value::value_of(&cell, strings), cell.get_style()),
                None => visit(&Value::Empty, 0),
            }
        }
    }
}

/// Whether the cells hold numbers that are no dates, and nothing else.
fn all_numbers(engine: &Engine, text: &str) -> bool {
    let (mut any, mut other) = (false, false);
    each_value(engine, text, &mut |value, _| match value {
        Value::Number(_) => any = true,
        Value::Empty => {}
        _ => other = true,
    });
    any && !other
}

fn cache(name: &str, format: Option<String>, points: Vec<Option<String>>) -> Element {
    let mut cache = Element::new(name);
    if let Some(format) = format {
        cache = cache.text_child("c:formatCode", format);
    }
    cache = cache.child(Element::new("c:ptCount").with("val", points.len()));
    for (at, point) in points.into_iter().enumerate() {
        if let Some(point) = point {
            let point = Element::new("c:pt")
                .with("idx", at)
                .text_child("c:v", point);
            cache = cache.child(point);
        }
    }
    cache
}

fn text_points(engine: &Engine, cells: &str) -> Vec<Option<String>> {
    let mut points = Vec::new();
    each_value(engine, cells, &mut |value, look| {
        points.push(match value {
            Value::Empty => None,
            value => Some(value::show(value, &engine.style(look).num_fmt)),
        });
    });
    points
}

fn number_points(engine: &Engine, cells: &str) -> (String, Vec<Option<f64>>) {
    let mut points = Vec::new();
    let mut format = None;
    each_value(engine, cells, &mut |value, look| {
        points.push(match value {
            Value::Number(number) => {
                format.get_or_insert(look);
                Some(*number)
            }
            _ => None,
        });
    });
    let format = format.map_or_else(|| "general".to_owned(), |look| engine.style(look).num_fmt);
    let format = if format.eq_ignore_ascii_case("general") {
        "General".to_owned()
    } else {
        format
    };
    (format, points)
}

fn text_ref(engine: &Engine, cells: &str) -> Element {
    Element::new("c:strRef")
        .text_child("c:f", cells)
        .child(cache("c:strCache", None, text_points(engine, cells)))
}

fn number_ref(engine: &Engine, cells: &str) -> Element {
    let (format, points) = number_points(engine, cells);
    let points = points
        .into_iter()
        .map(|p| p.map(|n| n.to_string()))
        .collect();
    Element::new("c:numRef")
        .text_child("c:f", cells)
        .child(cache("c:numCache", Some(format), points))
}

/// Brings the numbers and texts a chart part repeats up to date with the cells they come from.
fn refresh_cache(e: &mut Element, engine: &Engine) {
    let (kind, fresh): (&str, fn(&Engine, &str) -> Element) = match e.local() {
        "numRef" => ("numCache", number_ref),
        "strRef" => ("strCache", text_ref),
        _ => return,
    };
    let Some(cells) = e.find("f").map(Element::text) else {
        return;
    };
    if cells_of(engine, &cells).is_none() {
        return;
    }
    let prefix = e.name.split_once(':').map(|(p, _)| p.to_owned());
    let fresh = fresh(engine, &cells);
    let Some(mut new) = fresh.find(kind).cloned() else {
        return;
    };
    new.walk_mut(&mut |e| {
        let local = e.local().to_owned();
        e.name = match &prefix {
            Some(prefix) => format!("{prefix}:{local}"),
            None => local,
        };
    });
    match e.find_mut(kind) {
        Some(old) => {
            // Its own number format stays.
            if let (Some(from), Some(to)) =
                (old.find("formatCode").cloned(), new.find_mut("formatCode"))
            {
                *to = from;
            }
            *old = new;
        }
        None => e.children.push(Node::Element(new)),
    }
}

/// How a new chart divides a block of cells into series.
pub(super) fn series_of(
    engine: &Engine,
    index: usize,
    rect: Rect,
    has_header: bool,
    by_rows: bool,
    kind: NativeChartKind,
) -> Vec<Series> {
    let name = refs::quote_sheet(&engine.sheet(index).name);
    let full = Rect {
        r2: if rect.all_rows() {
            engine.used(engine.id(index)).0.max(rect.r1)
        } else {
            rect.r2
        },
        ..rect
    };
    // Seen as if the series were columns: `lines` across, `points` down.
    let (lines, points) = if by_rows {
        (full.rows(), full.cols())
    } else {
        (full.cols(), full.rows())
    };
    let first = i32::from(has_header && points > 1);
    let block = |line: i32, from: i32, to: i32| {
        let rect = if by_rows {
            Rect {
                r1: full.r1 + line,
                r2: full.r1 + line,
                c1: full.c1 + from,
                c2: full.c1 + to,
            }
        } else {
            Rect {
                r1: full.r1 + from,
                r2: full.r1 + to,
                c1: full.c1 + line,
                c2: full.c1 + line,
            }
        };
        format!("{name}!{}", rect.to_absolute())
    };
    // The first line names the points if it holds texts or dates, or has no header itself.
    let leads = lines > 1 && {
        let mut names = kind == NativeChartKind::Scatter;
        each_value(engine, &block(0, first, points - 1), &mut |value, look| {
            names |= match value {
                Value::Text(_) => true,
                Value::Number(_) => value::is_moment(&engine.style(look).num_fmt),
                _ => false,
            };
        });
        if first == 1 {
            each_value(engine, &block(0, 0, 0), &mut |value, _| {
                names |= matches!(value, Value::Empty);
            });
        }
        names
    };
    let skip = i32::from(leads);
    let count = if kind == NativeChartKind::Pie {
        1
    } else {
        (lines - skip).min(255)
    };
    (skip..skip + count)
        .map(|line| Series {
            name: (first == 1).then(|| SeriesName::Cell(block(line, 0, 0))),
            categories: leads.then(|| block(0, first, points - 1)),
            values: block(line, first, points - 1),
        })
        .collect()
}

type Numbers = Vec<Option<f64>>;

/// What a chart shows, as numbers and names.
pub(super) struct ChartValues {
    pub(super) categories: Vec<String>,
    /// The name of each series, its values and, in a scatter chart, where they stand across.
    pub(super) series: Vec<(String, Numbers, Numbers)>,
}

pub(super) fn values_of(engine: &Engine, chart: &Chart) -> ChartValues {
    let mut categories = Vec::new();
    let mut series = Vec::new();
    for (at, one) in chart.series.iter().enumerate() {
        let name = match &one.name {
            Some(SeriesName::Text(text)) => text.clone(),
            Some(SeriesName::Cell(cell)) => {
                let texts = text_points(engine, cell).into_iter().flatten();
                texts.collect::<Vec<_>>().join(" ")
            }
            None => format!("Series {}", at + 1),
        };
        let (_, values) = number_points(engine, &one.values);
        let mut across = Vec::new();
        if let Some(cells) = &one.categories {
            if chart.kind == NativeChartKind::Scatter {
                across = number_points(engine, cells).1;
            }
            if categories.is_empty() {
                let texts = text_points(engine, cells).into_iter();
                categories = texts.map(Option::unwrap_or_default).collect();
            }
        }
        series.push((name, values, across));
    }
    let longest = series.iter().map(|s| s.1.len()).max().unwrap_or(0);
    for at in categories.len()..longest {
        categories.push((at + 1).to_string());
    }
    ChartValues { categories, series }
}
