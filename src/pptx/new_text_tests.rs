//! New text shapes (F-p3-placeholders): a missing layout placeholder, a text box, a text body
//! without paragraphs, unique ids, refusals, and the gate.

use serde_json::json;

use super::*;
use crate::edit_pptx::edit_pptx_bytes;
use crate::gate_pptx::verify_pptx_edit;
use crate::pptx::apply::Inputs;
use crate::pptx::ops::parse_ops;
use crate::pptx::para_edit::paragraph_text;
use crate::pptx::test_support::part_text;

/// A one-slide deck (Title and Content) whose shapes are all removed, so both placeholders
/// are missing on the slide; the deck bytes.
fn bare() -> Vec<u8> {
    let template = crate::pptx::neutral::template_bytes().unwrap();
    let ops = parse_ops(
        &json!([{ "op": "add_slide", "layout": "Title and Content", "title": "T", "body": ["b"] }]),
    )
    .unwrap();
    let base = edit_pptx_bytes(&template, &ops, &Inputs::default(), true)
        .unwrap()
        .bytes;
    let mut d = Deck::open(base).unwrap();
    let part = d.slide(1).unwrap().part;
    let tree = sp_tree_mut(&mut d.doc(&part).unwrap().root).unwrap();
    tree.children
        .retain(|n| !matches!(n, Node::El(e) if e.local() == "sp"));
    d.touch(&part);
    d.save().unwrap()
}

fn ids(bytes: &[u8]) -> Vec<u32> {
    let mut d = Deck::open(bytes.to_vec()).unwrap();
    let part = d.slide(1).unwrap().part;
    let root = &d.doc(&part).unwrap().root;
    let mut out = vec![];
    root.walk(&mut |e| {
        if e.local() == "cNvPr" {
            out.push(e.get("id").unwrap().parse().unwrap());
        }
    });
    out
}

fn gated(input: &[u8], done: &NewTextEdited) {
    let g = verify_pptx_edit(input, &done.bytes, &done.scope);
    assert!(g.ok, "gate: {:?}", g.problems);
}

fn slide_xml(bytes: &[u8]) -> String {
    let mut d = Deck::open(bytes.to_vec()).unwrap();
    let part = d.slide(1).unwrap().part;
    part_text(bytes, &part)
}

