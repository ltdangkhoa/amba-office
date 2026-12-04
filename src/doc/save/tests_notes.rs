//! BIN16: footnotes and endnotes inserted, edited and deleted, saved back into the `.doc` and
//! checked by the binary gate.

use super::super::test_writer::{notes_doc, write};
use super::tests::{edit_body, edit_part, part};
use super::*;
use crate::docx::owner_note::insert_note;
use crate::edit_docx::edit_doc_with;

fn fixture() -> Vec<u8> {
    write(&notes_doc())
}

fn docx(doc: &[u8]) -> Vec<u8> {
    crate::doc::convert(doc).unwrap().docx
}

/// Inserts a `kind` note at the end of body paragraph `index` (reading `text`) through the
/// app's save path (docx gate, `.doc` writer, binary gate).
fn insert(doc: &[u8], index: u32, text: &str, kind: &str) -> Vec<u8> {
    let at = text.chars().count();
    edit_doc_with(
        doc,
        |twin: &[u8]| {
            insert_note(twin, index, text, at, kind)
                .map(|n| n.edited)
                .map_err(|e| format!("{e:?}"))
        },
        |_| {},
    )
    .unwrap_or_else(|e| panic!("{e}"))
    .bytes
}

/// Saves a raw edit of the twin through the gate.
fn raw(doc: &[u8], edited: Vec<u8>) -> Vec<u8> {
    let s = save(doc, &edited).unwrap_or_else(|e| panic!("{e}"));
    let g = gate::verify_save(doc, &edited, &s.bytes);
    assert!(g.ok, "{:?}", g.problems);
    s.bytes
}

/// The text of each note of `part`, in id order.
fn notes(doc: &[u8], name: &str) -> Vec<String> {
    let x = part(&docx(doc), name);
    let root = crate::ods::dom::parse(x.as_bytes()).unwrap();
    fn text(e: &crate::ods::dom::Element, s: &mut String) {
        for k in e.elements() {
            if k.name == "w:t" {
                s.push_str(&k.text());
            } else {
                text(k, s);
            }
        }
    }
    root.elements()
        .filter(|n| n.attr("w:type").is_none())
        .map(|n| {
            let mut s = String::new();
            text(n, &mut s);
            s
        })
        .collect()
}

fn ccp(doc: &[u8]) -> crate::doc::fib::StoryLengths {
    let f = crate::cfb::Compound::open(doc, &crate::cfb::Limits::default()).unwrap();
    crate::doc::fib::Fib::parse(&f.stream("WordDocument").unwrap())
        .unwrap()
        .ccp
}

#[test]
fn a_footnote_inserted_after_the_first_keeps_both() {
    let doc = fixture();
    let out = insert(&doc, 2, "Kết luận", "footnote");
    assert_eq!(notes(&out, "word/footnotes.xml"), vec![" Nguồn cũ.", " "]);
    assert_eq!(notes(&out, "word/endnotes.xml"), vec![" Ghi chú cuối."]);
    let body = part(&docx(&out), "word/document.xml");
    assert_eq!(body.matches("w:footnoteReference").count(), 2);
    assert!(ccp(&out).footnotes > ccp(&doc).footnotes);
}

#[test]
fn a_footnote_inserted_before_renumbers_the_story() {
    let doc = fixture();
    let out = insert(&doc, 0, "Mở đầu", "footnote");
    // The new note opens first now; the old one follows.
    assert_eq!(notes(&out, "word/footnotes.xml"), vec![" ", " Nguồn cũ."]);
    // An endnote too, after the existing one.
    let out = insert(&out, 3, "Hết", "endnote");
    assert_eq!(
        notes(&out, "word/endnotes.xml"),
        vec![" Ghi chú cuối.", " "]
    );
}

