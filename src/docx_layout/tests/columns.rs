//! Text columns, footnotes and endnotes, and page fields in the body.

use super::fixture::{field, note, note_ref, p, r, Fx, A4};
use super::{layout, page_text, runs};
use crate::display::{Item, PathCmd};
use crate::docx_layout::PagedDocument;

const NORMAL: &str = r#"<w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/></w:style>"#;
const LEFT: f32 = 85.05;
const TEXT_W: f32 = 595.3 - 85.05 - 42.5;
const BOTTOM: f32 = 841.9 - 56.7;

fn doc(body: String, sect: String) -> PagedDocument {
    layout(
        &Fx {
            styles: NORMAL.into(),
            body,
            sect,
            ..Fx::default()
        }
        .build(),
    )
}

/// Straight lines drawn on a page: (x0, y0, x1, y1).
fn lines(d: &PagedDocument, page: usize) -> Vec<(f32, f32, f32, f32)> {
    d.pages[page]
        .list
        .items
        .iter()
        .filter_map(|i| match i {
            Item::StrokePath { path, .. } => match path.cmds.as_slice() {
                [PathCmd::MoveTo(x0, y0), PathCmd::LineTo(x1, y1)] => Some((*x0, *y0, *x1, *y1)),
                _ => None,
            },
            _ => None,
        })
        .collect()
}

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.05
}

