//! What each shape of a deck looks like, for a history of one shape across versions of a file:
//! per slide (by its stable id) every shape (by its id on the slide, groups looked into) with
//! its text, its own frame and its own fill. Pure: it parses the bytes in memory.
//!
//! Text is read as [`super::step_diff`] reads it. The frame is the shape's own `a:xfrm` (a
//! placeholder that inherits its frame has none); the fill is the shape's own fill element
//! (`a:solidFill`, `a:gradFill`, `a:noFill`, `a:pattFill`, `a:blipFill`, `a:grpFill`) as XML,
//! so two versions compare equal when the fill did not change. Fills from the theme or the
//! layout are not read.
//!
//! [`top_level_groups`] lists the groups themselves, which [`shape_states`] looks into but does
//! not list: one entry per top-level group, its text the texts of its members.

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

/// The top-level groups (`p:grpSp` directly in the shape tree) of every slide of a deck, in
/// slide order, as [`SlideShapes`] whose `shapes` are the groups in tree order. A group's
/// `text` is the non-empty texts of its members (nested groups looked into) in tree order,
/// trimmed and joined by a blank line; its `frame` and `fill` are the group's own
/// (`p:grpSpPr`). The member shapes themselves are in [`shape_states`].
pub fn top_level_groups(bytes: &[u8]) -> EResult<Vec<SlideShapes>> {
    let mut deck = Deck::open(bytes.to_vec())?;
    let mut out = vec![];
    for s in deck.slides()? {
        let mut groups = vec![];
        if !s.part.is_empty() && deck.has_part(&s.part) {
            let root = deck.doc(&s.part)?.root.clone();
            for g in sp_tree(&root)?.els().filter(|e| e.local() == "grpSp") {
                let Some(id) = shapes::shape_id(g) else {
                    continue;
                };
                let mut members = vec![];
                collect(g, &mut members);
                let texts: Vec<&str> = members
                    .iter()
                    .map(|m| m.text.trim())
                    .filter(|t| !t.is_empty())
                    .collect();
                let pr = g.child("grpSpPr");
                groups.push(ShapeState {
                    id,
                    name: shapes::shape_name(g),
                    text: texts.join("\n\n"),
                    frame: pr.and_then(group_frame),
                    fill: pr.and_then(fill_in),
                });
            }
        }
        out.push(SlideShapes {
            slide_id: s.id,
            number: s.number as u32,
            shapes: groups,
        });
    }
    Ok(out)
}

fn group_frame(pr: &El) -> Option<(i64, i64, i64, i64)> {
    let x = pr.child("xfrm")?;
    let (off, ext) = (x.child("off")?, x.child("ext")?);
    let n = |e: &El, k: &str| e.get(k).and_then(|v| v.parse::<i64>().ok());
    Some((n(off, "x")?, n(off, "y")?, n(ext, "cx")?, n(ext, "cy")?))
}

fn fill_in(pr: &El) -> Option<String> {
    let f = pr.els().find(|c| FILLS.contains(&c.local()))?;
    let mut xml = String::new();
    write_el(f, &mut xml);
    Some(xml)
}

fn fill_of(e: &El) -> Option<String> {
    fill_in(e.child("spPr")?)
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

    const NS: &str = r#"xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main""#;

    fn sp(id: u32, name: &str, text: &str) -> String {
        format!(
            r#"<p:sp><p:nvSpPr><p:cNvPr id="{id}" name="{name}"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:t>{text}</a:t></a:r></a:p></p:txBody></p:sp>"#
        )
    }

    /// A one-slide deck built here: the template's slide plus a top-level group "Flow" (id 90,
    /// own frame and fill) holding "Order", an empty shape and a nested group with "Ship".
    fn grouped_deck() -> Vec<u8> {
        use crate::verifier::xml::{parse, Node};
        let template = crate::pptx::neutral::template_bytes().unwrap();
        let ops = crate::pptx::ops::parse_ops(&serde_json::json!([
            { "op": "add_slide", "layout": "Title and Content", "title": "T", "body": ["b"] }
        ]))
        .unwrap();
        let base = crate::edit_pptx::edit_pptx_bytes(
            &template,
            &ops,
            &crate::pptx::apply::Inputs::default(),
            true,
        )
        .unwrap()
        .bytes;
        let grp = format!(
            r#"<p:grpSp {NS}><p:nvGrpSpPr><p:cNvPr id="90" name="Flow"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:xfrm><a:off x="10" y="20"/><a:ext cx="300" cy="400"/><a:chOff x="10" y="20"/><a:chExt cx="300" cy="400"/></a:xfrm><a:solidFill><a:srgbClr val="FF0000"/></a:solidFill></p:grpSpPr>{}{}<p:grpSp><p:nvGrpSpPr><p:cNvPr id="93" name="Inner"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>{}</p:grpSp></p:grpSp>"#,
            sp(91, "A", "Order"),
            sp(92, "B", " "),
            sp(94, "C", "Ship"),
        );
        let mut d = Deck::open(base).unwrap();
        let part = d.slide(1).unwrap().part;
        let root = &mut d.doc(&part).unwrap().root;
        let g = parse(grp.as_bytes()).unwrap().root;
        shapes::sp_tree_mut(root)
            .unwrap()
            .children
            .push(Node::El(g));
        d.touch(&part);
        d.save().unwrap()
    }

    #[test]
    fn top_level_groups_join_their_members_text() {
        let bytes = grouped_deck();
        let groups = top_level_groups(&bytes).unwrap();
        let states = shape_states(&bytes).unwrap();
        assert_eq!(groups.len(), states.len(), "one entry per slide");
        let s = groups.iter().find(|s| s.number == 1).unwrap();
        assert_eq!(s.slide_id, states[0].slide_id);
        assert_eq!(
            s.shapes.len(),
            1,
            "only the top-level group: {:?}",
            s.shapes
        );
        let g = s.shape(90).unwrap();
        assert_eq!(g.name, "Flow");
        assert_eq!(g.text, "Order\n\nShip");
        assert_eq!(g.frame, Some((10, 20, 300, 400)));
        assert!(g.fill.as_deref().unwrap().contains("FF0000"));
        // The members stay listed by shape_states, the groups do not.
        let ids: Vec<u32> = states[0].shapes.iter().map(|x| x.id).collect();
        assert!(ids.contains(&91) && ids.contains(&94), "{ids:?}");
        assert!(!ids.contains(&90) && !ids.contains(&93), "{ids:?}");
    }

    #[test]
    fn every_slide_has_a_groups_entry() {
        let groups = top_level_groups(&fixture("deck_filled.pptx")).unwrap();
        assert!(!groups.is_empty());
        let states = shape_states(&fixture("deck_filled.pptx")).unwrap();
        assert_eq!(groups.len(), states.len());
    }
}
