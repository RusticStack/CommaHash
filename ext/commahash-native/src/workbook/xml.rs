//! A small XML tree for the parts of a workbook that are carried from the opened file into the saved
//! one. It keeps names, attributes and text exactly, so an element that nobody touches is written
//! back meaning what it meant.

use quick_xml::Reader;
use quick_xml::escape::{resolve_predefined_entity, unescape};
use quick_xml::events::{BytesStart, Event};

/// How deep elements may nest. Real files stay below thirty.
const MAX_DEPTH: usize = 200;

/// An element with its attributes and content.
#[derive(Debug, Clone, PartialEq, Default)]
pub(super) struct Element {
    /// The name with its prefix, as written.
    pub(super) name: String,
    pub(super) attrs: Vec<(String, String)>,
    pub(super) children: Vec<Node>,
}

/// What an element holds.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Node {
    Element(Element),
    Text(String),
}

/// The part of a name after its prefix.
pub(super) fn local_name(name: &str) -> &str {
    name.rsplit_once(':').map_or(name, |(_, local)| local)
}

impl Element {
    pub(super) fn new(name: &str) -> Self {
        Self {
            name: name.to_owned(),
            ..Self::default()
        }
    }

    pub(super) fn with(mut self, name: &str, value: impl ToString) -> Self {
        self.set(name, value);
        self
    }

    pub(super) fn child(mut self, child: Element) -> Self {
        self.children.push(Node::Element(child));
        self
    }

    pub(super) fn text_child(self, name: &str, text: impl ToString) -> Self {
        let mut child = Element::new(name);
        child.children.push(Node::Text(text.to_string()));
        self.child(child)
    }

    pub(super) fn local(&self) -> &str {
        local_name(&self.name)
    }

    /// The value of the attribute written exactly as `name`.
    pub(super) fn attr(&self, name: &str) -> Option<&str> {
        let found = self.attrs.iter().find(|(n, _)| n == name);
        found.map(|(_, value)| value.as_str())
    }

    /// The value of a prefixed attribute with the local name `local`, whatever its prefix (`r:id`).
    pub(super) fn attr_prefixed(&self, local: &str) -> Option<&str> {
        let found = self.attrs.iter().find(|(n, _)| {
            n.split_once(':')
                .is_some_and(|(p, l)| l == local && p != "xmlns")
        });
        found.map(|(_, value)| value.as_str())
    }

    pub(super) fn set(&mut self, name: &str, value: impl ToString) {
        let value = value.to_string();
        match self.attrs.iter_mut().find(|(n, _)| n == name) {
            Some(slot) => slot.1 = value,
            None => self.attrs.push((name.to_owned(), value)),
        }
    }

    pub(super) fn unset(&mut self, name: &str) {
        self.attrs.retain(|(n, _)| n != name);
    }

    pub(super) fn elements(&self) -> impl Iterator<Item = &Element> {
        self.children.iter().filter_map(|node| match node {
            Node::Element(element) => Some(element),
            Node::Text(_) => None,
        })
    }

    pub(super) fn elements_mut(&mut self) -> impl Iterator<Item = &mut Element> {
        self.children.iter_mut().filter_map(|node| match node {
            Node::Element(element) => Some(element),
            Node::Text(_) => None,
        })
    }

    /// The first child element with this local name.
    pub(super) fn find(&self, local: &str) -> Option<&Element> {
        self.elements().find(|e| e.local() == local)
    }

    pub(super) fn find_mut(&mut self, local: &str) -> Option<&mut Element> {
        self.elements_mut().find(|e| e.local() == local)
    }

    /// The element at the end of a path of local names.
    pub(super) fn path(&self, path: &[&str]) -> Option<&Element> {
        path.iter().try_fold(self, |at, local| at.find(local))
    }

    /// Whether this element or one below it satisfies `test`.
    pub(super) fn any(&self, test: &dyn Fn(&Element) -> bool) -> bool {
        test(self) || self.elements().any(|e| e.any(test))
    }