#[test]
fn note_text_edits_and_typing_beside_a_reference_save() {
    let doc = fixture();
    let edited = edit_part(&docx(&doc), "word/footnotes.xml", |x| {
        x.replace("Nguồn cũ.", "Nguồn mới, năm 2026.")
    });
    let out = raw(&doc, edited);
    assert_eq!(
        notes(&out, "word/footnotes.xml"),
        vec![" Nguồn mới, năm 2026."]
    );
    // Typing in the paragraph that holds the reference keeps the note.
    let edited = edit_body(&docx(&out), |x| {
        x.replace("Xem chú thích", "Xem kỹ chú thích")
    });
    let out = raw(&out, edited);
    let body = part(&docx(&out), "word/document.xml");
    assert!(body.contains("Xem kỹ chú thích"));
    assert!(body.contains("w:footnoteReference"));
    assert_eq!(
        notes(&out, "word/footnotes.xml"),
        vec![" Nguồn mới, năm 2026."]
    );
}

#[test]
fn a_deleted_note_leaves_its_story() {
    let doc = fixture();
    let two = insert(&doc, 2, "Kết luận", "footnote");
    // Delete the first footnote: its reference run and the note.
    let base = docx(&two);
    let body = part(&base, "word/document.xml");
    let at = body.find("<w:footnoteReference w:id=\"1\"/>").unwrap();
    let run_start = body[..at].rfind("<w:r>").unwrap();
    let run_end = at + body[at..].find("</w:r>").unwrap() + "</w:r>".len();
    let cut = format!("{}{}", &body[..run_start], &body[run_end..]);
    let edited = edit_body(&base, |_| cut);
    let edited = edit_part(&edited, "word/footnotes.xml", |x| {
        let a = x.find("<w:footnote w:id=\"1\">").unwrap();
        let b = a + x[a..].find("</w:footnote>").unwrap() + "</w:footnote>".len();
        format!("{}{}", &x[..a], &x[b..])
    });
    let out = raw(&two, edited);
    assert_eq!(notes(&out, "word/footnotes.xml"), vec![" "]);
    let body = part(&docx(&out), "word/document.xml");
    assert_eq!(body.matches("w:footnoteReference").count(), 1);
    assert!(body.contains("Xem chú thích"));
}

#[test]
fn unchanged_notes_keep_the_original_bytes() {
    let doc = fixture();
    let s = save(&doc, &docx(&doc)).unwrap();
    assert!(s.report.unchanged);
    assert_eq!(s.bytes, doc);
}

/// ONLYOFFICE x2t as an independent reader of a `.doc` with an inserted footnote and typing
/// beside a reference: `X2T=/path/to/x2t cargo test -- --ignored x2t_reads_doc_notes`. x2t 10
/// does not decode the note stories of the test writer's files (the originals too: their
/// references come back as empty superscript runs), so it checks the body: the text and one
/// more reference.
#[test]
#[ignore = "needs ONLYOFFICE x2t (X2T env var)"]
fn x2t_reads_doc_notes() {
    let x2t = std::env::var("X2T").expect("X2T");
    let dir = std::env::temp_dir().join(format!("bin16-x2t-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let read = |name: &str, doc: &[u8]| {
        let input = dir.join(format!("{name}.doc"));
        let output = dir.join(format!("{name}.docx"));
        std::fs::write(&input, doc).unwrap();
        let status = std::process::Command::new(&x2t)
            .arg(&input)
            .arg(&output)
            .status()
            .unwrap();
        assert!(status.success(), "x2t failed on {name}");
        part(&std::fs::read(&output).unwrap(), "word/document.xml")
    };
    let doc = insert(&fixture(), 0, "Mở đầu", "footnote");
    let edited = edit_body(&docx(&doc), |x| {
        x.replace("Xem chú thích", "Xem kỹ chú thích")
    });
    let doc = raw(&doc, edited);
    let (before, after) = (read("orig", &fixture()), read("notes", &doc));
    let refs = |b: &str| b.matches("superscript").count();
    assert_eq!(refs(&after), refs(&before) + 1, "x2t references");
    for want in ["Mở đầu", "Xem kỹ chú thích", "Kết luận", "Hết"] {
        assert!(after.contains(want), "x2t body lacks {want}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}
