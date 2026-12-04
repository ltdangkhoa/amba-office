//! Layout change tests (P3c): placeholder content follows the new layout, content without a
//! counterpart keeps its place, the gate passes, only that slide's parts change.
use serde_json::json;

use super::test_support::*;
use crate::pptx::Deck;

fn change(input: &[u8], slide: usize, layout: &str) -> crate::edit_pptx::DeckEdited {
    run(
        input,
        json!([{ "op": "change_layout", "slide": slide, "layout": layout }]),
    )
}

#[test]
fn layout_list_follows_the_master_order() {
    let mut d = Deck::open(fixture("deck_filled.pptx")).unwrap();
    let names: Vec<String> = d.layouts().unwrap().into_iter().map(|l| l.name).collect();
    assert_eq!(
        names[..3],
        ["Title Slide", "Title and Content", "Section Header"]
    );
    assert_eq!(names.len(), 11);
}

#[test]
fn content_without_a_counterpart_keeps_its_text_and_place() {
    let input = fixture("deck_filled.pptx");
    let before = inspect(&input)["slides"][1]["shapes"][1].clone();
    let e = change(&input, 2, "Title Only");
    let m = inspect(&e.bytes);
    let s = &m["slides"][1];
    assert_eq!(s["layout"], "Title Only");
    assert_eq!(
        s["shapes"][0]["id"],
        inspect(&input)["slides"][1]["shapes"][0]["id"]
    );
    let body = &s["shapes"][1];
    assert_eq!(body["text"], before["text"], "text kept");
    let xml = part_text(&e.bytes, "ppt/slides/slide2.xml");
    assert!(xml.contains("<a:xfrm>"), "explicit frame written: {xml}");
    // Only the edited slide's parts changed.
    for p in changed(&input, &e.bytes) {
        assert!(
            p == "ppt/slides/slide2.xml" || p == "ppt/slides/_rels/slide2.xml.rels",
            "unexpected change {p}"
        );
    }
}

#[test]
fn placeholders_map_by_type_and_new_ones_appear_empty() {
    let input = fixture("deck_filled.pptx");
    let e = change(&input, 2, "Two Content");
    let s = &inspect(&e.bytes)["slides"][1];
    assert_eq!(s["layout"], "Two Content");
    let shapes = s["shapes"].as_array().unwrap();
    assert_eq!(
        shapes.len(),
        3,
        "title, body (kept) and the empty second content: {shapes:?}"
    );
    assert_eq!(
        shapes[1]["text"],
        inspect(&input)["slides"][1]["shapes"][1]["text"]
    );
    assert_eq!(shapes[1]["placeholder"]["idx"], 1);
    assert_eq!(shapes[2]["placeholder"]["idx"], 2);
}

#[test]
fn a_title_only_slide_gains_the_empty_body_and_a_second_change_round_trips() {
    let input = fixture("deck_filled.pptx");
    let e = change(&input, 4, "Title and Content");
    let s = &inspect(&e.bytes)["slides"][3];
    assert_eq!(s["layout"], "Title and Content");
    assert_eq!(
        s["shapes"].as_array().unwrap().len(),
        3,
        "chart kept, empty body added"
    );
    let back = change(&e.bytes, 4, "Title Only");
    assert_eq!(inspect(&back.bytes)["slides"][3]["layout"], "Title Only");
}

#[test]
fn the_same_layout_is_refused() {
    let input = fixture("deck_filled.pptx");
    let ops = json!([{ "op": "change_layout", "slide": 2, "layout": 2 }]);
    let err = try_run_with(&input, ops, &[]).err().expect("refused");
    assert!(err.contains("already uses"), "{err}");
}
