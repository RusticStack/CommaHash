//! Looks of cells. A look is an index into the formats of the workbook; changing one property makes a
//! new format from the old one and remembers where it came from, so that what IronCalc does not know
//! (rotation, protection, dashed lines) is still there when the file is saved.

use std::collections::{HashMap, HashSet};

use ironcalc_base::number_format::{get_default_num_fmt_id, get_num_fmt};
use ironcalc_base::types::{
    Alignment, Border, BorderItem, BorderStyle, CellXfs, Color, HorizontalAlignment, NumFmt, Style,
    Styles, VerticalAlignment,
};

/// Custom number formats have ids from here on.
const FIRST_FORMAT_ID: i32 = 164;

/// Which format, font and border each new one was made from.
#[derive(Debug, Clone, Default)]
pub(super) struct Origins {
    pub(super) formats: HashMap<i32, i32>,
    pub(super) fonts: HashMap<i32, i32>,
    pub(super) borders: HashMap<i32, i32>,
    /// Fills of the opened file with a pattern. Only the color of a fill is known here.
    pub(super) patterns: HashSet<i32>,
}

/// The one an entry goes back to.
pub(super) fn root_of(origins: &HashMap<i32, i32>, index: i32) -> i32 {
    origins.get(&index).copied().unwrap_or(index)
}

/// The look an index stands for.
pub(super) fn style_of(styles: &Styles, index: i32) -> Style {
    let xf = usize::try_from(index)
        .ok()
        .and_then(|i| styles.cell_xfs.get(i))
        .or_else(|| styles.cell_xfs.first());
    let Some(xf) = xf else {
        return Style::default();
    };
    fn part<T: Clone + Default>(list: &[T], id: i32) -> T {
        let at = usize::try_from(id).unwrap_or(0);
        list.get(at).cloned().unwrap_or_default()
    }
    Style {
        alignment: xf.alignment.clone(),
        num_fmt: get_num_fmt(xf.num_fmt_id, &styles.num_fmts),
        fill: part(&styles.fills, xf.fill_id),
        font: part(&styles.fonts, xf.font_id),
        border: part(&styles.borders, xf.border_id),
        quote_prefix: xf.quote_prefix,
    }
}

/// The index of an entry equal to `new` with the same root as `old`, added if there is none.
fn place<T: PartialEq>(
    list: &mut Vec<T>,
    origins: &mut HashMap<i32, i32>,
    old: i32,
    new: T,
) -> i32 {
    let root = root_of(origins, old);
    let found = (0i32..)
        .zip(list.iter())
        .find(|(i, item)| **item == new && root_of(origins, *i) == root);
    if let Some((index, _)) = found {
        return index;
    }
    list.push(new);
    let index = i32::try_from(list.len() - 1).unwrap_or(0);
    origins.insert(index, root);
    index
}

fn format_id(styles: &mut Styles, code: &str) -> i32 {
    if code.eq_ignore_ascii_case("general") {
        return 0;
    }
    if let Some(id) = get_default_num_fmt_id(code) {
        return id;
    }
    let mut own = styles.num_fmts.iter();
    if let Some(format) = own.find(|f| f.format_code == code && f.num_fmt_id >= FIRST_FORMAT_ID) {
        return format.num_fmt_id;
    }
    let last = styles.num_fmts.iter().map(|f| f.num_fmt_id).max();
    let id = last.map_or(FIRST_FORMAT_ID, |id| {
        id.saturating_add(1).max(FIRST_FORMAT_ID)
    });
    styles.num_fmts.push(NumFmt {
        num_fmt_id: id,
        format_code: code.to_owned(),
    });
    id
}

/// The index of the look `index` after `change`.
pub(super) fn restyle(
    styles: &mut Styles,
    origins: &mut Origins,
    index: i32,
    change: impl FnOnce(&mut Style),
) -> i32 {
    let old = style_of(styles, index);
    let mut new = old.clone();
    change(&mut new);
    if new == old {
        return index;
    }
    let base = usize::try_from(index)
        .ok()
        .and_then(|i| styles.cell_xfs.get(i));
    let mut xf = base.cloned().unwrap_or_default();
    if new.font != old.font {
        xf.font_id = place(&mut styles.fonts, &mut origins.fonts, xf.font_id, new.font);
        xf.apply_font = true;
    }
    if new.fill != old.fill {
        // The first two fills are fixed: none, and a grey pattern.
        let found = (0i32..)
            .zip(styles.fills.iter())
            .find(|(i, fill)| **fill == new.fill && *i != 1 && !origins.patterns.contains(i));
        xf.fill_id = match found {
            Some((id, _)) => id,
            None => {
                styles.fills.push(new.fill);
                i32::try_from(styles.fills.len() - 1).unwrap_or(0)
            }
        };
        xf.apply_fill = true;
    }
    if new.border != old.border {
        let borders = &mut styles.borders;
        xf.border_id = place(borders, &mut origins.borders, xf.border_id, new.border);
        xf.apply_border = true;
    }
    if new.num_fmt != old.num_fmt {
        xf.num_fmt_id = format_id(styles, &new.num_fmt);
        xf.apply_number_format = true;
    }
    if new.alignment != old.alignment {
        xf.alignment = new.alignment;
        xf.apply_alignment = true;
    }
    xf.quote_prefix = new.quote_prefix;

    let root = root_of(&origins.formats, index);
    let same = |a: &CellXfs| {
        (a.xf_id, a.num_fmt_id, a.font_id, a.fill_id, a.border_id)
            == (
                xf.xf_id,
                xf.num_fmt_id,
                xf.font_id,
                xf.fill_id,
                xf.border_id,
            )
            && a.quote_prefix == xf.quote_prefix
            && a.alignment == xf.alignment
    };
    let found = (0i32..)
        .zip(styles.cell_xfs.iter())
        .find(|(i, a)| same(a) && root_of(&origins.formats, *i) == root);
    if let Some((index, _)) = found {
        return index;
    }
    styles.cell_xfs.push(xf);
    let made = i32::try_from(styles.cell_xfs.len() - 1).unwrap_or(0);
    origins.formats.insert(made, root);
    made
}

