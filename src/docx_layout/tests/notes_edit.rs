//! F-w-edit WE1: note references are one-character atoms of the light editor, read by the
//! layout as their labels; a paragraph ending a two-column section splits with its section
//! mark on the second half. The layout's texts and the editor's agree after every edit.

use super::fixture::{note, note_ref, r, Fx, A4};
use super::layout;
use crate::docx::para_delete::delete_range;
use crate::docx::para_edit::{check_paragraph, edit_paragraph_text, ParaError, ParaRefusal};
use crate::docx::para_split::{merge_paragraphs, split_paragraph};
use crate::docx::test_support::part_text;
use crate::edit_docx::DocEdited;
use crate::gate_docx::verify_docx_edit;

const SUP: &str = r#"<w:vertAlign w:val="superscript"/>"#;

/// Paragraph 0 holds references 1..=9, paragraph 1 is `text` + reference 10 + `more text`,
/// paragraph 2 ends a two-column section, paragraph 3 is one column again.
fn doc() -> Vec<u8> {
    let mut first = String::from("<w:p>");
    for i in 1..=9 {
        first.push_str(&r("", "n"));
        first.push_str(&note_ref("footnote", i));
    }
    first.push_str("</w:p>");
    let body = format!(
        r#"{first}<w:p>{}{}{}</w:p><w:p><w:pPr><w:sectPr>{A4}<w:cols w:num="2" w:space="720"/><w:type w:val="continuous"/></w:sectPr></w:pPr>{}</w:p><w:p>{}</w:p>"#,
        r("", "text"),
        note_ref("footnote", 10),
        r("", "more text"),
        r("", "Section end"),
        r("", "Outro"),
    );
    let notes: String = (1..=10)
        .map(|i| note("footnote", i, &[&format!("Note {i}.")]))
        .collect();
    Fx {
        body,
        sect: format!(r#"{A4}<w:type w:val="continuous"/>"#),
        footnotes: notes,
        ..Fx::default()
    }
    .build()
}

fn texts(bytes: &[u8]) -> Vec<String> {
    layout(bytes).texts
}

fn gate(input: &[u8], e: &DocEdited) {
    let g = verify_docx_edit(input, &e.bytes, &e.scope, None);
    assert!(g.ok, "gate: {:?}", g.problems);
}

fn refusal<T>(r: Result<T, ParaError>) -> ParaRefusal {
    match r {
        Err(ParaError::Refused(r)) => r,
        Err(ParaError::Failed(m)) => panic!("failed instead of refused: {m}"),
        Ok(_) => panic!("not refused"),
    }
}

/// Typed text never takes the reference's superscript, and the reference run stays.
fn runs_ok(bytes: &[u8]) -> String {
    let xml = part_text(bytes, "word/document.xml");
    assert_eq!(xml.matches("w:footnoteReference").count(), 10);
    xml
}

#[test]
fn the_layout_text_holds_the_labels_and_fragments_agree() {
    let input = doc();
    let d = layout(&input);
    assert_eq!(d.texts[0], "n1n2n3n4n5n6n7n8n9");
    assert_eq!(d.texts[1], "text10more text");
    for f in d.fragments.iter().filter(|f| f.paragraph < 4) {
        assert!(f.end as usize <= d.texts[f.paragraph as usize].chars().count());
    }
    let last = |i: u32| {
        d.fragments
            .iter()
            .filter(|f| f.paragraph == i)
            .map(|f| f.end)
            .max()
    };
    assert_eq!(last(1), Some(15));
    assert_eq!(
        check_paragraph(&input, 1, "text10more text").unwrap().text,
        "text10more text"
    );
}

#[test]
fn typing_around_a_reference_keeps_it_intact() {
    let input = doc();
    let t = "text10more text";
    // After the reference: a run of its own, not superscript.
    let e = edit_paragraph_text(&input, 1, t, "text10Xmore text").unwrap();
    gate(&input, &e.edited);
    assert_eq!(e.previous, t);
    let xml = runs_ok(&e.edited.bytes);
    assert!(!xml.contains(&format!(
        "<w:rPr>{SUP}</w:rPr><w:t xml:space=\"preserve\">X"
    )));
    assert_eq!(texts(&e.edited.bytes)[1], "text10Xmore text");
    // Before it.
    let e = edit_paragraph_text(&input, 1, t, "textY10more text").unwrap();
    gate(&input, &e.edited);
    runs_ok(&e.edited.bytes);
    assert_eq!(texts(&e.edited.bytes)[1], "textY10more text");
    // A digit typed before the label "10" reads as typed inside it: placed before it.
    let e = edit_paragraph_text(&input, 1, t, "text110more text").unwrap();
    runs_ok(&e.edited.bytes);
    assert_eq!(texts(&e.edited.bytes)[1], "text110more text");
    let xml = part_text(&e.edited.bytes, "word/document.xml");
    assert!(xml.find(">1</w:t>").unwrap() < xml.find("w:id=\"10\"").unwrap());
    // At the paragraph's start before a reference: not superscript.
    let e = edit_paragraph_text(&input, 0, "n1n2n3n4n5n6n7n8n9", "n1n2n3n4n5n6n7n8n9!").unwrap();
    gate(&input, &e.edited);
    assert_eq!(texts(&e.edited.bytes)[0], "n1n2n3n4n5n6n7n8n9!");
    // Selection replace beside it.
    let e = edit_paragraph_text(&input, 1, t, "text10MORE text").unwrap();
    runs_ok(&e.edited.bytes);
    assert_eq!(texts(&e.edited.bytes)[1], "text10MORE text");
}

#[test]
fn deleting_a_reference_is_refused() {
    let input = doc();
    let t = "text10more text";
    for new in ["text1more text", "textmore text", "tex0more text", "text10"] {
        if new == "text10" {
            // Deleting text after it is fine.
            let e = edit_paragraph_text(&input, 1, t, new).unwrap();
            gate(&input, &e.edited);
            continue;
        }
        assert_eq!(
            refusal(edit_paragraph_text(&input, 1, t, new)),
            ParaRefusal::Note,
            "{new}"
        );
    }
    // A selection across paragraphs that holds the reference.
    let first = "n1n2n3n4n5n6n7n8n9";
    assert_eq!(
        refusal(delete_range(&input, 0, first, 17, 1, t, 2)),
        ParaRefusal::Note
    );
    assert_eq!(
        refusal(delete_range(&input, 0, first, 18, 1, t, 6)),
        ParaRefusal::Note
    );
    let e = delete_range(&input, 0, first, 18, 1, t, 2).unwrap();
    assert_eq!(e.text, "n1n2n3n4n5n6n7n8n9xt10more text");
    gate(&input, &e.edited);
    assert_eq!(texts(&e.edited.bytes)[0], e.text);
}

#[test]
fn enter_and_join_around_a_reference() {
    let input = doc();
    let t = "text10more text";
    for (at, a, b) in [(6, "text10", "more text"), (4, "text", "10more text")] {
        let s = split_paragraph(&input, 1, t, at).unwrap();
        gate(&input, &s.edited);
        assert_eq!((s.first.as_str(), s.second.as_str()), (a, b));
        runs_ok(&s.edited.bytes);
        assert_eq!(texts(&s.edited.bytes)[1..3], [a.to_string(), b.to_string()]);
        let m = merge_paragraphs(&s.edited.bytes, 1, a, b).unwrap();
        gate(&s.edited.bytes, &m.edited);
        assert_eq!((m.text.as_str(), m.junction), (t, at));
        assert_eq!(texts(&m.edited.bytes)[1], t);
    }
    assert_eq!(refusal(split_paragraph(&input, 1, t, 5)), ParaRefusal::Note);
}

#[test]
fn the_section_end_of_two_columns_splits() {
    let input = doc();
    let s = split_paragraph(&input, 2, "Section end", 7).unwrap();
    gate(&input, &s.edited);
    assert_eq!(
        texts(&s.edited.bytes)[2..5],
        ["Section".to_string(), " end".into(), "Outro".into()]
    );
    // Both halves stay in the two-column section, the paragraph after it does not.
    let d = layout(&s.edited.bytes);
    let sec = |i: u32| {
        d.fragments
            .iter()
            .find(|f| f.paragraph == i)
            .map(|f| f.rect.w)
    };
    assert_eq!(sec(2), sec(3));
    assert!(sec(4) > sec(3));
    let m = merge_paragraphs(&s.edited.bytes, 2, "Section", " end").unwrap();
    gate(&s.edited.bytes, &m.edited);
    assert_eq!(texts(&m.edited.bytes)[2], "Section end");
}
