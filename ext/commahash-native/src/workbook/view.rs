//! How cells look: the text they show, its color, its side, and the lines around them.

use std::collections::HashMap;
use std::rc::Rc;

use ironcalc_base::colors::get_indexed_color;
use ironcalc_base::types::{
    Alignment, BorderItem, BorderStyle, Cell, Color, HorizontalAlignment, Style, VerticalAlignment,
};
use nsh_core::prelude::*;

use super::engine::{Engine, Inherited};
use super::value::{self, Value};

/// The side of its cell a text is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, PropEnum)]
pub enum NativeCellAlign {
    #[default]
    Left,
    Center,
    Right,
}

/// Whether a text is at the top, in the middle or at the bottom of its cell.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, PropEnum)]
pub enum NativeCellVerticalAlign {
    Top,
    Center,
    #[default]
    Bottom,
}

/// How a line at the side of a cell is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, PropEnum)]
pub enum NativeBorderStyle {
    #[default]
    Thin,
    Medium,
    Thick,
    Double,
    Dotted,
    Dashed,
}

/// A line at the side of a cell.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct NativeBorderLine {
    /// How the line is drawn.
    pub style: NativeBorderStyle,
    /// Its color as `#RRGGBB`.
    pub color: String,
}

/// The lines around a cell. Sides without a line are left out.
#[derive(Debug, Clone, PartialEq, Default, JsObject)]
pub struct NativeCellBorders {
    /// The line above.
    pub top: Option<NativeBorderLine>,
    /// The line on the right.
    pub right: Option<NativeBorderLine>,
    /// The line below.
    pub bottom: Option<NativeBorderLine>,
    /// The line on the left.
    pub left: Option<NativeBorderLine>,
}

impl NativeCellBorders {
    fn is_empty(&self) -> bool {
        self.top.is_none() && self.right.is_none() && self.bottom.is_none() && self.left.is_none()
    }
}

/// The look of a cell with its colors worked out.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Look {
    pub(super) bold: bool,
    pub(super) italic: bool,
    pub(super) underline: bool,
    pub(super) strike: bool,
    /// `None` is the usual color of text, or no background.
    pub(super) color: Option<String>,
    pub(super) background: Option<String>,
    pub(super) horizontal: HorizontalAlignment,
    pub(super) vertical: NativeCellVerticalAlign,
    pub(super) wrap: bool,
    pub(super) font_size: i32,
    pub(super) font_name: String,
    pub(super) borders: Option<NativeCellBorders>,
    pub(super) format: String,
}

/// What a cell shows.
pub(super) struct Shown {
    pub(super) text: String,
    pub(super) look: Rc<Look>,
    pub(super) align: NativeCellAlign,
    pub(super) numeric: bool,
    pub(super) error: bool,
    /// The color its number format gives it, which wins over that of the font.
    pub(super) color: Option<String>,
}

/// Works out how the cells of a sheet look, each look once.
pub(super) struct Viewer<'a> {
    engine: &'a Engine,
    index: usize,
    inherited: Inherited,
    looks: HashMap<i32, Rc<Look>>,
    rules: bool,
}

impl<'a> Viewer<'a> {
    pub(super) fn of(engine: &'a Engine, index: usize) -> Self {
        let sheet = engine.sheet(index);
        Self {
            engine,
            index,
            inherited: Inherited::of(sheet),
            looks: HashMap::new(),
            rules: !sheet.conditional_formatting.is_empty(),
        }
    }

    /// The look of a new workbook's cells, which is not worth mentioning.
    pub(super) fn plain(&mut self) -> Rc<Look> {
        self.look_of(0)
    }

    fn look_of(&mut self, index: i32) -> Rc<Look> {
        let engine = self.engine;
        let look = self
            .looks
            .entry(index)
            .or_insert_with(|| Rc::new(resolve(engine, &engine.style(index))));
        Rc::clone(look)
    }

    /// The look of a cell with what conditional formats add.
    fn look_at(&mut self, row: i32, col: i32, index: i32) -> Rc<Look> {
        let plain = self.look_of(index);
        if !self.rules {
            return plain;
        }
        let sheet = u32::try_from(self.index).unwrap_or(u32::MAX);
        let model = &self.engine.model;
        match model.get_extended_style_for_cell(sheet, row, col) {
            Ok(extended) if extended.style != self.engine.style(index) => {
                Rc::new(resolve(self.engine, &extended.style))
            }
            _ => plain,
        }
    }

