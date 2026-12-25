//! Shape tree of a slide: stable shape ids (`p:cNvPr/@id`), selectors (id, name,
//! placeholder type/idx), placeholder copies from layouts and empty-placeholder cleanup.

use crate::verifier::xml::{El, Node};
use serde::Deserialize;

use super::{Deck, EResult};

/// Which shape an op addresses. Exactly one field is normally given.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct ShapeSel {
    /// Shape id (`p:cNvPr/@id`, unique per slide); searched in groups too. Wins over every other field.
    #[serde(default)]
    pub shape_id: Option<u32>,
    /// Exact shape name (`p:cNvPr/@name`); searched in groups too. Used when `shape_id` is absent.
    #[serde(default)]
    pub shape_name: Option<String>,
    /// Placeholder type: `title` (also matches `ctrTitle`), `subTitle`, `body` (also
    /// untyped content placeholders), `pic`, `chart`, `tbl`, `dt`, `ftr`, `sldNum`, ….
    #[serde(default)]
    pub placeholder: Option<String>,
    /// Placeholder index (`p:ph/@idx`); combined with `placeholder` when both are given.
    #[serde(default)]
    pub placeholder_idx: Option<u32>,
}

impl ShapeSel {
    /// Whether no field is set.
    pub fn is_empty(&self) -> bool {
        self.shape_id.is_none()
            && self.shape_name.is_none()
            && self.placeholder.is_none()
            && self.placeholder_idx.is_none()
    }

    /// Short human-readable form of the selector for messages, e.g. `shape 4` or `placeholder title`.
    pub fn describe(&self) -> String {
        if let Some(i) = self.shape_id {
            return format!("shape {i}");
        }
        if let Some(n) = &self.shape_name {
            return format!("shape '{n}'");
        }
        match (&self.placeholder, self.placeholder_idx) {
            (Some(t), Some(i)) => format!("placeholder {t} idx {i}"),
            (Some(t), None) => format!("placeholder {t}"),
            (None, Some(i)) => format!("placeholder idx {i}"),
            _ => "shape".into(),
        }
    }
}

/// Local names of the elements that are shapes in a shape tree.
pub const SHAPE_KINDS: &[&str] = &["sp", "pic", "graphicFrame", "grpSp", "cxnSp", "contentPart"];

/// Non-visual properties element of a shape (`p:nvSpPr`, `p:nvPicPr`, …).
fn nv(e: &El) -> Option<&El> {
    e.els()
        .find(|c| c.local().starts_with("nv") && c.local().ends_with("Pr"))
}

/// Shape id (`cNvPr/@id`) of a shape element.
pub fn shape_id(e: &El) -> Option<u32> {
    nv(e)?.child("cNvPr")?.get("id")?.parse().ok()
}

/// Shape name (`cNvPr/@name`) of a shape element; empty when absent.
pub fn shape_name(e: &El) -> String {
    nv(e)
        .and_then(|n| n.child("cNvPr"))
        .and_then(|c| c.get("name"))
        .unwrap_or("")
        .to_string()
}

/// Placeholder (type, idx) — type defaults to `body`, idx to 0 as in the schema.
pub fn placeholder(e: &El) -> Option<(String, u32)> {
    let ph = nv(e)?.child("nvPr")?.child("ph")?;
    Some((
        ph.get("type").unwrap_or("body").to_string(),
        ph.get("idx").and_then(|v| v.parse().ok()).unwrap_or(0),
    ))
}

/// Coarse kind for inspect: title, body, text, picture, table, chart, group, connector, ….
pub fn kind(e: &El) -> &'static str {
    match e.local() {
        "pic" => "picture",
        "grpSp" => "group",
        "cxnSp" => "connector",
        "contentPart" => "ink",
        "graphicFrame" => {
            let uri = e
                .find_all("graphicData")
                .first()
                .and_then(|g| g.get("uri").map(String::from))
                .unwrap_or_default();
            if uri.ends_with("/table") {
                "table"
            } else if uri.ends_with("/chart") {
                "chart"
            } else if uri.contains("diagram") {
                "smartart"
            } else {
                "object"
            }
        }
        _ => match placeholder(e).map(|p| p.0) {
            Some(t) if t == "title" || t == "ctrTitle" => "title",
            Some(t) if t == "subTitle" => "subtitle",
            Some(_) => "placeholder",
            None if e.child("txBody").is_some() => "text",
            None => "shape",
        },
    }
}

pub(crate) fn type_matches(want: &str, have: &str) -> bool {
    let w = want.to_ascii_lowercase();
    let h = have.to_ascii_lowercase();
    w == h
        || (w == "title" && h == "ctrtitle")
        || (w == "subtitle" && h == "subtitle")
        || (w == "body" && h == "obj")
        || (w == "content" && matches!(h.as_str(), "body" | "obj"))
}

