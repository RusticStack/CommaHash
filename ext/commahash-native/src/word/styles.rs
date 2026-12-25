//! How text looks: the styles, the theme and the lists a document defines.

use std::collections::{HashMap, HashSet};

use super::model::{Align, ListKind, Script};
use super::xml::{El, Ns, parse_part};

/// Settings of a run; `None` where nothing is said. An empty color says "none" or "automatic".
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct RunProps {
    pub(super) style: Option<String>,
    pub(super) bold: Option<bool>,
    pub(super) italic: Option<bool>,
    pub(super) strike: Option<bool>,
    pub(super) caps: Option<bool>,
    pub(super) small_caps: Option<bool>,
    pub(super) vanish: Option<bool>,
    pub(super) underline: Option<bool>,
    pub(super) script: Option<Script>,
    pub(super) color: Option<String>,
    pub(super) font: Option<String>,
    pub(super) size: Option<i32>,
    pub(super) highlight: Option<String>,
    pub(super) shade: Option<String>,
}

/// The space a line takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Line {
    /// In 240ths of the font's own height.
    Multiple(i32),
    /// In twentieths of a point.
    Exact(i32),
    AtLeast(i32),
}

/// One edge of a table, a cell or a paragraph.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Border {
    /// In points; 0 for none.
    pub(super) width: f64,
    pub(super) color: String,
}

/// The edges of a table, a cell or a paragraph.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct Borders {
    pub(super) top: Option<Border>,
    pub(super) left: Option<Border>,
    pub(super) bottom: Option<Border>,
    pub(super) right: Option<Border>,
    pub(super) inside_h: Option<Border>,
    pub(super) inside_v: Option<Border>,
}

/// Where a tab stops.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Stop {
    /// In twentieths of a point.
    pub(super) at: i32,
    /// Which side of the text after the tab is there.
    pub(super) align: Align,
    /// Whether dots lead to it.
    pub(super) dots: bool,
}

/// Settings of a paragraph; `None` where nothing is said. Lengths are in twentieths of a point.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct ParaProps {
    pub(super) style: Option<String>,
    /// `Left` stands for where the text starts, also in text from right to left.
    pub(super) align: Option<Align>,
    pub(super) bidi: Option<bool>,
    pub(super) left: Option<i32>,
    pub(super) right: Option<i32>,
    pub(super) first: Option<i32>,
    pub(super) before: Option<i32>,
    pub(super) after: Option<i32>,
    /// Whether the room above and below is what a web page would have.
    pub(super) auto_before: Option<bool>,
    pub(super) auto_after: Option<bool>,
    pub(super) line: Option<Line>,
    pub(super) contextual: Option<bool>,
    pub(super) keep_next: Option<bool>,
    pub(super) keep_lines: Option<bool>,
    pub(super) break_before: Option<bool>,
    pub(super) num: Option<i32>,
    pub(super) ilvl: Option<u8>,
    pub(super) outline: Option<u8>,
    pub(super) shade: Option<String>,
    pub(super) borders: Borders,
    pub(super) tabs: Vec<Stop>,
}

macro_rules! take {
    ($self:ident, $other:ident, $($field:ident),+) => {
        $(if $other.$field.is_some() { $self.$field.clone_from(&$other.$field); })+
    };
}

impl RunProps {
    /// Lays `other` over it.
    pub(super) fn merge(&mut self, other: &Self) {
        take!(
            self, other, style, bold, italic, strike, caps, small_caps, vanish, underline, script,
            color, font, size, highlight, shade
        );
    }

    /// Reads `w:rPr`.
    pub(super) fn read(el: Option<&El<'_>>, theme: &Theme) -> Self {
        let Some(el) = el else {
            return Self::default();
        };
        let mut out = Self::default();
        for item in el.els().filter(|item| item.ns == Ns::W) {
            match item.name {
                "rStyle" => out.style = item.attr("val").map(str::to_owned),
                "b" => out.bold = Some(item.on()),
                "i" => out.italic = Some(item.on()),
                "strike" | "dstrike" => {
                    out.strike = Some(item.on() || out.strike == Some(true));
                }
                "caps" => out.caps = Some(item.on()),
                "smallCaps" => out.small_caps = Some(item.on()),
                "vanish" => out.vanish = Some(item.on()),
                "u" => out.underline = Some(!matches!(item.attr("val"), None | Some("none"))),
                "vertAlign" => {
                    out.script = Some(match item.attr("val") {
                        Some("superscript") => Script::Super,
                        Some("subscript") => Script::Sub,
                        _ => Script::None,
                    });
                }
                "color" => out.color = theme.color(item, "val", "themeColor"),
                "sz" => out.size = item.int("val").filter(|size| (1..=3276).contains(size)),
                "rFonts" => out.font = theme.font(item),
                "highlight" => {
                    out.highlight = item
                        .attr("val")
                        .map(|name| highlight_color(name).unwrap_or_default().to_owned());
                }
                "shd" => out.shade = Some(shade(item, theme)),
                _ => {}
            }
        }
        out
    }
}

/// The background `w:shd` gives; empty for none.
pub(super) fn shade(item: &El<'_>, theme: &Theme) -> String {
    if item.attr("val") == Some("solid") {
        return theme.color(item, "color", "themeColor").unwrap_or_default();
    }
    if item.attr("val") == Some("nil") {
        return String::new();
    }
    theme.color(item, "fill", "themeFill").unwrap_or_default()
}