#[test]
fn equal_columns_flow_with_separator_and_column_break() {
    let cols = format!(r#"{A4}<w:cols w:num="2" w:space="720" w:sep="1"/>"#);
    let mut body: String = (0..60).map(|i| p(None, "", &format!("Line {i}"))).collect();
    body.push_str(&format!(
        r#"<w:p>{}<w:r><w:br w:type="column"/></w:r>{}</w:p>"#,
        r("", "before break"),
        r("", "after break")
    ));
    let d = doc(body, cols);
    let col_w = (TEXT_W - 36.0) / 2.0;
    let first = d.place_of(0).unwrap();
    assert!(
        close(first.rect.x, LEFT) && close(first.rect.w, col_w),
        "{first:?}"
    );
    // The first column fills, then the text continues at the top of the second.
    let second: Vec<_> = d
        .fragments
        .iter()
        .filter(|f| f.page == 0 && close(f.rect.x, LEFT + col_w + 36.0))
        .collect();
    assert!(!second.is_empty());
    assert!(close(second[0].rect.y, first.rect.y), "{:?}", second[0]);
    // The separator: a vertical line in the middle of the gap.
    let mid = LEFT + col_w + 18.0;
    assert!(
        lines(&d, 0)
            .iter()
            .any(|(x0, y0, x1, y1)| close(*x0, mid) && close(*x1, mid) && y1 - y0 > 300.0),
        "{:?}",
        lines(&d, 0)
    );
    // A column break moves the rest of the paragraph to the next column (here: a page).
    let brk: Vec<_> = d.fragments.iter().filter(|f| f.paragraph == 60).collect();
    assert_eq!(brk.len(), 2);
    assert!(brk[1].page > brk[0].page || brk[1].rect.x > brk[0].rect.x + 100.0);
    assert!(close(brk[1].rect.y, 56.7));
}

#[test]
fn explicit_column_widths_are_scaled_to_the_text_width() {
    let cols = format!(
        r#"{A4}<w:cols w:num="2" w:equalWidth="0"><w:col w:w="2880" w:space="720"/><w:col w:w="5000"/></w:cols>"#
    );
    let body = format!(
        r#"{}<w:p>{}<w:r><w:br w:type="column"/></w:r>{}</w:p>"#,
        p(None, "", "narrow"),
        r("", "x"),
        r("", "wide")
    );
    let d = doc(body, cols);
    let k = TEXT_W / (144.0 + 36.0 + 250.0);
    let a = d.place_of(0).unwrap();
    assert!(close(a.rect.w, 144.0 * k), "{a:?}");
    let b = d
        .fragments
        .iter()
        .find(|f| f.paragraph == 1 && f.start > 0)
        .unwrap();
    assert!(
        close(b.rect.x, LEFT + 180.0 * k) && close(b.rect.w, 250.0 * k),
        "{b:?}"
    );
    assert_eq!(b.page, 0);
}

#[test]
fn columns_are_balanced_before_a_continuous_section() {
    let two = format!(r#"<w:sectPr>{A4}<w:cols w:num="2" w:space="720"/></w:sectPr>"#);
    let mut body: String = (0..9).map(|i| p(None, "", &format!("Item {i}"))).collect();
    body.push_str(&format!(
        r#"<w:p><w:pPr>{two}</w:pPr>{}</w:p>"#,
        r("", "Item 9")
    ));
    body.push_str(&p(None, "", "AFTER"));
    let d = doc(body, format!(r#"<w:type w:val="continuous"/>{A4}"#));
    assert_eq!(d.pages.len(), 1);
    let col_w = (TEXT_W - 36.0) / 2.0;
    let left: Vec<_> = (0..10u32)
        .filter(|&i| close(d.place_of(i).unwrap().rect.x, LEFT))
        .collect();
    let right: Vec<_> = (0..10u32)
        .filter(|&i| close(d.place_of(i).unwrap().rect.x, LEFT + col_w + 36.0))
        .collect();
    assert_eq!((left.len(), right.len()), (5, 5), "{left:?} {right:?}");
    // The next section starts below the longer column, across the full width.
    let bottom = (0..10u32)
        .map(|i| d.place_of(i).unwrap().rect.bottom())
        .fold(0.0f32, f32::max);
    let after = d.place_of(10).unwrap();
    assert!(
        after.rect.y >= bottom - 0.01 && after.rect.y < bottom + 30.0,
        "{after:?}"
    );
    assert!(close(after.rect.w, TEXT_W));
}

fn notes_doc(body: String, footnotes: String, endnotes: String, settings: &str) -> PagedDocument {
    layout(
        &Fx {
            styles: NORMAL.into(),
            body,
            footnotes,
            endnotes,
            settings: settings.into(),
            ..Fx::default()
        }
        .build(),
    )
}

#[test]
fn footnotes_sit_at_the_page_bottom_below_a_separator() {
    let body = format!(
        r#"<w:p>{}{}{}{}</w:p>{}"#,
        r("", "Revenue"),
        note_ref("footnote", 1),
        r("", " and costs"),
        note_ref("footnote", 2),
        p(None, "", "Next paragraph")
    );
    let notes = [
        note("footnote", 1, &["Note one."]),
        note("footnote", 2, &["Note two."]),
    ]
    .concat();
    let d = notes_doc(body, notes, String::new(), "");
    assert_eq!(d.pages.len(), 1);
    let rs = runs(&d.pages[0].list);
    let body_run = rs.iter().find(|g| g.text.starts_with("Revenue")).unwrap();
    let marks: Vec<_> = rs
        .iter()
        .filter(|g| (g.text == "1" || g.text == "2") && g.y < body_run.y + 1.0)
        .collect();
    assert_eq!(marks.len(), 2, "two superscript marks in the text");
    assert!(marks
        .iter()
        .all(|m| m.size < body_run.size && m.y < body_run.y));
    let one = rs.iter().find(|g| g.text.contains("Note one")).unwrap();
    let two = rs.iter().find(|g| g.text.contains("Note two")).unwrap();
    assert!(
        one.y > 700.0 && two.y > one.y && two.y < BOTTOM,
        "{} {}",
        one.y,
        two.y
    );
    // The separator: 144 pt from the left margin, above the notes.
    let sep = lines(&d, 0)
        .into_iter()
        .find(|(x0, y0, x1, y1)| close(*x0, LEFT) && close(*x1, LEFT + 144.0) && close(*y0, *y1))
        .expect("separator");
    assert!(sep.1 < one.y && sep.1 > 680.0);
    // The notes' own marks: "1" and "2" before their text.
    assert!(rs.iter().any(|g| g.text == "1" && g.y > sep.1));
}

#[test]
fn note_numbering_format_comes_from_the_settings() {
    let body = format!(
        "<w:p>{}{}{}</w:p>",
        r("", "A"),
        note_ref("footnote", 1),
        note_ref("footnote", 2)
    );
    let notes = [note("footnote", 1, &["x"]), note("footnote", 2, &["y"])].concat();
    let d = notes_doc(
        body,
        notes,
        String::new(),
        r#"<w:footnotePr><w:numFmt w:val="lowerRoman"/><w:numStart w:val="3"/></w:footnotePr>"#,
    );
    let text = page_text(&d.pages[0].list);
    assert!(text.starts_with("Aiiiiv"), "{text}");
}

#[test]
fn a_long_footnote_continues_on_the_next_page() {
    // Enough body text that the reference sits low on the first page.
    let mut body: String = (0..28).map(|i| p(None, "", &format!("Body {i}"))).collect();
    body.push_str(&format!(
        "<w:p>{}{}</w:p>",
        r("", "Ref"),
        note_ref("footnote", 1)
    ));
    body.push_str(&p(None, "", "Tail"));
    let lines_text: Vec<String> = (0..40).map(|i| format!("Footnote line {i}")).collect();
    let refs: Vec<&str> = lines_text.iter().map(String::as_str).collect();
    let d = notes_doc(body, note("footnote", 1, &refs), String::new(), "");
    assert!(d.pages.len() >= 2);
    let t0 = page_text(&d.pages[0].list);
    let t1 = page_text(&d.pages[1].list);
    assert!(t0.contains("Ref") && t0.contains("Footnote line 0"), "{t0}");
    assert!(t1.contains("Footnote line 39"), "{t1}");
    assert!(!t0.contains("Footnote line 39"));
    // Page 2 starts its notes with Word's continuation separator: the full text width.
    assert!(lines(&d, 1)
        .iter()
        .any(|(x0, y0, x1, y1)| close(*x0, LEFT) && close(*x1, LEFT + TEXT_W) && close(*y0, *y1)));
    // Body text never runs into the notes.
    let rs = runs(&d.pages[0].list);
    let note_top = rs
        .iter()
        .filter(|g| g.text.contains("Footnote line"))
        .map(|g| g.y)
        .fold(f32::MAX, f32::min);
    assert!(rs
        .iter()
        .filter(|g| g.text.starts_with("Body") || g.text == "Ref")
        .all(|g| g.y < note_top - 10.0));
}

#[test]
fn endnotes_follow_the_last_paragraph() {
    let body = format!(
        "<w:p>{}{}</w:p>{}",
        r("", "Claim"),
        note_ref("endnote", 1),
        p(None, "", "Last body paragraph")
    );
    let d = notes_doc(
        body,
        String::new(),
        note("endnote", 1, &["The source."]),
        "",
    );
    let rs = runs(&d.pages[0].list);
    let last = rs.iter().find(|g| g.text.contains("Last body")).unwrap();
    let src = rs.iter().find(|g| g.text.contains("The source")).unwrap();
    assert!(src.y > last.y);
    // Endnotes are numbered i, ii, ... by default.
    assert!(rs.iter().filter(|g| g.text == "i").count() >= 2);
}

#[test]
fn page_fields_in_the_body_show_the_real_page() {
    let body = format!(
        r#"{}<w:p><w:r><w:br w:type="page"/></w:r>{}{}{}{}</w:p>"#,
        p(None, "", "first"),
        r("", "Page "),
        field("PAGE", "7"),
        r("", " of "),
        field("NUMPAGES", "9")
    );
    let d = doc(body, A4.into());
    assert_eq!(d.pages.len(), 2);
    assert_eq!(page_text(&d.pages[1].list), "Page 2 of 2");
}

/// A section ending in `two` (section properties) whose text carries a footnote, then a
/// continuous section with `AFTER`, plus `filler` plain paragraphs before the note.
fn continuous_after_notes(cols: u32, filler: usize, with_note: bool) -> PagedDocument {
    let sect = format!(r#"<w:sectPr>{A4}<w:cols w:num="{cols}" w:space="720"/></w:sectPr>"#);
    let mut body = String::new();
    if with_note {
        body.push_str(&format!(
            r#"<w:p>{}{}</w:p>"#,
            r("", "Noted"),
            note_ref("footnote", 1)
        ));
    }
    for i in 0..filler {
        body.push_str(&p(None, "", &format!("Filler {i}")));
    }
    body.push_str(&format!(
        r#"<w:p><w:pPr>{sect}</w:pPr>{}</w:p>"#,
        r("", "END")
    ));
    body.push_str(&p(None, "", "AFTER"));
    let notes = if with_note {
        note("footnote", 1, &["The note."])
    } else {
        String::new()
    };
    layout(
        &Fx {
            styles: NORMAL.into(),
            body,
            footnotes: notes,
            sect: format!(r#"<w:type w:val="continuous"/>{A4}"#),
            ..Fx::default()
        }
        .build(),
    )
}

fn page_of(d: &PagedDocument, text: &str) -> usize {
    d.pages
        .iter()
        .position(|pg| page_text(&pg.list).contains(text))
        .unwrap_or_else(|| panic!("{text} not laid out"))
}

#[test]
fn a_continuous_section_starts_a_new_page_after_a_page_with_footnotes() {
    // As the reference renderer: the footnotes of the page close it, one column or several.
    for cols in [1, 2] {
        let d = continuous_after_notes(cols, 0, true);
        assert_eq!(d.pages.len(), 2, "{cols} columns");
        assert_eq!(
            (page_of(&d, "END"), page_of(&d, "AFTER")),
            (0, 1),
            "{cols} columns"
        );
        assert!(page_text(&d.pages[0].list).contains("The note."));
    }
    // Two columns are not balanced then: the short section stays in the first column.
    let d = continuous_after_notes(2, 0, true);
    let x = |i: u32| d.place_of(i).unwrap().rect.x;
    assert!(close(x(0), LEFT) && close(x(1), LEFT), "{} {}", x(0), x(1));
    // Without a note the continuous section stays on the page.
    let d = continuous_after_notes(2, 0, false);
    assert_eq!((d.pages.len(), page_of(&d, "AFTER")), (1, 0));
}

#[test]
fn notes_on_an_earlier_page_do_not_move_a_continuous_section() {
    // The note is on page 1, the section break on page 2 (no notes there): no new page.
    let d = continuous_after_notes(1, 50, true);
    let end = page_of(&d, "END");
    assert!(end >= 1, "the break is on a later page");
    assert_eq!(page_of(&d, "AFTER"), end);
    assert!(page_text(&d.pages[0].list).contains("The note."));
}

#[test]
fn a_note_in_the_second_column_stays_below_the_first_column() {
    // luan-van-dai (F-w-edit WE4): the footnote area spans the text width; notes referenced
    // in column 2 rose over the lines column 1 already held, and the page drew body text
    // over the notes (a click there found the note's fragment, not the paragraph's).
    let mut body = String::new();
    for k in 0..36 {
        body.push_str(&p(None, "", &format!("Filler line {k}")));
    }
    for k in 1..=6u32 {
        body.push_str(&format!(
            "<w:p>{}{}</w:p>",
            r("", &format!("Column two {k}")),
            note_ref("footnote", k)
        ));
    }
    let notes: String = (1..=6u32)
        .map(|k| {
            note(
                "footnote",
                k,
                &[
                    "A note long enough to take a line.",
                    "Its second paragraph.",
                ],
            )
        })
        .collect();
    let d = layout(
        &Fx {
            styles: NORMAL.into(),
            body,
            sect: format!(r#"{A4}<w:cols w:num="2" w:space="720"/>"#),
            footnotes: notes,
            ..Fx::default()
        }
        .build(),
    );
    let mut seen = 0;
    for page in 0..d.pages.len() as u32 {
        let notes_top = d
            .story_fragments
            .iter()
            .filter(|f| f.page == page)
            .map(|f| f.rect.y)
            .fold(f32::INFINITY, f32::min);
        if notes_top.is_finite() {
            seen += 1;
        }
        for f in d.fragments.iter().filter(|f| f.page == page) {
            assert!(
                f.rect.y + f.rect.h <= notes_top + 0.5,
                "page {page}: paragraph {} reaches {} below the notes' top {notes_top}",
                f.paragraph,
                f.rect.y + f.rect.h
            );
        }
    }
    assert!(seen > 0, "the notes are drawn");
}
