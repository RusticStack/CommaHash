//! A small XML tree that remembers where every element is in its part, so that whatever nobody changed can be
//! copied byte for byte.

use std::borrow::Cow;
use std::ops::Range;

use quick_xml::events::Event;
use quick_xml::events::attributes::Attributes;
use quick_xml::reader::Reader;

/// How deep elements may nest. Word itself stays far below it.
const MAX_DEPTH: usize = 240;

/// The namespaces the document engine knows, whatever prefix a file gives them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Ns {
    /// WordprocessingML.
    W,
    /// Relationships of the office document (`r:id`).
    R,
    /// Drawings placed in a text.
    Wp,
    /// DrawingML.
    A,
    /// Pictures.
    Pic,
    /// Markup compatibility.
    Mc,
    /// Old vector markup.
    V,
    /// Equations.
    M,
    /// Word 2010.
    W14,
    /// No namespace.
    None,
    /// Any other.
    Other,
}

fn namespace_of(uri: &str) -> Ns {
    match uri {
        "http://schemas.openxmlformats.org/wordprocessingml/2006/main"
        | "http://purl.oclc.org/ooxml/wordprocessingml/main" => Ns::W,
        "http://schemas.openxmlformats.org/officeDocument/2006/relationships"
        | "http://purl.oclc.org/ooxml/officeDocument/relationships" => Ns::R,
        "http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing"
        | "http://purl.oclc.org/ooxml/drawingml/wordprocessingDrawing" => Ns::Wp,
        "http://schemas.openxmlformats.org/drawingml/2006/main"
        | "http://purl.oclc.org/ooxml/drawingml/main" => Ns::A,
        "http://schemas.openxmlformats.org/drawingml/2006/picture"
        | "http://purl.oclc.org/ooxml/drawingml/picture" => Ns::Pic,
        "http://schemas.openxmlformats.org/markup-compatibility/2006" => Ns::Mc,
        "urn:schemas-microsoft-com:vml" => Ns::V,
        "http://schemas.openxmlformats.org/officeDocument/2006/math"
        | "http://purl.oclc.org/ooxml/officeDocument/math" => Ns::M,
        "http://schemas.microsoft.com/office/word/2010/wordml" => Ns::W14,
        "" => Ns::None,
        _ => Ns::Other,
    }
}

/// The prefixes in scope at a place of a part, the innermost last.
#[derive(Debug, Clone, Default)]
pub(super) struct Scope(Vec<(Box<str>, Ns)>);

impl Scope {
    fn get(&self, prefix: &str) -> Ns {
        self.0
            .iter()
            .rev()
            .find(|(known, _)| &**known == prefix)
            .map_or(
                if prefix.is_empty() {
                    Ns::None
                } else {
                    Ns::Other
                },
                |(_, ns)| *ns,
            )
    }

    /// Whether `prefix` names `ns` here.
    pub(super) fn binds(&self, prefix: &str, ns: Ns) -> bool {
        self.get(prefix) == ns
    }

    /// Adds what the attributes of a start tag declare.
    fn declare(&mut self, tag: &str) -> Result<(), String> {
        if !tag.contains("xmlns") {
            return Ok(());
        }
        for (key, value) in raw_attributes(tag)? {
            if key == "xmlns" {
                self.0.push(("".into(), namespace_of(&unescape(value))));
            } else if let Some(prefix) = key.strip_prefix("xmlns:") {
                self.0.push((prefix.into(), namespace_of(&unescape(value))));
            }
        }
        Ok(())
    }
}

/// An attribute: its namespace, its name without prefix and its value.
#[derive(Debug, Clone)]
pub(super) struct Attr<'a> {
    pub(super) ns: Ns,
    pub(super) name: &'a str,
    pub(super) value: Cow<'a, str>,
}

/// An element and where it is.
#[derive(Debug, Clone)]
pub(super) struct El<'a> {
    pub(super) ns: Ns,
    pub(super) name: &'a str,
    pub(super) attrs: Vec<Attr<'a>>,
    pub(super) nodes: Vec<Node<'a>>,
    /// The whole element in its part.
    pub(super) range: Range<usize>,
    /// What is between its tags; empty at the end of an element without content.
    pub(super) inner: Range<usize>,
}