fn matches(e: &El, sel: &ShapeSel) -> bool {
    if let Some(id) = sel.shape_id {
        return shape_id(e) == Some(id);
    }
    if let Some(n) = &sel.shape_name {
        return shape_name(e) == *n;
    }
    match placeholder(e) {
        None => false,
        Some((t, idx)) => {
            sel.placeholder.as_ref().is_none_or(|w| type_matches(w, &t))
                && sel.placeholder_idx.is_none_or(|i| i == idx)
        }
    }
}

/// A shape found in the tree: child-index path from `spTree` and the id of its top-level
/// ancestor (what the declared scope records).
#[derive(Debug, Clone)]
pub struct Found {
    /// Child-index path from `p:spTree` down to the shape (one index for a top-level shape).
    pub path: Vec<usize>,
    /// Id of the top-level shape (the shape itself, or the group that contains it).
    pub top_id: u32,
    /// Id of the shape itself.
    pub id: u32,
}

fn collect(
    tree: &El,
    sel: &ShapeSel,
    prefix: &mut Vec<usize>,
    top: Option<u32>,
    out: &mut Vec<Found>,
) {
    for (i, n) in tree.children.iter().enumerate() {
        let Node::El(e) = n else { continue };
        if !SHAPE_KINDS.contains(&e.local()) {
            continue;
        }
        prefix.push(i);
        let id = shape_id(e).unwrap_or(0);
        let top_id = top.unwrap_or(id);
        if matches(e, sel) {
            out.push(Found {
                path: prefix.clone(),
                top_id,
                id,
            });
        }
        if e.local() == "grpSp" && (sel.shape_id.is_some() || sel.shape_name.is_some()) {
            collect(e, sel, prefix, Some(top_id), out);
        }
        prefix.pop();
    }
}

/// The slide's (or layout's, master's) shape tree `p:cSld/p:spTree`; error when missing.
pub fn sp_tree(root: &El) -> EResult<&El> {
    root.child("cSld")
        .and_then(|c| c.child("spTree"))
        .ok_or_else(|| "slide has no shape tree".into())
}

/// Mutable [`sp_tree`].
pub fn sp_tree_mut(root: &mut El) -> EResult<&mut El> {
    root.child_mut("cSld")
        .and_then(|c| c.child_mut("spTree"))
        .ok_or_else(|| "slide has no shape tree".into())
}

/// Finds exactly one shape; ambiguous placeholder selectors are refused with the ids.
pub fn find(root: &El, sel: &ShapeSel) -> EResult<Found> {
    if sel.is_empty() {
        return Err("give shape_id, shape_name, placeholder or placeholder_idx".into());
    }
    let tree = sp_tree(root)?;
    let mut out = vec![];
    collect(tree, sel, &mut vec![], None, &mut out);
    match out.len() {
        1 => Ok(out.remove(0)),
        0 => {
            let have: Vec<String> = tree
                .els()
                .filter(|e| SHAPE_KINDS.contains(&e.local()))
                .map(|e| {
                    let ph = placeholder(e)
                        .map(|(t, i)| format!(" [{t} idx {i}]"))
                        .unwrap_or_default();
                    format!("{} '{}'{ph}", shape_id(e).unwrap_or(0), shape_name(e))
                })
                .collect();
            Err(format!(
                "{} not found on this slide (shapes: {})",
                sel.describe(),
                have.join(", ")
            ))
        }
        _ => Err(format!(
            "{} matches several shapes (ids {}); use shape_id or placeholder_idx",
            sel.describe(),
            out.iter()
                .map(|f| f.id.to_string())
                .collect::<Vec<_>>()
                .join(", ")
        )),
    }
}

/// Element at a child-index `path` below `tree` (as in [`Found::path`]); `None` when a
/// step is missing or not an element.
pub fn at<'a>(tree: &'a El, path: &[usize]) -> Option<&'a El> {
    let mut cur = tree;
    for &i in path {
        match cur.children.get(i) {
            Some(Node::El(e)) => cur = e,
            _ => return None,
        }
    }
    Some(cur)
}

/// Mutable [`at`].
pub fn at_mut<'a>(tree: &'a mut El, path: &[usize]) -> Option<&'a mut El> {
    let mut cur = tree;
    for &i in path {
        match cur.children.get_mut(i) {
            Some(Node::El(e)) => cur = e,
            _ => return None,
        }
    }
    Some(cur)
}

