//! Undo of an agent's write to a deck: shape text, added and removed shapes, slides that are
//! not undoable, superseded places and the verification gate.

use serde_json::json;

use super::*;
use crate::gate_pptx::verify_pptx_edit;
use crate::pptx::motion_deck::{motion_deck, NEXT};
use crate::pptx::step_diff::deck_texts;
use crate::pptx::test_support::{fixture, part_text, run};

fn undo_all(current: &[u8], pre: &[u8], post: &[u8]) -> Undone {
    let u = undo(
        current,
        &[Job {
            pre,
            post,
            keys: None,
        }],
    )
    .unwrap();
    let gate = verify_pptx_edit(current, &u.bytes, &u.scope);
    assert!(gate.ok, "gate rejected: {:?}", gate.problems);
    u
}

fn title_op(text: &str) -> serde_json::Value {
    json!([{ "op": "set_text", "slide": 2, "placeholder": "title", "text": text }])
}

#[test]
fn a_changed_shape_gets_its_old_text_back() {
    let pre = fixture("deck_filled.pptx");
    let post = run(&pre, title_op("Key highlights")).bytes;
    let u = undo_all(&post, &pre, &post);
    assert_eq!(u.undone.len(), 1);
    assert!(u.superseded.is_empty());
    assert_eq!(deck_texts(&u.bytes).unwrap(), deck_texts(&pre).unwrap());
    assert!(
        pptx_step_diff(&pre, &u.bytes).unwrap().is_empty(),
        "nothing differs from the old deck"
    );
}

/// Its link has an action and no target, so there is no relationship to bring back.
#[test]
fn a_button_that_leads_to_the_next_slide_is_put_back() {
    let d = motion_deck(true);
    let id = d.button.unwrap();
    for op in [
        json!([{ "op": "set_text", "slide": 1, "shape_id": id, "text": "Sang trang" }]),
        json!([{ "op": "delete_shape", "slide": 1, "shape_id": id }]),
    ] {
        let post = run(&d.bytes, op).bytes;
        let u = undo_all(&post, &d.bytes, &post);
        assert_eq!(u.undone.len(), 1);
        assert_eq!(deck_texts(&u.bytes).unwrap(), deck_texts(&d.bytes).unwrap());
        assert!(part_text(&u.bytes, &d.slides[0]).contains(NEXT));
    }
}

#[test]
fn the_animations_come_back_with_the_shape_and_with_the_text() {
    let d = motion_deck(false);
    for (op, what) in [
        (
            json!({ "op": "delete_shape", "slide": 1, "shape_id": d.body }),
            "the shape",
        ),
        (
            json!({ "op": "set_text", "slide": 1, "shape_id": d.body, "text": "Khác" }),
            "the text",
        ),
    ] {
        let post = run(&d.bytes, json!([op])).bytes;
        let part = &d.slides[0];
        assert!(!part_text(&post, part).contains("p:pRg"), "{what}");
        let u = undo_all(&post, &d.bytes, &post);
        let timing = |bytes: &[u8]| {
            let xml = part_text(bytes, part);
            xml[xml.find("<p:timing>").unwrap()..].to_string()
        };
        assert_eq!(timing(&u.bytes), timing(&d.bytes), "{what}");
        assert_eq!(u.applied.len(), 1, "{:?}", u.applied);
    }
}

/// Something else went since: the shape gets its own animation back, not that one's.
#[test]
fn the_animations_of_a_shape_that_went_since_stay_away() {
    let d = motion_deck(false);
    let delete = |id: u32| json!([{ "op": "delete_shape", "slide": 1, "shape_id": id }]);
    let post = run(&d.bytes, delete(d.body)).bytes;
    let current = run(&post, delete(d.picture)).bytes;
    let u = undo_all(&current, &d.bytes, &post);
    let xml = part_text(&u.bytes, &d.slides[0]);
    assert!(xml.contains("<p:pRg st=\"2\" end=\"2\"/>"));
    assert!(!xml.contains(&format!("spid=\"{}\"", d.picture)));
    assert_eq!(u.applied.len(), 1, "{:?}", u.applied);
}

#[test]
fn animations_that_cannot_come_back_are_named() {
    let d = motion_deck(false);
    let delete = json!([{ "op": "delete_shape", "slide": 1, "shape_id": d.body }]);
    let post = run(&d.bytes, delete).bytes;
    // Someone changed the animations since.
    let mut deck = Deck::open(post.clone()).unwrap();
    let root = &mut deck.doc(&d.slides[0]).unwrap().root;
    root.walk_mut(&mut |e| {
        if e.local() == "cMediaNode" {
            e.set("vol", "50000");
        }
    });
    deck.touch(&d.slides[0]);
    let u = undo_all(&deck.save().unwrap(), &d.bytes, &post);
    assert_eq!(u.undone.len(), 1);
    let line = format!("the animation of shape {} did not come back", d.body);
    assert_eq!(u.applied[1..], [line]);
}

