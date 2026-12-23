//! The document between the file and the editor: what the editor's JSON says, in plain types. Comparing two of
//! them tells whether the user changed something.

use serde_json::{Map, Value, json};

/// How text is set in a paragraph.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Align {
    Left,
    Center,
    Right,
    Justify,
}

impl Align {
    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Left => "left",
            Self::Center => "center",
            Self::Right => "right",
            Self::Justify => "justify",
        }
    }

    fn from_name(name: &str) -> Option<Self> {
        match name {
            "left" | "start" => Some(Self::Left),
            "center" => Some(Self::Center),
            "right" | "end" => Some(Self::Right),
            "justify" => Some(Self::Justify),
            _ => None,
        }
    }
}

/// Text above or below the line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub(super) enum Script {
    #[default]
    None,
    Sub,
    Super,
}

/// What sets a piece of text apart from its paragraph's style.
#[derive(Debug, Clone, PartialEq, Eq, Default, Hash)]
pub(super) struct Marks {
    pub(super) bold: bool,
    pub(super) italic: bool,
    pub(super) underline: bool,
    pub(super) strike: bool,
    pub(super) script: Script,
    pub(super) code: bool,
    pub(super) link: Option<String>,
    pub(super) highlight: Option<String>,
    pub(super) color: Option<String>,
    pub(super) font: Option<String>,
    /// In half points, as Word counts.
    pub(super) size: Option<i32>,
    pub(super) background: Option<String>,
}

impl Marks {
    /// Only the link, for what is not text.
    pub(super) fn only_link(self) -> Self {
        Self {
            link: self.link,
            ..Self::default()
        }
    }

    /// The same without the link.
    pub(super) fn without_link(&self) -> Self {
        Self {
            link: None,
            ..self.clone()
        }
    }
}

/// A picture in a line.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(super) struct Image {
    pub(super) src: String,
    pub(super) alt: String,
    pub(super) title: String,
    /// In pixels of 1/96 inch.
    pub(super) width: Option<i32>,
    pub(super) height: Option<i32>,
    /// Which picture of the opened file it is.
    pub(super) embed_id: Option<String>,
}

/// Something the editor only shows as a labelled box.
#[derive(Debug, Clone, Eq)]
pub(super) struct Opaque {
    pub(super) id: String,
    pub(super) label: String,
    pub(super) text: String,
}

