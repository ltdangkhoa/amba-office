//! Navigation: link annotations ([`DisplayList::links`]) and the document outline
//! ([`DisplayList::outline`]).
//!
//! * An address link becomes a `/Link` annotation with a `/URI` action. Only `http:`,
//!   `https:` and `mailto:` addresses are written (anything else, such as `file:` or
//!   `javascript:`, is dropped); characters outside printable ASCII are percent-encoded, as a
//!   PDF URI is 7-bit ASCII.
//! * An internal link becomes a `/Link` annotation with a `/Dest` to the page of the named
//!   [`Anchor`](crate::display::Anchor) (first one of that name in page order), scrolled to
//!   its top. A link to a name no page holds is dropped.
//! * Outline entries of all pages, in page order, nest by level (an entry nests under the last
//!   entry before it with a smaller level) and open at their page and top.

use std::collections::HashMap;

use lopdf::{dictionary, Dictionary, Document, Object, ObjectId};

use super::{page_size, text_string};
use crate::display::{DisplayList, LinkTarget, OutlineEntry, Rect};

/// Most link annotations written per page.
const MAX_LINKS_PER_PAGE: usize = 2000;
/// Most outline entries written.
const MAX_OUTLINE: usize = 20_000;
/// Deepest outline level kept (deeper entries go to this level).
const MAX_LEVEL: u32 = 9;

/// Named places: name → (page index, top in page points).
pub(super) fn anchors(pages: &[&DisplayList]) -> HashMap<String, (usize, f32)> {
    let mut out = HashMap::new();
    for (i, list) in pages.iter().enumerate() {
        for a in &list.anchors {
            out.entry(a.name.clone()).or_insert((i, a.y));
        }
    }
    out
}

/// `/XYZ` destination at `y` (page points, y down) of page `page`.
fn dest(page: ObjectId, height: f32, y: f32) -> Object {
    let top = (height - y.clamp(0.0, height)).round() as i64;
    Object::Array(vec![
        page.into(),
        "XYZ".into(),
        Object::Null,
        top.into(),
        Object::Null,
    ])
}

/// A URI as PDF wants it (ASCII), or `None` when its scheme is not allowed.
pub(super) fn safe_uri(uri: &str) -> Option<String> {
    let t = uri.trim();
    let lower = t.to_ascii_lowercase();
    if !(lower.starts_with("http://")
        || lower.starts_with("https://")
        || lower.starts_with("mailto:"))
    {
        return None;
    }
    let mut out = String::with_capacity(t.len());
    for b in t.bytes() {
        if (0x21..0x7f).contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    Some(out)
}

fn rect_of(r: &Rect, height: f32) -> Object {
    Object::Array(super::reals(&[
        r.x,
        height - (r.y + r.h),
        r.x + r.w,
        height - r.y,
    ]))
}

/// The `/Annots` of page `index`, or `None` when it has no link.
pub(super) fn annotations(
    doc: &mut Document,
    list: &DisplayList,
    page_ids: &[ObjectId],
    pages: &[&DisplayList],
    names: &HashMap<String, (usize, f32)>,
) -> Option<Object> {
    let (_, h) = page_size(list);
    let mut annots = Vec::new();
    for link in list.links.iter().take(MAX_LINKS_PER_PAGE) {
        let mut d = dictionary! {
            "Type" => "Annot",
            "Subtype" => "Link",
            "Rect" => rect_of(&link.rect, h),
            "Border" => vec![0.into(), 0.into(), 0.into()],
            "F" => 4,
        };
        match &link.target {
            LinkTarget::Uri(u) => {
                let Some(uri) = safe_uri(u) else { continue };
                d.set(
                    "A",
                    dictionary! { "S" => "URI", "URI" => Object::string_literal(uri) },
                );
            }
            LinkTarget::Anchor(name) => {
                let Some(&(page, y)) = names.get(name) else {
                    continue;
                };
                let (_, ph) = page_size(pages[page]);
                d.set("Dest", dest(page_ids[page], ph, y));
            }
        }
        annots.push(Object::Reference(doc.add_object(d)));
    }
    (!annots.is_empty()).then_some(Object::Array(annots))
}

struct Node {
    title: String,
    page: usize,
    y: f32,
    children: Vec<usize>,
}

/// Writes the outline of all pages; its root's id, or `None` when no page has an entry.
pub(super) fn outline(
    doc: &mut Document,
    pages: &[&DisplayList],
    page_ids: &[ObjectId],
    extra: &[(usize, OutlineEntry)],
) -> Option<ObjectId> {
    let mut nodes: Vec<Node> = Vec::new();
    let mut top: Vec<usize> = Vec::new();
    // Open entries by level: (level, node).
    let mut stack: Vec<(u32, usize)> = Vec::new();
    'pages: for (pi, list) in pages.iter().enumerate() {
        let added = extra.iter().filter(|(p, _)| *p == pi).map(|(_, e)| e);
        for e in list.outline.iter().chain(added) {
            if nodes.len() >= MAX_OUTLINE {
                break 'pages;
            }
            let level = e.level.clamp(1, MAX_LEVEL);
            while stack.last().is_some_and(|(l, _)| *l >= level) {
                stack.pop();
            }
            let title: String = e.title.split_whitespace().collect::<Vec<_>>().join(" ");
            let n = nodes.len();
            nodes.push(Node {
                title,
                page: pi,
                y: e.y,
                children: Vec::new(),
            });
            match stack.last() {
                Some(&(_, parent)) => nodes[parent].children.push(n),
                None => top.push(n),
            }
            stack.push((level, n));
        }
    }
    if top.is_empty() {
        return None;
    }
    let ids: Vec<ObjectId> = nodes.iter().map(|_| doc.new_object_id()).collect();
    let root = doc.new_object_id();
    // Visible descendants (every entry open).
    fn count(nodes: &[Node], n: usize) -> i64 {
        nodes[n].children.iter().map(|&c| 1 + count(nodes, c)).sum()
    }
    fn siblings(
        doc: &mut Document,
        nodes: &[Node],
        ids: &[ObjectId],
        list: &[usize],
        parent: ObjectId,
        pages: &[&DisplayList],
        page_ids: &[ObjectId],
    ) {
        for (k, &n) in list.iter().enumerate() {
            let node = &nodes[n];
            let (_, h) = page_size(pages[node.page]);
            let mut d = Dictionary::new();
            d.set("Title", text_string(&node.title));
            d.set("Parent", parent);
            d.set("Dest", dest(page_ids[node.page], h, node.y));
            if k > 0 {
                d.set("Prev", ids[list[k - 1]]);
            }
            if let Some(&next) = list.get(k + 1) {
                d.set("Next", ids[next]);
            }
            if let (Some(&first), Some(&last)) = (node.children.first(), node.children.last()) {
                d.set("First", ids[first]);
                d.set("Last", ids[last]);
                d.set("Count", count(nodes, n));
            }
            doc.objects.insert(ids[n], Object::Dictionary(d));
            siblings(doc, nodes, ids, &node.children, ids[n], pages, page_ids);
        }
    }
    siblings(doc, &nodes, &ids, &top, root, pages, page_ids);
    let total: i64 = top.iter().map(|&n| 1 + count(&nodes, n)).sum();
    let first = ids[top[0]];
    let last = ids[*top.last().unwrap_or(&top[0])];
    doc.objects.insert(
        root,
        Object::Dictionary(dictionary! {
            "Type" => "Outlines", "First" => first, "Last" => last, "Count" => total,
        }),
    );
    Some(root)
}
