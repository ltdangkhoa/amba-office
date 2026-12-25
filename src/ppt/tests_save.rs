//! `.ppt` save-back (BIN7): edits on the twin written back into the binary, the compaction,
//! the refusals and the binary gate.

use serde_json::json;

use super::test_writer::{sample, sample_with_title_master};
use super::twin::{self, Slide};
use crate::edit_pptx::{edit_ppt_with, edit_with, EditedPpt};
use crate::pptx::apply::Inputs;
use crate::pptx::ops::parse_ops;

pub(super) fn run(input: &[u8], ops: serde_json::Value) -> Result<EditedPpt, super::SaveError> {
    edit_ppt_with(
        input,
        |twin| {
            let ops = parse_ops(&ops)?;
            let e = edit_with(twin, &ops, &Inputs::default(), false, |_| Ok(()))?;
            Ok((e.bytes, e.scope))
        },
        |_| {},
    )
}

pub(super) fn slides(ppt: &[u8]) -> Vec<Slide> {
    twin::read(&super::convert(ppt).unwrap().pptx).unwrap()
}

pub(super) fn texts(s: &Slide) -> Vec<String> {
    s.shapes
        .iter()
        .filter_map(|x| x.text.as_ref())
        .map(|t| t.iter().map(|p| p.text()).collect::<Vec<_>>().join("\n"))
        .collect()
}

#[test]
fn a_no_op_save_compacts_and_keeps_every_slide() {
    let input = sample(true);
    let out = run(
        &input,
        json!([{ "op": "set_text", "slide": 3, "shape_id": 9999, "text": "x" }]),
    );
    assert!(out.is_err(), "unknown shape is an op error");
    let base = super::convert(&input).unwrap();
    let saved = super::save_with_base(&input, &base, &base.pptx).unwrap();
    assert!(saved.report.garbage_dropped > 0, "{:?}", saved.report);
    assert_eq!(slides(&saved.bytes), slides(&input));
    let again = super::save(&saved.bytes, &super::convert(&saved.bytes).unwrap().pptx).unwrap();
    assert_eq!(again.bytes.len(), saved.bytes.len());
}

#[test]
fn title_text_and_bold_are_written_back() {
    let input = sample(false);
    let e = run(
        &input,
        json!([{ "op": "set_text", "slide": 1, "placeholder": "title",
                 "paragraphs": [{ "runs": [{ "text": "Doanh thu năm", "bold": true }] }] }]),
    )
    .unwrap();
    assert_eq!(&e.bytes[..4], &[0xD0, 0xCF, 0x11, 0xE0]);
    let s = slides(&e.bytes);
    let title = s[0]
        .shapes
        .iter()
        .find(|x| x.ph.as_ref().is_some_and(|p| p.0.contains("itle")))
        .unwrap();
    let p = &title.text.as_ref().unwrap()[0];
    assert_eq!(p.text(), "Doanh thu năm");
    assert!(p.runs.iter().all(|r| r.bold == Some(true)));
    assert_eq!(texts(&s[2]), texts(&slides(&input)[2]));
}

#[test]
fn a_shape_moves_resizes_and_rotates() {
    let input = sample(false);
    let e = run(
        &input,
        json!([{ "op": "set_shape_xfrm", "slide": 2, "shape_id": 2,
                 "x": 1_587_500, "y": 793_750, "cx": 3_175_000, "cy": 1_587_500, "rot": 5_400_000 }]),
    )
    .unwrap();
    assert_eq!(e.report.shapes_moved, 1);
    let s = slides(&e.bytes);
    let sh = s[1].shapes.iter().find(|x| x.id == 2).unwrap();
    assert_eq!(sh.rect, Some([1_587_500, 793_750, 3_175_000, 1_587_500]));
    assert_eq!(sh.rot, 5_400_000);
}

#[test]
fn slides_are_added_reordered_and_deleted() {
    let input = sample(false);
    let before = slides(&input);
    let e = run(
        &input,
        json!([
            { "op": "add_slide", "layout": 1, "position": 2 },
            { "op": "move_slide", "slide": 4, "to": 1 },
            { "op": "delete_slide", "slide": 4 }
        ]),
    )
    .unwrap();
    assert_eq!((e.report.slides_added, e.report.slides_deleted), (1, 1));
    let s = slides(&e.bytes);
    assert_eq!(s.len(), 3);
    assert_eq!(texts(&s[0]), texts(&before[2]));
    assert_eq!(texts(&s[1]), texts(&before[0]));
    assert!(
        texts(&s[2]).iter().all(|t| t.is_empty()),
        "{:?}",
        texts(&s[2])
    );
}

#[test]
fn notes_text_is_written_back() {
    let input = sample(false);
    let e = run(
        &input,
        json!([{ "op": "set_notes", "slide": 1, "text": "Ghi chú đã sửa" }]),
    )
    .unwrap();
    let s = slides(&e.bytes);
    let notes = s[0].notes.as_ref().unwrap();
    assert!(texts(&Slide {
        shapes: notes.clone(),
        ..Slide::default()
    })
    .contains(&"Ghi chú đã sửa".to_string()));
}

#[test]
fn unsupported_edits_are_refused_with_a_code() {
    let input = sample(false);
    let e = run(
        &input,
        json!([{ "op": "delete_shape", "slide": 2, "shape_id": 2 }]),
    );
    assert_eq!(e.err().map(|x| x.code), Some("ppt_shape_unsupported"));
}

