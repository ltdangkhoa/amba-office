//! New text for several paragraphs in one edit: each in its own cell, in the format of the cell,
//! and all of them or none.

use super::*;
use crate::docx::owner_format::Span;
use crate::docx::owner_paste::{paste_paragraphs, PasteRun};
use crate::docx::para_edit::edit_paragraph_text_at;
use crate::docx::para_tracked::tests::{ins, r, xml};
use crate::docx::test_support::{changed, mini, table_cells, texts};
use crate::gate_docx::verify_docx_edit;

fn of<'a>(index: u32, expected: &'a str, text: &'a str) -> ParaText<'a> {
    ParaText {
        index,
        expected,
        text,
        caret: None,
    }
}

/// A table of two rows and two columns behind a line of text; the cells are paragraphs 1 to 4.
fn table(cells: [&str; 4]) -> Vec<u8> {
    let cell = |p: &str| format!("<w:tc><w:tcPr/>{p}</w:tc>");
    let row = |a: &str, b: &str| format!("<w:tr>{}{}</w:tr>", cell(a), cell(b));
    mini(&format!(
        r#"<w:p>{}</w:p><w:tbl><w:tblPr/><w:tblGrid><w:gridCol w:w="2000"/><w:gridCol w:w="2000"/></w:tblGrid>{}{}</w:tbl><w:p>{}</w:p>"#,
        r("Prices"),
        row(cells[0], cells[1]),
        row(cells[2], cells[3]),
        r("End")
    ))
}

fn empty() -> Vec<u8> {
    table(["<w:p/>"; 4])
}

