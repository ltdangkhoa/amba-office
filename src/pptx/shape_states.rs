//! What each shape of a deck looks like, for a history of one shape across versions of a file:
//! per slide (by its stable id) every shape (by its id on the slide, groups looked into) with
//! its text, its own frame and its own fill. Pure: it parses the bytes in memory.
//!
//! Text is read as [`super::step_diff`] reads it. The frame is the shape's own `a:xfrm` (a
//! placeholder that inherits its frame has none); the fill is the shape's own fill element
//! (`a:solidFill`, `a:gradFill`, `a:noFill`, `a:pattFill`, `a:blipFill`, `a:grpFill`) as XML,
//! so two versions compare equal when the fill did not change. Fills from the theme or the
//! layout are not read.

use crate::verifier::xml::{write_el, El};

use super::shapes::{self, sp_tree, SHAPE_KINDS};
use super::{Deck, EResult};

const FILLS: &[&str] = &[
    "solidFill",
    "gradFill",
    "noFill",
    "pattFill",
    "blipFill",
    "grpFill",
];

/// One shape of a slide.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShapeState {
    /// Its id on the slide (`p:cNvPr/@id`).
    pub id: u32,
    /// Its name (may be empty or shared).
    pub name: String,
    /// Its text (empty for a shape without text).
    pub text: String,
    /// Its own frame in EMU: x, y, cx, cy.
    pub frame: Option<(i64, i64, i64, i64)>,
    /// Its own fill element as XML.
    pub fill: Option<String>,
}

/// The shapes of one slide.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlideShapes {
    /// The slide's stable id (`p:sldId/@id`).
    pub slide_id: u32,
    /// 1-based slide number.
    pub number: u32,
    /// Shapes in tree order.
    pub shapes: Vec<ShapeState>,
}

impl SlideShapes {
    /// The shape with id `id`.
    pub fn shape(&self, id: u32) -> Option<&ShapeState> {
        self.shapes.iter().find(|s| s.id == id)
    }
}

/// The shapes of every slide of a deck, in slide order.
pub fn shape_states(bytes: &[u8]) -> EResult<Vec<SlideShapes>> {
    let mut deck = Deck::open(bytes.to_vec())?;
    let mut out = vec![];
    for s in deck.slides()? {
        let mut list = vec![];
        if !s.part.is_empty() && deck.has_part(&s.part) {
            let root = deck.doc(&s.part)?.root.clone();
            collect(sp_tree(&root)?, &mut list);
        }
        out.push(SlideShapes {
            slide_id: s.id,
            number: s.number as u32,
            shapes: list,
        });
    }
    Ok(out)
}

fn fill_of(e: &El) -> Option<String> {
    let f = e
        .child("spPr")
        .and_then(|sp| sp.els().find(|c| FILLS.contains(&c.local())))?;
    let mut xml = String::new();
    write_el(f, &mut xml);
    Some(xml)
}

fn collect(parent: &El, out: &mut Vec<ShapeState>) {
    for e in parent.els().filter(|e| SHAPE_KINDS.contains(&e.local())) {
        if e.local() == "grpSp" {
            collect(e, out);
            continue;
        }
        if let Some(id) = shapes::shape_id(e) {
            out.push(ShapeState {
                id,
                name: shapes::shape_name(e),
                text: super::step_diff::shape_text(e),
                frame: shapes::xfrm(e),
                fill: fill_of(e),
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pptx::test_support::fixture;

    #[test]
    fn every_slide_lists_its_shapes_with_text_and_frame() {
        let slides = shape_states(&fixture("deck_filled.pptx")).unwrap();
        assert!(!slides.is_empty());
        assert_eq!(slides[0].number, 1);
        let ids: std::collections::HashSet<u32> = slides.iter().map(|s| s.slide_id).collect();
        assert_eq!(ids.len(), slides.len(), "slide ids are unique");
        let with_text = slides
            .iter()
            .flat_map(|s| &s.shapes)
            .filter(|x| !x.text.is_empty())
            .count();
        assert!(with_text > 0, "some shape has text");
        let s = &slides[0];
        let first = &s.shapes[0];
        assert_eq!(s.shape(first.id), Some(first));
    }
}
