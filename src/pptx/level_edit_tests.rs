//! Multi-paragraph Tab / Shift+Tab: every paragraph shifts, bounds hold, one package.

use serde_json::json;

use super::*;
use crate::edit_pptx::edit_pptx_bytes;
use crate::gate_pptx::verify_pptx_edit;
use crate::pptx::apply::Inputs;
use crate::pptx::format_edit::read_format;
use crate::pptx::ops::parse_ops;
use crate::pptx::Deck;

/// A one-slide deck with a three-paragraph body; deck and the body shape's id.
fn deck() -> (Vec<u8>, u32) {
    let template = crate::pptx::neutral::template_bytes().unwrap();
    let ops = parse_ops(&json!([{ "op": "add_slide", "layout": "Title and Content", "title": "T", "body": ["a", "b", "c"] }])).unwrap();
    let bytes = edit_pptx_bytes(&template, &ops, &Inputs::default(), true)
        .unwrap()
        .bytes;
    let mut d = Deck::open(bytes.clone()).unwrap();
    let part = d.slide(1).unwrap().part;
    let root = &d.doc(&part).unwrap().root;
    let sp = crate::pptx::shapes::sp_tree(root)
        .unwrap()
        .els()
        .filter(|e| e.local() == "sp")
        .nth(1)
        .unwrap();
    (bytes, crate::pptx::shapes::shape_id(sp).unwrap())
}

fn level(b: &[u8], id: u32, p: usize) -> u8 {
    read_format(b, 1, id, p, 0, 0).unwrap().level.unwrap_or(0)
}

#[test]
fn every_selected_paragraph_goes_one_level_deeper_then_back() {
    let (input, id) = deck();
    let deeper = shift_levels(&input, 1, &[(id, 0), (id, 1)], 1).unwrap();
    assert_eq!(
        (
            level(&deeper.bytes, id, 0),
            level(&deeper.bytes, id, 1),
            level(&deeper.bytes, id, 2)
        ),
        (1, 1, 0)
    );
    assert!(verify_pptx_edit(&input, &deeper.bytes, &deeper.scope).ok);
    let back = shift_levels(&deeper.bytes, 1, &[(id, 0), (id, 1)], -1).unwrap();
    assert_eq!(
        (level(&back.bytes, id, 0), level(&back.bytes, id, 1)),
        (0, 0)
    );
    // And deeper again after coming back (Tab, Shift+Tab, Tab).
    let again = shift_levels(&back.bytes, 1, &[(id, 0), (id, 1)], 1).unwrap();
    assert_eq!(
        (level(&again.bytes, id, 0), level(&again.bytes, id, 1)),
        (1, 1)
    );
}

#[test]
fn paragraphs_at_different_levels_keep_their_distance_and_the_bounds_hold() {
    let (input, id) = deck();
    let one = shift_levels(&input, 1, &[(id, 1)], 1).unwrap();
    let both = shift_levels(&one.bytes, 1, &[(id, 0), (id, 1)], 1).unwrap();
    assert_eq!(
        (level(&both.bytes, id, 0), level(&both.bytes, id, 1)),
        (1, 2)
    );
    // Shift+Tab: the paragraph at the top level stays, the other goes up.
    let up = shift_levels(&one.bytes, 1, &[(id, 0), (id, 1)], -1).unwrap();
    assert_eq!((level(&up.bytes, id, 0), level(&up.bytes, id, 1)), (0, 0));
    assert!(matches!(
        shift_levels(&input, 1, &[(id, 0), (id, 2)], -1),
        Err(ParaError::Refused(ParaRefusal::NoChange))
    ));
    let mut b = input.clone();
    for _ in 0..MAX_LEVEL {
        b = shift_levels(&b, 1, &[(id, 0), (id, 1)], 1).unwrap().bytes;
    }
    assert_eq!((level(&b, id, 0), level(&b, id, 1)), (MAX_LEVEL, MAX_LEVEL));
    assert!(matches!(
        shift_levels(&b, 1, &[(id, 0), (id, 1), (id, 1)], 1),
        Err(ParaError::Refused(ParaRefusal::NoChange))
    ));
}

const NS: &str = r#"xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main""#;

#[test]
fn tab_works_in_table_cells_and_group_children_as_one_package() {
    use crate::pptx::shapes::{shape_id, sp_tree, sp_tree_mut};
    use crate::verifier::xml::Node;
    let template = crate::pptx::neutral::template_bytes().unwrap();
    let ops = parse_ops(&json!([
        { "op": "add_slide", "layout": "Title Only", "title": "T" },
        { "op": "add_table", "slide": 1, "rows": [["Khu vực", "Doanh thu"], ["Miền Bắc", 3.1]] }
    ]))
    .unwrap();
    let input = edit_pptx_bytes(&template, &ops, &Inputs::default(), true)
        .unwrap()
        .bytes;
    let mut d = Deck::open(input).unwrap();
    let part = d.slide(1).unwrap().part;
    let root = &mut d.doc(&part).unwrap().root;
    let fid = shape_id(
        sp_tree(root)
            .unwrap()
            .els()
            .find(|e| e.local() == "graphicFrame")
            .unwrap(),
    )
    .unwrap();
    let p = |t: &str| format!("<a:p><a:r><a:rPr lang=\"en-US\"/><a:t>{t}</a:t></a:r></a:p>");
    let grp = format!(
        r#"<p:grpSp {NS}><p:nvGrpSpPr><p:cNvPr id="90" name="G"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/><p:sp><p:nvSpPr><p:cNvPr id="91" name="A"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:lstStyle/>{}{}</p:txBody></p:sp></p:grpSp>"#,
        p("one"),
        p("two")
    );
    let g = crate::verifier::xml::parse(grp.as_bytes()).unwrap().root;
    sp_tree_mut(root).unwrap().children.push(Node::El(g));
    d.touch(&part);
    let input = d.save().unwrap();

    let cell = |r, c| Target {
        slide: 1,
        shape_id: fid,
        cell: Some((r, c)),
        para: 0,
    };
    let child = |para| Target::shape(1, 91, para);
    let lvl = |b: &[u8], t: &Target| read_format_at(b, t, 0, 0).unwrap().level.unwrap_or(0);

    // A cell, a second cell and both group-child paragraphs in one call.
    let ts = [cell(1, 0), cell(0, 1), child(0), child(1)];
    let deeper = shift_levels_at(&input, &ts, 1).unwrap();
    assert!(verify_pptx_edit(&input, &deeper.bytes, &deeper.scope).ok);
    for t in &ts {
        assert_eq!(lvl(&deeper.bytes, t), 1, "{t:?}");
    }
    assert_eq!(lvl(&deeper.bytes, &cell(0, 0)), 0);
    // Shift+Tab takes them back; a repeat is no change.
    let back = shift_levels_at(&deeper.bytes, &ts, -1).unwrap();
    for t in &ts {
        assert_eq!(lvl(&back.bytes, t), 0, "{t:?}");
    }
    assert!(matches!(
        shift_levels_at(&back.bytes, &ts, -1),
        Err(ParaError::Refused(ParaRefusal::NoChange))
    ));
    // A frame without a cell is still refused, not skipped.
    assert!(shift_levels_at(&input, &[Target::shape(1, fid, 0)], 1).is_err());
}