    pub(super) fn look(&mut self, row: i32, col: i32, cell: Option<&Cell>) -> Rc<Look> {
        let index = cell.map_or_else(|| self.inherited.look(row, col), Cell::get_style);
        self.look_at(row, col, index)
    }

    /// What a cell shows; `cell` is what the sheet has at this place.
    pub(super) fn show(&mut self, row: i32, col: i32, cell: Option<&Cell>) -> Shown {
        let look = self.look(row, col, cell);
        let strings = &self.engine.model.workbook.shared_strings;
        let value = cell.map_or(Value::Empty, |c| value::value_of(c, strings));
        let mut color = None;
        let text = match value {
            Value::Number(number) => {
                let shown = value::show_number(number, &look.format);
                color = shown.color.map(get_indexed_color);
                match shown.error {
                    Some(_) => value::plain_number(number),
                    None => shown.text,
                }
            }
            ref value => value::show(value, &look.format),
        };
        let usual = match value {
            Value::Number(_) => NativeCellAlign::Right,
            Value::Bool(_) | Value::Error(_) => NativeCellAlign::Center,
            Value::Text(_) | Value::Empty => NativeCellAlign::Left,
        };
        Shown {
            text,
            align: match look.horizontal {
                HorizontalAlignment::General => usual,
                HorizontalAlignment::Center
                | HorizontalAlignment::CenterContinuous
                | HorizontalAlignment::Distributed => NativeCellAlign::Center,
                HorizontalAlignment::Right => NativeCellAlign::Right,
                HorizontalAlignment::Left
                | HorizontalAlignment::Justify
                | HorizontalAlignment::Fill => NativeCellAlign::Left,
            },
            numeric: matches!(value, Value::Number(_)),
            error: matches!(value, Value::Error(_)),
            look,
            color,
        }
    }

    /// Whether empty cells of a row or column can look like anything but nothing.
    pub(super) fn shows_empty_cells(&mut self) -> bool {
        let sheet = self.engine.sheet(self.index);
        self.rules
            || sheet.rows.iter().any(|r| r.custom_format)
            || sheet.cols.iter().any(|c| c.style.is_some_and(|s| s != 0))
    }
}

fn resolve(engine: &Engine, style: &Style) -> Look {
    let theme = &engine.model.workbook.theme;
    let rgb = |color: &Color| Some(color.to_rgb(theme)).filter(|rgb| !rgb.is_empty());
    let line = |item: &Option<BorderItem>| {
        item.as_ref().map(|item| NativeBorderLine {
            style: match item.style {
                BorderStyle::Thin => NativeBorderStyle::Thin,
                BorderStyle::Medium => NativeBorderStyle::Medium,
                BorderStyle::Thick => NativeBorderStyle::Thick,
                BorderStyle::Double => NativeBorderStyle::Double,
                BorderStyle::Dotted => NativeBorderStyle::Dotted,
                BorderStyle::SlantDashDot
                | BorderStyle::MediumDashed
                | BorderStyle::MediumDashDotDot
                | BorderStyle::MediumDashDot => NativeBorderStyle::Dashed,
            },
            color: rgb(&item.color).unwrap_or_else(|| "#000000".to_owned()),
        })
    };
    let borders = NativeCellBorders {
        top: line(&style.border.top),
        right: line(&style.border.right),
        bottom: line(&style.border.bottom),
        left: line(&style.border.left),
    };
    let alignment: Alignment = style.alignment.clone().unwrap_or_default();
    Look {
        bold: style.font.b,
        italic: style.font.i,
        underline: style.font.u,
        strike: style.font.strike,
        color: match &style.font.color {
            // The text color of the theme is that of any text.
            Color::Theme(1, tint) if *tint == 0.0 => None,
            color => rgb(color),
        },
        background: rgb(&style.fill.color),
        horizontal: alignment.horizontal,
        vertical: match alignment.vertical {
            VerticalAlignment::Top => NativeCellVerticalAlign::Top,
            VerticalAlignment::Center
            | VerticalAlignment::Distributed
            | VerticalAlignment::Justify => NativeCellVerticalAlign::Center,
            VerticalAlignment::Bottom => NativeCellVerticalAlign::Bottom,
        },
        wrap: alignment.wrap_text,
        font_size: style.font.sz,
        font_name: style.font.name.clone(),
        borders: Some(borders).filter(|b| !b.is_empty()),
        format: style.num_fmt.clone(),
    }
}
