//! Inline pictures in the light text edit (WP1): a picture (`w:drawing/wp:inline` showing an
//! image) is one character of the paragraph text, [`PIC_CH`], as Word and the page layout
//! count it. Text is typed on either side of it without touching its run
//! ([`super::para_notes::insert_at_note`] places the new run beside it); removing its
//! character removes the picture: its `w:drawing`, and its run when nothing else is left in
//! it. As with the page view's picture removal (`owner_image`), the media part stays in the
//! package. Floating drawings, charts, SmartArt and VML objects stay refused.

use crate::verifier::xml::{El, Node};

use super::text::{at_path_mut, path_ref, segments, Seg};

/// The character an inline picture stands for (the layout's [`crate::docx_layout::OBJECT_CH`]).
pub const PIC_CH: char = crate::docx_layout::OBJECT_CH;

const PICTURE_URI: &str = "http://schemas.openxmlformats.org/drawingml/2006/picture";

fn positive(e: &El, name: &str) -> bool {
    e.attrs
        .iter()
        .find(|(k, _)| crate::verifier::xml::local(k) == name)
        .and_then(|(_, v)| v.trim().parse::<i64>().ok())
        .is_some_and(|v| v > 0)
}

/// Whether `w:drawing` `d` is an inline object the layout draws as a character of the line:
/// `wp:inline` with a size and an embedded image (`a:blip r:embed`).
fn inline_shown(d: &El) -> bool {
    let Some(inline) = d.child("inline") else {
        return false;
    };
    let sized = inline
        .child("extent")
        .is_some_and(|x| positive(x, "cx") && positive(x, "cy"));
    sized
        && inline.find_all("blip").into_iter().next().is_some_and(|b| {
            b.attrs
                .iter()
                .any(|(k, _)| crate::verifier::xml::local(k) == "embed")
        })
}

/// Whether run item `x` reads as one [`PIC_CH`] in the layout's text: an inline picture's
/// `w:drawing`, or an `mc:AlternateContent` whose first choice with a drawing is one.
pub(crate) fn counts(x: &El) -> bool {
    match x.local() {
        "drawing" => inline_shown(x),
        "AlternateContent" => x
            .els()
            .filter(|c| c.local() == "Choice")
            .chain(x.els().filter(|c| c.local() == "Fallback"))
            .find_map(|c| c.els().find(|e| e.local() == "drawing"))
            .is_some_and(inline_shown),
        _ => false,
    }
}

/// Whether run item `x` is a picture the light editor types around and removes: an inline
/// `w:drawing` holding a `pic:pic` image only (no chart, SmartArt, shape or text box).
pub(super) fn editable(x: &El) -> bool {
    x.local() == "drawing"
        && inline_shown(x)
        && x.child("inline")
            .and_then(|i| i.child("graphic"))
            .and_then(|g| g.child("graphicData"))
            .is_some_and(|gd| {
                gd.attrs
                    .iter()
                    .any(|(k, v)| crate::verifier::xml::local(k) == "uri" && v == PICTURE_URI)
            })
}

/// The run item of run-text character `k` when it is a picture.
pub(super) fn pic_seg(segs: &[Seg], p: &El, k: usize) -> Option<Seg> {
    let s = segs
        .iter()
        .find(|s| s.start == k && s.len == 1 && !s.is_text)?;
    let Some(Node::El(r)) = path_ref(p, &s.path).children.get(s.run) else {
        return None;
    };
    let Some(Node::El(x)) = r.children.get(s.item) else {
        return None;
    };
    counts(x).then(|| s.clone())
}

/// Removes the pictures whose characters lie in run-text range `[a, b)` of `p`, last first;
/// how many went. A run left with nothing but its properties goes too.
pub(super) fn remove_in(p: &mut El, a: usize, b: usize) -> usize {
    let mut gone = 0;
    for k in (a..b).rev() {
        let (_, segs) = segments(p);
        let Some(seg) = pic_seg(&segs, p, k) else {
            continue;
        };
        let container = at_path_mut(p, &seg.path);
        let Node::El(run) = &mut container.children[seg.run] else {
            continue;
        };
        run.children.remove(seg.item);
        if !run.els().any(|x| x.local() != "rPr") {
            container.children.remove(seg.run);
        }
        gone += 1;
    }
    gone
}

#[cfg(test)]
#[path = "para_pictures_tests.rs"]
mod tests;