impl PartialEq for Opaque {
    /// Its id says which one it is; the rest only shows it.
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id && (!self.id.is_empty() || self.text == other.text)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Piece {
    Text(String),
    Break,
    Image(Box<Image>),
    Opaque(Box<Opaque>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Inline {
    pub(super) piece: Piece,
    pub(super) marks: Marks,
}

/// A paragraph or a heading. Lengths are in twentieths of a point; `None` leaves the matter to the style.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(super) struct Para {
    /// 1 to 6 for a heading.
    pub(super) level: Option<u8>,
    pub(super) style: Option<String>,
    pub(super) align: Option<Align>,
    pub(super) indent_left: Option<i32>,
    pub(super) indent_first: Option<i32>,
    pub(super) space_before: Option<i32>,
    pub(super) space_after: Option<i32>,
    /// In 240ths of a line.
    pub(super) line: Option<i32>,
    pub(super) page_break_before: bool,
    pub(super) inlines: Vec<Inline>,
    pub(super) src: Option<u64>,
    /// The number the file gives a heading, only to show.
    pub(super) number: Option<String>,
}

impl Para {
    /// Whether both say the same, wherever they come from.
    pub(super) fn same(&self, other: &Self) -> bool {
        self.same_attrs(other) && self.inlines == other.inlines
    }

    /// Whether both are set the same way.
    pub(super) fn same_attrs(&self, other: &Self) -> bool {
        self.level == other.level
            && self.style == other.style
            && self.align == other.align
            && self.indent_left == other.indent_left
            && self.indent_first == other.indent_first
            && self.space_before == other.space_before
            && self.space_after == other.space_after
            && self.line == other.line
            && self.page_break_before == other.page_break_before
    }

    /// Whether it is an empty paragraph somebody typed or the editor added.
    pub(super) fn is_blank(&self) -> bool {
        self.src.is_none() && self.same(&Self::default())
    }

    pub(super) fn text(&self) -> String {
        let mut out = String::new();
        for inline in &self.inlines {
            match &inline.piece {
                Piece::Text(text) => out.push_str(text),
                Piece::Break => out.push('\n'),
                Piece::Image(image) => out.push_str(&image.alt),
                Piece::Opaque(opaque) => {
                    if opaque.label != "Footnote" && opaque.label != "Endnote" {
                        out.push_str(&opaque.text);
                    }
                }
            }
        }
        out
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ListKind {
    Bullet,
    Ordered,
    Task,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ListItem {
    pub(super) checked: bool,
    pub(super) blocks: Vec<Block>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct List {
    pub(super) kind: ListKind,
    pub(super) start: i32,
    pub(super) items: Vec<ListItem>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Cell {
    pub(super) header: bool,
    pub(super) colspan: usize,
    pub(super) rowspan: usize,
    /// Pixels of 1/96 inch, one for each column it covers.
    pub(super) colwidth: Option<Vec<i32>>,
    pub(super) background: Option<String>,
    pub(super) blocks: Vec<Block>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(super) struct Row {
    /// Pixels of 1/96 inch.
    pub(super) height: Option<i32>,
    pub(super) cells: Vec<Cell>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(super) struct Table {
    pub(super) src: Option<u64>,
    /// The style of the file; for the editor to show, as it cannot change it.
    pub(super) style: Option<String>,
    pub(super) rows: Vec<Row>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Block {
    Para(Para),
    List(List),
    Table(Table),
    PageBreak(Option<u64>),
    Opaque(Opaque),
    Quote(Vec<Block>),
    Code(String),
    Rule,
}

/// Twentieths of a point from points.
pub(super) fn twips(points: f64) -> i32 {
    (points * 20.0).round().clamp(-2_000_000.0, 2_000_000.0) as i32
}

/// Points from twentieths.
pub(super) fn points(twips: i32) -> f64 {
    f64::from(twips) / 20.0
}

/// Pixels of 1/96 inch from twentieths of a point.
pub(super) fn px_of_twips(twips: i32) -> i32 {
    (f64::from(twips) / 15.0).round() as i32
}

/// A color as `#rrggbb`, from any way CSS or an editor writes one.
pub(super) fn color(text: &str) -> Option<String> {
    let text = text.trim();
    let rgb = if let Some(hex) = text.strip_prefix('#') {
        if !hex.is_ascii() {
            return None;
        }
        let digit = |at: usize| {
            u8::from_str_radix(hex.get(at..=at)?, 16)
                .ok()
                .map(|d| d * 17)
        };
        let pair = |at: usize| u8::from_str_radix(hex.get(at..at + 2)?, 16).ok();
        match hex.len() {
            3 | 4 => [digit(0)?, digit(1)?, digit(2)?],
            6 | 8 => [pair(0)?, pair(2)?, pair(4)?],
            _ => return None,
        }
    } else if let Some(list) = text
        .strip_prefix("rgba(")
        .or_else(|| text.strip_prefix("rgb("))
        .and_then(|t| t.strip_suffix(')'))
    {
        let mut parts = list
            .split([',', ' ', '/'])
            .filter(|part| !part.is_empty())
            .map(|part| {
                part.parse::<f64>()
                    .ok()
                    .map(|n| n.round().clamp(0.0, 255.0) as u8)
            });
        [parts.next()??, parts.next()??, parts.next()??]
    } else {
        match text.to_ascii_lowercase().as_str() {
            "black" => [0, 0, 0],
            "white" => [255, 255, 255],
            "red" => [255, 0, 0],
            "green" => [0, 128, 0],
            "blue" => [0, 0, 255],
            "yellow" => [255, 255, 0],
            "orange" => [255, 165, 0],
            "purple" => [128, 0, 128],
            "gray" | "grey" => [128, 128, 128],
            _ => return None,
        }
    };
    Some(format!("#{:02x}{:02x}{:02x}", rgb[0], rgb[1], rgb[2]))
}

/// Half points from a size such as `11pt`, `14px` or a number of points.
fn font_size(value: &Value) -> Option<i32> {
    let points = match value {
        Value::Number(number) => number.as_f64()?,
        Value::String(text) => {
            let text = text.trim();
            if let Some(px) = text.strip_suffix("px") {
                px.trim().parse::<f64>().ok()? * 0.75
            } else if let Some(rem) = text.strip_suffix("rem").or_else(|| text.strip_suffix("em")) {
                rem.trim().parse::<f64>().ok()? * 12.0
            } else {
                text.trim_end_matches("pt").trim().parse::<f64>().ok()?
            }
        }
        _ => return None,
    };
    (points > 0.0).then(|| (points * 2.0).round().clamp(2.0, 3276.0) as i32)
}

/// The first of the fonts a CSS list names.
fn font_family(text: &str) -> Option<String> {
    let first = text.split(',').next()?.trim().trim_matches(['"', '\'']);
    (!first.is_empty() && first.len() < 100).then(|| first.to_owned())
}

fn number_text(value: f64) -> Value {
    if value.fract() == 0.0 && value.abs() < 1e15 {
        json!(value as i64)
    } else {
        json!(value)
    }
}

/* ── From JSON ── */

const NOT_A_DOC: &str = "The text to save is not a document";

fn str_attr<'a>(attrs: &'a Value, name: &str) -> Option<&'a str> {
    attrs.get(name)?.as_str().filter(|text| !text.is_empty())
}

fn twips_attr(attrs: &Value, name: &str) -> Option<i32> {
    attrs.get(name)?.as_f64().map(twips)
}

fn whole_attr(attrs: &Value, name: &str) -> Option<i64> {
    let value = attrs.get(name)?;
    value
        .as_f64()
        .or_else(|| value.as_str()?.trim_end_matches("px").parse().ok())
        .filter(|n| n.is_finite())
        .map(|n| n.round() as i64)
}

fn px_attr(attrs: &Value, name: &str) -> Option<i32> {
    whole_attr(attrs, name)
        .filter(|n| *n > 0)
        .map(|n| n.min(20_000) as i32)
}

fn src_attr(attrs: &Value) -> Option<u64> {
    whole_attr(attrs, "src").and_then(|n| u64::try_from(n).ok())
}

fn marks_from(node: &Value) -> Marks {
    let mut marks = Marks::default();
    let list = node.get("marks").and_then(Value::as_array);
    for mark in list.into_iter().flatten() {
        let attrs = mark.get("attrs").unwrap_or(&Value::Null);
        match mark.get("type").and_then(Value::as_str).unwrap_or_default() {
            "bold" => marks.bold = true,
            "italic" => marks.italic = true,
            "underline" => marks.underline = true,
            "strike" => marks.strike = true,
            "subscript" => marks.script = Script::Sub,
            "superscript" => marks.script = Script::Super,
            "code" => marks.code = true,
            "link" => marks.link = str_attr(attrs, "href").map(str::to_owned),
            "highlight" => {
                marks.highlight = Some(
                    str_attr(attrs, "color")
                        .and_then(color)
                        .unwrap_or_else(|| "#ffff00".to_owned()),
                );
            }
            "textStyle" => {
                marks.color = str_attr(attrs, "color").and_then(color);
                marks.font = str_attr(attrs, "fontFamily").and_then(font_family);
                marks.size = attrs.get("fontSize").and_then(font_size);
                marks.background = str_attr(attrs, "backgroundColor").and_then(color);
            }
            _ => {}
        }
    }
    marks
}

/// Adds a piece, joining text set the same way.
pub(super) fn push_inline(out: &mut Vec<Inline>, piece: Piece, marks: Marks) {
    let marks = match piece {
        Piece::Text(_) => marks,
        _ => marks.only_link(),
    };
    if let Piece::Text(more) = &piece {
        if more.is_empty() {
            return;
        }
        if let Some(Inline {
            piece: Piece::Text(text),
            marks: last,
        }) = out.last_mut()
            && *last == marks
        {
            text.push_str(more);
            return;
        }
    }
    out.push(Inline { piece, marks });
}

fn opaque_from(attrs: &Value) -> Opaque {
    let text = |name: &str| str_attr(attrs, name).unwrap_or_default().to_owned();
    Opaque {
        id: text("id"),
        label: text("label"),
        text: text("text"),
    }
}

fn inlines_from(node: &Value) -> Vec<Inline> {
    let mut out = Vec::new();
    for child in node
        .get("content")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let attrs = child.get("attrs").unwrap_or(&Value::Null);
        let piece = match child
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or_default()
        {
            "text" => {
                let text = child
                    .get("text")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                // The editor's line breaks are nodes; a raw one is a space, as in a web page.
                Piece::Text(text.replace(['\n', '\r'], " "))
            }
            "hardBreak" => Piece::Break,
            "image" => Piece::Image(Box::new(image_from(attrs))),
            "docxInline" => Piece::Opaque(Box::new(opaque_from(attrs))),
            _ => continue,
        };
        push_inline(&mut out, piece, marks_from(child));
    }
    out
}

fn image_from(attrs: &Value) -> Image {
    Image {
        src: str_attr(attrs, "src").unwrap_or_default().to_owned(),
        alt: str_attr(attrs, "alt").unwrap_or_default().to_owned(),
        title: str_attr(attrs, "title").unwrap_or_default().to_owned(),
        width: px_attr(attrs, "width"),
        height: px_attr(attrs, "height"),
        embed_id: str_attr(attrs, "embedId").map(str::to_owned),
    }
}

fn para_from(node: &Value, level: Option<u8>) -> Para {
    let attrs = node.get("attrs").unwrap_or(&Value::Null);
    Para {
        level,
        style: str_attr(attrs, "styleId").map(str::to_owned),
        align: str_attr(attrs, "textAlign").and_then(Align::from_name),
        indent_left: twips_attr(attrs, "indentLeft"),
        indent_first: twips_attr(attrs, "indentFirst"),
        space_before: twips_attr(attrs, "spaceBefore"),
        space_after: twips_attr(attrs, "spaceAfter"),
        line: attrs
            .get("lineHeight")
            .and_then(|v| v.as_f64().or_else(|| v.as_str()?.parse().ok()))
            .filter(|n| *n > 0.0)
            .map(|n| (n * 240.0).round().clamp(1.0, 31_680.0) as i32),
        page_break_before: attrs.get("pageBreakBefore") == Some(&Value::Bool(true)),
        inlines: inlines_from(node),
        src: src_attr(attrs),
        number: None,
    }
}

fn cell_from(node: &Value, header: bool) -> Cell {
    let attrs = node.get("attrs").unwrap_or(&Value::Null);
    let span = |name: &str| whole_attr(attrs, name).unwrap_or(1).clamp(1, 1000) as usize;
    let mut blocks = blocks_from(node);
    if blocks.is_empty() {
        blocks.push(Block::Para(Para::default()));
    }
    Cell {
        header,
        colspan: span("colspan"),
        rowspan: span("rowspan"),
        colwidth: attrs
            .get("colwidth")
            .and_then(Value::as_array)
            .map(|widths| {
                widths
                    .iter()
                    .map(|w| w.as_f64().unwrap_or(0.0).round().clamp(0.0, 20_000.0) as i32)
                    .collect()
            }),
        background: str_attr(attrs, "background").and_then(color),
        blocks,
    }
}

fn table_from(node: &Value) -> Table {
    let rows = node
        .get("content")
        .and_then(Value::as_array)
        .into_iter()
        .flatten();
    let attrs = node.get("attrs").unwrap_or(&Value::Null);
    Table {
        src: src_attr(attrs),
        style: str_attr(attrs, "styleId").map(str::to_owned),
        rows: rows
            .map(|row| Row {
                height: row.get("attrs").and_then(|attrs| px_attr(attrs, "height")),
                cells: row
                    .get("content")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .map(|cell| {
                        cell_from(
                            cell,
                            cell.get("type").and_then(Value::as_str) == Some("tableHeader"),
                        )
                    })
                    .collect(),
            })
            .collect(),
    }
}

fn list_from(node: &Value, kind: ListKind) -> List {
    let items = node
        .get("content")
        .and_then(Value::as_array)
        .into_iter()
        .flatten();
    List {
        kind,
        start: node
            .get("attrs")
            .and_then(|attrs| whole_attr(attrs, "start"))
            .unwrap_or(1)
            .clamp(0, 32_767) as i32,
        items: items
            .map(|item| ListItem {
                checked: item.get("attrs").and_then(|a| a.get("checked"))
                    == Some(&Value::Bool(true)),
                blocks: blocks_from(item),
            })
            .collect(),
    }
}

fn blocks_from(node: &Value) -> Vec<Block> {
    let mut out = Vec::new();
    for child in node
        .get("content")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let attrs = child.get("attrs").unwrap_or(&Value::Null);
        let block = match child
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or_default()
        {
            "paragraph" => Block::Para(para_from(child, None)),
            "heading" => {
                let level = whole_attr(attrs, "level").unwrap_or(1).clamp(1, 6) as u8;
                Block::Para(para_from(child, Some(level)))
            }
            "bulletList" => Block::List(list_from(child, ListKind::Bullet)),
            "orderedList" => Block::List(list_from(child, ListKind::Ordered)),
            "taskList" => Block::List(list_from(child, ListKind::Task)),
            "table" => Block::Table(table_from(child)),
            "pageBreak" => Block::PageBreak(src_attr(attrs)),
            "docxBlock" => Block::Opaque(opaque_from(attrs)),
            "blockquote" => Block::Quote(blocks_from(child)),
            "codeBlock" => Block::Code(
                child
                    .get("content")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(|text| text.get("text").and_then(Value::as_str))
                    .collect(),
            ),
            "horizontalRule" => Block::Rule,
            // A picture on its own, from an editor that keeps them as blocks.
            "image" => Block::Para(Para {
                inlines: vec![Inline {
                    piece: Piece::Image(Box::new(image_from(attrs))),
                    marks: Marks::default(),
                }],
                ..Para::default()
            }),
            // An unknown wrapper: what is in it still counts.
            _ => {
                out.extend(blocks_from(child));
                continue;
            }
        };
        out.push(block);
    }
    out
}

/// Reads the editor's document.
pub(super) fn from_json(text: &str) -> Result<Vec<Block>, String> {
    let doc: Value = serde_json::from_str(text).map_err(|_| NOT_A_DOC.to_owned())?;
    if doc.get("type").and_then(Value::as_str) != Some("doc") {
        return Err(NOT_A_DOC.to_owned());
    }
    Ok(blocks_from(&doc))
}

/* ── To JSON ── */

fn node(kind: &str, attrs: Map<String, Value>, content: Option<Vec<Value>>) -> Value {
    let mut out = Map::new();
    out.insert("type".into(), kind.into());
    if !attrs.is_empty() {
        out.insert("attrs".into(), Value::Object(attrs));
    }
    if let Some(content) = content
        && !content.is_empty()
    {
        out.insert("content".into(), Value::Array(content));
    }
    Value::Object(out)
}

fn marks_to(marks: &Marks) -> Vec<Value> {
    let mut out = Vec::new();
    let mut plain = |on: bool, name: &str| {
        if on {
            out.push(json!({ "type": name }));
        }
    };
    plain(marks.bold, "bold");
    plain(marks.italic, "italic");
    plain(marks.underline, "underline");
    plain(marks.strike, "strike");
    plain(marks.script == Script::Sub, "subscript");
    plain(marks.script == Script::Super, "superscript");
    plain(marks.code, "code");
    if let Some(href) = &marks.link {
        out.push(json!({ "type": "link", "attrs": { "href": href } }));
    }
    if let Some(color) = &marks.highlight {
        out.push(json!({ "type": "highlight", "attrs": { "color": color } }));
    }
    let mut style = Map::new();
    if let Some(color) = &marks.color {
        style.insert("color".into(), color.as_str().into());
    }
    if let Some(font) = &marks.font {
        style.insert("fontFamily".into(), font.as_str().into());
    }
    if let Some(size) = marks.size {
        let points = number_text(f64::from(size) / 2.0);
        style.insert("fontSize".into(), format!("{points}pt").into());
    }
    if let Some(color) = &marks.background {
        style.insert("backgroundColor".into(), color.as_str().into());
    }
    if !style.is_empty() {
        out.push(json!({ "type": "textStyle", "attrs": style }));
    }
    out
}

fn inline_to(inline: &Inline) -> Value {
    let mut out = match &inline.piece {
        Piece::Text(text) => json!({ "type": "text", "text": text }),
        Piece::Break => json!({ "type": "hardBreak" }),
        Piece::Image(image) => {
            let mut attrs = Map::new();
            attrs.insert("src".into(), image.src.as_str().into());
            for (name, text) in [("alt", &image.alt), ("title", &image.title)] {
                if !text.is_empty() {
                    attrs.insert(name.into(), text.as_str().into());
                }
            }
            for (name, size) in [("width", image.width), ("height", image.height)] {
                if let Some(size) = size {
                    attrs.insert(name.into(), size.into());
                }
            }
            if let Some(id) = &image.embed_id {
                attrs.insert("embedId".into(), id.as_str().into());
            }
            node("image", attrs, None)
        }
        Piece::Opaque(opaque) => opaque_to("docxInline", opaque),
    };
    let marks = marks_to(&inline.marks);
    if !marks.is_empty()
        && let Some(out) = out.as_object_mut()
    {
        out.insert("marks".into(), Value::Array(marks));
    }
    out
}

fn opaque_to(kind: &str, opaque: &Opaque) -> Value {
    json!({
        "type": kind,
        "attrs": { "id": opaque.id, "label": opaque.label, "text": opaque.text }
    })
}

fn para_to(para: &Para) -> Value {
    let mut attrs = Map::new();
    if let Some(level) = para.level {
        attrs.insert("level".into(), level.into());
    }
    if let Some(align) = para.align {
        attrs.insert("textAlign".into(), align.name().into());
    }
    if let Some(style) = &para.style {
        attrs.insert("styleId".into(), style.as_str().into());
    }
    for (name, value) in [
        ("indentLeft", para.indent_left),
        ("indentFirst", para.indent_first),
        ("spaceBefore", para.space_before),
        ("spaceAfter", para.space_after),
    ] {
        if let Some(value) = value {
            attrs.insert(name.into(), number_text(points(value)));
        }
    }
    if let Some(line) = para.line {
        let multiple = (f64::from(line) / 240.0 * 10_000.0).round() / 10_000.0;
        attrs.insert("lineHeight".into(), number_text(multiple));
    }
    if para.page_break_before {
        attrs.insert("pageBreakBefore".into(), true.into());
    }
    if let Some(number) = &para.number {
        attrs.insert("number".into(), number.as_str().into());
    }
    if let Some(src) = para.src {
        attrs.insert("src".into(), src.into());
    }
    let kind = if para.level.is_some() {
        "heading"
    } else {
        "paragraph"
    };
    node(
        kind,
        attrs,
        Some(para.inlines.iter().map(inline_to).collect()),
    )
}

fn table_to(table: &Table) -> Value {
    let rows = table.rows.iter().map(|row| {
        let cells = row.cells.iter().map(|cell| {
            let mut attrs = Map::new();
            attrs.insert("colspan".into(), cell.colspan.into());
            attrs.insert("rowspan".into(), cell.rowspan.into());
            attrs.insert("colwidth".into(), json!(cell.colwidth));
            if let Some(background) = &cell.background {
                attrs.insert("background".into(), background.as_str().into());
            }
            let kind = if cell.header {
                "tableHeader"
            } else {
                "tableCell"
            };
            node(
                kind,
                attrs,
                Some(cell.blocks.iter().map(block_to).collect()),
            )
        });
        let mut attrs = Map::new();
        if let Some(height) = row.height {
            attrs.insert("height".into(), height.into());
        }
        node("tableRow", attrs, Some(cells.collect()))
    });
    let mut attrs = Map::new();
    if let Some(src) = table.src {
        attrs.insert("src".into(), src.into());
    }
    if let Some(style) = &table.style {
        attrs.insert("styleId".into(), style.as_str().into());
    }
    node("table", attrs, Some(rows.collect()))
}

fn block_to(block: &Block) -> Value {
    match block {
        Block::Para(para) => para_to(para),
        Block::Table(table) => table_to(table),
        Block::PageBreak(src) => {
            let mut attrs = Map::new();
            if let Some(src) = src {
                attrs.insert("src".into(), (*src).into());
            }
            node("pageBreak", attrs, None)
        }
        Block::Opaque(opaque) => opaque_to("docxBlock", opaque),
        Block::Rule => node("horizontalRule", Map::new(), None),
        Block::Quote(blocks) => node(
            "blockquote",
            Map::new(),
            Some(blocks.iter().map(block_to).collect()),
        ),
        Block::Code(text) => {
            let content = (!text.is_empty()).then(|| vec![json!({ "type": "text", "text": text })]);
            node("codeBlock", Map::new(), content)
        }
        Block::List(list) => {
            let mut attrs = Map::new();
            let (kind, item_kind) = match list.kind {
                ListKind::Bullet => ("bulletList", "listItem"),
                ListKind::Ordered => {
                    attrs.insert("start".into(), list.start.into());
                    ("orderedList", "listItem")
                }
                ListKind::Task => ("taskList", "taskItem"),
            };
            let items = list.items.iter().map(|item| {
                let mut attrs = Map::new();
                if list.kind == ListKind::Task {
                    attrs.insert("checked".into(), item.checked.into());
                }
                node(
                    item_kind,
                    attrs,
                    Some(item.blocks.iter().map(block_to).collect()),
                )
            });
            node(kind, attrs, Some(items.collect()))
        }
    }
}

/// Writes the document for the editor.
pub(super) fn to_json(blocks: &[Block]) -> String {
    node(
        "doc",
        Map::new(),
        Some(blocks.iter().map(block_to).collect()),
    )
    .to_string()
}

/// The text of the blocks: a line for a paragraph, tabs between cells.
pub(super) fn plain_text(blocks: &[Block], out: &mut String) {
    for block in blocks {
        match block {
            Block::Para(para) => {
                out.push_str(&para.text());
                out.push('\n');
            }
            Block::List(list) => {
                for item in &list.items {
                    plain_text(&item.blocks, out);
                }
            }
            Block::Table(table) => {
                for row in &table.rows {
                    for (i, cell) in row.cells.iter().enumerate() {
                        if i > 0 {
                            out.push('\t');
                        }
                        let mut text = String::new();
                        plain_text(&cell.blocks, &mut text);
                        out.push_str(&text.trim_end().replace('\n', " "));
                    }
                    out.push('\n');
                }
            }
            Block::Opaque(opaque) => {
                if !opaque.text.is_empty() {
                    out.push_str(&opaque.text);
                    out.push('\n');
                }
            }
            Block::Quote(blocks) => plain_text(blocks, out),
            Block::Code(text) => {
                out.push_str(text);
                out.push('\n');
            }
            Block::PageBreak(_) | Block::Rule => {}
        }
    }
}
