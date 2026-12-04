//! Undo of an agent's write to a Word document: changed, added and removed blocks, tables,
//! blocks that moved since, superseded places and the verification gate.

use super::*;
use crate::docx::test_support::mini;
use crate::gate_docx::verify_docx_edit;

fn p(text: &str) -> String {
    format!(r#"<w:p><w:r><w:rPr><w:b/></w:rPr><w:t xml:space="preserve">{text}</w:t></w:r></w:p>"#)
}

const TABLE: &str = r#"<w:tbl><w:tblPr/><w:tblGrid><w:gridCol w:w="2000"/></w:tblGrid><w:tr><w:tc><w:p><w:r><w:t>cell</w:t></w:r></w:p></w:tc></w:tr></w:tbl>"#;

fn doc(texts: &[&str]) -> Vec<u8> {
    mini(&texts.iter().map(|t| p(t)).collect::<String>())
}

fn texts(bytes: &[u8]) -> Vec<String> {
    body_blocks(bytes)
        .unwrap()
        .into_iter()
        .map(|b| b.text)
        .collect()
}

/// Undoes every place of `pre` → `post` in `current` and checks the gate against `current`.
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
    let gate = verify_docx_edit(current, &u.edited.bytes, &u.edited.scope, None);
    assert!(gate.ok, "gate rejected: {:?}", gate.problems);
    u
}

#[test]
fn a_changed_block_goes_back_to_the_old_block() {
    let (pre, post) = (doc(&["a", "b", "c"]), doc(&["a", "B", "c"]));
    let u = undo_all(&post, &pre, &post);
    assert_eq!(texts(&u.edited.bytes), ["a", "b", "c"]);
    assert_eq!(u.undone.len(), 1);
    assert!(u.superseded.is_empty());
    // the whole old block comes back: its run properties too
    assert_eq!(
        super::super::test_support::part_text(&u.edited.bytes, "word/document.xml")
            .matches("<w:b/>")
            .count(),
        3
    );
}

#[test]
fn an_added_block_is_removed() {
    let (pre, post) = (doc(&["a", "c"]), doc(&["a", "b", "c"]));
    let u = undo_all(&post, &pre, &post);
    assert_eq!(texts(&u.edited.bytes), ["a", "c"]);
    assert_eq!((u.edited.blocks_before, u.edited.blocks_after), (3, 2));
}

#[test]
fn a_removed_block_is_inserted_after_the_block_before_it() {
    let (pre, post) = (doc(&["a", "b", "c"]), doc(&["a", "c"]));
    let u = undo_all(&post, &pre, &post);
    assert_eq!(texts(&u.edited.bytes), ["a", "b", "c"]);
    let first = undo_all(&doc(&["b2"]), &doc(&["x", "b2"]), &doc(&["b2"]));
    assert_eq!(
        texts(&first.edited.bytes),
        ["x", "b2"],
        "a block removed at the start goes back to the start"
    );
}

#[test]
fn several_removed_blocks_go_back_in_their_old_order() {
    let (pre, post) = (doc(&["a", "b", "c", "d"]), doc(&["a", "d"]));
    let u = undo_all(&post, &pre, &post);
    assert_eq!(texts(&u.edited.bytes), ["a", "b", "c", "d"]);
    assert_eq!(u.undone.len(), 2);
}

#[test]
fn a_table_is_restored_and_removed_as_one_block() {
    let with = mini(&format!("{}{TABLE}{}", p("a"), p("c")));
    let without = doc(&["a", "c"]);
    let back = undo_all(&without, &with, &without);
    assert_eq!(
        body_blocks(&back.edited.bytes).unwrap()[1].kind,
        BlockKind::Table
    );
    let gone = undo_all(&with, &without, &with);
    assert_eq!(texts(&gone.edited.bytes), ["a", "c"]);
}

#[test]
fn a_block_is_found_by_text_when_blocks_moved_since() {
    let (pre, post) = (doc(&["a", "b", "c"]), doc(&["a", "B", "c"]));
    // the owner added two blocks in front since: B is at index 3 now, not 1
    let current = doc(&["x", "y", "a", "B", "c"]);
    let u = undo_all(&current, &pre, &post);
    assert_eq!(texts(&u.edited.bytes), ["x", "y", "a", "b", "c"]);
}

#[test]
fn an_edited_block_is_superseded_and_left_alone() {
    let (pre, post) = (doc(&["a", "b", "c"]), doc(&["a", "B", "c"]));
    let current = doc(&["a", "owner wrote this", "c"]);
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
    assert_eq!(texts(&u.edited.bytes), ["a", "owner wrote this", "c"]);
}

#[test]
fn a_removed_block_that_is_back_already_is_superseded() {
    let (pre, post) = (doc(&["a", "b", "c"]), doc(&["a", "c"]));
    let u = undo(
        &pre,
        &[Job {
            pre: &pre,
            post: &post,
            keys: None,
        }],
    )
    .unwrap();
    assert!(u.undone.is_empty() && u.superseded.len() == 1);
}

#[test]
fn only_the_wanted_places_are_undone_and_keys_are_stable() {
    let (pre, post) = (doc(&["a", "b", "c"]), doc(&["A", "b", "C"]));
    let places = plan_bytes(&pre, &post).unwrap();
    assert_eq!(places.len(), 2);
    assert_eq!(
        places,
        plan_bytes(&pre, &post).unwrap(),
        "the same write gives the same keys"
    );
    assert_ne!(places[0].key, places[1].key);
    let keys = vec![places[1].key.clone()];
    let u = undo(
        &post,
        &[Job {
            pre: &pre,
            post: &post,
            keys: Some(&keys),
        }],
    )
    .unwrap();
    assert_eq!(texts(&u.edited.bytes), ["A", "b", "c"]);
    assert_eq!(u.undone, vec![(0, places[1].key.clone())]);
}

#[test]
fn two_writes_are_undone_newest_first_in_one_session() {
    let (v0, v1, v2) = (doc(&["a", "b"]), doc(&["a", "B"]), doc(&["a", "B", "tail"]));
    let jobs = [
        Job {
            pre: &v1,
            post: &v2,
            keys: None,
        },
        Job {
            pre: &v0,
            post: &v1,
            keys: None,
        },
    ];
    let u = undo(&v2, &jobs).unwrap();
    assert_eq!(texts(&u.edited.bytes), ["a", "b"]);
    assert_eq!(u.undone.len(), 2);
    let gate = verify_docx_edit(&v2, &u.edited.bytes, &u.edited.scope, None);
    assert!(gate.ok, "{:?}", gate.problems);
}

#[test]
fn an_empty_added_paragraph_is_told_from_an_empty_removed_one() {
    let (pre, post) = (doc(&["a", "c"]), doc(&["a", "", "c"]));
    let places = plan_bytes(&pre, &post).unwrap();
    assert_eq!((places.len(), places[0].change.op), (1, BlockOp::Added));
    let u = undo_all(&post, &pre, &post);
    assert_eq!(texts(&u.edited.bytes), ["a", "c"]);
}