    /// Calls `visit` on this element and every element below it.
    pub(super) fn walk<'a>(&'a self, visit: &mut dyn FnMut(&'a Element)) {
        visit(self);
        for element in self.elements() {
            element.walk(visit);
        }
    }

    /// Calls `visit` on this element and every element below it.
    pub(super) fn walk_mut(&mut self, visit: &mut dyn FnMut(&mut Element)) {
        visit(self);
        for element in self.elements_mut() {
            element.walk_mut(visit);
        }
    }

    /// The text directly inside the element.
    pub(super) fn text(&self) -> String {
        let texts = self.children.iter().filter_map(|node| match node {
            Node::Text(text) => Some(text.as_str()),
            Node::Element(_) => None,
        });
        texts.collect()
    }

    pub(super) fn set_text(&mut self, text: &str) {
        self.children = vec![Node::Text(text.to_owned())];
    }

    /// Appends the element as XML.
    pub(super) fn write(&self, out: &mut String) {
        out.push('<');
        out.push_str(&self.name);
        for (name, value) in &self.attrs {
            out.push(' ');
            out.push_str(name);
            out.push_str("=\"");
            push_escaped(out, value, true);
            out.push('"');
        }
        if self.children.is_empty() {
            out.push_str("/>");
            return;
        }
        out.push('>');
        for node in &self.children {
            match node {
                Node::Element(element) => element.write(out),
                Node::Text(text) => push_escaped(out, text, false),
            }
        }
        out.push_str("</");
        out.push_str(&self.name);
        out.push('>');
    }

    /// The element as a whole XML part.
    pub(super) fn to_part(&self) -> Vec<u8> {
        let mut out = String::from(XML_HEAD);
        self.write(&mut out);
        out.into_bytes()
    }
}

/// The declaration every part starts with.
pub(super) const XML_HEAD: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n";

/// Appends text for XML content or an attribute. Characters XML cannot hold are left out.
pub(super) fn push_escaped(out: &mut String, text: &str, attribute: bool) {
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' if attribute => out.push_str("&quot;"),
            '\n' if attribute => out.push_str("&#10;"),
            '\t' if attribute => out.push_str("&#9;"),
            '\r' => out.push_str("&#13;"),
            '\n' | '\t' => out.push(c),
            '\u{0}'..='\u{1F}' | '\u{FFFE}' | '\u{FFFF}' => {}
            _ => out.push(c),
        }
    }
}

/// Parses a part and returns its root element. With `own_prefix` the prefix of the root is taken off
/// every name that has it, so `<x:worksheet>` reads as `<worksheet>`.
pub(super) fn parse(bytes: &[u8], own_prefix: bool) -> Result<Element, String> {
    let damaged = || "a part of the file is damaged".to_owned();
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    let text = std::str::from_utf8(bytes).map_err(|_| damaged())?;
    let mut reader = Reader::from_str(text);
    let mut stack: Vec<Element> = Vec::new();
    let mut root = None;
    let mut prefix: Option<String> = None;
    let push_text = |stack: &mut Vec<Element>, text: &str| {
        if let Some(top) = stack.last_mut() {
            match top.children.last_mut() {
                Some(Node::Text(last)) => last.push_str(text),
                _ => top.children.push(Node::Text(text.to_owned())),
            }
        }
    };
    loop {
        match reader.read_event().map_err(|_| damaged())? {
            Event::Start(start) => {
                if stack.len() >= MAX_DEPTH || root.is_some() {
                    return Err(damaged());
                }
                let element = element_of(&start, own_prefix && stack.is_empty(), &mut prefix)?;
                stack.push(element);
            }
            Event::Empty(start) => {
                let element = element_of(&start, own_prefix && stack.is_empty(), &mut prefix)?;
                match stack.last_mut() {
                    Some(top) => top.children.push(Node::Element(element)),
                    None if root.is_none() => root = Some(element),
                    None => return Err(damaged()),
                }
            }
            Event::End(_) => {
                let element = stack.pop().ok_or_else(damaged)?;
                match stack.last_mut() {
                    Some(top) => top.children.push(Node::Element(element)),
                    None => root = Some(element),
                }
            }
            Event::Text(text) => {
                push_text(&mut stack, &normal_lines(&text));
            }
            Event::CData(data) => {
                push_text(&mut stack, &normal_lines(&data));
            }
            Event::GeneralRef(reference) => {
                let resolved = match reference.resolve_char_ref().map_err(|_| damaged())? {
                    Some(c) => c.to_string(),
                    None => {
                        let known = resolve_predefined_entity(&reference);
                        known.ok_or_else(damaged)?.to_owned()
                    }
                };
                push_text(&mut stack, &resolved);
            }
            Event::DocType(_) => return Err(damaged()),
            Event::Eof => break,
            Event::Decl(_) | Event::PI(_) | Event::Comment(_) => {}
        }
    }
    if !stack.is_empty() {
        return Err(damaged());
    }
    root.ok_or_else(damaged)
}

