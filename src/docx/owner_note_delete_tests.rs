//! Deleting a note reference deletes its note (F-w-note-insert): Backspace on a label, a range
//! with text around a label, a cut label, a shared note kept, and the note's own mark refused.

use super::*;
use crate::docx::owner_note::insert_note;
use crate::docx::para_edit::edit_paragraph_text;
use crate::docx::target::{within, ParaScope};
use crate::docx::test_support::{mini, part_text};
use crate::gate_docx::verify_docx_edit;

const FOOT: &str = "word/footnotes.xml";

fn gated(input: &[u8], e: &DocEdited) {
    let g = verify_docx_edit(input, &e.bytes, &e.scope, None);
    assert!(g.ok, "gate: {:?}", g.problems);
}

/// "Alpha" + footnote 1 + " beta" + footnote 2 + " gamma" (viewer text "Alpha1 beta2 gamma").
fn two_notes() -> Vec<u8> {
    let input = mini(r#"<w:p><w:r><w:t xml:space="preserve">Alpha beta gamma</w:t></w:r></w:p>"#);
    let one = insert_note(&input, 0, "Alpha beta gamma", 5, "footnote").unwrap();
    let two = insert_note(&one.edited.bytes, 0, "Alpha1 beta gamma", 11, "footnote").unwrap();
    two.edited.bytes
}

#[test]
fn backspace_on_a_label_deletes_the_reference_and_its_note() {
    let input = two_notes();
    // The light edit refuses it as a note.
    assert!(matches!(
        edit_paragraph_text(&input, 0, "Alpha1 beta2 gamma", "Alpha beta2 gamma"),
        Err(ParaError::Refused(ParaRefusal::Note))
    ));
    let d = delete_note_refs(&input, 0, "Alpha1 beta2 gamma", "Alpha beta2 gamma").expect("delete");
    gated(&input, &d.edited);
    assert_eq!(d.notes, vec![("footnote".to_string(), "1".to_string())]);
    assert_eq!((d.caret, d.text.as_str()), (5, "Alpha beta2 gamma"));
    let out = &d.edited.bytes;
    let doc = part_text(out, "word/document.xml");
    assert!(
        !doc.contains(r#"w:footnoteReference w:id="1""#)
            && doc.contains(r#"w:footnoteReference w:id="2""#),
        "{doc}"
    );
    let notes = part_text(out, FOOT);
    assert!(
        !notes.contains(r#"<w:footnote w:id="1">"#) && notes.contains(r#"<w:footnote w:id="2">"#),
        "{notes}"
    );
    assert!(
        notes.contains(r#"w:id="-1""#),
        "the separators stay: {notes}"
    );
}

#[test]
fn a_range_over_text_and_a_label_deletes_both() {
    let input = two_notes();
    // " beta2" selected and deleted.
    let d = delete_note_refs(&input, 0, "Alpha1 beta2 gamma", "Alpha1 gamma").expect("delete");
    gated(&input, &d.edited);
    assert_eq!(d.notes, vec![("footnote".to_string(), "2".to_string())]);
    let doc = part_text(&d.edited.bytes, "word/document.xml");
    assert!(
        !doc.contains("beta") && doc.contains("gamma") && doc.contains(r#"w:id="1""#),
        "{doc}"
    );
}

#[test]
fn a_cut_label_takes_the_whole_label_and_a_shared_note_stays() {
    // A label "12" (the viewer may number it so): Backspace removes "2" only.
    let input = mini(r#"<w:p><w:r><w:t>Ab</w:t></w:r></w:p>"#);
    let one = insert_note(&input, 0, "Ab", 2, "footnote")
        .unwrap()
        .edited
        .bytes;
    let d = delete_note_refs(&one, 0, "Ab12", "Ab1").expect("cut label");
    gated(&one, &d.edited);
    assert_eq!(d.text, "Ab");
    // Two references to note 1: deleting one keeps the note.
    let doc = part_text(&one, "word/document.xml");
    let twice = doc.replace(
        "</w:p>",
        r#"<w:r><w:rPr><w:vertAlign w:val="superscript"/></w:rPr><w:footnoteReference w:id="1"/></w:r></w:p>"#,
    );
    let shared = rewrite_doc(&one, &twice);
    let d = delete_note_refs(&shared, 0, "Ab11", "Ab1").expect("shared");
    assert!(d.notes.is_empty());
    assert!(part_text(&d.edited.bytes, FOOT).contains(r#"<w:footnote w:id="1">"#));
}

#[test]
fn the_notes_own_mark_and_plain_text_are_not_taken() {
    let input = two_notes();
    // In the note, the mark stays refused.
    let r = within(
        &ParaScope::Note {
            part: FOOT.into(),
            id: "1".into(),
        },
        || delete_note_refs(&input, 0, "1 ", " "),
    );
    assert!(matches!(r, Err(ParaError::Refused(ParaRefusal::Note))));
    // A deletion without a reference, or an insertion, is not this edit.
    assert!(delete_note_refs(&input, 0, "Alpha1 beta2 gamma", "Alph1 beta2 gamma").is_err());
    assert!(delete_note_refs(&input, 0, "Alpha1 beta2 gamma", "Alpha1 beta2 gammas").is_err());
}

fn rewrite_doc(bytes: &[u8], doc: &str) -> Vec<u8> {
    use std::io::Write;
    let mut buf = std::io::Cursor::new(Vec::new());
    let mut z = zip::ZipWriter::new(&mut buf);
    for (n, c) in crate::docx::test_support::parts(bytes) {
        z.start_file(n.as_str(), zip::write::SimpleFileOptions::default())
            .unwrap();
        if n == "word/document.xml" {
            z.write_all(doc.as_bytes()).unwrap();
        } else {
            z.write_all(&c).unwrap();
        }
    }
    z.finish().unwrap();
    buf.into_inner()
}
