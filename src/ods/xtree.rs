//! An element tree of an ODF part that writes back every byte it was not asked to change.
//!
//! Text, comments and processing instructions are kept as their raw (escaped) source, and
//! attribute values as their raw source too, so an element the save does not touch is
//! written as it was read (attribute quotes become `"`). The rows of `content.xml`
//! (`table:table-row`) are not parsed when the tree is read: each is a [`RawRow`] that points
//! at its bytes in the source, and is parsed only when an edit lands on it.

use std::ops::Range;

use quick_xml::events::{BytesStart, Event};
use quick_xml::Reader;

/// A child of an element.
#[derive(Debug, Clone)]
pub(crate) enum XNode {
    /// An element.
    El(XEl),
    /// Raw source text: character data with its references, comments, processing
    /// instructions, CDATA sections.
    Text(String),
    /// A row not parsed yet.
    Row(RawRow),
}

/// A `table:table-row` kept as its source bytes.
#[derive(Debug, Clone)]
pub(crate) struct RawRow {
    /// The row's bytes in the source, start tag to end tag.
    pub span: Range<usize>,
    /// `table:number-rows-repeated`, at least 1.
    pub repeat: u32,
}

/// An element. Attribute values are raw (escaped) source text.
#[derive(Debug, Clone, Default)]
pub(crate) struct XEl {
    pub name: String,
    pub attrs: Vec<(String, String)>,
    pub children: Vec<XNode>,
    /// Written with an end tag even when empty (`<a></a>`), as it was read.
    pub open: bool,
}

/// A parsed part: the bytes around the root element, and the root.
pub(crate) struct XDoc {
    pub src: Vec<u8>,
    pub prolog: Range<usize>,
    pub root: XEl,
    pub epilog: Range<usize>,
}

/// Escapes text for an attribute value or character data.
pub(crate) fn esc(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            '\n' => out.push_str("&#10;"),
            '\t' => out.push_str("&#9;"),
            '\r' => out.push_str("&#13;"),
            c if (c as u32) < 0x20 => {}
            c => out.push(c),
        }
    }
    out
}

/// Unescapes a raw attribute value; a malformed reference is kept as written.
pub(crate) fn unesc(raw: &str) -> String {
    if !raw.contains('&') {
        return raw.to_string();
    }
    quick_xml::escape::unescape(raw)
        .map(|c| c.into_owned())
        .unwrap_or_else(|_| raw.to_string())
}

/// The text of `table:number-*-repeated`-like attributes: at least 1.
pub(crate) fn count(v: Option<String>) -> u32 {
    v.and_then(|v| v.trim().parse::<u32>().ok())
        .filter(|n| *n > 0)
        .unwrap_or(1)
}

impl XEl {
    pub fn new(name: &str) -> Self {
        Self {
            name: name.to_string(),
            ..Self::default()
        }
    }

