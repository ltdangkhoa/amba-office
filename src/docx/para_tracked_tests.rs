//! Owner edits in paragraphs with tracked changes (WT1): text typed around revisions and
//! inside insertions (WTC1), edits across a revision's edge refused, the markup view's text, Enter and joins, formatting; every revision
//! kept byte for byte and still accepted or rejected as before.

use crate::docx::owner_format::{format_span, FormatChange, Span};
use crate::docx::para_edit::{check_paragraph, edit_paragraph_text, ParaError, ParaRefusal};
use crate::docx::para_split::{merge_paragraphs, split_paragraph};
use crate::docx::review::{review_changes, ReviewAction, ReviewTarget};
use crate::docx::test_support::{mini, part_text, texts};
use crate::edit_docx::DocEdited;
use crate::gate_docx::verify_docx_edit;

pub(crate) const A: &str = r#"w:author="Lan" w:date="2026-11-01T09:00:00Z""#;

pub(crate) fn r(text: &str) -> String {
    format!(r#"<w:r><w:t xml:space="preserve">{text}</w:t></w:r>"#)
}

pub(crate) fn ins(id: u32, text: &str) -> String {
    format!(r#"<w:ins w:id="{id}" {A}>{}</w:ins>"#, r(text))
}

pub(crate) fn del(id: u32, text: &str) -> String {
    format!(
        r#"<w:del w:id="{id}" {A}><w:r><w:delText xml:space="preserve">{text}</w:delText></w:r></w:del>"#
    )
}

/// "Hello [big ]world [old ]end": an insertion and a deletion.
fn mixed() -> Vec<u8> {
    mini(&format!(
        "<w:p>{}{}{}{}{}</w:p>",
        r("Hello "),
        ins(1, "big "),
        r("world "),
        del(2, "old "),
        r("end")
    ))
}

const FINAL: &str = "Hello big world end";
const MARKUP: &str = "Hello big world old end";

pub(crate) fn xml(b: &[u8]) -> String {
    part_text(b, "word/document.xml")
}

/// The revision elements of a document's XML (`w:ins`, `w:del`, `w:moveFrom`, `w:moveTo`,
/// whole, not nested), in order.
pub(crate) fn revisions(x: &str) -> Vec<String> {
    let mut out = Vec::new();
    for tag in ["ins", "del", "moveFrom", "moveTo"] {
        let (open, close) = (format!("<w:{tag} "), format!("</w:{tag}>"));
        let mut rest = x;
        while let Some(i) = rest.find(&open) {
            let Some(j) = rest[i..].find(&close) else {
                break;
            };
            out.push(rest[i..i + j + close.len()].to_string());
            rest = &rest[i + j + close.len()..];
        }
    }
    out
}

pub(crate) fn gate(input: &[u8], e: &DocEdited) -> Vec<u8> {
    let g = verify_docx_edit(input, &e.bytes, &e.scope, None);
    assert!(g.ok, "gate: {:?}", g.problems);
    e.bytes.clone()
}

fn edit(input: &[u8], i: u32, old: &str, new: &str) -> Vec<u8> {
    let done = edit_paragraph_text(input, i, old, new).unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(done.previous, old);
    let out = gate(input, &done.edited);
    assert_eq!(
        revisions(&xml(&out)),
        revisions(&xml(input)),
        "revisions kept"
    );
    out
}

pub(crate) fn refused<T>(r: Result<T, ParaError>) -> ParaRefusal {
    match r {
        Err(ParaError::Refused(r)) => r,
        Err(ParaError::Failed(m)) => panic!("failed instead of refused: {m}"),
        Ok(_) => panic!("not refused"),
    }
}

pub(crate) fn reviewed(input: &[u8], action: ReviewAction) -> String {
    let out = review_changes(input, action, &ReviewTarget::All).unwrap_or_else(|e| panic!("{e:?}"));
    texts(&gate(input, &out.edited))
}

fn markup_texts(input: &[u8]) -> Vec<String> {
    let fonts = crate::text::FontLibrary::bundled();
    let options = crate::docx_layout::LayoutOptions {
        markup: true,
        ..Default::default()
    };
    crate::docx_layout::layout_docx(input, &fonts, &options)
        .unwrap()
        .texts
}

#[test]
fn typing_goes_around_insertions_and_deletions() {
    let input = mixed();
    assert_eq!(markup_texts(&input)[0], MARKUP);
    // At the start, at the insertion's end, beside the deletion, at the end.
    let out = edit(&input, 0, FINAL, "Oh Hello big world end");
    assert_eq!(
        reviewed(&out, ReviewAction::Accept),
        "Oh Hello big world end"
    );
    let out = edit(&input, 0, FINAL, "Hello big Xworld end");
    assert_eq!(reviewed(&out, ReviewAction::Accept), "Hello big Xworld end");
    assert_eq!(reviewed(&out, ReviewAction::Reject), "Hello Xworld old end");
    let out = edit(&input, 0, FINAL, "Hello big world, end");
    assert_eq!(reviewed(&out, ReviewAction::Reject), "Hello world, old end");
    let out = edit(&input, 0, FINAL, "Hello big world end.");
    assert_eq!(reviewed(&out, ReviewAction::Accept), "Hello big world end.");
    // Backspace right before the deletion, and a word replaced away from both.
    let out = edit(&input, 0, FINAL, "Hello big worldend");
    assert_eq!(reviewed(&out, ReviewAction::Reject), "Hello worldold end");
    let out = edit(&input, 0, FINAL, "Hi big world end");
    assert_eq!(reviewed(&out, ReviewAction::Reject), "Hi world old end");
}

/// The text of each tracked insertion in a document's XML.
fn ins_text(x: &str) -> Vec<String> {
    revisions(x)
        .iter()
        .filter(|r| r.starts_with("<w:ins "))
        .map(|r| {
            r.split('<')
                .filter_map(|t| t.strip_prefix(r#"w:t xml:space="preserve">"#))
                .collect()
        })
        .collect()
}

/// Edits the paragraph and checks the gate; the document and its XML after.
fn edited_xml(input: &[u8], old: &str, new: &str) -> (Vec<u8>, String) {
    let done = edit_paragraph_text(input, 0, old, new).unwrap_or_else(|e| panic!("{new}: {e:?}"));
    let out = gate(input, &done.edited);
    let x = xml(&out);
    (out, x)
}

#[test]
fn text_typed_inside_an_insertion_joins_it() {
    let input = mixed();
    let (out, x) = edited_xml(&input, FINAL, "Hello biXg world end");
    // Inside the same `w:ins`, by its author, as Word writes it with track changes off.
    assert_eq!(ins_text(&x), ["biXg "], "{x}");
    assert_eq!(revisions(&x)[1..], revisions(&xml(&input))[1..]);
    assert_eq!(reviewed(&out, ReviewAction::Accept), "Hello biXg world end");
    assert_eq!(reviewed(&out, ReviewAction::Reject), "Hello world old end");
    // Typed back out (Backspace): the insertion's text as it was.
    let (back, x) = edited_xml(&out, "Hello biXg world end", FINAL);
    assert_eq!(ins_text(&x), ["big "]);
    assert_eq!(reviewed(&back, ReviewAction::Reject), "Hello world old end");
    // A word replaced inside the insertion stays in it too.
    let (_, x) = edited_xml(&input, FINAL, "Hello small world end");
    assert_eq!(ins_text(&x), ["small "], "{x}");
}

#[test]
fn backspace_inside_an_insertion_removes_its_characters() {
    let input = mixed();
    // The insertion's last letter (Backspace after it) and one inside it.
    let (out, x) = edited_xml(&input, FINAL, "Hello bi world end");
    assert_eq!(ins_text(&x), ["bi "], "{x}");
    assert_eq!(reviewed(&out, ReviewAction::Reject), "Hello world old end");
    let (_, x) = edited_xml(&input, FINAL, "Hello bg world end");
    assert_eq!(ins_text(&x), ["bg "], "{x}");
    // Its whole text removed: the insertion goes, as in Word; the deletion stays.
    let (out, x) = edited_xml(&input, FINAL, "Hello world end");
    assert!(!x.contains("<w:ins "), "{x}");
    assert_eq!(revisions(&x), revisions(&xml(&input))[1..]);
    assert_eq!(reviewed(&out, ReviewAction::Reject), "Hello world old end");
}

#[test]
fn a_deletion_inside_an_insertion_stays_as_it_is() {
    // Lan inserted "new text here"; someone then deleted "text" from it.
    let input = mini(&format!(
        r#"<w:p>{}<w:ins w:id="1" {A}>{}{}{}</w:ins>{}</w:p>"#,
        r("A "),
        r("new "),
        del(2, "text"),
        r(" here"),
        r(" B")
    ));
    let shown = "A new  here B";
    // Typed at the deleted text: in the insertion, never in the deletion.
    let (out, x) = edited_xml(&input, shown, "A new X here B");
    assert!(x.contains(&del(2, "text")), "{x}");
    assert_eq!(ins_text(&x), ["new X here"]);
    assert_eq!(reviewed(&out, ReviewAction::Accept), "A new X here B");
    assert_eq!(reviewed(&out, ReviewAction::Reject), "A  B");
    // Removing text on both sides of the deletion is refused.
    assert_eq!(
        refused(edit_paragraph_text(&input, 0, shown, "A newhere B")),
        ParaRefusal::TrackedInside
    );
}

#[test]
fn edits_across_a_revision_edge_are_refused() {
    let input = mixed();
    for new in [
        "Hello biXorld end",  // replaces the insertion's end and text after it
        "HelloXig world end", // replaces text before it and its start
        "Hello big worlnd",   // removes text around the deletion
    ] {
        assert_eq!(
            refused(edit_paragraph_text(&input, 0, FINAL, new)),
            ParaRefusal::TrackedInside,
            "{new}"
        );
    }
    // The paragraph itself is editable: the check passes.
    assert_eq!(check_paragraph(&input, 0, FINAL).unwrap().text, FINAL);
}

#[test]
fn the_markup_view_maps_onto_the_final_view() {
    let input = mixed();
    assert_eq!(check_paragraph(&input, 0, MARKUP).unwrap().text, MARKUP);
    // Typed after the deleted text: outside it.
    let out = edit(&input, 0, MARKUP, "Hello big world old Xend");
    assert_eq!(reviewed(&out, ReviewAction::Accept), "Hello big world Xend");
    assert_eq!(markup_texts(&out)[0], "Hello big world old Xend");
    // Typed before the deleted text: it stays before it.
    let out = edit(&input, 0, MARKUP, "Hello big world Xold end");
    assert_eq!(markup_texts(&out)[0], "Hello big world Xold end");
    // Enter at either edge of the deleted text keeps it on its side.
    for (at, want) in [
        (16, ["Hello big world ", "old end"]),
        (20, ["Hello big world old ", "end"]),
    ] {
        let split = split_paragraph(&input, 0, MARKUP, at).unwrap_or_else(|e| panic!("{e:?}"));
        assert_eq!(markup_texts(&gate(&input, &split.edited))[..2], want);
    }
    // "o" typed before the deleted "old" reads as typed inside it; it slides out.
    let out = edit(&input, 0, MARKUP, "Hello big world oold end");
    assert_eq!(reviewed(&out, ReviewAction::Accept), "Hello big world oend");
    for new in [
        "Hello big world oXld end",
        "Hello big worl end",
        "Hello big world end",
    ] {
        assert_eq!(
            refused(edit_paragraph_text(&input, 0, MARKUP, new)),
            ParaRefusal::TrackedInside,
            "{new}"
        );
    }
}

/// A bold run whose old formatting is recorded, in a paragraph whose properties changed.
fn format_changed() -> Vec<u8> {
    mini(&format!(
        r#"<w:p><w:pPr><w:jc w:val="center"/><w:pPrChange w:id="7" {A}><w:pPr/></w:pPrChange></w:pPr><w:r><w:rPr><w:b/><w:rPrChange w:id="8" {A}><w:rPr/></w:rPrChange></w:rPr><w:t>Bold text</w:t></w:r></w:p><w:p>{}</w:p>"#,
        r("Next")
    ))
}

fn change(json: &str) -> FormatChange {
    serde_json::from_str(json).unwrap()
}

fn span(i: u32, text: &str, a: usize, b: usize) -> Span {
    Span {
        from: i,
        from_text: text.into(),
        from_offset: a,
        to: i,
        to_text: text.into(),
        to_offset: b,
    }
}

#[test]
fn recorded_format_changes_stay_and_refuse_formatting() {
    let input = format_changed();
    let out = edit(&input, 0, "Bold text", "Bold new text");
    let x = xml(&out);
    assert!(
        x.contains("<w:rPrChange") && x.contains("<w:pPrChange"),
        "{x}"
    );
    // Enter in the run: both halves keep the recorded change; the paragraph's stays on it.
    let split = split_paragraph(&input, 0, "Bold text", 5).unwrap_or_else(|e| panic!("{e:?}"));
    let out = gate(&input, &split.edited);
    let x = xml(&out);
    assert_eq!(x.matches("<w:rPrChange").count(), 2, "{x}");
    assert_eq!(x.matches("<w:pPrChange").count(), 1, "{x}");
    assert_eq!(reviewed(&out, ReviewAction::Reject), "Bold \ntext\nNext");
    // Joining them back drops no recorded change; joining away the changed paragraph would.
    let joined = merge_paragraphs(&out, 0, "Bold ", "text").unwrap_or_else(|e| panic!("{e:?}"));
    gate(&out, &joined.edited);
    let next = mini(&format!(
        r#"<w:p>{}</w:p><w:p><w:pPr><w:pPrChange w:id="9" {A}><w:pPr/></w:pPrChange></w:pPr>{}</w:p>"#,
        r("First"),
        r("Second")
    ));
    assert_eq!(
        refused(merge_paragraphs(&next, 0, "First", "Second")),
        ParaRefusal::Tracked
    );
    // Formatting the run or the paragraph would rewrite the recorded old formatting.
    let fmt = |s: Span, c: &str| format_span(&input, &s, &change(c));
    assert_eq!(
        refused(fmt(span(0, "Bold text", 0, 4), r#"{"bold":false}"#)),
        ParaRefusal::Tracked
    );
    assert_eq!(
        refused(fmt(span(0, "Bold text", 0, 4), r#"{"align":"left"}"#)),
        ParaRefusal::Tracked
    );
    gate(
        &input,
        &fmt(span(1, "Next", 0, 4), r#"{"bold":true}"#)
            .unwrap()
            .edited,
    );
}

#[test]
fn formatting_goes_around_insertions() {
    let input = mixed();
    let fmt = |a: usize, b: usize, text: &str| {
        format_span(&input, &span(0, text, a, b), &change(r#"{"italic":true}"#))
    };
    let out = gate(&input, &fmt(0, 5, FINAL).unwrap().edited);
    assert_eq!(revisions(&xml(&out)), revisions(&xml(&input)));
    // Across the deletion in the final view: it stays as it is.
    let out = gate(&input, &fmt(10, 19, FINAL).unwrap().edited);
    assert_eq!(revisions(&xml(&out)), revisions(&xml(&input)));
    assert_eq!(refused(fmt(4, 8, FINAL)), ParaRefusal::TrackedInside);
    // The markup view: deleted text in the selection is refused, beside it is fine.
    assert_eq!(refused(fmt(10, 23, MARKUP)), ParaRefusal::TrackedInside);
    gate(&input, &fmt(20, 23, MARKUP).unwrap().edited);
}

#[test]
fn tracked_paragraph_marks_refuse_enter_and_join_not_typing() {
    let marked = mini(&format!(
        r#"<w:p><w:pPr><w:rPr><w:ins w:id="4" {A}/></w:rPr></w:pPr>{}</w:p><w:p>{}</w:p>"#,
        r("Text"),
        r("Next")
    ));
    let out = edit(&marked, 0, "Text", "Texts");
    assert!(xml(&out).contains(r#"<w:ins w:id="4""#));
    assert_eq!(
        refused(split_paragraph(&marked, 0, "Text", 2)),
        ParaRefusal::Tracked
    );
    assert_eq!(
        refused(merge_paragraphs(&marked, 0, "Text", "Next")),
        ParaRefusal::Tracked
    );
    // A whole paragraph inserted: its runs are inside `w:ins`, typed at its edges.
    let inserted = mini(&format!(
        r#"<w:p><w:pPr><w:rPr><w:ins w:id="5" {A}/></w:rPr></w:pPr>{}</w:p>"#,
        ins(6, "New")
    ));
    let out = edit(&inserted, 0, "New", "News");
    assert_eq!(reviewed(&out, ReviewAction::Accept), "News");
    // Backspace inside it removes the letter from the insertion (WTC1).
    let (out, x) = edited_xml(&inserted, "New", "Nw");
    assert_eq!(ins_text(&x), ["Nw"]);
    assert_eq!(reviewed(&out, ReviewAction::Reject), "");
}

#[test]
fn moves_are_revisions_too() {
    let input = mini(&format!(
        r#"<w:p>{}<w:moveFrom w:id="1" {A}><w:r><w:t>gone </w:t></w:r></w:moveFrom><w:moveTo w:id="2" {A}><w:r><w:t>here </w:t></w:r></w:moveTo>{}</w:p>"#,
        r("A "),
        r("B")
    ));
    assert_eq!(markup_texts(&input)[0], "A gone here B");
    let out = edit(&input, 0, "A here B", "A here xB");
    assert_eq!(reviewed(&out, ReviewAction::Accept), "A here xB");
    assert_eq!(reviewed(&out, ReviewAction::Reject), "A gone xB");
    // Typed inside the moved text: it stays in the move (WTC1).
    let (out, x) = edited_xml(&input, "A here B", "A hare B");
    assert!(
        x.contains(r#"<w:moveTo w:id="2""#) && ins_text(&x).is_empty(),
        "{x}"
    );
    assert_eq!(reviewed(&out, ReviewAction::Accept), "A hare B");
    assert_eq!(reviewed(&out, ReviewAction::Reject), "A gone B");
    assert_eq!(
        refused(edit_paragraph_text(
            &input,
            0,
            "A gone here B",
            "A goe here B"
        )),
        ParaRefusal::TrackedInside
    );
    edit(&input, 0, "A gone here B", "A gone here Bb");
    // At both edges of the moved-away text in the markup view (the type sweep's K26).
    let out = edit(&input, 0, "A gone here B", "A xgone here B");
    assert_eq!(markup_texts(&out)[0], "A xgone here B");
    let out = edit(&input, 0, "A gone here B", "A gone xhere B");
    assert_eq!(markup_texts(&out)[0], "A gone xhere B");
    let split = split_paragraph(&input, 0, "A gone here B", 2).unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(
        markup_texts(&gate(&input, &split.edited))[..2],
        ["A ", "gone here B"]
    );
}

#[test]
fn a_paragraph_whose_text_is_all_deleted() {
    let input = mini(&format!("<w:p>{}</w:p>", del(3, "Gone.")));
    assert_eq!(markup_texts(&input)[0], "Gone.");
    // Typed at the end of the markup view: after the deletion; at the start: before it.
    for new in ["Gone.x", "xGone."] {
        let out = edit(&input, 0, "Gone.", new);
        assert_eq!(markup_texts(&out)[0], new);
        let back = edit(&out, 0, new, "Gone.");
        assert_eq!(markup_texts(&back)[0], "Gone.");
    }
    // The final view reads it as empty.
    let out = edit(&input, 0, "", "x");
    assert_eq!(reviewed(&out, ReviewAction::Accept), "x");
}
