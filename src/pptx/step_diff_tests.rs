//! Step diff of slide decks: changed shape text per slide, added and removed slides.

use serde_json::json;

use super::*;
use crate::pptx::test_support::{fixture, run};

fn row(c: &ShapeChange) -> (u32, &str, &str) {
    (c.slide, c.old.as_str(), c.new.as_str())
}

#[test]
fn an_unchanged_deck_has_no_changes() {
    let d = fixture("deck_filled.pptx");
    assert!(pptx_step_diff(&d, &d).unwrap().is_empty());
}

#[test]
fn a_changed_title_is_old_to_new_on_its_slide_and_shape() {
    let before = fixture("deck_filled.pptx");
    let after = run(
        &before,
        json!([{ "op": "set_text", "slide": 2, "placeholder": "title", "text": "Key highlights" }]),
    )
    .bytes;
    let c = pptx_step_diff(&before, &after).unwrap();
    assert_eq!(c.len(), 1, "{c:?}");
    assert_eq!((c[0].slide, c[0].new.as_str()), (2, "Key highlights"));
    assert!(c[0].shape_id.is_some() && !c[0].old.is_empty() && c[0].old != c[0].new);
}

#[test]
fn an_added_slide_lists_its_text_as_new_and_a_removed_one_as_gone() {
    let before = fixture("deck_filled.pptx");
    let added = run(
        &before,
        json!([{ "op": "add_slide", "layout": 2, "title": "Brand new slide" }]),
    )
    .bytes;
    let c = pptx_step_diff(&before, &added).unwrap();
    assert!(
        c.iter()
            .any(|x| x.new.contains("Brand new slide") && x.old.is_empty()),
        "{c:?}"
    );
    let back = pptx_step_diff(&added, &before).unwrap();
    assert!(
        back.iter()
            .any(|x| x.shape_id.is_none() && x.new.is_empty() && x.old.contains("Brand new slide")),
        "{back:?}"
    );
    assert!(back.iter().all(|x| row(x).0 >= 1));
}