fn border(el: &El<'_>, name: &str, theme: &Theme) -> Option<Border> {
    let edge = el.child(name)?;
    let none = matches!(edge.attr("val"), None | Some("nil" | "none"));
    let color = theme.color(edge, "color", "themeColor").unwrap_or_default();
    Some(Border {
        // Eighths of a point.
        width: if none {
            0.0
        } else {
            f64::from(edge.int("sz").unwrap_or(4).clamp(2, 96)) / 8.0
        },
        color: if color.is_empty() {
            "#000000".to_owned()
        } else {
            color
        },
    })
}

impl Borders {
    /// Reads the edges of `w:tblBorders`, `w:tcBorders` or `w:pBdr`.
    pub(super) fn read(el: Option<&El<'_>>, theme: &Theme) -> Self {
        let Some(el) = el else {
            return Self::default();
        };
        let edge =
            |name: &str, other: &str| border(el, name, theme).or_else(|| border(el, other, theme));
        Self {
            top: border(el, "top", theme),
            left: edge("left", "start"),
            bottom: border(el, "bottom", theme),
            right: edge("right", "end"),
            inside_h: border(el, "insideH", theme),
            inside_v: border(el, "insideV", theme),
        }
    }

    /// Lays `other` over it.
    pub(super) fn merge(&mut self, other: &Self) {
        take!(self, other, top, left, bottom, right, inside_h, inside_v);
    }
}

impl ParaProps {
    /// Lays `other` over it.
    pub(super) fn merge(&mut self, other: &Self) {
        take!(
            self,
            other,
            style,
            align,
            bidi,
            left,
            right,
            first,
            before,
            after,
            auto_before,
            auto_after,
            line,
            contextual,
            keep_next,
            keep_lines,
            break_before,
            num,
            ilvl,
            outline,
            shade
        );
        self.borders.merge(&other.borders);
        if !other.tabs.is_empty() {
            self.tabs.clone_from(&other.tabs);
        }
    }

    /// Reads `w:pPr`.
    pub(super) fn read(el: Option<&El<'_>>, theme: &Theme) -> Self {
        let Some(el) = el else {
            return Self::default();
        };
        let mut out = Self::default();
        for item in el.els().filter(|item| item.ns == Ns::W) {
            match item.name {
                "pStyle" => out.style = item.attr("val").map(str::to_owned),
                "jc" => {
                    out.align = match item.attr("val") {
                        Some("left" | "start") => Some(Align::Left),
                        Some("center") => Some(Align::Center),
                        Some("right" | "end") => Some(Align::Right),
                        Some("both" | "distribute" | "thaiDistribute") => Some(Align::Justify),
                        _ => None,
                    };
                }
                "bidi" => out.bidi = Some(item.on()),
                "ind" => {
                    out.left = item.int("left").or_else(|| item.int("start"));
                    out.right = item.int("right").or_else(|| item.int("end"));
                    out.first = item
                        .int("hanging")
                        .map(|n| n.saturating_neg())
                        .or_else(|| item.int("firstLine"));
                }
                "spacing" => {
                    let auto = |name: &str| {
                        item.attr(name)
                            .map(|value| matches!(value, "1" | "true" | "on"))
                    };
                    out.auto_before = auto("beforeAutospacing");
                    out.auto_after = auto("afterAutospacing");
                    let room = |auto: Option<bool>, name: &str| {
                        if auto == Some(true) {
                            Some(280)
                        } else {
                            item.int(name)
                        }
                    };
                    out.before = room(out.auto_before, "before");
                    out.after = room(out.auto_after, "after");
                    out.line =
                        item.int("line")
                            .filter(|n| *n > 0)
                            .map(|n| match item.attr("lineRule") {
                                Some("exact") => Line::Exact(n),
                                Some("atLeast") => Line::AtLeast(n),
                                _ => Line::Multiple(n),
                            });
                }
                "contextualSpacing" => out.contextual = Some(item.on()),
                "keepNext" => out.keep_next = Some(item.on()),
                "keepLines" => out.keep_lines = Some(item.on()),
                "pageBreakBefore" => out.break_before = Some(item.on()),
                "numPr" => {
                    out.num = item.child("numId").and_then(|n| n.int("val"));
                    out.ilvl = item
                        .child("ilvl")
                        .and_then(|n| n.int("val"))
                        .map(|n| n.clamp(0, 8) as u8);
                }
                "outlineLvl" => out.outline = item.int("val").map(|n| n.clamp(0, 9) as u8),
                "shd" => out.shade = Some(shade(item, theme)),
                "pBdr" => out.borders = Borders::read(Some(item), theme),
                "tabs" => {
                    out.tabs = item
                        .els()
                        .filter(|tab| tab.is("tab") && tab.attr("val") != Some("clear"))
                        .filter_map(|tab| {
                            Some(Stop {
                                at: tab.int("pos")?,
                                align: match tab.attr("val") {
                                    Some("right" | "end" | "decimal") => Align::Right,
                                    Some("center") => Align::Center,
                                    _ => Align::Left,
                                },
                                dots: tab.attr("leader").is_some_and(|leader| leader != "none"),
                            })
                        })
                        .collect();
                    out.tabs.sort_by_key(|stop| stop.at);
                }
                _ => {}
            }
        }
        out
    }