/// What an element holds.
#[derive(Debug, Clone)]
pub(super) enum Node<'a> {
    El(El<'a>),
    Text(Cow<'a, str>),
}

impl<'a> El<'a> {
    /// Whether it is WordprocessingML's `name`.
    pub(super) fn is(&self, name: &str) -> bool {
        self.ns == Ns::W && self.name == name
    }

    /// Whether it is `name` of `ns`.
    pub(super) fn is_ns(&self, ns: Ns, name: &str) -> bool {
        self.ns == ns && self.name == name
    }

    /// Its elements, in order.
    pub(super) fn els(&self) -> impl Iterator<Item = &El<'a>> {
        self.nodes.iter().filter_map(|node| match node {
            Node::El(el) => Some(el),
            Node::Text(_) => None,
        })
    }

    /// Its first WordprocessingML element named `name`.
    pub(super) fn child(&self, name: &str) -> Option<&El<'a>> {
        self.els().find(|el| el.is(name))
    }

    /// Its first element `name` of `ns`.
    pub(super) fn child_ns(&self, ns: Ns, name: &str) -> Option<&El<'a>> {
        self.els().find(|el| el.is_ns(ns, name))
    }

    /// The first element `name` of `ns` anywhere under it.
    pub(super) fn find(&self, ns: Ns, name: &str) -> Option<&El<'a>> {
        self.els().find_map(|el| {
            if el.is_ns(ns, name) {
                Some(el)
            } else {
                el.find(ns, name)
            }
        })
    }

    /// The WordprocessingML attribute `name` (`w:val`).
    pub(super) fn attr(&self, name: &str) -> Option<&str> {
        self.attr_ns(Ns::W, name)
            .or_else(|| self.attr_ns(Ns::None, name))
    }

    /// The attribute `name` of `ns`.
    pub(super) fn attr_ns(&self, ns: Ns, name: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|attr| attr.ns == ns && attr.name == name)
            .map(|attr| &*attr.value)
    }

    /// The `w:val` of its element `name`.
    pub(super) fn val(&self, name: &str) -> Option<&str> {
        self.child(name)?.attr("val")
    }

    /// Its `w:val` as a switch: on without a value.
    pub(super) fn on(&self) -> bool {
        !matches!(self.attr("val"), Some("0" | "false" | "off" | "none"))
    }

    /// The switch `name` among its elements.
    pub(super) fn switch(&self, name: &str) -> Option<bool> {
        self.child(name).map(El::on)
    }

    /// Its attribute `name` as a whole number.
    pub(super) fn int(&self, name: &str) -> Option<i32> {
        parse_int(self.attr(name)?)
    }

    /// The text directly in it.
    pub(super) fn own_text(&self) -> String {
        self.nodes
            .iter()
            .filter_map(|node| match node {
                Node::Text(text) => Some(&**text),
                Node::El(_) => None,
            })
            .collect()
    }

    /// Where its start tag is.
    pub(super) fn open(&self) -> Range<usize> {
        self.range.start..self.inner.start
    }

    /// Where its end tag is; empty for an element without content.
    pub(super) fn close(&self) -> Range<usize> {
        self.inner.end..self.range.end
    }

    /// Whether it is written as one tag (`<w:p/>`).
    pub(super) fn is_single_tag(&self) -> bool {
        self.inner.start == self.range.end
    }
}

/// Reads a whole number, also one written with a fraction, as some programs do.
pub(super) fn parse_int(text: &str) -> Option<i32> {
    let text = text.trim();
    text.parse::<i32>().ok().or_else(|| {
        let number = text.trim_end_matches("pt").parse::<f64>().ok()?;
        let points = if text.ends_with("pt") { 20.0 } else { 1.0 };
        let value = (number * points).round();
        (value.abs() < 1e9).then_some(value as i32)
    })
}

fn raw_attributes(tag: &str) -> Result<Vec<(&str, &str)>, String> {
    // The tag without its brackets; the name ends at the first white space.
    let content = tag
        .trim_start_matches('<')
        .trim_end_matches('>')
        .trim_end_matches('/');
    let name_len = content
        .find(|c: char| c.is_ascii_whitespace())
        .unwrap_or(content.len());
    let mut out = Vec::new();
    for attr in Attributes::new(content, name_len).with_checks(false) {
        let attr = attr.map_err(|_| BROKEN.to_owned())?;
        let start = attr.value.as_ptr() as usize - content.as_ptr() as usize;
        out.push((attr.key.0, &content[start..start + attr.value.len()]));
    }
    Ok(out)
}

