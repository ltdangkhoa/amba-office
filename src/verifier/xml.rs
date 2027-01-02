//! Minimal mutable XML tree over quick-xml. Preserves element order, attribute order,
//! namespace prefixes, comments and processing instructions. Only parts that an
//! operation actually edits are re-serialised; everything else stays raw in the zip.

use quick_xml::events::Event;
use quick_xml::Reader;

use crate::xml_chars::{clean, cleaned, held};

/// Deepest nesting of elements that is read; Office files rarely pass 60. What works on a tree calls itself for the
/// elements in an element, and without a limit a small file would end the stack, and with it the process.
pub(crate) const MAX_DEPTH: usize = 256;

#[derive(Clone, Debug)]
pub enum Node {
    El(El),
    Text(String),
    Raw(String),
}

#[derive(Clone, Debug, Default)]
pub struct El {
    pub name: String,
    pub attrs: Vec<(String, String)>,
    pub children: Vec<Node>,
}

#[derive(Clone, Debug)]
pub struct Doc {
    pub decl: Option<String>,
    pub root: El,
}

pub fn local(name: &str) -> &str {
    name.rsplit_once(':').map(|(_, l)| l).unwrap_or(name)
}

impl El {
    pub fn new(name: &str) -> Self {
        El {
            name: name.to_string(),
            attrs: vec![],
            children: vec![],
        }
    }
    pub fn with_attr(mut self, k: &str, v: &str) -> Self {
        self.set(k, v);
        self
    }
    pub fn with_child(mut self, c: El) -> Self {
        self.children.push(Node::El(c));
        self
    }
    pub fn with_text(mut self, t: &str) -> Self {
        self.children.push(Node::Text(t.to_string()));
        self
    }
    pub fn local(&self) -> &str {
        local(&self.name)
    }
    pub fn get(&self, k: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|(a, _)| a == k)
            .map(|(_, v)| v.as_str())
    }
    pub fn set(&mut self, k: &str, v: &str) {
        if let Some(a) = self.attrs.iter_mut().find(|(a, _)| a == k) {
            a.1 = v.to_string();
        } else {
            self.attrs.push((k.to_string(), v.to_string()));
        }
    }
    pub fn remove(&mut self, k: &str) {
        self.attrs.retain(|(a, _)| a != k);
    }
    pub fn els(&self) -> impl Iterator<Item = &El> {
        self.children
            .iter()
            .filter_map(|n| if let Node::El(e) = n { Some(e) } else { None })
    }
    pub fn els_mut(&mut self) -> impl Iterator<Item = &mut El> {
        self.children
            .iter_mut()
            .filter_map(|n| if let Node::El(e) = n { Some(e) } else { None })
    }
    pub fn child(&self, l: &str) -> Option<&El> {
        self.els().find(|e| e.local() == l)
    }
    pub fn child_mut(&mut self, l: &str) -> Option<&mut El> {
        self.els_mut().find(|e| e.local() == l)
    }
    pub fn text(&self) -> String {
        let mut s = String::new();
        for n in &self.children {
            match n {
                Node::Text(t) => s.push_str(t),
                Node::El(e) => s.push_str(&e.text()),
                _ => {}
            }
        }
        s
    }
    pub fn set_text(&mut self, t: &str) {
        self.children = vec![Node::Text(t.to_string())];
    }
    /// Depth-first visit of every element (mutable).
    pub fn walk_mut(&mut self, f: &mut dyn FnMut(&mut El)) {
        f(self);
        for c in self.els_mut() {
            c.walk_mut(f);
        }
    }
    pub fn walk(&self, f: &mut dyn FnMut(&El)) {
        f(self);
        for c in self.els() {
            c.walk(f);
        }
    }
    pub fn find_all(&self, l: &str) -> Vec<&El> {
        let mut v = Vec::new();
        fn rec<'a>(e: &'a El, l: &str, v: &mut Vec<&'a El>) {
            if e.local() == l {
                v.push(e);
            }
            for c in e.els() {
                rec(c, l, v);
            }
        }
        rec(self, l, &mut v);
        v
    }
}

/// Appends text to the element, continuing its last text node when `joins`.
fn push_text(el: &mut El, text: &str, joins: bool) {
    let text = clean(text);
    if joins {
        if let Some(Node::Text(last)) = el.children.last_mut() {
            last.push_str(&text);
            return;
        }
    }
    el.children.push(Node::Text(text.into_owned()));
}

