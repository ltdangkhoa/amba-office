//! Speaker notes added to `.ppt` slides that have none (BIN27), with a notes master when the
//! deck has none, and the binary gate's check of the new links.

use serde_json::json;

use super::persist::{rt, Persist};
use super::test_writer::{sample, sample_without_notes};
use super::tests_save::{run, slides, texts};
use super::twin::Slide;
use crate::edit_pptx::edit_with;
use crate::pptx::apply::Inputs;
use crate::pptx::ops::parse_ops;

fn notes_text(s: &Slide) -> Vec<String> {
    texts(&Slide {
        shapes: s.notes.clone().unwrap_or_default(),
        ..Slide::default()
    })
    .into_iter()
    .filter(|t| !t.is_empty())
    .collect()
}

fn streams(ppt: &[u8]) -> (Vec<u8>, Vec<u8>) {
    let file = crate::cfb::Compound::open(ppt, &crate::cfb::Limits::default()).unwrap();
    (
        file.stream("PowerPoint Document").unwrap(),
        file.stream("Current User").unwrap(),
    )
}

/// `DocumentAtom.notesMasterPersistIdRef` and the number of notes list entries.
fn notes_structure(ppt: &[u8]) -> (u32, usize) {
    let (s, u) = streams(ppt);
    let p = Persist::read(&s, &u).unwrap();
    let doc = p.object(p.document, &Default::default()).unwrap();
    let master = crate::odraw::u32_at(doc.child(rt::DOCUMENT_ATOM).unwrap().body(), 24);
    let notes = doc
        .children_of(rt::SLIDE_LIST_WITH_TEXT)
        .filter(|l| l.instance == 2)
        .map(|l| l.children_of(rt::SLIDE_PERSIST_ATOM).count())
        .sum();
    (master, notes)
}

#[test]
fn notes_are_added_to_a_slide_that_has_none() {
    let input = sample(false);
    assert_eq!(notes_structure(&input), (0, 2));
    let e = run(
        &input,
        json!([{ "op": "set_notes", "slide": 3, "text": "Ghi chú mới" }]),
    )
    .unwrap();
    let s = slides(&e.bytes);
    assert_eq!(notes_text(&s[2]), vec!["Ghi chú mới".to_string()]);
    assert_eq!(notes_text(&s[0]), vec!["Ghi chú slide một".to_string()]);
    let (master, notes) = notes_structure(&e.bytes);
    assert!(master != 0, "a notes master was written");
    assert_eq!(notes, 3);
}

#[test]
fn the_first_note_of_a_deck_without_notes_gets_a_notes_master() {
    let input = sample_without_notes();
    assert_eq!(notes_structure(&input), (0, 0));
    assert!(slides(&input).iter().all(|s| s.notes.is_none()));
    let e = run(
        &input,
        json!([{ "op": "set_notes", "slide": 2, "text": "Ghi chú đầu tiên\nDòng hai" }]),
    )
    .unwrap();
    let s = slides(&e.bytes);
    assert_eq!(
        notes_text(&s[1]),
        vec!["Ghi chú đầu tiên\nDòng hai".to_string()]
    );
    assert!(s[0].notes.is_none() && s[2].notes.is_none());
    let (master, notes) = notes_structure(&e.bytes);
    assert!(master != 0);
    assert_eq!(notes, 1);
    // The saved deck edits again: the note retyped, and a note on a new slide.
    let again = run(
        &e.bytes,
        json!([
            { "op": "set_notes", "slide": 2, "text": "Đã sửa" },
            { "op": "add_slide", "layout": 1, "position": 4 },
            { "op": "set_notes", "slide": 4, "text": "Slide mới" }
        ]),
    )
    .unwrap();
    let s = slides(&again.bytes);
    assert_eq!(notes_text(&s[1]), vec!["Đã sửa".to_string()]);
    assert_eq!(notes_text(&s[3]), vec!["Slide mới".to_string()]);
    assert_eq!(notes_structure(&again.bytes), (master, 2));
}

#[test]
fn a_letter_typed_into_notes_keeps_their_formats() {
    let runs = json!([{ "runs": ["Nói ", { "text": "chậm", "bold": true }, " ở đây"] }]);
    let formatted = run(
        &sample(false),
        json!([{ "op": "set_notes", "slide": 1, "text": runs }]),
    )
    .unwrap();
    let typed = run(
        &formatted.bytes,
        json!([{ "op": "set_notes", "slide": 1, "text": "Nói chậm ở đây nhé" }]),
    )
    .unwrap();
    let s = slides(&typed.bytes);
    assert_eq!(notes_text(&s[0]), vec!["Nói chậm ở đây nhé".to_string()]);
    let bold: String = s[0]
        .notes
        .iter()
        .flatten()
        .filter_map(|shape| shape.text.as_ref())
        .flatten()
        .flat_map(|p| &p.runs)
        .filter(|r| r.bold == Some(true))
        .map(|r| r.text.as_str())
        .collect();
    assert_eq!(bold, "chậm");
}

#[test]
fn the_binary_gate_rejects_a_new_note_not_linked_to_its_slide() {
    let input = sample_without_notes();
    let base = super::convert(&input).unwrap();
    let ops = parse_ops(&json!([{ "op": "set_notes", "slide": 1, "text": "x" }])).unwrap();
    let edited = edit_with(&base.pptx, &ops, &Inputs::default(), false, |_| Ok(())).unwrap();
    let saved = super::save_with_base(&input, &base, &edited.bytes).unwrap();
    let ok = super::verify_save(&input, &base, &edited.bytes, &saved.bytes, &edited.scope);
    assert!(ok.ok, "{:?}", ok.problems);
    // Point the new notes page (the highest persist id) at a slide id that does not exist.
    let (mut s, u) = streams(&saved.bytes);
    let at = {
        let p = Persist::read(&s, &u).unwrap();
        let id = *p.offsets.keys().max().unwrap();
        let notes = p.object(id, &Default::default()).unwrap();
        assert_eq!(notes.rec_type, rt::NOTES);
        notes.child(rt::NOTES_ATOM).unwrap().offset + 8
    };
    s[at..at + 4].copy_from_slice(&0x7777u32.to_le_bytes());
    let file = crate::cfb::Compound::open(&saved.bytes, &crate::cfb::Limits::default()).unwrap();
    let mut w = crate::cfb::Writer::copy_of(&file).unwrap();
    w.replace("PowerPoint Document", s);
    let tampered = w.finish().unwrap();
    let r = super::verify_save(&input, &base, &edited.bytes, &tampered, &edited.scope);
    assert!(
        r.problems
            .iter()
            .any(|p| p.contains("not linked to its slide")),
        "{:?}",
        r.problems
    );
}