/// What a file that is not well-formed is refused with.
pub(super) const BROKEN: &str = "The document is damaged: a part of it is not valid XML";

/// The character an entity or a character reference stands for.
fn reference(name: &str) -> Option<char> {
    match name {
        "amp" => Some('&'),
        "lt" => Some('<'),
        "gt" => Some('>'),
        "quot" => Some('"'),
        "apos" => Some('\''),
        _ => {
            let number = name.strip_prefix('#')?;
            let code = match number.strip_prefix(['x', 'X']) {
                Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                None => number.parse().ok()?,
            };
            char::from_u32(code)
        }
    }
}

/// Text without its entities; ones nobody knows stay as they are.
pub(super) fn unescape(text: &str) -> Cow<'_, str> {
    if !text.contains('&') {
        return Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let known = rest
            .find(';')
            .and_then(|end| Some((reference(&rest[1..end])?, end)));
        match known {
            Some((c, end)) => {
                out.push(c);
                rest = &rest[end + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    Cow::Owned(out)
}

/// The parts of a qualified name.
fn split_name(name: &str) -> (&str, &str) {
    name.split_once(':').unwrap_or(("", name))
}

/// The name in a start tag, with its prefix.
pub(super) fn tag_name(tag: &str) -> &str {
    let name = tag.trim_start_matches('<');
    let end = name
        .find(|c: char| c.is_ascii_whitespace() || c == '/' || c == '>')
        .unwrap_or(name.len());
    &name[..end]
}

fn element<'a>(source: &'a str, range: Range<usize>, scope: &mut Scope) -> Result<El<'a>, String> {
    let tag = &source[range.clone()];
    scope.declare(tag)?;
    let (prefix, name) = split_name(tag_name(tag));
    let mut attrs = Vec::new();
    for (key, value) in raw_attributes(tag)? {
        if key.starts_with("xmlns") {
            continue;
        }
        let (prefix, name) = split_name(key);
        let ns = if prefix.is_empty() {
            Ns::None
        } else {
            scope.get(prefix)
        };
        attrs.push(Attr {
            ns,
            name,
            value: unescape(value),
        });
    }
    Ok(El {
        ns: scope.get(prefix),
        name,
        attrs,
        nodes: Vec::new(),
        inner: range.end..range.end,
        range,
    })
}

/// Steps through the XML in `within`, telling `visit` each event and where it is.
fn walk<'a>(
    source: &'a str,
    within: Range<usize>,
    mut visit: impl FnMut(Event<'a>, Range<usize>) -> Result<(), String>,
) -> Result<(), String> {
    let mut reader = Reader::from_str(&source[within.clone()]);
    reader.config_mut().allow_dangling_amp = true;
    let mut depth = 0usize;
    loop {
        let start = within.start + reader.buffer_position() as usize;
        let event = reader.read_event().map_err(|_| BROKEN.to_owned())?;
        let end = within.start + reader.buffer_position() as usize;
        match &event {
            Event::Eof => {
                return if depth == 0 {
                    Ok(())
                } else {
                    Err(BROKEN.to_owned())
                };
            }
            Event::Start(_) => {
                depth += 1;
                if depth > MAX_DEPTH {
                    return Err("The document is nested too deeply to open".to_owned());
                }
            }
            Event::End(_) => depth = depth.checked_sub(1).ok_or_else(|| BROKEN.to_owned())?,
            // Office files have none, and one could name other files or grow without end.
            Event::DocType(_) => {
                return Err("The document has a part that Word files must not have".to_owned());
            }
            _ => {}
        }
        visit(event, start..end)?;
    }
}

/// Reads the elements in `within`.
pub(super) fn parse<'a>(
    source: &'a str,
    within: Range<usize>,
    scope: &Scope,
) -> Result<Vec<Node<'a>>, String> {
    let mut scope = scope.clone();
    let mut open: Vec<(El<'a>, usize)> = Vec::new();
    let mut roots: Vec<Node<'a>> = Vec::new();

    fn push<'a>(open: &mut [(El<'a>, usize)], roots: &mut Vec<Node<'a>>, node: Node<'a>) {
        let nodes = match open.last_mut() {
            Some((parent, _)) => &mut parent.nodes,
            None => roots,
        };
        // Text comes in pieces around its entities.
        if let (Node::Text(piece), Some(Node::Text(text))) = (&node, nodes.last_mut()) {
            text.to_mut().push_str(piece);
            return;
        }
        nodes.push(node);
    }

    walk(source, within, |event, range| {
        match event {
            Event::Start(_) => {
                let names = scope.0.len();
                let el = element(source, range, &mut scope)?;
                open.push((el, names));
            }
            Event::Empty(_) => {
                let names = scope.0.len();
                let el = element(source, range, &mut scope)?;
                scope.0.truncate(names);
                push(&mut open, &mut roots, Node::El(el));
            }
            Event::End(_) => {
                let (mut el, names) = open.pop().ok_or_else(|| BROKEN.to_owned())?;
                scope.0.truncate(names);
                el.inner = el.inner.start..range.start;
                el.range.end = range.end;
                push(&mut open, &mut roots, Node::El(el));
            }
            Event::Text(_) => {
                let text = &source[range];
                push(&mut open, &mut roots, Node::Text(Cow::Borrowed(text)));
            }
            Event::CData(_) => {
                let text = &source[range];
                let text = text
                    .strip_prefix("<![CDATA[")
                    .and_then(|t| t.strip_suffix("]]>"))
                    .unwrap_or_default();
                push(&mut open, &mut roots, Node::Text(Cow::Borrowed(text)));
            }
            Event::GeneralRef(_) => {
                let name = source[range].trim_start_matches('&').trim_end_matches(';');
                if let Some(c) = reference(name) {
                    push(&mut open, &mut roots, Node::Text(Cow::Owned(c.to_string())));
                }
            }
            _ => {}
        }
        Ok(())
    })?;
    Ok(roots)
}