fn normal_lines(text: &str) -> std::borrow::Cow<'_, str> {
    if text.contains('\r') {
        text.replace("\r\n", "\n").replace('\r', "\n").into()
    } else {
        text.into()
    }
}

fn element_of(
    start: &BytesStart<'_>,
    is_root: bool,
    prefix: &mut Option<String>,
) -> Result<Element, String> {
    let damaged = || "a part of the file is damaged".to_owned();
    let name = start.name().as_ref().to_owned();
    if is_root && let Some((own, _)) = name.split_once(':') {
        *prefix = Some(own.to_owned());
    }
    let own = prefix.as_deref();
    let without = |name: String| match own {
        Some(own) => match name.strip_prefix(own).and_then(|r| r.strip_prefix(':')) {
            Some(rest) => rest.to_owned(),
            None => name,
        },
        None => name,
    };
    let mut element = Element::new(&without(name));
    for attribute in start.attributes() {
        let attribute = attribute.map_err(|_| damaged())?;
        let key = attribute.key.as_ref();
        let key = match own {
            Some(own) if key.strip_prefix("xmlns:") == Some(own) => "xmlns".to_owned(),
            _ => key.to_owned(),
        };
        // Breaks and tabs in a value stand for spaces, unless they are written as numbers.
        let mut value = normal_lines(&attribute.value);
        if value.contains(['\n', '\t']) {
            value = value.replace(['\n', '\t'], " ").into();
        }
        let value = unescape(&value).map_err(|_| damaged())?.into_owned();
        element.attrs.push((key, value));
    }
    Ok(element)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_untouched_tree_is_written_as_it_was() {
        let xml = r#"<a xmlns:r="u" r:id="1&amp;2"><b x="&lt;&quot;"/>t &lt; &#233;<c> </c></a>"#;
        let root = parse(xml.as_bytes(), false).unwrap();
        assert_eq!(root.attr_prefixed("id"), Some("1&2"));
        let mut out = String::new();
        root.write(&mut out);
        assert_eq!(
            out,
            r#"<a xmlns:r="u" r:id="1&amp;2"><b x="&lt;&quot;"/>t &lt; é<c> </c></a>"#
        );
    }

    #[test]
    fn the_prefix_of_the_root_can_be_taken_off() {
        let root = parse(br#"<x:a xmlns:x="u"><x:b/><y:c xmlns:y="v"/></x:a>"#, true).unwrap();
        let mut out = String::new();
        root.write(&mut out);
        assert_eq!(out, r#"<a xmlns="u"><b/><y:c xmlns:y="v"/></a>"#);
    }

    #[test]
    fn a_break_in_an_attribute_is_a_space() {
        let root = parse(b"<a b=\"1\r\n2\t3&#10;4\"/>", false).unwrap();
        assert_eq!(root.attr("b"), Some("1 2 3\n4"));
    }

    #[test]
    fn damaged_xml_is_an_error() {
        let deep = "<a>".repeat(5000);
        for xml in [
            "",
            "<a>",
            "<a></b>",
            "<a/><b/>",
            "<a b=\"1\" b=\"2\"/>",
            "<a>&nope;</a>",
            &deep,
        ] {
            assert!(parse(xml.as_bytes(), true).is_err(), "{:.20}", xml);
        }
    }
}
