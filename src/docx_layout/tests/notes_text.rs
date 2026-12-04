//! F-w-edit WE2: footnote and endnote text is a caret target. The layout lists every note
//! paragraph as a story paragraph addressed by its notes part, the note's `w:id` and the
//! index inside the note, with fragments where the page draws it (the footnote area, the
//! endnotes after the text); edits through `ParaScope::Note` change only the notes part,
//! pass the gate, and the incremental layout equals a full one after each.

use super::super::{LayoutCache, PagedDocument, StoryKind, STORY_BASE};
use super::fixture::{note, note_ref, r, Fx, A4};
use super::{layout, page_text};
use crate::docx::owner_format::{format_span, FormatChange, Span};
use crate::docx::para_edit::{edit_paragraph_text, ParaError, ParaRefusal};
use crate::docx::para_split::{merge_paragraphs, split_paragraph};
use crate::docx::target::{within, ParaScope};
use crate::docx::test_support::{changed, part_text};
use crate::edit_docx::DocEdited;
use crate::gate_docx::verify_docx_edit;

const FOOT: &str = "word/footnotes.xml";
const END: &str = "word/endnotes.xml";

/// Footnote 1 (two paragraphs, the second with a bold word), footnote 2, endnote 1; the body
/// is a one-column section, then a two-column section whose paragraph references footnote 2.
fn doc() -> Vec<u8> {
    let body = format!(
        r#"<w:p>{}{}{}</w:p><w:p><w:pPr><w:sectPr>{A4}<w:type w:val="continuous"/></w:sectPr></w:pPr>{}{}</w:p><w:p>{}{}{}</w:p><w:p><w:pPr><w:sectPr>{A4}<w:cols w:num="2" w:space="720"/><w:type w:val="continuous"/></w:sectPr></w:pPr>{}</w:p>"#,
        r("", "Intro"),
        note_ref("footnote", 1),
        r("", " text."),
        r("", "Ends"),
        note_ref("endnote", 1),
        r("", "Two columns"),
        note_ref("footnote", 2),
        r("", " here."),
        r("", "Column end"),
    );
    let bold_second = r#"<w:p><w:r><w:t xml:space="preserve">Second </w:t></w:r><w:r><w:rPr><w:b/></w:rPr><w:t>bold</w:t></w:r><w:r><w:t xml:space="preserve"> part.</w:t></w:r></w:p>"#;
    let foot1 = note("footnote", 1, &["First note."])
        .replace("</w:footnote>", &format!("{bold_second}</w:footnote>"));
    Fx {
        body,
        sect: format!(r#"{A4}<w:type w:val="continuous"/>"#),
        footnotes: format!("{foot1}{}", note("footnote", 2, &["Column note."])),
        endnotes: note("endnote", 1, &["End note."]),
        ..Fx::default()
    }
    .build()
}

fn scope(part: &str, id: &str) -> ParaScope {
    ParaScope::Note {
        part: part.into(),
        id: id.into(),
    }
}

/// Story id of paragraph `index` of note `id` of `kind`.
fn sid(d: &PagedDocument, kind: StoryKind, id: &str, index: u32) -> usize {
    d.stories
        .iter()
        .position(|s| s.kind == kind && s.note.as_deref() == Some(id) && s.index == index)
        .unwrap_or_else(|| panic!("story {kind:?} {id}/{index}: {:?}", d.stories))
}

fn text(d: &PagedDocument, kind: StoryKind, id: &str, index: u32) -> String {
    d.stories[sid(d, kind, id, index)].text.clone()
}

/// The edit passed the gate, changed only `part`, and the cached layout equals a full one.
fn ok(input: &[u8], e: &DocEdited, part: &str, cache: &LayoutCache) -> Vec<u8> {
    let g = verify_docx_edit(input, &e.bytes, &e.scope, None);
    assert!(g.ok, "gate: {:?}", g.problems);
    assert_eq!(changed(input, &e.bytes), vec![part.to_string()]);
    let cached = cache.run(|| layout(&e.bytes));
    assert!(cached == layout(&e.bytes), "the incremental layout differs");
    e.bytes.clone()
}

fn refusal<T>(r: Result<T, ParaError>) -> ParaRefusal {
    match r {
        Err(ParaError::Refused(r)) => r,
        Err(ParaError::Failed(m)) => panic!("failed instead of refused: {m}"),
        Ok(_) => panic!("not refused"),
    }
}

#[test]
fn note_paragraphs_are_listed_and_drawn_where_the_page_shows_them() {
    let d = layout(&doc());
    let f0 = sid(&d, StoryKind::Footnote, "1", 0);
    assert_eq!(d.stories[f0].part.as_deref(), Some(FOOT));
    // The note's own mark reads as its label, as the page draws it.
    assert_eq!(text(&d, StoryKind::Footnote, "1", 0), "1First note.");
    assert_eq!(text(&d, StoryKind::Footnote, "1", 1), "Second bold part.");
    assert_eq!(text(&d, StoryKind::Footnote, "2", 0), "2Column note.");
    assert_eq!(text(&d, StoryKind::Endnote, "1", 0), "iEnd note.");
    let frag = |s: usize| {
        d.story_fragments
            .iter()
            .find(|f| f.paragraph == STORY_BASE + s as u32)
            .unwrap_or_else(|| panic!("no fragment for story {s}"))
    };
    let body_bottom = d
        .fragments
        .iter()
        .filter(|f| f.page == 0)
        .map(|f| f.rect.y + f.rect.h)
        .fold(0.0f32, f32::max);
    let (a, b) = (frag(f0), frag(sid(&d, StoryKind::Footnote, "1", 1)));
    assert!(a.rect.y > body_bottom && a.rect.y > 600.0, "{a:?}");
    assert!(b.rect.y > a.rect.y);
    assert_eq!(a.end as usize, "1First note.".chars().count());
    // The two-column page's note spans the text width, the endnote follows the text.
    let c = frag(sid(&d, StoryKind::Footnote, "2", 0));
    assert!(c.rect.y > 600.0 && c.rect.w > 300.0, "{c:?}");
    let e = frag(sid(&d, StoryKind::Endnote, "1", 0));
    assert_eq!(e.page as usize, d.pages.len() - 1);
    assert!(d
        .fragments
        .iter()
        .filter(|f| f.page == e.page)
        .all(|f| f.rect.y < e.rect.y));
    // Story fragments are grouped by page.
    assert!(d.story_fragments.windows(2).all(|w| w[0].page <= w[1].page));
}

#[test]
fn typing_enter_and_join_inside_a_footnote() {
    let cache = LayoutCache::new();
    let input = doc();
    cache.run(|| layout(&input));
    let s = scope(FOOT, "1");
    // Type after the label.
    let e = within(&s, || {
        edit_paragraph_text(&input, 0, "1First note.", "1First long note.")
    })
    .unwrap_or_else(|e| panic!("{e:?}"));
    let b1 = ok(&input, &e.edited, FOOT, &cache);
    let d = layout(&b1);
    assert_eq!(text(&d, StoryKind::Footnote, "1", 0), "1First long note.");
    assert!(page_text(&d.pages[0].list).contains("First long note."));
    // Enter in the middle, then Backspace joins again.
    let sp = within(&s, || split_paragraph(&b1, 0, "1First long note.", 6)).unwrap();
    let b2 = ok(&b1, &sp.edited, FOOT, &cache);
    let d = layout(&b2);
    assert_eq!(text(&d, StoryKind::Footnote, "1", 0), "1First");
    assert_eq!(text(&d, StoryKind::Footnote, "1", 1), " long note.");
    assert_eq!(text(&d, StoryKind::Footnote, "1", 2), "Second bold part.");
    let mg = within(&s, || merge_paragraphs(&b2, 0, "1First", " long note.")).unwrap();
    let b3 = ok(&b2, &mg.edited, FOOT, &cache);
    assert_eq!(
        text(&layout(&b3), StoryKind::Footnote, "1", 0),
        "1First long note."
    );
    // Joining the note's two paragraphs.
    let mg = within(&s, || {
        merge_paragraphs(&b3, 0, "1First long note.", "Second bold part.")
    })
    .unwrap();
    let b4 = ok(&b3, &mg.edited, FOOT, &cache);
    let d = layout(&b4);
    assert_eq!(
        text(&d, StoryKind::Footnote, "1", 0),
        "1First long note.Second bold part."
    );
    let xml = part_text(&b4, FOOT);
    assert_eq!(xml.matches("w:footnoteRef").count(), 2);
    assert!(xml.contains("<w:b/>"), "the bold run keeps its format");
    // The body is untouched.
    assert_eq!(
        part_text(&b4, "word/document.xml"),
        part_text(&input, "word/document.xml")
    );
}

#[test]
fn deleting_the_note_mark_is_refused() {
    let input = doc();
    let s = scope(FOOT, "1");
    let r = within(&s, || {
        edit_paragraph_text(&input, 0, "1First note.", "First note.")
    });
    assert_eq!(refusal(r), ParaRefusal::Note);
    // Backspace at the start of the note has no paragraph to join: the mark stays too.
    let r = within(&s, || split_paragraph(&input, 0, "1First note.", 0));
    if let Ok(sp) = r {
        let xml = part_text(&sp.edited.bytes, FOOT);
        assert_eq!(xml.matches("w:footnoteRef").count(), 2);
    }
}

#[test]
fn select_replace_and_bold_in_a_note() {
    let cache = LayoutCache::new();
    let input = doc();
    cache.run(|| layout(&input));
    let s = scope(FOOT, "1");
    let e = within(&s, || {
        edit_paragraph_text(&input, 1, "Second bold part.", "Second bold end.")
    })
    .unwrap();
    let b1 = ok(&input, &e.edited, FOOT, &cache);
    let span = Span {
        from: 0,
        from_text: "1First note.".into(),
        from_offset: 1,
        to: 0,
        to_text: "1First note.".into(),
        to_offset: 6,
    };
    let change = FormatChange {
        bold: Some(true),
        ..Default::default()
    };
    let f = within(&s, || format_span(&b1, &span, &change)).unwrap_or_else(|e| panic!("{e:?}"));
    let b2 = ok(&b1, &f.edited, FOOT, &cache);
    let xml = part_text(&b2, FOOT);
    assert_eq!(xml.matches("<w:b/>").count(), 2, "{xml}");
    assert_eq!(
        text(&layout(&b2), StoryKind::Footnote, "1", 1),
        "Second bold end."
    );
}

#[test]
fn typing_in_an_endnote_and_a_two_column_page_note() {
    let cache = LayoutCache::new();
    let input = doc();
    cache.run(|| layout(&input));
    let e = within(&scope(END, "1"), || {
        edit_paragraph_text(&input, 0, "iEnd note.", "iEnd note, edited.")
    })
    .unwrap_or_else(|e| panic!("{e:?}"));
    let b1 = ok(&input, &e.edited, END, &cache);
    assert_eq!(
        text(&layout(&b1), StoryKind::Endnote, "1", 0),
        "iEnd note, edited."
    );
    let e = within(&scope(FOOT, "2"), || {
        edit_paragraph_text(&b1, 0, "2Column note.", "2Column note typed.")
    })
    .unwrap();
    let b2 = ok(&b1, &e.edited, FOOT, &cache);
    let d = layout(&b2);
    assert_eq!(text(&d, StoryKind::Footnote, "2", 0), "2Column note typed.");
    assert!(d
        .pages
        .iter()
        .any(|p| page_text(&p.list).contains("Column note typed.")));
}

#[test]
fn a_separator_or_missing_note_is_not_addressable() {
    let input = doc();
    for id in ["-1", "0", "9"] {
        let r = within(&scope(FOOT, id), || edit_paragraph_text(&input, 0, "", "x"));
        assert!(r.is_err(), "note {id}");
    }
    let r = within(&scope("word/document.xml", "1"), || {
        edit_paragraph_text(&input, 0, "1First note.", "1x")
    });
    assert!(r.is_err());
}

#[test]
fn a_note_referenced_twice_is_not_edited() {
    // tai-lieu-ky-thuat (F-w-edit WE3): endnote 1 is referenced twice, so the page draws it
    // twice; an Enter in one copy changed both and the undo could not find its paragraphs.
    let body = format!(
        "<w:p>{}{}</w:p><w:p>{}{}</w:p>",
        r("", "One"),
        note_ref("endnote", 1),
        r("", "Two"),
        note_ref("endnote", 1),
    );
    let input = Fx {
        body,
        endnotes: note("endnote", 1, &["Shared."]),
        ..Fx::default()
    }
    .build();
    let s = scope(END, "1");
    let d = layout(&input);
    let shown = text(&d, StoryKind::Endnote, "1", 0);
    // Drawn at both references.
    let copies = d
        .stories
        .iter()
        .filter(|x| x.note.as_deref() == Some("1"))
        .count();
    assert_eq!(copies, 2, "{:?}", d.stories);
    // Every edit is refused: the copies read with different labels ("i", "ii"), so an edit
    // made in the second copy could not be undone, and Enter or a join moved the ids of the
    // copy after it.
    let r = within(&s, || split_paragraph(&input, 0, &shown, 2));
    assert_eq!(refusal(r), ParaRefusal::SharedNote);
    let r = within(&s, || merge_paragraphs(&input, 0, &shown, ""));
    assert_eq!(refusal(r), ParaRefusal::SharedNote);
    let typed = format!("{shown}!");
    let r = within(&s, || edit_paragraph_text(&input, 0, &shown, &typed));
    assert_eq!(refusal(r), ParaRefusal::SharedNote);
    let span = Span {
        from: 0,
        from_text: shown.clone(),
        from_offset: 1,
        to: 0,
        to_text: shown.clone(),
        to_offset: 4,
    };
    let change = FormatChange {
        bold: Some(true),
        ..Default::default()
    };
    let r = within(&s, || format_span(&input, &span, &change));
    assert_eq!(refusal(r), ParaRefusal::SharedNote);
}