/// Reads a whole part: its outermost element and the names it declares.
pub(super) fn parse_part(source: &str) -> Result<(El<'_>, Scope), String> {
    let nodes = parse(source, 0..source.len(), &Scope::default())?;
    let root = nodes
        .into_iter()
        .find_map(|node| match node {
            Node::El(el) => Some(el),
            Node::Text(_) => None,
        })
        .ok_or_else(|| BROKEN.to_owned())?;
    let mut scope = Scope::default();
    scope.declare(&source[root.open()])?;
    Ok((root, scope))
}

/// Reads one element that is at `range`.
pub(super) fn parse_one<'a>(
    source: &'a str,
    range: Range<usize>,
    scope: &Scope,
) -> Result<El<'a>, String> {
    parse(source, range, scope)?
        .into_iter()
        .find_map(|node| match node {
            Node::El(el) => Some(el),
            Node::Text(_) => None,
        })
        .ok_or_else(|| BROKEN.to_owned())
}

/// The names in scope inside the element whose start tag is at `tag`.
pub(super) fn scope_in(source: &str, tag: Range<usize>, outer: &Scope) -> Result<Scope, String> {
    let mut scope = outer.clone();
    scope.declare(&source[tag])?;
    Ok(scope)
}

/// Makes sure that a part is well-formed and that every name in it means something.
pub(super) fn check(source: &str) -> Result<(), String> {
    const NOT_SAVED: &str = "The document could not be saved: the result would not open again";
    let mut scope = Scope::default();
    scope.0.push(("xml".into(), Ns::Other));
    let mut open = Vec::new();
    walk(source, 0..source.len(), |event, range| {
        match event {
            Event::Start(_) | Event::Empty(_) => {
                let names = scope.0.len();
                let tag = &source[range];
                scope.declare(tag)?;
                let knows = |name: &str| {
                    let (prefix, _) = split_name(name);
                    prefix.is_empty() || scope.0.iter().any(|(known, _)| &**known == prefix)
                };
                let is_known = knows(tag_name(tag))
                    && raw_attributes(tag)?
                        .iter()
                        .all(|(key, _)| key.starts_with("xmlns") || knows(key));
                if !is_known {
                    return Err(NOT_SAVED.to_owned());
                }
                if matches!(event, Event::Start(_)) {
                    open.push(names);
                } else {
                    scope.0.truncate(names);
                }
            }
            Event::End(_) => scope.0.truncate(open.pop().unwrap_or(0)),
            _ => {}
        }
        Ok(())
    })
    .map_err(|_| NOT_SAVED.to_owned())
}