#[test]
fn the_binary_gate_rejects_a_tampered_save() {
    let input = sample(false);
    let e = edit_ppt_with(
        &input,
        |twin| {
            let ops = parse_ops(&json!([{ "op": "set_notes", "slide": 1, "text": "x" }]))?;
            let e = edit_with(twin, &ops, &Inputs::default(), false, |_| Ok(()))?;
            Ok((e.bytes, e.scope))
        },
        // Swap the saved file for the original: the notes edit is then missing.
        |b| *b = input.clone(),
    );
    assert_eq!(e.err().map(|x| x.code), Some("gate_bin_rejected"));
}

/// Writes an edited and saved `.ppt` for the x2t cross-check
/// (`PPT_SAMPLE_DIR=... cargo test -p amba-office ppt::tests_save::write_edited -- --ignored`).
#[test]
#[ignore]
fn write_edited() {
    let dir = std::path::PathBuf::from(std::env::var("PPT_SAMPLE_DIR").expect("PPT_SAMPLE_DIR"));
    let e = run(
        &sample(true),
        json!([
            { "op": "set_text", "slide": 1, "placeholder": "title",
              "paragraphs": [{ "runs": [{ "text": "Doanh thu năm", "bold": true }] }] },
            { "op": "set_shape_xfrm", "slide": 2, "shape_id": 2, "x": 1_587_500, "y": 793_750 },
            { "op": "set_notes", "slide": 1, "text": "Ghi chú đã sửa" },
            { "op": "add_slide", "layout": 1, "position": 3 },
            { "op": "move_slide", "slide": 2, "to": 1 }
        ]),
    )
    .unwrap();
    std::fs::write(dir.join("edited.ppt"), e.bytes).unwrap();
}

#[test]
fn formatting_one_run_leaves_the_bold_state_of_the_others() {
    let input = sample(false);
    let bold = |ppt: &[u8]| -> Vec<Vec<Option<bool>>> {
        slides(ppt)[0]
            .shapes
            .iter()
            .filter_map(|x| x.text.as_ref())
            .map(|t| {
                t.iter()
                    .flat_map(|p| p.runs.iter().map(|r| r.bold))
                    .collect()
            })
            .collect()
    };
    let before = bold(&input);
    let title_was = before[0].clone();
    assert!(
        before.iter().skip(1).flatten().any(|b| *b == Some(true)),
        "mixed fixture"
    );
    // The title starts bold; setting it plain must not touch the other shapes' runs.
    let e = run(
        &input,
        json!([{ "op": "set_text", "slide": 1, "placeholder": "title",
                 "paragraphs": [{ "runs": [{ "text": "Báo cáo quý", "bold": false }] }] }]),
    )
    .unwrap();
    let after = bold(&e.bytes);
    assert_ne!(after[0], title_was, "the title's bold state changed");
    assert_eq!(
        after[1..],
        before[1..],
        "the other runs keep their bold state"
    );
}

/// A title master is a second layout, so the layout of a slide can change. The save writes the
/// new layout or refuses the edit with a code of its own; it never leaves the change out.
#[test]
fn a_changed_layout_is_saved_or_refused_never_dropped() {
    let mut dropped = Vec::new();
    for placeholders in [false, true] {
        let input = sample_with_title_master(placeholders);
        let before = slides(&input);
        assert_eq!(before.len(), 3);
        for slide in 1..=3 {
            let what = format!("slide {slide}, title master with placeholders: {placeholders}");
            let ops = json!([{ "op": "change_layout", "slide": slide, "layout": 2 }]);
            let out = match run(&input, ops) {
                Ok(out) => out,
                Err(e) => {
                    // `ppt_edit_failed` would mean that the op itself did not run.
                    assert_ne!(e.code, "ppt_edit_failed", "{what}: {e}");
                    assert!(!e.reason.is_empty(), "{what}");
                    continue;
                }
            };
            let k = slide - 1;
            let want = twin::read(&out.twin).unwrap();
            assert_ne!(
                want[k].layout, before[k].layout,
                "{what}: no change in the edit"
            );
            let got = slides(&out.bytes);
            if (&got[k].layout, &got[k].shapes) != (&want[k].layout, &want[k].shapes) {
                dropped.push(what);
            }
        }
    }
    assert!(
        dropped.is_empty(),
        "saved without the new layout: {dropped:#?}"
    );
}

/// A picture over the bound of what is decoded is a box in the view. Its bytes stay in the file.
#[test]
fn a_picture_that_is_only_a_box_keeps_its_bytes() {
    let mut emf = crate::metafile::writer::chart_emf();
    emf.resize(5_000_000, 0);
    let input = super::test_writer::sample_with_metafile(true, &emf);
    let edited = run(
        &input,
        json!([{ "op": "set_text", "slide": 1, "placeholder": "title", "text": "Năm" }]),
    )
    .unwrap();
    let pictures = |ppt: &[u8]| {
        let file = crate::cfb::Compound::open(ppt, &Default::default()).unwrap();
        file.stream("Pictures").unwrap()
    };
    assert!(!pictures(&input).is_empty());
    assert_eq!(pictures(&edited.bytes), pictures(&input));
    assert_eq!(texts(&slides(&edited.bytes)[0])[0], "Năm");
}
