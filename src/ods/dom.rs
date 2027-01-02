//! A small element tree for the parts of an ODF package that are read whole (`styles.xml`,
//! `settings.xml`, and the style sections of `content.xml`). The body of `content.xml` is
//! streamed instead (`content.rs`).

use crate::verifier::xml::MAX_DEPTH;
use std::io::BufRead;

use quick_xml::events::{BytesStart, Event};
use quick_xml::Reader;

#[derive(Debug, Clone, Default)]
pub(crate) struct Element {
    /// Qualified name, e.g. `style:style`.
    pub name: String,
    pub attrs: Vec<(String, String)>,
    pub children: Vec<Node>,
}

#[derive(Debug, Clone)]
pub(crate) enum Node {
    Element(Element),
    Text(String),
}

impl Element {
    pub fn attr(&self, name: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.as_str())
    }

    pub fn elements(&self) -> impl Iterator<Item = &Element> {
        self.children.iter().filter_map(|n| match n {
            Node::Element(e) => Some(e),
            Node::Text(_) => None,
        })
    }

    pub fn child(&self, name: &str) -> Option<&Element> {
        self.elements().find(|e| e.name == name)
    }

    /// The text directly inside this element.
    pub fn text(&self) -> String {
        self.children
            .iter()
            .filter_map(|n| match n {
                Node::Text(t) => Some(t.as_str()),
                Node::Element(_) => None,
            })
            .collect()
    }
}

/// The attributes of a start tag, unescaped. A malformed attribute is skipped.
pub(crate) fn attributes(start: &BytesStart<'_>) -> Vec<(String, String)> {
    start
        .attributes()
        .flatten()
        .filter_map(|a| {
            let key = String::from_utf8_lossy(a.key.as_ref().as_bytes()).into_owned();
            let value = quick_xml::escape::unescape(&a.value).ok()?.into_owned();
            Some((key, value))
        })
        .collect()
}

pub(crate) fn name_of(start: &BytesStart<'_>) -> String {
    String::from_utf8_lossy(start.name().as_ref().as_bytes()).into_owned()
}

/// Appends text to the element, continuing its last text node when `joins`.
fn push_text(top: &mut Element, text: &str, joins: bool) {
    if joins {
        if let Some(Node::Text(last)) = top.children.last_mut() {
            last.push_str(text);
            return;
        }
    }
    top.children.push(Node::Text(text.to_owned()));
}

/// Reads the element that `start` opened, up to and including its end tag.
pub(crate) fn read_subtree<R: BufRead>(
    reader: &mut Reader<R>,
    start: &BytesStart<'_>,
) -> Result<Element, quick_xml::Error> {
    let mut stack = vec![Element {
        name: name_of(start),
        attrs: attributes(start),
        children: Vec::new(),
    }];
    let mut buf = Vec::new();
    // Text and the references inside it arrive as separate events; they make one text node.
    let mut in_text = false;
    loop {
        let event = reader.read_event_into(&mut buf)?;
        let joins = std::mem::replace(
            &mut in_text,
            matches!(event, Event::Text(_) | Event::GeneralRef(_)),
        );
        match event {
            Event::Start(e) => {
                if stack.len() >= MAX_DEPTH {
                    let deep = format!("elements nested deeper than {MAX_DEPTH}");
                    return Err(std::io::Error::other(deep).into());
                }
                stack.push(Element {
                    name: name_of(&e),
                    attrs: attributes(&e),
                    children: Vec::new(),
                });
            }
            Event::Empty(e) => {
                if let Some(top) = stack.last_mut() {
                    top.children.push(Node::Element(Element {
                        name: name_of(&e),
                        attrs: attributes(&e),
                        children: Vec::new(),
                    }));
                }
            }
            Event::Text(t) => {
                if let Some(top) = stack.last_mut() {
                    push_text(top, &t, joins);
                }
            }
            Event::GeneralRef(r) => {
                if let (Some(top), Ok(text)) = (stack.last_mut(), crate::xml_ref::ref_text(&r)) {
                    push_text(top, &text, joins);
                }
            }
            Event::CData(t) => {
                if let Some(top) = stack.last_mut() {
                    top.children.push(Node::Text((*t).to_owned()));
                }
            }
            Event::End(_) => {
                let done = stack.pop().unwrap_or_default();
                match stack.last_mut() {
                    Some(parent) => parent.children.push(Node::Element(done)),
                    None => return Ok(done),
                }
            }
            Event::Eof => {
                return Ok(stack.into_iter().next().unwrap_or_default());
            }
            _ => {}
        }
        buf.clear();
    }
}

/// Parses a whole XML document into its root element.
pub(crate) fn parse(xml: &[u8]) -> Result<Element, quick_xml::Error> {
    let mut reader = Reader::from_reader(xml);
    let mut buf = Vec::new();
    loop {
        match reader.read_event_into(&mut buf)? {
            Event::Start(e) => {
                let e = e.into_owned();
                return read_subtree(&mut reader, &e);
            }
            Event::Empty(e) => {
                return Ok(Element {
                    name: name_of(&e),
                    attrs: attributes(&e),
                    children: Vec::new(),
                });
            }
            Event::Eof => return Ok(Element::default()),
            _ => {}
        }
        buf.clear();
    }
}