/// Whether XML can hold the character at all.
fn is_xml_char(c: char) -> bool {
    matches!(c, '\t' | '\n' | '\r' | '\u{20}'..='\u{D7FF}' | '\u{E000}'..='\u{FFFD}' | '\u{10000}'..)
}

/// Writes text between tags.
pub(super) fn push_text(out: &mut String, text: &str) {
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            c if is_xml_char(c) => out.push(c),
            _ => {}
        }
    }
}

/// Text ready to go between quotes in a tag.
pub(super) fn attr_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 8);
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\n' => out.push_str("&#10;"),
            '\r' => out.push_str("&#13;"),
            '\t' => out.push_str("&#9;"),
            c if is_xml_char(c) => out.push(c),
            _ => {}
        }
    }
    out
}

/// The elements of a property list (`w:rPr`, `w:pPr`, …), changed one at a time while the others stay as they
/// were written.
#[derive(Debug, Clone)]
pub(super) struct Props {
    tag: &'static str,
    /// The start tag's attributes, as written.
    attrs: String,
    /// The name of every WordprocessingML element (empty for others) and its text.
    items: Vec<(String, String)>,
    /// The order the format wants its elements in.
    order: &'static [&'static str],
}

impl Props {
    /// The list written as `raw`, or an empty one.
    pub(super) fn new(
        tag: &'static str,
        order: &'static [&'static str],
        raw: Option<&str>,
        scope: &Scope,
    ) -> Result<Self, String> {
        let mut props = Self {
            tag,
            attrs: String::new(),
            items: Vec::new(),
            order,
        };
        if let Some(raw) = raw {
            let el = parse_one(raw, 0..raw.len(), scope)?;
            let open = &raw[el.open()];
            let name = tag_name(open);
            props.attrs = open[1 + name.len()..]
                .trim_end_matches('>')
                .trim_end_matches('/')
                .trim_end()
                .to_owned();
            for child in el.els() {
                let name = if child.ns == Ns::W { child.name } else { "" };
                props
                    .items
                    .push((name.to_owned(), raw[child.range.clone()].to_owned()));
            }
        }
        Ok(props)
    }

    /// The text of the element `name`.
    pub(super) fn get(&self, name: &str) -> Option<&str> {
        self.items
            .iter()
            .find(|(known, _)| known == name)
            .map(|(_, xml)| xml.as_str())
    }

    /// Takes every element `name` out.
    pub(super) fn remove(&mut self, name: &str) {
        self.items.retain(|(known, _)| known != name);
    }

    /// Puts `xml` in the place of the element `name`, or where the format wants it.
    pub(super) fn set(&mut self, name: &str, xml: String) {
        if let Some(item) = self.items.iter_mut().find(|(known, _)| known == name) {
            item.1 = xml;
            return;
        }
        let rank = |name: &str| {
            self.order
                .iter()
                .position(|known| *known == name)
                .unwrap_or(usize::MAX)
        };
        let own = rank(name);
        let at = self
            .items
            .iter()
            .position(|(known, _)| rank(known) > own)
            .unwrap_or(self.items.len());
        self.items.insert(at, (name.to_owned(), xml));
    }

    /// Puts elements before all others.
    pub(super) fn lead(&mut self, xml: &[String]) {
        let new = xml.iter().map(|xml| (String::new(), xml.clone()));
        self.items.splice(0..0, new);
    }

    /// The whole list, or nothing when it says nothing.
    pub(super) fn xml(&self) -> String {
        if self.items.is_empty() && self.attrs.is_empty() {
            return String::new();
        }
        let mut out = format!("<{}{}>", self.tag, self.attrs);
        for (_, xml) in &self.items {
            out.push_str(xml);
        }
        out.push_str("</");
        out.push_str(self.tag);
        out.push('>');
        out
    }
}