/// The tree of a part. Characters XML cannot hold are left out, as they are when it is written:
/// a part that has some is read, and compared, as it will be once it is saved.
pub fn parse(bytes: &[u8]) -> Result<Doc, String> {
    parse_split(bytes, &mut |_, el| Some(el))
}

/// [`parse`] that hands each finished element to `take` before it joins its parent:
/// `take(ancestors, el)` returns the element to keep it in the tree, or `None` when it
/// consumed it. `ancestors` starts with a `#document` node, then the root, down to the
/// parent. Elements are finished in document order, children before their parent.
///
/// Every finished element's attribute and child lists are trimmed to their length: a
/// worksheet holds hundreds of thousands of small elements, and the spare capacity of
/// their lists was most of the tree's memory.
pub(crate) fn parse_split(
    bytes: &[u8],
    take: &mut dyn FnMut(&[El], El) -> Option<El>,
) -> Result<Doc, String> {
    let mut reader = Reader::from_reader(bytes);
    reader.config_mut().trim_text(false);
    let mut stack: Vec<El> = vec![El::new("#document")];
    let mut decl = None;
    let mut buf = Vec::new();
    let mut in_text = false;
    // A preview call (`crate::preview`) has a depth cap of its own.
    let max_depth = crate::preview::guard::max_xml_depth();
    let can_stop = max_depth.is_some() || crate::preview::guard::can_stop();
    let mut events = 0u32;
    loop {
        let ev = reader
            .read_event_into(&mut buf)
            .map_err(|e| format!("xml: {e}"))?;
        if can_stop {
            events = events.wrapping_add(1);
            if events.is_multiple_of(4096) && crate::preview::guard::expired() {
                return Err("xml: deadline passed".into());
            }
        }
        let is_empty = matches!(ev, Event::Empty(_));
        // Text and the references inside it arrive as separate events; they make one node.
        let joins = std::mem::replace(
            &mut in_text,
            matches!(ev, Event::Text(_) | Event::GeneralRef(_)),
        );
        match ev {
            Event::Decl(d) => decl = Some((*d).to_owned()),
            Event::Start(s) | Event::Empty(s) => {
                let mut el = El::new(&String::from_utf8_lossy(s.name().as_ref().as_bytes()));
                for a in s.attributes().with_checks(false) {
                    let a = a.map_err(|e| e.to_string())?;
                    let v = quick_xml::escape::unescape(&a.value)
                        .map(|c| c.to_string())
                        .unwrap_or_else(|_| a.value.to_string());
                    el.attrs.push((
                        String::from_utf8_lossy(a.key.as_ref().as_bytes()).to_string(),
                        cleaned(v),
                    ));
                }
                el.attrs.shrink_to_fit();
                let cap = max_depth.unwrap_or(MAX_DEPTH);
                if stack.len() > cap {
                    if max_depth.is_some() {
                        crate::preview::guard::note_too_deep();
                    }
                    return Err(format!("xml: elements nested deeper than {cap}"));
                }
                if is_empty {
                    if let Some(el) = take(&stack, el) {
                        stack.last_mut().unwrap().children.push(Node::El(el));
                    }
                } else {
                    stack.push(el);
                }
            }
            Event::End(_) => {
                let mut el = stack.pop().ok_or("unbalanced")?;
                el.children.shrink_to_fit();
                if stack.is_empty() {
                    return Err("unbalanced".into());
                }
                if let Some(el) = take(&stack, el) {
                    stack.last_mut().unwrap().children.push(Node::El(el));
                }
            }
            Event::Text(t) => push_text(stack.last_mut().unwrap(), &t, joins),
            Event::GeneralRef(r) => {
                // An unknown entity stays as written, as unescaping text did before.
                let s = crate::xml_ref::ref_text(&r)
                    .map(|c| c.into_owned())
                    .unwrap_or_else(|_| format!("&{};", &*r));
                push_text(stack.last_mut().unwrap(), &s, joins);
            }
            Event::CData(c) => {
                let s = clean(&c).into_owned();
                stack.last_mut().unwrap().children.push(Node::Text(s));
            }
            Event::Comment(c) => stack
                .last_mut()
                .unwrap()
                .children
                .push(Node::Raw(format!("<!--{}-->", &*c))),
            Event::PI(p) => stack
                .last_mut()
                .unwrap()
                .children
                .push(Node::Raw(format!("<?{}?>", &*p))),
            Event::DocType(_) => {}
            Event::Eof => break,
        }
        buf.clear();
    }
    let docnode = stack.pop().ok_or("empty")?;
    let root = docnode
        .children
        .into_iter()
        .find_map(|n| if let Node::El(e) = n { Some(e) } else { None })
        .ok_or("no root")?;
    Ok(Doc { decl, root })
}