    /// An attribute's value, unescaped.
    pub fn attr(&self, name: &str) -> Option<String> {
        self.attrs
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| unesc(v))
    }

    pub fn has(&self, name: &str) -> bool {
        self.attrs.iter().any(|(k, _)| k == name)
    }

    /// Sets an attribute to `value` (escaped here), in place when present.
    pub fn set(&mut self, name: &str, value: &str) {
        let raw = esc(value);
        match self.attrs.iter_mut().find(|(k, _)| k == name) {
            Some(slot) => slot.1 = raw,
            None => self.attrs.push((name.to_string(), raw)),
        }
    }

    pub fn with(mut self, name: &str, value: &str) -> Self {
        self.set(name, value);
        self
    }

    pub fn remove(&mut self, name: &str) {
        self.attrs.retain(|(k, _)| k != name);
    }

    /// The child elements.
    pub fn elements(&self) -> impl Iterator<Item = &XEl> {
        self.children.iter().filter_map(|n| match n {
            XNode::El(e) => Some(e),
            _ => None,
        })
    }

    pub fn elements_mut(&mut self) -> impl Iterator<Item = &mut XEl> {
        self.children.iter_mut().filter_map(|n| match n {
            XNode::El(e) => Some(e),
            _ => None,
        })
    }

    pub fn child(&self, name: &str) -> Option<&XEl> {
        self.elements().find(|e| e.name == name)
    }

    pub fn child_mut(&mut self, name: &str) -> Option<&mut XEl> {
        self.elements_mut().find(|e| e.name == name)
    }

    pub fn push(&mut self, e: XEl) {
        self.children.push(XNode::El(e));
    }

    /// Writes the element; raw rows are copied from `src`.
    pub fn write(&self, src: &[u8], out: &mut Vec<u8>) {
        out.push(b'<');
        out.extend_from_slice(self.name.as_bytes());
        for (k, v) in &self.attrs {
            out.push(b' ');
            out.extend_from_slice(k.as_bytes());
            out.extend_from_slice(b"=\"");
            if v.contains('"') {
                out.extend_from_slice(v.replace('"', "&quot;").as_bytes());
            } else {
                out.extend_from_slice(v.as_bytes());
            }
            out.push(b'"');
        }
        if self.children.is_empty() && !self.open {
            out.extend_from_slice(b"/>");
            return;
        }
        out.push(b'>');
        for c in &self.children {
            match c {
                XNode::El(e) => e.write(src, out),
                XNode::Text(t) => out.extend_from_slice(t.as_bytes()),
                XNode::Row(r) => out.extend_from_slice(&src[r.span.clone()]),
            }
        }
        out.extend_from_slice(b"</");
        out.extend_from_slice(self.name.as_bytes());
        out.push(b'>');
    }

    /// The element as text, for tests and small parts.
    pub fn to_xml(&self, src: &[u8]) -> String {
        let mut out = Vec::new();
        self.write(src, &mut out);
        String::from_utf8_lossy(&out).into_owned()
    }

    /// The character data inside the element and its descendants, unescaped (no paragraph
    /// structure); raw rows are skipped.
    pub fn text(&self) -> String {
        let mut s = String::new();
        for c in &self.children {
            match c {
                XNode::Text(t) if !t.starts_with("<!--") && !t.starts_with("<?") => {
                    s.push_str(&unesc(t))
                }
                XNode::El(e) => s.push_str(&e.text()),
                _ => {}
            }
        }
        s
    }
}

impl XDoc {
    /// The whole part.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.src.len() + 4096);
        out.extend_from_slice(&self.src[self.prolog.clone()]);
        self.root.write(&self.src, &mut out);
        out.extend_from_slice(&self.src[self.epilog.clone()]);
        out
    }
}

fn name_of(e: &BytesStart<'_>) -> String {
    String::from_utf8_lossy(e.name().as_ref().as_bytes()).into_owned()
}

fn attrs_of(e: &BytesStart<'_>) -> Result<Vec<(String, String)>, String> {
    let mut out = Vec::new();
    let mut it = e.attributes();
    it.with_checks(false);
    for a in it {
        let a = a.map_err(|e| e.to_string())?;
        out.push((
            String::from_utf8_lossy(a.key.as_ref().as_bytes()).into_owned(),
            a.value.to_string(),
        ));
    }
    Ok(out)
}

fn push_text(top: &mut XEl, raw: &[u8]) {
    let raw = String::from_utf8_lossy(raw);
    if let Some(XNode::Text(last)) = top.children.last_mut() {
        last.push_str(&raw);
    } else {
        top.children.push(XNode::Text(raw.into_owned()));
    }
}

/// Parses a part. With `lazy_rows`, `table:table-row` elements stay [`RawRow`]s.
pub(crate) fn parse(src: Vec<u8>, lazy_rows: bool) -> Result<XDoc, String> {
    let (root, prolog, epilog) = parse_in(&src, lazy_rows)?;
    Ok(XDoc {
        src,
        prolog,
        root,
        epilog,
    })
}

/// Parses one element (a row) on its own.
pub(crate) fn parse_fragment(bytes: &[u8]) -> Result<XEl, String> {
    parse_in(bytes, false).map(|r| r.0)
}

type Parsed = (XEl, Range<usize>, Range<usize>);