    /// Where the text goes on the page, with right-to-left text taken into account.
    pub(super) fn visible_align(&self) -> Option<Align> {
        if self.bidi != Some(true) {
            return self.align;
        }
        match self.align {
            None | Some(Align::Left) => Some(Align::Right),
            Some(Align::Right) => Some(Align::Left),
            other => other,
        }
    }
}

const HIGHLIGHTS: [(&str, &str); 16] = [
    ("yellow", "#ffff00"),
    ("green", "#00ff00"),
    ("cyan", "#00ffff"),
    ("magenta", "#ff00ff"),
    ("blue", "#0000ff"),
    ("red", "#ff0000"),
    ("darkBlue", "#00008b"),
    ("darkCyan", "#008b8b"),
    ("darkGreen", "#006400"),
    ("darkMagenta", "#8b008b"),
    ("darkRed", "#8b0000"),
    ("darkYellow", "#808000"),
    ("darkGray", "#a9a9a9"),
    ("lightGray", "#d3d3d3"),
    ("black", "#000000"),
    ("white", "#ffffff"),
];

fn highlight_color(name: &str) -> Option<&'static str> {
    HIGHLIGHTS
        .iter()
        .find(|(known, _)| *known == name)
        .map(|(_, color)| *color)
}

/// Word's name for a marker color, when it has one.
pub(super) fn highlight_name(color: &str) -> Option<&'static str> {
    HIGHLIGHTS
        .iter()
        .find(|(_, known)| *known == color)
        .map(|(name, _)| *name)
}

/// The fonts and colors of a document's theme.
#[derive(Debug, Clone, Default)]
pub(super) struct Theme {
    major: Option<String>,
    minor: Option<String>,
    colors: HashMap<String, String>,
}

impl Theme {
    /// Reads the theme part.
    pub(super) fn read(source: &str) -> Result<Self, String> {
        let (root, _) = parse_part(source)?;
        let font = |name: &str| {
            root.find(Ns::A, name)?
                .child_ns(Ns::A, "latin")?
                .attr("typeface")
                .filter(|face| !face.is_empty())
                .map(str::to_owned)
        };
        let mut colors = HashMap::new();
        for slot in root.find(Ns::A, "clrScheme").into_iter().flat_map(El::els) {
            let value = slot
                .els()
                .find_map(|c| c.attr("lastClr").or_else(|| c.attr("val")));
            if let Some(color) = value.and_then(|v| super::model::color(&format!("#{v}"))) {
                colors.insert(slot.name.to_owned(), color);
            }
        }
        Ok(Self {
            major: font("majorFont"),
            minor: font("minorFont"),
            colors,
        })
    }

    /// A color in `item`; empty for "automatic".
    fn color(&self, item: &El<'_>, value: &str, theme: &str) -> Option<String> {
        match item.attr(value) {
            Some("auto") if item.attr(theme).is_none() => Some(String::new()),
            // Word writes what the theme's color comes to beside its name.
            Some(hex) if hex != "auto" => super::model::color(&format!("#{hex}")),
            _ => {
                let slot = match item.attr(theme)? {
                    "text1" | "dark1" => "dk1",
                    "text2" | "dark2" => "dk2",
                    "background1" | "light1" => "lt1",
                    "background2" | "light2" => "lt2",
                    "hyperlink" => "hlink",
                    "followedHyperlink" => "folHlink",
                    other => other,
                };
                self.colors.get(slot).cloned()
            }
        }
    }

    fn font(&self, item: &El<'_>) -> Option<String> {
        let theme = item.attr("asciiTheme").or_else(|| item.attr("hAnsiTheme"));
        let named = match theme {
            Some(name) if name.starts_with("major") => self.major.as_deref(),
            Some(_) => self.minor.as_deref(),
            None => None,
        };
        let name = named
            .or_else(|| item.attr("ascii"))
            .or_else(|| item.attr("hAnsi"))?;
        // The same as the editor gives back, or untouched text would seem to have a new font.
        super::model::font_family(name)
    }
}

/// How a run looks once everything that applies to it is added up.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Look {
    pub(super) bold: bool,
    pub(super) italic: bool,
    pub(super) strike: bool,
    pub(super) caps: bool,
    pub(super) small_caps: bool,
    pub(super) vanish: bool,
    pub(super) underline: bool,
    pub(super) script: Script,
    pub(super) color: Option<String>,
    pub(super) font: String,
    /// Half points.
    pub(super) size: i32,
    pub(super) highlight: Option<String>,
    pub(super) shade: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum StyleKind {
    Paragraph,
    Character,
    Table,
    Other,
}

#[derive(Debug, Clone)]
pub(super) struct Style {
    pub(super) id: String,
    pub(super) name: String,
    pub(super) kind: StyleKind,
    based_on: Option<String>,
    pub(super) quick: bool,
    run: RunProps,
    para: ParaProps,
    table: TableProps,
    /// What a table style says about its first row, its bands and so on.
    parts: Vec<(String, TableProps, RunProps, ParaProps)>,
}

/// What a table, a part of one or a cell says about its edges and background.
#[derive(Debug, Clone, Default)]
pub(super) struct TableProps {
    pub(super) borders: Borders,
    pub(super) shade: Option<String>,
    pub(super) pads: Pads,
}