#[test]
fn a_missing_layout_placeholder_is_created_with_the_layouts_type_and_idx() {
    let input = bare();
    let spec = NewTextShape::Placeholder {
        ph_type: Some("title".into()),
        idx: 0,
    };
    let done = create_text_shape(&input, 1, &spec, "Tiêu đề").unwrap();
    gated(&input, &done);
    let xml = slide_xml(&done.bytes);
    assert!(xml.contains(r#"type="title""#), "{xml}");
    assert!(xml.contains("<p:spPr/>"), "frame inherited: {xml}");
    assert!(
        xml.contains("<a:bodyPr/>") && xml.contains("<a:lstStyle/>"),
        "{xml}"
    );
    assert_eq!(
        paragraph_text(&done.bytes, 1, done.shape_id, 0).unwrap(),
        "Tiêu đề"
    );
    assert_eq!((done.text.as_str(), done.paragraphs), ("Tiêu đề", 1));
}

#[test]
fn the_body_placeholder_by_idx_and_a_second_create_is_refused() {
    let input = bare();
    let (ty, idx) = {
        let mut d = Deck::open(input.clone()).unwrap();
        let part = d.slide(1).unwrap().part;
        let layout = d.rel_target(&part, "slideLayout").unwrap().unwrap();
        let lroot = &d.doc(&layout).unwrap().root;
        let ph = sp_tree(lroot)
            .unwrap()
            .els()
            .filter(|e| e.local() == "sp")
            .find(|e| placeholder(e).is_some_and(|(t, _)| t == "body"))
            .and_then(|e| e.child("nvSpPr")?.child("nvPr")?.child("ph").cloned())
            .unwrap();
        (ph.get("type").map(String::from), placeholder_idx(&ph))
    };
    let spec = NewTextShape::Placeholder { ph_type: ty, idx };
    let done = create_text_shape(&input, 1, &spec, "a\nb").unwrap();
    gated(&input, &done);
    assert_eq!(done.paragraphs, 2);
    assert_eq!(
        paragraph_text(&done.bytes, 1, done.shape_id, 1).unwrap(),
        "b"
    );
    let again = create_text_shape(&done.bytes, 1, &spec, "c");
    assert!(
        matches!(again, Err(ParaError::Refused(ParaRefusal::Unsupported))),
        "refused"
    );
}

fn placeholder_idx(ph: &El) -> u32 {
    ph.get("idx").and_then(|v| v.parse().ok()).unwrap_or(0)
}

#[test]
fn a_text_box_gets_txbox_the_frame_and_a_unique_id() {
    let input = bare();
    let spec = NewTextShape::TextBox {
        x: 914_400,
        y: 1_828_800,
        cx: 4_064_000,
        cy: 457_200,
    };
    let first = create_text_shape(&input, 1, &spec, "Ghi chú").unwrap();
    gated(&input, &first);
    let second = create_text_shape(&first.bytes, 1, &spec, "Hai").unwrap();
    gated(&first.bytes, &second);
    assert_ne!(first.shape_id, second.shape_id);
    let all = ids(&second.bytes);
    let mut sorted = all.clone();
    sorted.sort();
    sorted.dedup();
    assert_eq!(sorted.len(), all.len(), "ids are unique: {all:?}");
    let xml = slide_xml(&second.bytes);
    assert!(
        xml.contains(r#"txBox="1""#)
            && xml.contains(r#"<a:off x="914400" y="1828800"/>"#)
            && xml.contains(r#"cx="4064000""#),
        "{xml}"
    );
    assert_eq!(
        paragraph_text(&second.bytes, 1, first.shape_id, 0).unwrap(),
        "Ghi chú"
    );
}

#[test]
fn empty_text_and_bad_input_create_nothing() {
    let input = bare();
    let tb = NewTextShape::TextBox {
        x: 0,
        y: 0,
        cx: 100,
        cy: 100,
    };
    let refused = |r: Result<NewTextEdited, ParaError>| match r {
        Err(ParaError::Refused(x)) => x,
        other => panic!("not refused: {:?}", other.map(|_| ())),
    };
    assert_eq!(
        refused(create_text_shape(&input, 1, &tb, "")),
        ParaRefusal::NoChange
    );
    assert_eq!(
        refused(create_text_shape(&input, 9, &tb, "x")),
        ParaRefusal::NotFound
    );
    assert_eq!(
        refused(create_text_shape(&input, 1, &tb, "a\u{7}")),
        ParaRefusal::BadText
    );
    let flat = NewTextShape::TextBox {
        x: 0,
        y: 0,
        cx: 0,
        cy: 5,
    };
    assert_eq!(
        refused(create_text_shape(&input, 1, &flat, "x")),
        ParaRefusal::Unsupported
    );
    let pic = NewTextShape::Placeholder {
        ph_type: Some("pic".into()),
        idx: 2,
    };
    assert_eq!(
        refused(create_text_shape(&input, 1, &pic, "x")),
        ParaRefusal::Unsupported
    );
    let nope = NewTextShape::Placeholder {
        ph_type: Some("title".into()),
        idx: 77,
    };
    assert_eq!(
        refused(create_text_shape(&input, 1, &nope, "x")),
        ParaRefusal::NotFound
    );
}

#[test]
fn a_text_body_without_paragraphs_takes_its_first_text() {
    let input = bare();
    let spec = NewTextShape::Placeholder {
        ph_type: Some("title".into()),
        idx: 0,
    };
    let made = create_text_shape(&input, 1, &spec, "x").unwrap();
    // Strip every `a:p` from the new shape's body, as some generators write it.
    let mut d = Deck::open(made.bytes.clone()).unwrap();
    let part = d.slide(1).unwrap().part;
    let tree = sp_tree_mut(&mut d.doc(&part).unwrap().root).unwrap();
    let sp = tree.els_mut().find(|e| e.local() == "sp").unwrap();
    sp.child_mut("txBody")
        .unwrap()
        .children
        .retain(|n| !matches!(n, Node::El(e) if e.local() == "p"));
    d.touch(&part);
    let hollow = d.save().unwrap();
    let done = crate::pptx::para_edit::edit_paragraph_text(&hollow, 1, made.shape_id, 0, "Có chữ")
        .unwrap();
    assert!(verify_pptx_edit(&hollow, &done.bytes, &done.scope).ok);
    assert_eq!(
        paragraph_text(&done.bytes, 1, made.shape_id, 0).unwrap(),
        "Có chữ"
    );
}