/// Characters XML cannot hold are left out ([`crate::xml_chars`]), here and in [`esc_attr`].
fn esc_text(s: &str, out: &mut String) {
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            _ => out.extend(held(c)),
        }
    }
}
fn esc_attr(s: &str, out: &mut String) {
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '"' => out.push_str("&quot;"),
            '\n' => out.push_str("&#10;"),
            '\r' => out.push_str("&#13;"),
            '\t' => out.push_str("&#9;"),
            _ => out.extend(held(c)),
        }
    }
}

pub fn write_el(e: &El, out: &mut String) {
    out.push('<');
    out.push_str(&e.name);
    for (k, v) in &e.attrs {
        out.push(' ');
        out.push_str(k);
        out.push_str("=\"");
        esc_attr(v, out);
        out.push('"');
    }
    if e.children.is_empty() {
        out.push_str("/>");
        return;
    }
    out.push('>');
    for c in &e.children {
        match c {
            Node::El(x) => write_el(x, out),
            Node::Text(t) => esc_text(t, out),
            Node::Raw(r) => out.push_str(r),
        }
    }
    out.push_str("</");
    out.push_str(&e.name);
    out.push('>');
}

pub fn to_bytes(doc: &Doc) -> Vec<u8> {
    let mut s = String::new();
    if let Some(d) = &doc.decl {
        s.push_str("<?");
        s.push_str(d);
        s.push_str("?>\r\n");
    }
    write_el(&doc.root, &mut s);
    s.into_bytes()
}

/// Namespace-resolved canonical form: `{uri}local`, sorted attributes, whitespace-only
/// text dropped, xmlns declarations and mc:Ignorable dropped. Used for semantic equality.
pub fn canonical(doc: &Doc) -> String {
    let mut out = String::new();
    let mut scopes: Vec<Vec<(String, String)>> = vec![vec![(
        "xml".into(),
        "http://www.w3.org/XML/1998/namespace".into(),
    )]];
    canon_el(&doc.root, &mut scopes, &mut out);
    out
}

fn resolve(prefix: &str, scopes: &[Vec<(String, String)>]) -> String {
    for s in scopes.iter().rev() {
        if let Some((_, u)) = s.iter().find(|(p, _)| p == prefix) {
            return u.clone();
        }
    }
    String::new()
}

fn qn(name: &str, scopes: &[Vec<(String, String)>], is_attr: bool) -> String {
    match name.split_once(':') {
        Some((p, l)) => format!("{{{}}}{}", resolve(p, scopes), l),
        None if is_attr => name.to_string(),
        None => format!("{{{}}}{}", resolve("", scopes), name),
    }
}

fn canon_el(e: &El, scopes: &mut Vec<Vec<(String, String)>>, out: &mut String) {
    let mut scope = vec![];
    for (k, v) in &e.attrs {
        if k == "xmlns" {
            scope.push((String::new(), v.clone()));
        } else if let Some(p) = k.strip_prefix("xmlns:") {
            scope.push((p.to_string(), v.clone()));
        }
    }
    scopes.push(scope);
    out.push('<');
    out.push_str(&qn(&e.name, scopes, false));
    let mut attrs: Vec<(String, String)> = e
        .attrs
        .iter()
        .filter(|(k, _)| k != "xmlns" && !k.starts_with("xmlns:") && local(k) != "Ignorable")
        .map(|(k, v)| (qn(k, scopes, true), v.clone()))
        .collect();
    attrs.sort();
    for (k, v) in attrs {
        out.push(' ');
        out.push_str(&k);
        out.push_str("=\"");
        out.push_str(&v);
        out.push('"');
    }
    out.push('>');
    for c in &e.children {
        match c {
            Node::El(x) => canon_el(x, scopes, out),
            Node::Text(t) if !t.trim().is_empty() => out.push_str(t),
            _ => {}
        }
    }
    out.push_str("</>");
    scopes.pop();
}

#[cfg(test)]
#[path = "xml_depth_tests.rs"]
mod depth_tests;
