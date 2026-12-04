//! Placeholder inheritance helpers shared by the layout checks and the app's slide preview
//! (`context/adapters/shared/pptx_inherit.rs`): one copy of how a slide placeholder finds
//! the layout/master placeholder it inherits from.

use crate::verifier::xml::{Doc, El};

/// `p:nvPr` of a shape (`nvSpPr`, `nvPicPr`, `nvGraphicFramePr`, …).
pub fn nv_pr(e: &El) -> Option<&El> {
    e.els()
        .find(|c| c.local().starts_with("nv"))
        .and_then(|nv| nv.child("nvPr"))
}

/// `(type, idx)` of a placeholder shape (`type` defaults to `body`, `idx` to `0`).
pub fn placeholder(e: &El) -> Option<(String, String)> {
    let ph = nv_pr(e)?.child("ph")?;
    Some((
        ph.get("type").unwrap_or("body").to_string(),
        ph.get("idx").unwrap_or("0").to_string(),
    ))
}

/// `(id, name)` of a shape's `cNvPr`.
pub fn cnv(e: &El) -> (String, String) {
    let c = e
        .els()
        .find(|c| c.local().starts_with("nv"))
        .and_then(|nv| nv.child("cNvPr"));
    (
        c.and_then(|c| c.get("id")).unwrap_or("").to_string(),
        c.and_then(|c| c.get("name")).unwrap_or("").to_string(),
    )
}

/// Placeholder types that inherit from each other (title ↔ centre title, body ↔ subtitle/object).
pub fn same_kind(a: &str, b: &str) -> bool {
    fn norm(t: &str) -> &str {
        match t {
            "ctrTitle" | "title" => "title",
            "subTitle" | "body" | "obj" => "body",
            o => o,
        }
    }
    norm(a) == norm(b)
}

/// The placeholder of a layout/master tree that a slide placeholder inherits from: same idx
/// (and kind), else same idx, else same type, else same kind.
pub fn find_ph<'a>(tree: &'a El, ty: &str, idx: &str) -> Option<&'a El> {
    let phs: Vec<(&El, (String, String))> = tree
        .els()
        .filter_map(|e| placeholder(e).map(|p| (e, p)))
        .collect();
    phs.iter()
        .find(|(_, (t, i))| i == idx && idx != "0" && (t == ty || same_kind(t, ty)))
        .or_else(|| phs.iter().find(|(_, (_, i))| i == idx && idx != "0"))
        .or_else(|| phs.iter().find(|(_, (t, _))| t == ty))
        .or_else(|| phs.iter().find(|(_, (t, _))| same_kind(t, ty)))
        .map(|(e, _)| *e)
}

/// `p:cSld/p:spTree` of a slide, layout or master.
pub fn sp_tree(d: &Doc) -> Option<&El> {
    d.root.child("cSld").and_then(|c| c.child("spTree"))
}
