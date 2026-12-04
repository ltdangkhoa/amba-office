//! Inserting a footnote or endnote at the caret (F-w-note-insert): the reference run, the note
//! with the next free id, the notes part created when the file has none, the gate, and the
//! layout listing the new note's paragraph.

use super::*;
use crate::docx::para_edit::edit_paragraph_text;
use crate::docx::target::{within, ParaScope};
use crate::docx::test_support::{changed, mini, part_text, parts};
use crate::docx_layout::{layout_docx, LayoutOptions, StoryKind};
use crate::gate_docx::verify_docx_edit;
use crate::text::FontLibrary;

const BODY: &str =
    r#"<w:p><w:r><w:t>Hello world</w:t></w:r></w:p><w:p><w:r><w:t>Second</w:t></w:r></w:p>"#;
const FOOT: &str = "word/footnotes.xml";

fn gated(input: &[u8], e: &DocEdited) {
    let g = verify_docx_edit(input, &e.bytes, &e.scope, None);
    assert!(g.ok, "gate: {:?}", g.problems);
}

/// Rewrites the parts of `bytes` with `f(name, text)`, adding `extra` parts.
fn rewrite(bytes: &[u8], f: impl Fn(&str, String) -> String, extra: &[(&str, &str)]) -> Vec<u8> {
    use std::io::Write;
    let mut buf = std::io::Cursor::new(Vec::new());
    let mut z = zip::ZipWriter::new(&mut buf);
    for (n, c) in parts(bytes) {
        z.start_file(n.as_str(), zip::write::SimpleFileOptions::default())
            .unwrap();
        let text = f(&n, String::from_utf8_lossy(&c).into_owned());
        z.write_all(text.as_bytes()).unwrap();
    }
    for (n, c) in extra {
        z.start_file(*n, zip::write::SimpleFileOptions::default())
            .unwrap();
        z.write_all(c.as_bytes()).unwrap();
    }
    z.finish().unwrap();
    buf.into_inner()
}

const W: &str = r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships""#;