/// The room between the edges of a cell and its text, in twentieths of a point.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Pads {
    pub(super) top: Option<i32>,
    pub(super) right: Option<i32>,
    pub(super) bottom: Option<i32>,
    pub(super) left: Option<i32>,
}

impl Pads {
    /// Reads `w:tblCellMar` or `w:tcMar`.
    pub(super) fn read(el: Option<&El<'_>>) -> Self {
        let side = |names: [&str; 2]| {
            let side = names.into_iter().find_map(|name| el?.child(name))?;
            let is_length = matches!(side.attr("type"), None | Some("dxa" | "nil"));
            side.int("w")
                .filter(|_| is_length)
                .map(|width| width.clamp(0, 5000))
        };
        Self {
            top: side(["top", "top"]),
            right: side(["right", "end"]),
            bottom: side(["bottom", "bottom"]),
            left: side(["left", "start"]),
        }
    }

    /// Lays `other` over it.
    pub(super) fn merge(&mut self, other: &Self) {
        take!(self, other, top, right, bottom, left);
    }
}

impl TableProps {
    fn merge(&mut self, other: &Self) {
        self.borders.merge(&other.borders);
        self.pads.merge(&other.pads);
        take!(self, other, shade);
    }
}

/// The styles of a document.
#[derive(Debug, Clone, Default)]
pub(super) struct Styles {
    pub(super) list: Vec<Style>,
    by_id: HashMap<String, usize>,
    /// The style of a paragraph that names none.
    pub(super) default_para: Option<String>,
    default_table: Option<String>,
    run: RunProps,
    para: ParaProps,
    pub(super) theme: Theme,
}

/// Which parts of a table style apply to a table (`w:tblLook`).
#[derive(Debug, Clone, Copy)]
pub(super) struct TableLook {
    first_row: bool,
    last_row: bool,
    first_col: bool,
    last_col: bool,
    h_bands: bool,
    v_bands: bool,
}

impl TableLook {
    pub(super) fn read(props: Option<&El<'_>>) -> Self {
        let look = props.and_then(|props| props.child("tblLook"));
        let bits = look
            .and_then(|look| look.attr("val"))
            .and_then(|val| u32::from_str_radix(val, 16).ok())
            .unwrap_or(if look.is_some() { 0 } else { 0x04A0 });
        let flag = |name: &str, bit: u32| match look.and_then(|look| look.attr(name)) {
            Some(value) => matches!(value, "1" | "true" | "on"),
            None => bits & bit != 0,
        };
        Self {
            first_row: flag("firstRow", 0x20),
            last_row: flag("lastRow", 0x40),
            first_col: flag("firstColumn", 0x80),
            last_col: flag("lastColumn", 0x100),
            h_bands: !flag("noHBand", 0x200),
            v_bands: !flag("noVBand", 0x400),
        }
    }

    /// The parts of the style a cell is in, the ones that win last.
    fn parts(self, row: usize, col: usize, rows: usize, cols: usize) -> Vec<&'static str> {
        let mut out = vec!["wholeTable"];
        let first_row = self.first_row && row == 0;
        let last_row = self.last_row && row + 1 == rows && !first_row;
        let first_col = self.first_col && col == 0;
        let last_col = self.last_col && col + 1 == cols && !first_col;
        if self.v_bands && !first_col && !last_col {
            let at = col - usize::from(self.first_col);
            out.push(if at.is_multiple_of(2) {
                "band1Vert"
            } else {
                "band2Vert"
            });
        }
        if self.h_bands && !first_row && !last_row {
            let at = row - usize::from(self.first_row);
            out.push(if at.is_multiple_of(2) {
                "band1Horz"
            } else {
                "band2Horz"
            });
        }
        for (on, name) in [
            (first_col, "firstCol"),
            (last_col, "lastCol"),
            (first_row, "firstRow"),
            (last_row, "lastRow"),
            (first_row && first_col, "nwCell"),
            (first_row && last_col, "neCell"),
            (last_row && first_col, "swCell"),
            (last_row && last_col, "seCell"),
        ] {
            if on {
                out.push(name);
            }
        }
        out
    }
}

/// What a table style gives the cell and its text.
#[derive(Debug, Clone, Default)]
pub(super) struct CellStyle {
    pub(super) table: TableProps,
    pub(super) run: RunProps,
    pub(super) para: ParaProps,
}

