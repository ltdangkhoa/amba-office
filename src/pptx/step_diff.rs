//! Step diff of a slide deck for the agent history (F-agent-trace S2b): which shapes' text one
//! write changed, per slide, old → new. Pure: it parses the two byte versions in memory and
//! reads no file. Slides are matched by their stable id, shapes by their id on the slide.
//! Shape text is the text body's paragraphs on lines, a table's cells (rows on lines, cells
//! joined by ` | `). Geometry, pictures and charts are out of scope.

use std::collections::HashMap;

use crate::verifier::xml::El;

use super::shapes::{self, sp_tree, SHAPE_KINDS};
use super::{table, text, Deck, EResult};

/// How a place differs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShapeOp {
    /// The shape's text changed.
    Changed,
    /// The shape was not on the slide.
    Added,
    /// The shape is gone (its slide is still there).
    Removed,
    /// The whole slide is gone.
    SlideRemoved,
}

/// One shape whose text differs. `slide` is the 1-based number in the written (new) deck;
/// `shape_id` is `None` for a removed slide (`new` empty, `old` the slide's text).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShapeChange {
    /// What happened to the shape.
    pub op: ShapeOp,
    /// The slide's stable id (`p:sldId/@id`).
    pub slide_id: u32,
    /// The place can be put back by [`super::step_undo`]. Not so: a removed slide, a shape on
    /// a slide the write added, a shape whose old XML needs relationships (pictures, links),
    /// or a removed shape that sat inside a group.
    pub undoable: bool,
    /// 1-based slide number in the written deck.
    pub slide: u32,
    /// The shape's id on the slide; `None` for a removed slide.
    pub shape_id: Option<u32>,
    /// The shape's name (empty for a removed slide).
    pub shape_name: String,
    /// Text before the write (empty for a new shape).
    pub old: String,
    /// Text after the write (empty for a removed shape or slide).
    pub new: String,
}

struct ShapeText {
    id: u32,
    name: String,
    text: String,
    /// A child of the shape tree itself, not of a group.
    top: bool,
    /// The element refers to package relationships (`r:embed`, `r:id`, ...).
    rels: bool,
}

struct SlideText {
    id: u32,
    number: u32,
    shapes: Vec<ShapeText>,
}

fn text_of(e: &El) -> String {
    if e.local() == "graphicFrame" {
        return table::tbl(e)
            .map(|t| {
                table::texts(t)
                    .into_iter()
                    .map(|r| r.join(" | "))
                    .collect::<Vec<_>>()
                    .join("\n")
            })
            .unwrap_or_default();
    }
    e.child("txBody")
        .map(|tx| text::paragraphs(tx).join("\n"))
        .unwrap_or_default()
}

/// Whether `e` or anything below it has an attribute in the `r:` (relationships) namespace.
fn has_rels(e: &El) -> bool {
    let mut found = false;
    // The empty id of a link that only has an action refers to nothing.
    let refers = |(k, v): &(String, String)| k.starts_with("r:") && !v.is_empty();
    e.walk(&mut |x| found |= x.attrs.iter().any(refers));
    found
}

/// The text of a shape element as the step diff reads it.
pub(super) fn shape_text(e: &El) -> String {
    text_of(e)
}

fn collect(parent: &El, top: bool, out: &mut Vec<ShapeText>) {
    for e in parent.els().filter(|e| SHAPE_KINDS.contains(&e.local())) {
        if e.local() == "grpSp" {
            collect(e, false, out);
            continue;
        }
        if let Some(id) = shapes::shape_id(e) {
            out.push(ShapeText {
                id,
                name: shapes::shape_name(e),
                text: text_of(e),
                top,
                rels: has_rels(e),
            });
        }
    }
}

/// Shape text of a deck by slide id then shape id: what the deck holds now.
pub type DeckTexts = HashMap<u32, HashMap<u32, String>>;

/// The text of every shape of every slide of a deck.
pub fn deck_texts(bytes: &[u8]) -> EResult<DeckTexts> {
    Ok(slide_texts(bytes)?
        .into_iter()
        .map(|s| (s.id, s.shapes.into_iter().map(|x| (x.id, x.text)).collect()))
        .collect())
}

fn slide_texts(bytes: &[u8]) -> EResult<Vec<SlideText>> {
    let mut deck = Deck::open(bytes.to_vec())?;
    let mut out = vec![];
    for s in deck.slides()? {
        let mut shapes = vec![];
        if !s.part.is_empty() && deck.has_part(&s.part) {
            let root = deck.doc(&s.part)?.root.clone();
            collect(sp_tree(&root)?, true, &mut shapes);
        }
        out.push(SlideText {
            id: s.id,
            number: s.number as u32,
            shapes,
        });
    }
    Ok(out)
}

/// The shapes whose text differs between two versions of a deck, in slide then shape order.
pub fn pptx_step_diff(old: &[u8], new: &[u8]) -> EResult<Vec<ShapeChange>> {
    let (old, new) = (slide_texts(old)?, slide_texts(new)?);
    let old_by_id: HashMap<u32, &SlideText> = old.iter().map(|s| (s.id, s)).collect();
    let mut out = vec![];
    for s in &new {
        let before = old_by_id.get(&s.id);
        let was: HashMap<u32, &ShapeText> = before
            .map(|b| b.shapes.iter().map(|x| (x.id, x)).collect())
            .unwrap_or_default();
        for sh in &s.shapes {
            let old_text = was.get(&sh.id).map(|x| x.text.as_str()).unwrap_or("");
            if old_text != sh.text {
                let (op, undoable) = match was.get(&sh.id) {
                    Some(x) => (ShapeOp::Changed, !x.rels),
                    None => (ShapeOp::Added, before.is_some()),
                };
                out.push(ShapeChange {
                    op,
                    slide_id: s.id,
                    undoable,
                    slide: s.number,
                    shape_id: Some(sh.id),
                    shape_name: sh.name.clone(),
                    old: old_text.to_string(),
                    new: sh.text.clone(),
                });
            }
        }
        if let Some(b) = before {
            let now: std::collections::HashSet<u32> = s.shapes.iter().map(|x| x.id).collect();
            for sh in b
                .shapes
                .iter()
                .filter(|x| !now.contains(&x.id) && !x.text.is_empty())
            {
                out.push(ShapeChange {
                    op: ShapeOp::Removed,
                    slide_id: s.id,
                    undoable: sh.top && !sh.rels,
                    slide: s.number,
                    shape_id: Some(sh.id),
                    shape_name: sh.name.clone(),
                    old: sh.text.clone(),
                    new: String::new(),
                });
            }
        }
    }
    let kept: std::collections::HashSet<u32> = new.iter().map(|s| s.id).collect();
    for s in old.iter().filter(|s| !kept.contains(&s.id)) {
        let text = s
            .shapes
            .iter()
            .map(|x| x.text.as_str())
            .filter(|t| !t.is_empty())
            .collect::<Vec<_>>()
            .join("\n");
        out.push(ShapeChange {
            op: ShapeOp::SlideRemoved,
            slide_id: s.id,
            undoable: false,
            slide: s.number.min(new.len().max(1) as u32),
            shape_id: None,
            shape_name: String::new(),
            old: text,
            new: String::new(),
        });
    }
    out.sort_by_key(|c| c.slide);
    Ok(out)
}

#[cfg(test)]
#[path = "step_diff_tests.rs"]
mod tests;