/// `mini(body)` with the footnote styles and a footnotes part holding note 1 (and 5).
fn with_notes(body: &str) -> Vec<u8> {
    let notes = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:footnotes {W}><w:footnote w:type="separator" w:id="-1"><w:p><w:r><w:separator/></w:r></w:p></w:footnote><w:footnote w:type="continuationSeparator" w:id="0"><w:p><w:r><w:continuationSeparator/></w:r></w:p></w:footnote><w:footnote w:id="1"><w:p><w:pPr><w:pStyle w:val="FootnoteText"/></w:pPr><w:r><w:rPr><w:rStyle w:val="FootnoteReference"/></w:rPr><w:footnoteRef/></w:r><w:r><w:t xml:space="preserve"> First note.</w:t></w:r></w:p></w:footnote><w:footnote w:id="5"><w:p><w:r><w:footnoteRef/></w:r><w:r><w:t xml:space="preserve"> Five.</w:t></w:r></w:p></w:footnote></w:footnotes>"#
    );
    rewrite(
        &mini(body),
        |n, t| {
            match n {
            "word/styles.xml" => t.replace("</w:styles>", r#"<w:style w:type="paragraph" w:styleId="FootnoteText"><w:name w:val="footnote text"/></w:style><w:style w:type="character" w:styleId="FootnoteReference"><w:name w:val="footnote reference"/><w:rPr><w:vertAlign w:val="superscript"/></w:rPr></w:style></w:styles>"#),
            "word/_rels/document.xml.rels" => t.replace("</Relationships>", r#"<Relationship Id="rIdFn" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/footnotes" Target="footnotes.xml"/></Relationships>"#),
            "[Content_Types].xml" => t.replace("</Types>", &format!(r#"<Override PartName="/word/footnotes.xml" ContentType="{CT_FOOTNOTES}"/></Types>"#)),
            _ => t,
        }
        },
        &[(FOOT, &notes)],
    )
}

fn layout(bytes: &[u8]) -> crate::docx_layout::PagedDocument {
    layout_docx(bytes, &FontLibrary::bundled(), &LayoutOptions::default()).expect("layout")
}

#[test]
fn a_file_without_footnotes_gets_the_part_its_relationship_and_content_type() {
    let input = mini(BODY);
    let n = insert_note(&input, 0, "Hello world", 5, "footnote").expect("insert");
    gated(&input, &n.edited);
    assert_eq!(
        (n.part.as_str(), n.id.as_str(), n.created_part),
        (FOOT, "1", true)
    );
    let out = &n.edited.bytes;
    let notes = part_text(out, FOOT);
    assert!(notes.contains(r#"w:type="separator" w:id="-1""#), "{notes}");
    assert!(
        notes.contains(r#"w:type="continuationSeparator" w:id="0""#),
        "{notes}"
    );
    // No FootnoteText / FootnoteReference styles in this file: plain paragraph, superscript mark.
    assert!(
        notes.contains(r#"<w:footnote w:id="1"><w:p><w:r><w:rPr><w:vertAlign w:val="superscript"/></w:rPr><w:footnoteRef/></w:r>"#),
        "{notes}"
    );
    let rels = part_text(out, "word/_rels/document.xml.rels");
    assert!(
        rels.contains("relationships/footnotes") && rels.contains(r#"Target="footnotes.xml""#),
        "{rels}"
    );
    let ct = part_text(out, "[Content_Types].xml");
    assert!(
        ct.contains(r#"PartName="/word/footnotes.xml""#) && ct.contains(CT_FOOTNOTES),
        "{ct}"
    );
    let doc = part_text(out, "word/document.xml");
    assert!(
        doc.contains(r#"<w:t xml:space="preserve">Hello</w:t></w:r><w:r><w:rPr><w:vertAlign w:val="superscript"/></w:rPr><w:footnoteReference w:id="1"/></w:r><w:r><w:t xml:space="preserve"> world</w:t></w:r>"#),
        "{doc}"
    );
    // Only the main part, its relationships, the content types and the new part changed.
    let mut ch = changed(&input, out);
    ch.sort();
    assert_eq!(
        ch,
        vec![
            "[Content_Types].xml",
            "word/_rels/document.xml.rels",
            "word/document.xml",
            FOOT
        ]
    );
    // The page draws the reference and lists the note's paragraph with its part and id.
    let d = layout(out);
    let s = d
        .stories
        .iter()
        .find(|s| s.kind == StoryKind::Footnote && s.note.as_deref() == Some("1"))
        .expect("note story");
    assert_eq!((s.part.as_deref(), s.index), (Some(FOOT), 0));
    assert_eq!(s.text, "1 ");
}

#[test]
fn an_existing_part_gets_the_next_free_id_and_the_files_styles() {
    let body = r#"<w:p><w:r><w:t>Alpha</w:t></w:r><w:r><w:rPr><w:rStyle w:val="FootnoteReference"/></w:rPr><w:footnoteReference w:id="1"/></w:r><w:r><w:t xml:space="preserve"> beta</w:t></w:r></w:p>"#;
    let input = with_notes(body);
    // The viewer reads the reference as its label "1": "Alpha1 beta"; the caret at the end.
    let n = insert_note(&input, 0, "Alpha1 beta", 11, "footnote").expect("insert");
    gated(&input, &n.edited);
    assert_eq!((n.id.as_str(), n.created_part), ("6", false));
    let out = &n.edited.bytes;
    let notes = part_text(out, FOOT);
    assert!(
        notes.ends_with(r#"<w:footnote w:id="6"><w:p><w:pPr><w:pStyle w:val="FootnoteText"/></w:pPr><w:r><w:rPr><w:rStyle w:val="FootnoteReference"/></w:rPr><w:footnoteRef/></w:r><w:r><w:t xml:space="preserve"> </w:t></w:r></w:p></w:footnote></w:footnotes>"#),
        "{notes}"
    );
    let doc = part_text(out, "word/document.xml");
    assert!(
        doc.contains(r#"<w:t xml:space="preserve"> beta</w:t></w:r><w:r><w:rPr><w:rStyle w:val="FootnoteReference"/></w:rPr><w:footnoteReference w:id="6"/></w:r></w:p>"#),
        "{doc}"
    );
    let mut ch = changed(&input, out);
    ch.sort();
    assert_eq!(ch, vec!["word/document.xml", FOOT]);
    // The new note's text can be typed into at once (WE2 note editing).
    let d = layout(out);
    let s = d
        .stories
        .iter()
        .find(|s| s.note.as_deref() == Some("6"))
        .expect("note story");
    let typed = format!("{}Typed.", s.text);
    let e = within(
        &ParaScope::Note {
            part: FOOT.into(),
            id: "6".into(),
        },
        || edit_paragraph_text(out, 0, &s.text, &typed),
    )
    .expect("type in the new note");
    assert!(part_text(&e.edited.bytes, FOOT).contains("Typed."));
}

#[test]
fn endnotes_and_the_paragraph_start_and_an_empty_paragraph() {
    let input = mini(r#"<w:p/><w:p><w:r><w:t>Text</w:t></w:r></w:p>"#);
    let n = insert_note(&input, 0, "", 0, "endnote").expect("empty paragraph");
    gated(&input, &n.edited);
    assert_eq!(n.part, "word/endnotes.xml");
    let out = n.edited.bytes;
    assert!(part_text(&out, "word/endnotes.xml").contains(r#"<w:endnote w:id="1">"#));
    assert!(part_text(&out, "word/document.xml").contains(r#"<w:endnoteReference w:id="1"/>"#));
    let n2 = insert_note(&out, 1, "Text", 0, "endnote").expect("paragraph start");
    gated(&out, &n2.edited);
    assert_eq!((n2.id.as_str(), n2.created_part), ("2", false));
    let doc = part_text(&n2.edited.bytes, "word/document.xml");
    assert!(
        doc.contains(r#"<w:endnoteReference w:id="2"/></w:r><w:r><w:t>Text</w:t>"#),
        "{doc}"
    );
}

#[test]
fn refusals_leave_the_file_alone() {
    let input = mini(BODY);
    // A stale read of the paragraph, a caret past its end, an unknown kind.
    assert!(matches!(
        insert_note(&input, 0, "Hello", 2, "footnote"),
        Err(ParaError::Refused(_))
    ));
    assert!(insert_note(&input, 0, "Hello world", 40, "footnote").is_err());
    assert!(insert_note(&input, 0, "Hello world", 2, "comment").is_err());
    // Inside a header: refused (Word has no notes there).
    let r = within(&ParaScope::Part("word/header1.xml".into()), || {
        insert_note(&input, 0, "Hello world", 2, "footnote")
    });
    assert!(r.is_err());
}