fn written(input: &[u8], new: &[ParaText<'_>]) -> (Vec<u8>, usize) {
    let done = edit_texts(input, new).unwrap();
    let TextsEdited::Written { edited, written } = done else {
        panic!("{done:?}");
    };
    let g = verify_docx_edit(input, &edited.bytes, &edited.scope, None);
    assert!(g.ok, "gate: {:?}", g.problems);
    assert_eq!(changed(input, &edited.bytes), ["word/document.xml"]);
    (edited.bytes, written)
}

fn refused(input: &[u8], new: &[ParaText<'_>]) -> PlaceRefused {
    match edit_texts(input, new).unwrap() {
        TextsEdited::Refused(r) => r,
        other => panic!("{other:?}"),
    }
}

/// `t` written on its own as an editor writes it: typed text, or lines from an Enter on.
fn alone(input: &[u8], t: &ParaText<'_>) -> Vec<u8> {
    let (a, b, new) = text_diff(t.expected, t.text);
    if !new.contains('\n') {
        let e = edit_paragraph_text_at(input, t.index, t.expected, t.text, t.caret);
        return e.unwrap().edited.bytes;
    }
    let span = Span {
        from: t.index,
        from_text: t.expected.into(),
        from_offset: a,
        to: t.index,
        to_text: t.expected.into(),
        to_offset: b,
    };
    let run = |l: &str| PasteRun {
        text: l.into(),
        ..PasteRun::default()
    };
    let lines: Vec<Vec<PasteRun>> = new.split('\n').map(|l| vec![run(l)]).collect();
    paste_paragraphs(input, &span, &lines).unwrap().edited.bytes
}

#[test]
fn each_text_goes_into_its_own_cell() {
    let new = [of(1, "", "12"), of(2, "", "34"), of(4, "", "56")];
    let (out, n) = written(&empty(), &new);
    assert_eq!(n, 3);
    assert_eq!(table_cells(&out, 0), [["12", "34"], ["", "56"]]);
}

/// One by one, the lower paragraph is written first, so that the upper one's lines do not move it.
#[test]
fn a_text_in_the_list_is_written_as_it_is_alone() {
    let bold = r#"<w:p><w:r><w:rPr><w:b/></w:rPr><w:t xml:space="preserve">Sum </w:t></w:r><w:r><w:t>one</w:t></w:r></w:p>"#;
    let soft = r#"<w:p><w:r><w:t>A</w:t><w:br/><w:t>B</w:t></w:r></w:p>"#;
    let input = table([bold, "<w:p/>", soft, "<w:p/>"]);
    let placed = ParaText {
        caret: Some(7),
        ..of(1, "Sum one", "Sum of one")
    };
    for upper in [placed, of(1, "Sum one", "Sum of\nall\none")] {
        let new = [upper, of(2, "", "C\u{b}D"), of(3, "A\nB", "A\nBC")];
        let (out, n) = written(&input, &new);
        assert_eq!(n, 3);
        let one_by_one = new.iter().rev().fold(input.clone(), |b, t| alone(&b, t));
        assert_eq!(xml(&out), xml(&one_by_one));
    }
}

#[test]
fn an_enter_begins_a_paragraph_and_the_places_behind_it_stay_theirs() {
    let new = [of(4, "", "56"), of(1, "", "1\n2"), of(2, "", "34")];
    let (out, _) = written(&empty(), &new);
    let x = xml(&out);
    assert!(!x.contains("<w:br"), "{x}");
    let cells = table_cells(&out, 0);
    assert_eq!([&cells[0][1], &cells[1][0], &cells[1][1]], ["34", "", "56"]);
    let first = x.split("</w:tc>").next().unwrap();
    assert!(first.contains(">1<") && first.contains(">2<"), "{first}");
}

#[test]
fn a_paragraph_with_another_text_stops_all_and_is_named() {
    let theirs = format!("<w:p>{}</w:p>", r("99"));
    let input = table(["<w:p/>", &theirs, "<w:p/>", "<w:p/>"]);
    let first = refused(&input, &[of(1, "", "12"), of(2, "", "34"), of(3, "x", "5")]);
    assert_eq!((first.place, first.index), (1, 2));
    assert!(first.is_changed(), "{:?}", first.refusal);
    let lines = refused(&input, &[of(1, "", "12"), of(2, "", "3\n4")]);
    assert!(lines.place == 1 && lines.is_changed(), "{lines:?}");

    // A paragraph that is gone.
    let gone = refused(&input, &[of(1, "", "12"), of(40, "", "34")]);
    assert_eq!((gone.place, gone.refusal), (1, ParaRefusal::NotFound));
    assert!(!gone.is_changed());
}

#[test]
fn a_paragraph_named_twice_is_refused() {
    for again in [of(1, "1", "12"), of(1, "", "1")] {
        let second = refused(&empty(), &[of(1, "", "1"), of(2, "", "3"), again]);
        assert_eq!((second.place, second.index), (2, 1));
        assert_eq!(second.refusal.detail(), Some("named-twice"));
    }
}

#[test]
fn a_text_beside_a_tracked_change_is_written_and_one_across_it_stops_all() {
    let tracked = format!("<w:p>{}{}{}</w:p>", r("Pay "), ins(1, "12"), r(" now"));
    let input = table([&tracked, "<w:p/>", "<w:p/>", "<w:p/>"]);
    let new = [of(1, "Pay 12 now", "Pay 12 now!"), of(2, "", "34")];
    let (out, _) = written(&input, &new);
    assert_eq!(table_cells(&out, 0)[0], ["Pay 12 now!", "34"]);
    assert!(xml(&out).contains(&ins(1, "12")), "{}", xml(&out));
    let across = refused(&input, &[of(2, "", "34"), of(1, "Pay 12 now", "Pa now")]);
    assert_eq!(across.place, 1);
    assert_eq!(across.refusal, ParaRefusal::TrackedInside);
}

#[test]
fn a_text_that_stands_there_already_is_left_and_not_counted() {
    let input = empty();
    // "Prices" was read as something else.
    let stands = [of(0, "Prices", "Prices"), of(0, "Costs", "Prices")];
    for t in stands {
        let (out, n) = written(&input, &[t, of(1, "", "12")]);
        assert_eq!((n, texts(&out).starts_with("Prices")), (1, true));
    }
    for nothing in [&[][..], &stands[..1], &stands[1..]] {
        let done = edit_texts(&input, nothing).unwrap();
        assert!(matches!(done, TextsEdited::Unchanged), "{done:?}");
    }
}

#[test]
fn there_is_a_bound_on_the_texts() {
    let many = vec![of(1, "", "1"); MAX_TEXTS + 1];
    let e = edit_texts(&empty(), &many).unwrap_err();
    let bound = ParaError::Refused(ParaRefusal::Unsupported("too-many-texts"));
    assert_eq!(e, bound);
}