impl Styles {
    /// Reads the styles part.
    pub(super) fn read(source: &str, theme: Theme) -> Result<Self, String> {
        let (root, _) = parse_part(source)?;
        let mut out = Self {
            theme,
            ..Self::default()
        };
        if let Some(defaults) = root.child("docDefaults") {
            let run = defaults.child("rPrDefault").and_then(|d| d.child("rPr"));
            let para = defaults.child("pPrDefault").and_then(|d| d.child("pPr"));
            out.run = RunProps::read(run, &out.theme);
            out.para = ParaProps::read(para, &out.theme);
        }
        for el in root.els().filter(|el| el.is("style")) {
            let Some(id) = el.attr("styleId") else {
                continue;
            };
            let kind = match el.attr("type") {
                Some("paragraph") | None => StyleKind::Paragraph,
                Some("character") => StyleKind::Character,
                Some("table") => StyleKind::Table,
                Some(_) => StyleKind::Other,
            };
            let theme = &out.theme;
            let table_props = |el: &El<'_>| TableProps {
                borders: Borders::read(
                    el.child("tblPr")
                        .and_then(|p| p.child("tblBorders"))
                        .or_else(|| el.child("tcPr").and_then(|p| p.child("tcBorders"))),
                    theme,
                ),
                shade: el
                    .child("tcPr")
                    .and_then(|p| p.child("shd"))
                    .map(|shd| shade(shd, theme)),
                pads: Pads::read(el.child("tblPr").and_then(|p| p.child("tblCellMar"))),
            };
            let style = Style {
                id: id.to_owned(),
                name: el.val("name").unwrap_or(id).to_owned(),
                kind,
                based_on: el.val("basedOn").map(str::to_owned),
                quick: el.switch("qFormat").unwrap_or(false),
                run: RunProps::read(el.child("rPr"), theme),
                para: ParaProps::read(el.child("pPr"), theme),
                table: table_props(el),
                parts: el
                    .els()
                    .filter(|part| part.is("tblStylePr"))
                    .filter_map(|part| {
                        Some((
                            part.attr("type")?.to_owned(),
                            table_props(part),
                            RunProps::read(part.child("rPr"), theme),
                            ParaProps::read(part.child("pPr"), theme),
                        ))
                    })
                    .collect(),
            };
            if matches!(el.attr("default"), Some("1" | "true" | "on")) {
                match kind {
                    StyleKind::Paragraph => out.default_para = Some(style.id.clone()),
                    StyleKind::Table => out.default_table = Some(style.id.clone()),
                    _ => {}
                }
            }
            out.by_id.insert(style.id.clone(), out.list.len());
            out.list.push(style);
        }
        Ok(out)
    }

    pub(super) fn get(&self, id: &str) -> Option<&Style> {
        self.by_id.get(id).map(|&at| &self.list[at])
    }

    /// The style with a built-in name, whatever its id in this document.
    pub(super) fn named(&self, name: &str, kind: StyleKind) -> Option<&Style> {
        self.list
            .iter()
            .find(|style| style.kind == kind && style.name.eq_ignore_ascii_case(name))
    }

    /// The style and all it is based on, the most basic first.
    fn chain(&self, id: Option<&str>) -> Vec<&Style> {
        let mut out: Vec<&Style> = Vec::new();
        let mut next = id;
        while let Some(style) = next.and_then(|id| self.get(id)) {
            // A style based on itself ends the search.
            if out.len() > 64 || out.iter().any(|known| known.id == style.id) {
                break;
            }
            out.push(style);
            next = style.based_on.as_deref();
        }
        out.reverse();
        out
    }

    /// What a style says about runs, with all it is based on.
    fn run_of(&self, id: Option<&str>) -> RunProps {
        let mut out = RunProps::default();
        for style in self.chain(id) {
            out.merge(&style.run);
        }
        out
    }

    /// What a style says about paragraphs, with all it is based on.
    pub(super) fn para_of(&self, id: Option<&str>) -> ParaProps {
        let mut out = ParaProps::default();
        for style in self.chain(id.or(self.default_para.as_deref())) {
            out.merge(&style.para);
        }
        out.style = id.map(str::to_owned);
        out
    }

    /// How the paragraphs of a style are set.
    pub(super) fn para_look(&self, id: Option<&str>, cell: Option<&ParaProps>) -> ParaProps {
        let mut out = self.para.clone();
        if let Some(cell) = cell {
            out.merge(cell);
        }
        out.merge(&self.para_of(id));
        out
    }

    /// How text looks in a paragraph style, in a table's cell and a character style, before its own settings.
    pub(super) fn look(
        &self,
        para: Option<&str>,
        cell: Option<&RunProps>,
        character: Option<&str>,
        own: &RunProps,
    ) -> Look {
        let para = self.run_of(para.or(self.default_para.as_deref()));
        let character = self.run_of(character);
        let none = RunProps::default();
        let cell = cell.unwrap_or(&none);
        let mut sum = self.run.clone();
        sum.merge(cell);
        sum.merge(&para);
        sum.merge(&character);
        sum.merge(own);
        // Switches on in two kinds of style cancel out.
        let toggle = |field: fn(&RunProps) -> Option<bool>| {
            field(own).unwrap_or_else(|| {
                let styles = [cell, &para, &character];
                if styles.iter().all(|props| field(props).is_none()) {
                    return field(&self.run).unwrap_or(false);
                }
                styles
                    .iter()
                    .fold(false, |on, props| on ^ field(props).unwrap_or(false))
            })
        };
        let filled = |text: Option<String>| text.filter(|text| !text.is_empty());
        Look {
            bold: toggle(|p| p.bold),
            italic: toggle(|p| p.italic),
            strike: toggle(|p| p.strike),
            caps: toggle(|p| p.caps),
            small_caps: toggle(|p| p.small_caps),
            vanish: toggle(|p| p.vanish),
            underline: sum.underline.unwrap_or(false),
            script: sum.script.unwrap_or_default(),
            color: filled(sum.color),
            font: sum.font.unwrap_or_else(|| "Times New Roman".to_owned()),
            size: sum.size.unwrap_or(20),
            highlight: filled(sum.highlight),
            shade: filled(sum.shade),
        }
    }

    /// The outline level of a heading style: 1 to 9.
    pub(super) fn heading_level(&self, id: &str) -> Option<u8> {
        let style = self.get(id)?;
        if style.kind != StyleKind::Paragraph {
            return None;
        }
        let name = style.name.to_ascii_lowercase();
        if let Some(level) = name.strip_prefix("heading ") {
            return level
                .trim()
                .parse()
                .ok()
                .filter(|level| (1..=9).contains(level));
        }
        if matches!(name.as_str(), "title" | "subtitle") || name.starts_with("toc") {
            return None;
        }
        self.para_of(Some(id))
            .outline
            .filter(|level| *level < 9)
            .map(|level| level + 1)
    }

    /// The style for headings of a level, when the document has it.
    pub(super) fn heading_style(&self, level: u8) -> Option<&Style> {
        self.named(&format!("heading {level}"), StyleKind::Paragraph)
    }

    /// Whether the character style only marks links, which the editor shows its own way.
    pub(super) fn is_link_style(&self, id: &str) -> bool {
        self.get(id).is_some_and(|style| {
            let name = style.name.to_ascii_lowercase();
            matches!(
                name.as_str(),
                "hyperlink" | "followedhyperlink" | "internet link" | "visited internet link"
            )
        })
    }

    /// What the style of a table gives all of it.
    pub(super) fn table_props(&self, table: Option<&str>) -> TableProps {
        let mut out = TableProps::default();
        for style in self.chain(table.or(self.default_table.as_deref())) {
            out.merge(&style.table);
            for (_, table, ..) in style.parts.iter().filter(|(part, ..)| part == "wholeTable") {
                out.merge(table);
            }
        }
        out
    }

    /// What the style of a table gives every cell, whatever its place.
    pub(super) fn whole_cell(&self, table: Option<&str>) -> CellStyle {
        // In the middle of a table without bands no other part of the style applies.
        let look = TableLook {
            first_row: false,
            last_row: false,
            first_col: false,
            last_col: false,
            h_bands: false,
            v_bands: false,
        };
        self.cell_style(table, look, (1, 1), (3, 3))
    }

    /// What the style of a table gives the cell at a place of its grid.
    pub(super) fn cell_style(
        &self,
        table: Option<&str>,
        look: TableLook,
        (row, col): (usize, usize),
        (rows, cols): (usize, usize),
    ) -> CellStyle {
        let chain = self.chain(table.or(self.default_table.as_deref()));
        let mut out = CellStyle::default();
        if chain.is_empty() {
            return out;
        }
        for style in &chain {
            out.run.merge(&style.run);
            out.para.merge(&style.para);
            // The edges of the whole table are not each cell's own.
            if style.table.shade.is_some() {
                out.table.shade.clone_from(&style.table.shade);
            }
        }
        for name in look.parts(row, col, rows, cols) {
            for style in &chain {
                for (part, table, run, para) in &style.parts {
                    if part == name && name == "wholeTable" {
                        if table.shade.is_some() {
                            out.table.shade.clone_from(&table.shade);
                        }
                        out.run.merge(run);
                        out.para.merge(para);
                    } else if part == name {
                        out.table.merge(table);
                        out.run.merge(run);
                        out.para.merge(para);
                    }
                }
            }
        }
        out
    }
}