#[test]
fn a_shape_edited_since_is_superseded_and_left_alone() {
    let pre = fixture("deck_filled.pptx");
    let post = run(&pre, title_op("Key highlights")).bytes;
    let current = run(&post, title_op("Owner wrote this")).bytes;
    let u = undo(
        &current,
        &[Job {
            pre: &pre,
            post: &post,
            keys: None,
        }],
    )
    .unwrap();
    assert!(u.undone.is_empty());
    assert_eq!(u.superseded.len(), 1);
    assert_eq!(deck_texts(&u.bytes).unwrap(), deck_texts(&current).unwrap());
}

#[test]
fn a_slide_moved_since_does_not_matter() {
    let pre = fixture("deck_filled.pptx");
    let post = run(&pre, title_op("Key highlights")).bytes;
    let current = run(&post, json!([{ "op": "move_slide", "slide": 2, "to": 1 }])).bytes;
    let u = undo_all(&current, &pre, &post);
    assert_eq!(u.undone.len(), 1, "slides are found by id");
}

#[test]
fn an_added_shape_is_removed() {
    let pre = fixture("deck_filled.pptx");
    let post = run(
        &pre,
        json!([{ "op": "add_table", "slide": 2, "rows": [["Q", "Amount"], ["Q1", 10]] }]),
    )
    .bytes;
    let places = pptx_step_diff(&pre, &post).unwrap();
    assert!(
        places.iter().any(|c| c.op == ShapeOp::Added && c.undoable),
        "{places:?}"
    );
    let u = undo_all(&post, &pre, &post);
    assert!(pptx_step_diff(&pre, &u.bytes).unwrap().is_empty());
}

#[test]
fn a_removed_shape_is_inserted_again_at_its_place() {
    let pre = fixture("deck_filled.pptx");
    let post = run(
        &pre,
        json!([{ "op": "delete_shape", "slide": 2, "placeholder": "title" }]),
    )
    .bytes;
    let places = pptx_step_diff(&pre, &post).unwrap();
    assert!(
        places
            .iter()
            .any(|c| c.op == ShapeOp::Removed && c.undoable),
        "{places:?}"
    );
    let u = undo_all(&post, &pre, &post);
    assert_eq!(u.undone.len(), 1);
    assert_eq!(deck_texts(&u.bytes).unwrap(), deck_texts(&pre).unwrap());
    // and a second undo finds it back already
    let again = undo(
        &u.bytes,
        &[Job {
            pre: &pre,
            post: &post,
            keys: None,
        }],
    )
    .unwrap();
    assert!(again.undone.is_empty() && again.superseded.len() == 1);
}

#[test]
fn a_removed_slide_and_the_shapes_of_an_added_one_are_not_undoable() {
    let pre = fixture("deck_filled.pptx");
    let added = run(
        &pre,
        json!([{ "op": "add_slide", "layout": 2, "title": "Brand new slide" }]),
    )
    .bytes;
    let on_new: Vec<_> = pptx_step_diff(&pre, &added).unwrap();
    assert!(
        !on_new.is_empty() && on_new.iter().all(|c| !c.undoable),
        "{on_new:?}"
    );
    let gone = pptx_step_diff(&added, &pre).unwrap();
    assert!(
        gone.iter()
            .any(|c| c.op == ShapeOp::SlideRemoved && !c.undoable),
        "{gone:?}"
    );
    let u = undo(
        &added,
        &[Job {
            pre: &pre,
            post: &added,
            keys: None,
        }],
    )
    .unwrap();
    assert!(
        u.undone.is_empty() && u.superseded.is_empty(),
        "left alone, not counted"
    );
}

#[test]
fn only_the_wanted_places_are_undone_and_keys_are_stable() {
    let pre = fixture("deck_filled.pptx");
    let post = run(
        &pre,
        json!([
            { "op": "set_text", "slide": 2, "placeholder": "title", "text": "Key highlights" },
            { "op": "set_text", "slide": 1, "placeholder": "title", "text": "New cover" }
        ]),
    )
    .bytes;
    let changes = pptx_step_diff(&pre, &post).unwrap();
    assert_eq!(changes.len(), 2, "{changes:?}");
    let keys: Vec<String> = changes.iter().map(key_of).collect();
    assert_ne!(keys[0], keys[1]);
    let want = vec![keys[1].clone()];
    let u = undo(
        &post,
        &[Job {
            pre: &pre,
            post: &post,
            keys: Some(&want),
        }],
    )
    .unwrap();
    assert_eq!(u.undone, vec![(0, keys[1].clone())]);
    let left = pptx_step_diff(&pre, &u.bytes).unwrap();
    assert_eq!(left.len(), 1);
    assert_eq!(
        key_of(&left[0]),
        keys[0],
        "the other place is still the agent's"
    );
}

#[test]
fn holds_reads_the_deck_texts() {
    let pre = fixture("deck_filled.pptx");
    let post = run(&pre, title_op("Key highlights")).bytes;
    let c = &pptx_step_diff(&pre, &post).unwrap()[0];
    assert!(holds(&deck_texts(&post).unwrap(), c));
    assert!(!holds(&deck_texts(&pre).unwrap(), c));
}