fn parse_in(src: &[u8], lazy_rows: bool) -> Result<Parsed, String> {
    let mut reader = Reader::from_reader(src);
    let mut stack: Vec<XEl> = Vec::new();
    let mut prolog_end = 0;
    loop {
        let before = reader.buffer_position() as usize;
        let event = reader.read_event().map_err(|e| e.to_string())?;
        let after = reader.buffer_position() as usize;
        match event {
            Event::Start(e) => {
                let name = name_of(&e);
                if lazy_rows && name == "table:table-row" && !stack.is_empty() {
                    let repeat = count(
                        attrs_of(&e)?
                            .into_iter()
                            .find(|(k, _)| k == "table:number-rows-repeated")
                            .map(|(_, v)| v),
                    );
                    let end = e.to_end().into_owned();
                    reader.read_to_end(end.name()).map_err(|e| e.to_string())?;
                    let span = before..reader.buffer_position() as usize;
                    if let Some(top) = stack.last_mut() {
                        top.children.push(XNode::Row(RawRow { span, repeat }));
                    }
                    continue;
                }
                if stack.is_empty() {
                    prolog_end = before;
                }
                stack.push(XEl {
                    name,
                    attrs: attrs_of(&e)?,
                    children: Vec::new(),
                    open: true,
                });
            }
            Event::Empty(e) => {
                let name = name_of(&e);
                let el = XEl {
                    attrs: attrs_of(&e)?,
                    name,
                    children: Vec::new(),
                    open: false,
                };
                match stack.last_mut() {
                    Some(top) if lazy_rows && el.name == "table:table-row" => {
                        let repeat = count(el.attr("table:number-rows-repeated"));
                        top.children.push(XNode::Row(RawRow {
                            span: before..after,
                            repeat,
                        }));
                    }
                    Some(top) => top.children.push(XNode::El(el)),
                    None => return Ok((el, 0..before, after..src.len())),
                }
            }
            Event::End(_) => {
                let done = stack.pop().ok_or("unbalanced end tag")?;
                match stack.last_mut() {
                    Some(parent) => parent.children.push(XNode::El(done)),
                    None => return Ok((done, 0..prolog_end, after..src.len())),
                }
            }
            Event::Eof => return Err("the part ends inside an element".into()),
            _ => {
                if let Some(top) = stack.last_mut() {
                    push_text(top, &src[before..after]);
                }
            }
        }
    }
}

/// Whether `needle` occurs in `hay`.
pub(crate) fn contains(hay: &[u8], needle: &[u8]) -> bool {
    let Some((&first, rest)) = needle.split_first() else {
        return true;
    };
    let mut i = 0;
    while i + needle.len() <= hay.len() {
        match hay[i..hay.len() - rest.len()]
            .iter()
            .position(|&b| b == first)
        {
            Some(p) => {
                let at = i + p;
                if &hay[at + 1..at + needle.len()] == rest {
                    return true;
                }
                i = at + 1;
            }
            None => return false,
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn untouched_parts_write_back_byte_for_byte() {
        let xml = "<?xml version=\"1.0\"?>\n<a x='1' y=\"&amp;\"><!-- c --><b>t &lt; u</b><table:table-row r=\"1\"><c/></table:table-row><table:table-row table:number-rows-repeated=\"5\"/></a>\n";
        let doc = parse(xml.as_bytes().to_vec(), true).unwrap();
        let back = String::from_utf8(doc.to_bytes()).unwrap();
        assert_eq!(back, xml.replace("x='1'", "x=\"1\""));
        let rows: Vec<&RawRow> = doc
            .root
            .children
            .iter()
            .filter_map(|n| match n {
                XNode::Row(r) => Some(r),
                _ => None,
            })
            .collect();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[1].repeat, 5);
        assert_eq!(
            parse_fragment(&doc.src[rows[0].span.clone()])
                .unwrap()
                .to_xml(&[]),
            "<table:table-row r=\"1\"><c/></table:table-row>"
        );
        assert_eq!(doc.root.child("b").unwrap().text(), "t < u");
    }

    #[test]
    fn contains_finds_needles() {
        assert!(contains(b"abc table:formula x", b"table:formula"));
        assert!(!contains(b"abc table:formul", b"table:formula"));
        assert!(contains(b"aab", b"ab"));
    }
}