/// Smallest id larger than every `cNvPr/@id` on the slide (ids are unique per slide) and than those
/// its animations name: a new shape must not move as one that is gone did.
pub fn next_id(root: &El) -> u32 {
    let mut max = super::timing::named_ids(root)
        .last()
        .map_or(1, |id| (*id).max(1));
    root.walk(&mut |e| {
        if e.local() == "cNvPr" {
            if let Some(v) = e.get("id").and_then(|v| v.parse::<u32>().ok()) {
                max = max.max(v);
            }
        }
    });
    max + 1
}

/// A slide placeholder that inherits everything from layout placeholder `lph` (empty
/// `spPr`; one empty paragraph, as PowerPoint inserts it).
pub fn placeholder_from_layout(lph: &El, id: u32) -> El {
    let ph_src = nv(lph)
        .and_then(|n| n.child("nvPr"))
        .and_then(|n| n.child("ph"));
    let mut ph = El::new("p:ph");
    if let Some(src) = ph_src {
        for k in ["type", "orient", "sz", "idx"] {
            if let Some(v) = src.get(k) {
                ph.set(k, v);
            }
        }
    }
    let name = shape_name(lph);
    let nv = El::new("p:nvSpPr")
        .with_child(
            El::new("p:cNvPr")
                .with_attr("id", &id.to_string())
                .with_attr("name", &name),
        )
        .with_child(El::new("p:cNvSpPr").with_child(El::new("a:spLocks").with_attr("noGrp", "1")))
        .with_child(El::new("p:nvPr").with_child(ph));
    let tx = El::new("p:txBody")
        .with_child(El::new("a:bodyPr"))
        .with_child(El::new("a:lstStyle"))
        .with_child(El::new("a:p"));
    El::new("p:sp")
        .with_child(nv)
        .with_child(El::new("p:spPr"))
        .with_child(tx)
}

/// Layout placeholders that a new slide gets (PowerPoint skips date, footer, slide number
/// and header placeholders).
pub fn layout_placeholders(layout_root: &El) -> Vec<El> {
    let Ok(tree) = sp_tree(layout_root) else {
        return vec![];
    };
    tree.els()
        .filter(|e| e.local() == "sp")
        .filter(|e| {
            placeholder(e)
                .is_some_and(|(t, _)| !matches!(t.as_str(), "dt" | "ftr" | "sldNum" | "hdr"))
        })
        .cloned()
        .collect()
}

fn is_empty_text_placeholder(e: &El) -> bool {
    e.local() == "sp"
        && placeholder(e).is_some()
        && e.child("txBody")
            .is_none_or(|tx| tx.find_all("t").iter().all(|t| t.text().is_empty()))
}

/// Removes placeholders of a slide created in this batch that are still empty.
pub fn drop_empty_placeholders(deck: &mut Deck, part: &str) -> EResult<()> {
    let d = deck.doc(part)?;
    let tree = sp_tree_mut(&mut d.root)?;
    let before = tree.children.len();
    tree.children
        .retain(|n| !matches!(n, Node::El(e) if is_empty_text_placeholder(e)));
    if tree.children.len() != before {
        deck.touch(part);
    }
    Ok(())
}

/// Geometry (x, y, cx, cy) of a shape's own `a:xfrm`, if it has one.
pub fn xfrm(e: &El) -> Option<(i64, i64, i64, i64)> {
    let x = e
        .child("spPr")
        .and_then(|s| s.child("xfrm"))
        .or_else(|| e.child("xfrm"))?;
    let off = x.child("off")?;
    let ext = x.child("ext")?;
    let n = |e: &El, k: &str| e.get(k).and_then(|v| v.parse::<i64>().ok());
    Some((n(off, "x")?, n(off, "y")?, n(ext, "cx")?, n(ext, "cy")?))
}

/// Inherited geometry of a placeholder (slide → layout → master by type/idx).
pub fn placeholder_geometry(
    deck: &mut Deck,
    slide_part: &str,
    ty: &str,
    idx: u32,
) -> EResult<Option<(i64, i64, i64, i64)>> {
    let Some(layout) = deck.rel_target(slide_part, "slideLayout")? else {
        return Ok(None);
    };
    let find_in = |root: &El| -> Option<(i64, i64, i64, i64)> {
        let tree = sp_tree(root).ok()?;
        let hit = tree
            .els()
            .find(|e| placeholder(e).is_some_and(|(t, i)| i == idx && (idx != 0 || t == ty)))
            .or_else(|| {
                tree.els()
                    .find(|e| placeholder(e).is_some_and(|(t, _)| type_matches(ty, &t)))
            })?;
        xfrm(hit)
    };
    if let Some(g) = find_in(&deck.doc(&layout)?.root) {
        return Ok(Some(g));
    }
    let Some(master) = deck.rel_target(&layout, "slideMaster")? else {
        return Ok(None);
    };
    Ok(find_in(&deck.doc(&master)?.root))
}