/// Whether a font has letters of one width, as code is written in.
pub(super) fn is_code_font(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    [
        "consolas",
        "courier",
        "menlo",
        "monaco",
        "cascadia",
        "mono",
        "lucida console",
        "source code",
    ]
    .iter()
    .any(|known| name.contains(known))
}

/* ── Lists ── */

/// One level of a list.
#[derive(Debug, Clone)]
pub(super) struct Level {
    pub(super) start: i32,
    /// Word's name for the kind of number (`decimal`, `lowerLetter`, `bullet`).
    pub(super) format: String,
    /// The label, with `%1` for the number of the first level.
    pub(super) text: String,
    pub(super) left: Option<i32>,
    pub(super) first: Option<i32>,
    style: Option<String>,
    restarts: bool,
}

#[derive(Debug, Clone, Default)]
struct Definition {
    levels: HashMap<u8, Level>,
    /// The list style that has the levels instead.
    linked: Option<String>,
}

#[derive(Debug, Clone, Default)]
struct Instance {
    definition: i32,
    starts: HashMap<u8, i32>,
    levels: HashMap<u8, Level>,
}

/// The lists a document defines.
#[derive(Debug, Clone, Default)]
pub(super) struct Numbering {
    definitions: HashMap<i32, Definition>,
    instances: HashMap<i32, Instance>,
}