/// One change of the look of cells.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum StyleChange {
    Bold(bool),
    Italic(bool),
    Underline(bool),
    Strike(bool),
    FontName(String),
    FontSize(i32),
    FontColor(Color),
    Fill(Color),
    Horizontal(HorizontalAlignment),
    Vertical(VerticalAlignment),
    Wrap(bool),
    Format(String),
    /// Lines on some sides of the block, or everywhere.
    Border(Lines, Option<BorderItem>),
}

/// Which lines of a block of cells.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Lines {
    All,
    Outer,
    Left,
    Right,
    Top,
    Bottom,
}

/// Where a cell is in the block that is changed: on which of its sides.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) struct Place {
    pub(super) left: bool,
    pub(super) right: bool,
    pub(super) top: bool,
    pub(super) bottom: bool,
}

/// The number formats a name stands for.
pub(super) fn format_preset(name: &str) -> &str {
    match name {
        "general" | "" => "general",
        "number" => "#,##0.00",
        "integer" => "#,##0",
        "currency" => "$#,##0.00",
        "eur" => "#,##0.00 €",
        "gbp" => "£#,##0.00",
        "percent" => "0.00%",
        "date" => "dd/mm/yyyy",
        "isoDate" => "yyyy-mm-dd",
        "time" => "hh:mm",
        "dateTime" => "dd/mm/yyyy hh:mm",
        "scientific" => "0.00E+00",
        "text" => "@",
        code => code,
    }
}

fn flag(value: &str) -> Result<bool, String> {
    match value {
        "true" => Ok(true),
        "false" | "" => Ok(false),
        _ => Err(format!("\"{value}\" is neither true nor false")),
    }
}

fn color(value: &str) -> Result<Color, String> {
    Color::from_param(value).map_err(|_| format!("\"{value}\" is not a color like #1F4E79"))
}

fn line(value: &str) -> Result<Option<BorderItem>, String> {
    let (style, tint) = value.split_once(' ').unwrap_or((value, "#000000"));
    let style = match style {
        "none" | "" => return Ok(None),
        "thin" => BorderStyle::Thin,
        "medium" => BorderStyle::Medium,
        _ => return Err(format!("\"{style}\" is not a kind of line")),
    };
    Ok(Some(BorderItem {
        style,
        color: color(tint)?,
    }))
}

impl StyleChange {
    /// Reads a change from the path and value the interface gives.
    pub(super) fn parse(path: &str, value: &str) -> Result<Self, String> {
        Ok(match path {
            "font.b" => Self::Bold(flag(value)?),
            "font.i" => Self::Italic(flag(value)?),
            "font.u" => Self::Underline(flag(value)?),
            "font.strike" => Self::Strike(flag(value)?),
            "font.name" if !value.trim().is_empty() => Self::FontName(value.trim().to_owned()),
            "font.size" => match value.parse::<i32>() {
                Ok(size @ 1..=409) => Self::FontSize(size),
                _ => return Err("a font size goes from 1 to 409".to_owned()),
            },
            "font.color" => Self::FontColor(color(value)?),
            "fill.color" => Self::Fill(color(value)?),
            "alignment.horizontal" => Self::Horizontal(match value {
                "general" | "" => HorizontalAlignment::General,
                "left" => HorizontalAlignment::Left,
                "center" => HorizontalAlignment::Center,
                "right" => HorizontalAlignment::Right,
                _ => return Err(format!("\"{value}\" is not an alignment")),
            }),
            "alignment.vertical" => Self::Vertical(match value {
                "bottom" | "" => VerticalAlignment::Bottom,
                "center" => VerticalAlignment::Center,
                "top" => VerticalAlignment::Top,
                _ => return Err(format!("\"{value}\" is not an alignment")),
            }),
            "alignment.wrapText" => Self::Wrap(flag(value)?),
            "numFmt" => {
                if value.chars().count() > 255 {
                    return Err("this number format is too long".to_owned());
                }
                Self::Format(format_preset(value).to_owned())
            }
            "border.all" => Self::Border(Lines::All, line(value)?),
            "border.outer" => Self::Border(Lines::Outer, line(value)?),
            "border.left" => Self::Border(Lines::Left, line(value)?),
            "border.right" => Self::Border(Lines::Right, line(value)?),
            "border.top" => Self::Border(Lines::Top, line(value)?),
            "border.bottom" => Self::Border(Lines::Bottom, line(value)?),
            _ => return Err(format!("\"{path}\" is not a property of a cell")),
        })
    }