impl Numbering {
    /// Reads the numbering part.
    pub(super) fn read(source: &str, styles: &Styles) -> Result<Self, String> {
        let (root, _) = parse_part(source)?;
        let read_level = |el: &El<'_>| {
            let para = ParaProps::read(el.child("pPr"), &styles.theme);
            let at = el.int("ilvl")?.clamp(0, 8) as u8;
            Some((
                at,
                Level {
                    start: el.child("start").and_then(|s| s.int("val")).unwrap_or(1),
                    format: el.val("numFmt").unwrap_or("decimal").to_owned(),
                    text: el.val("lvlText").unwrap_or_default().to_owned(),
                    left: para.left,
                    first: para.first,
                    style: el.val("pStyle").map(str::to_owned),
                    restarts: el.val("lvlRestart") != Some("0"),
                },
            ))
        };
        let mut out = Self::default();
        for el in root.els() {
            if el.is("abstractNum")
                && let Some(id) = el.int("abstractNumId")
            {
                out.definitions.insert(
                    id,
                    Definition {
                        levels: el
                            .els()
                            .filter(|l| l.is("lvl"))
                            .filter_map(read_level)
                            .collect(),
                        linked: el.val("numStyleLink").map(str::to_owned),
                    },
                );
            } else if el.is("num")
                && let (Some(id), Some(definition)) = (
                    el.int("numId"),
                    el.child("abstractNumId").and_then(|a| a.int("val")),
                )
            {
                let mut instance = Instance {
                    definition,
                    ..Instance::default()
                };
                for change in el.els().filter(|o| o.is("lvlOverride")) {
                    let at = change.int("ilvl").unwrap_or(0).clamp(0, 8) as u8;
                    if let Some(start) = change.child("startOverride").and_then(|s| s.int("val")) {
                        instance.starts.insert(at, start);
                    }
                    if let Some((_, level)) = change.child("lvl").and_then(read_level) {
                        instance.levels.insert(at, level);
                    }
                }
                out.instances.insert(id, instance);
            }
        }
        // A definition may only name the list style that has the levels.
        let linked: Vec<(i32, i32)> = out
            .definitions
            .iter()
            .filter_map(|(id, definition)| {
                let num = styles.para_of(Some(definition.linked.as_deref()?)).num?;
                Some((*id, out.instances.get(&num)?.definition))
            })
            .filter(|(id, target)| id != target)
            .collect();
        for (id, target) in linked {
            for instance in out.instances.values_mut() {
                if instance.definition == id {
                    instance.definition = target;
                }
            }
        }
        Ok(out)
    }

    /// A level of a list.
    pub(super) fn level(&self, num: i32, ilvl: u8) -> Option<&Level> {
        let instance = self.instances.get(&num)?;
        instance.levels.get(&ilvl).or_else(|| {
            self.definitions
                .get(&instance.definition)?
                .levels
                .get(&ilvl)
        })
    }

    /// The list and level of a paragraph, from its own settings or its style's.
    pub(super) fn of(&self, own: &ParaProps, styles: &Styles) -> Option<(i32, u8)> {
        let style_id = own.style.as_deref().or(styles.default_para.as_deref());
        let style = styles.para_of(style_id);
        let num = own.num.or(style.num).filter(|num| *num != 0)?;
        let instance = self.instances.get(&num)?;
        let by_style = || {
            let levels = &self.definitions.get(&instance.definition)?.levels;
            levels
                .iter()
                .find(|(_, level)| level.style.is_some() && level.style.as_deref() == style_id)
                .map(|(at, _)| *at)
        };
        let ilvl = match (own.ilvl, own.num) {
            (Some(ilvl), _) => ilvl,
            (None, Some(_)) => 0,
            (None, None) => by_style().or(style.ilvl).unwrap_or(0),
        };
        let level = self.level(num, ilvl)?;
        // A level without number and text is only an indent.
        (level.format != "none" || !level.text.is_empty()).then_some((num, ilvl))
    }

    /// The kind of list a level makes.
    pub(super) fn kind(&self, num: i32, ilvl: u8) -> Option<ListKind> {
        self.level(num, ilvl)
            .map(|level| match level.format.as_str() {
                "bullet" => ListKind::Bullet,
                _ => ListKind::Ordered,
            })
    }

    pub(super) fn definition_of(&self, num: i32) -> Option<i32> {
        self.instances.get(&num).map(|instance| instance.definition)
    }

    /// Adds a plain list of a kind; the id of its definition.
    pub(super) fn add_definition(&mut self, kind: ListKind) -> i32 {
        let id = self.definitions.keys().copied().max().unwrap_or(-1) + 1;
        let levels = (0..9u8).map(|at| {
            let (format, text) = match (kind, at % 3) {
                (ListKind::Ordered, _) => ("decimal", format!("%{}.", at + 1)),
                (_, 0) => ("bullet", "•".to_owned()),
                (_, 1) => ("bullet", "◦".to_owned()),
                _ => ("bullet", "▪".to_owned()),
            };
            let level = Level {
                start: 1,
                format: format.to_owned(),
                text,
                left: Some(720 * (i32::from(at) + 1)),
                first: Some(-360),
                style: None,
                restarts: true,
            };
            (at, level)
        });
        let definition = Definition {
            levels: levels.collect(),
            linked: None,
        };
        self.definitions.insert(id, definition);
        id
    }

    /// Adds a list that uses a definition, starting a level at a number; its id.
    pub(super) fn add_instance(&mut self, definition: i32, start: Option<(u8, i32)>) -> i32 {
        let id = self.instances.keys().copied().max().unwrap_or(0) + 1;
        let instance = Instance {
            definition,
            starts: start.into_iter().collect(),
            levels: HashMap::new(),
        };
        self.instances.insert(id, instance);
        id
    }

    /// Definitions as the numbering part has them.
    pub(super) fn definition_xml(&self, id: i32) -> String {
        let mut out = format!(
            "<w:abstractNum w:abstractNumId=\"{id}\"><w:multiLevelType w:val=\"hybridMultilevel\"/>"
        );
        for at in 0..9u8 {
            if let Some(level) = self.definitions.get(&id).and_then(|d| d.levels.get(&at)) {
                out.push_str(&format!(
                    "<w:lvl w:ilvl=\"{at}\"><w:start w:val=\"{}\"/><w:numFmt w:val=\"{}\"/><w:lvlText w:val=\"{}\"/><w:lvlJc w:val=\"left\"/><w:pPr><w:ind w:left=\"{}\" w:hanging=\"360\"/></w:pPr></w:lvl>",
                    level.start,
                    level.format,
                    level.text,
                    level.left.unwrap_or(720),
                ));
            }
        }
        out.push_str("</w:abstractNum>");
        out
    }

    /// A list as the numbering part has it.
    pub(super) fn instance_xml(&self, id: i32) -> String {
        let Some(instance) = self.instances.get(&id) else {
            return String::new();
        };
        let mut out = format!(
            "<w:num w:numId=\"{id}\"><w:abstractNumId w:val=\"{}\"/>",
            instance.definition
        );
        for (at, start) in &instance.starts {
            out.push_str(&format!(
                "<w:lvlOverride w:ilvl=\"{at}\"><w:startOverride w:val=\"{start}\"/></w:lvlOverride>"
            ));
        }
        out.push_str("</w:num>");
        out
    }
}

/// Counts the items of lists the way Word does.
#[derive(Debug, Clone, Default)]
pub(super) struct Counters {
    values: HashMap<i32, [Option<i32>; 9]>,
    seen: HashSet<i32>,
}

impl Counters {
    /// The number the next item of a level would get.
    pub(super) fn upcoming(&self, numbering: &Numbering, num: i32, ilvl: u8) -> i32 {
        let Some(instance) = numbering.instances.get(&num) else {
            return 1;
        };
        if let (false, Some(start)) = (self.seen.contains(&num), instance.starts.get(&ilvl)) {
            return *start;
        }
        self.values
            .get(&instance.definition)
            .and_then(|values| values[usize::from(ilvl)])
            .map_or_else(
                || numbering.level(num, ilvl).map_or(1, |level| level.start),
                |n| n.saturating_add(1),
            )
    }

    /// The numbers of the next item, one for each level down to its own.
    pub(super) fn next(&mut self, numbering: &Numbering, num: i32, ilvl: u8) -> Vec<i32> {
        let Some(instance) = numbering.instances.get(&num) else {
            return vec![1];
        };
        let start = |at: u8| numbering.level(num, at).map_or(1, |level| level.start);
        let values = self.values.entry(instance.definition).or_default();
        if self.seen.insert(num) {
            for (at, first) in &instance.starts {
                values[usize::from(*at)] = Some(first.saturating_sub(1));
            }
        }
        let own = usize::from(ilvl);
        for at in 0..ilvl {
            values[usize::from(at)].get_or_insert_with(|| start(at));
        }
        values[own] = Some(values[own].map_or_else(|| start(ilvl), |n| n.saturating_add(1)));
        for (at, value) in values.iter_mut().enumerate().skip(own + 1) {
            if numbering
                .level(num, at as u8)
                .is_none_or(|level| level.restarts)
            {
                *value = None;
            }
        }
        values[..=own]
            .iter()
            .map(|value| value.unwrap_or(1))
            .collect()
    }
}

/// The label of an item whose numbers are `values`.
pub(super) fn label(numbering: &Numbering, num: i32, ilvl: u8, values: &[i32]) -> String {
    let Some(level) = numbering.level(num, ilvl) else {
        return String::new();
    };
    let mut out = String::new();
    let mut chars = level.text.chars();
    while let Some(c) = chars.next() {
        if c != '%' {
            out.push(c);
            continue;
        }
        let Some(at) = chars.next().and_then(|d| d.to_digit(10)).filter(|d| *d > 0) else {
            continue;
        };
        let at = at as usize - 1;
        let format = numbering
            .level(num, at as u8)
            .map_or("decimal", |level| level.format.as_str());
        out.push_str(&number_in(values.get(at).copied().unwrap_or(1), format));
    }
    out
}

/// A number written in one of Word's ways.
pub(super) fn number_in(n: i32, format: &str) -> String {
    let lower = match format {
        "lowerLetter" | "upperLetter" if n > 0 => {
            // a to z, then aa, bb and so on.
            let letter = char::from(b'a' + ((n - 1) % 26) as u8);
            letter
                .to_string()
                .repeat((((n - 1) / 26) + 1).min(20) as usize)
        }
        "lowerRoman" | "upperRoman" if (1..4000).contains(&n) => {
            let mut rest = n;
            let mut out = String::new();
            for (value, digits) in [
                (1000, "m"),
                (900, "cm"),
                (500, "d"),
                (400, "cd"),
                (100, "c"),
                (90, "xc"),
                (50, "l"),
                (40, "xl"),
                (10, "x"),
                (9, "ix"),
                (5, "v"),
                (4, "iv"),
                (1, "i"),
            ] {
                while rest >= value {
                    out.push_str(digits);
                    rest -= value;
                }
            }
            out
        }
        "decimalZero" => format!("{n:02}"),
        "none" => String::new(),
        _ => n.to_string(),
    };
    if format.starts_with("upper") {
        lower.to_uppercase()
    } else {
        lower
    }
}