    pub(super) fn is_border(&self) -> bool {
        matches!(self, Self::Border(..))
    }

    pub(super) fn apply(&self, style: &mut Style, place: Place) {
        let alignment = |style: &mut Style, set: &dyn Fn(&mut Alignment)| {
            let mut alignment = style.alignment.take().unwrap_or_default();
            set(&mut alignment);
            style.alignment = (alignment != Alignment::default()).then_some(alignment);
        };
        match self {
            Self::Bold(on) => style.font.b = *on,
            Self::Italic(on) => style.font.i = *on,
            Self::Underline(on) => style.font.u = *on,
            Self::Strike(on) => style.font.strike = *on,
            Self::FontName(name) => {
                style.font.name.clone_from(name);
                // A font of the theme would win over the name.
                style.font.scheme = ironcalc_base::types::FontScheme::None;
            }
            Self::FontSize(size) => style.font.sz = *size,
            Self::FontColor(color) => style.font.color = color.clone(),
            Self::Fill(color) => style.fill.color = color.clone(),
            Self::Horizontal(to) => alignment(style, &|a| a.horizontal = to.clone()),
            Self::Vertical(to) => alignment(style, &|a| a.vertical = to.clone()),
            Self::Wrap(on) => alignment(style, &|a| a.wrap_text = *on),
            Self::Format(code) => style.num_fmt.clone_from(code),
            Self::Border(lines, item) => {
                let on = |edge: bool, side: Lines| match lines {
                    Lines::All => true,
                    Lines::Outer => edge,
                    lines => *lines == side && edge,
                };
                let border: &mut Border = &mut style.border;
                for (slot, edge, side) in [
                    (&mut border.left, place.left, Lines::Left),
                    (&mut border.right, place.right, Lines::Right),
                    (&mut border.top, place.top, Lines::Top),
                    (&mut border.bottom, place.bottom, Lines::Bottom),
                ] {
                    if on(edge, side) {
                        slot.clone_from(item);
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use ironcalc_base::types::Fill;

    use super::*;

    const INSIDE: Place = Place {
        left: false,
        right: false,
        top: false,
        bottom: false,
    };

    #[test]
    fn a_change_and_its_opposite_lead_back_to_the_same_look() {
        let mut styles = Styles::default();
        let mut origins = Origins::default();
        let mut set = |index, path: &str, value: &str| {
            let change = StyleChange::parse(path, value).unwrap();
            restyle(&mut styles, &mut origins, index, |s| {
                change.apply(s, INSIDE);
            })
        };
        let bold = set(0, "font.b", "true");
        assert_ne!(bold, 0);
        assert_eq!(set(bold, "font.b", "false"), 0);
        assert_eq!(set(0, "font.b", "true"), bold);
        let both = set(bold, "numFmt", "eur");
        assert_eq!(origins.formats[&both], 0);
        assert_eq!(style_of(&styles, both).num_fmt, "#,##0.00 €");
        assert!(style_of(&styles, both).font.b);
        assert_eq!(styles.num_fmts[0].num_fmt_id, FIRST_FORMAT_ID);
    }

    #[test]
    fn a_color_is_never_a_pattern_of_the_file() {
        let mut styles = Styles::default();
        let mut origins = Origins::default();
        let color = Color::from_param("#FF0000").unwrap();
        styles.fills.push(Fill {
            color: color.clone(),
        });
        let hatched = i32::try_from(styles.fills.len() - 1).unwrap();
        origins.patterns.insert(hatched);
        let made = restyle(&mut styles, &mut origins, 0, |s| s.fill.color = color);
        let made = usize::try_from(made).unwrap();
        assert_ne!(styles.cell_xfs[made].fill_id, hatched);
    }

    #[test]
    fn wrong_values_are_refused() {
        for (path, value) in [
            ("font.b", "yes"),
            ("font.size", "0"),
            ("font.color", "red"),
            ("nothing", "1"),
            ("border.all", "wavy"),
            ("alignment.horizontal", "up"),
        ] {
            assert!(StyleChange::parse(path, value).is_err(), "{path}");
        }
    }
}
