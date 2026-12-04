//! Replace in the page view (WR1): every match of several paragraphs in one edit, formatting
//! kept inside a run, a picture next to a match byte-identical, tracked and other refused
//! matches skipped and counted with their paragraph unchanged.

use super::*;
use crate::docx::owner_image::insert_image;
use crate::docx::para_split::merge_paragraphs;
use crate::docx::para_tracked::tests::{ins, r};
use crate::docx::test_support::{changed, mini, part_text, texts};
use crate::gate_docx::verify_docx_edit;

fn m(index: u32, expected: &str, ranges: &[(usize, usize)]) -> ParaMatches {
    ParaMatches {
        index,
        expected: expected.into(),
        ranges: ranges.to_vec(),
    }
}

/// Every `needle` of `text` as character ranges.
fn all(text: &str, needle: &str) -> Vec<(usize, usize)> {
    let n = needle.chars().count();
    text.match_indices(needle)
        .map(|(b, _)| {
            let s = text[..b].chars().count();
            (s, s + n)
        })
        .collect()
}

fn replaced(input: &[u8], paras: &[ParaMatches], with: &str) -> (Vec<u8>, ReplaceCounts) {
    let (edited, counts) = replace_matches(input, paras, with).expect("replace");
    let e = edited.expect("something replaced");
    let g = verify_docx_edit(input, &e.bytes, &e.scope, None);
    assert!(g.ok, "gate: {:?}", g.problems);
    assert_eq!(
        changed(input, &e.bytes),
        vec!["word/document.xml".to_string()]
    );
    (e.bytes, counts)
}

#[test]
fn every_match_of_several_paragraphs_in_one_edit() {
    let p0 = "Giới thiệu: đoạn 1, đoạn 2";
    let p2 = "Phạm vi: đoạn 3";
    let input = mini(&format!(
        "<w:p>{}</w:p><w:p>{}</w:p><w:p>{}</w:p>",
        r(p0),
        r("Không có"),
        r(p2)
    ));
    let (out, c) = replaced(
        &input,
        &[m(0, p0, &all(p0, "đoạn")), m(2, p2, &all(p2, "đoạn"))],
        "phần",
    );
    assert_eq!(
        c,
        ReplaceCounts {
            replaced: 3,
            skipped_tracked: 0,
            skipped_other: 0
        }
    );
    assert_eq!(
        texts(&out),
        "Giới thiệu: phần 1, phần 2\nKhông có\nPhạm vi: phần 3"
    );
}

#[test]
fn a_match_inside_a_run_keeps_that_run_and_a_match_across_runs_takes_its_first_character() {
    let b =
        |t: &str| format!(r#"<w:r><w:rPr><w:b/></w:rPr><w:t xml:space="preserve">{t}</w:t></w:r>"#);
    let i =
        |t: &str| format!(r#"<w:r><w:rPr><w:i/></w:rPr><w:t xml:space="preserve">{t}</w:t></w:r>"#);
    // "a đoạn b đo|ạn c": the first match bold, the second across bold and italic.
    let text = "a đoạn b đoạn c";
    let input = mini(&format!(
        "<w:p>{}{}{}{}</w:p>",
        r("a "),
        b("đoạn b đo"),
        i("ạn"),
        r(" c")
    ));
    let (out, c) = replaced(&input, &[m(0, text, &all(text, "đoạn"))], "phần");
    assert_eq!(c.replaced, 2);
    assert_eq!(texts(&out), "a phần b phần c");
    let xml = part_text(&out, "word/document.xml");
    let bold: String = xml
        .split(r#"<w:r><w:rPr><w:b/></w:rPr><w:t xml:space="preserve">"#)
        .skip(1)
        .map(|s| &s[..s.find("</w:t>").unwrap()])
        .collect();
    assert_eq!(bold, "phần b phần", "{xml}");
    assert!(
        !xml.contains("<w:i/>"),
        "the italic piece went with the match: {xml}"
    );
}

fn png() -> Vec<u8> {
    let mut pm = tiny_skia::Pixmap::new(30, 20).unwrap();
    pm.fill(tiny_skia::Color::from_rgba8(20, 120, 200, 255));
    pm.encode_png().unwrap()
}

fn gated(before: &[u8], e: &DocEdited) -> Vec<u8> {
    let g = verify_docx_edit(before, &e.bytes, &e.scope, None);
    assert!(g.ok, "gate: {:?}", g.problems);
    e.bytes.clone()
}

/// The XML of the run holding the picture.
fn picture_run(bytes: &[u8]) -> String {
    let xml = part_text(bytes, "word/document.xml");
    let d = xml.find("<w:drawing").expect("a picture");
    let start = xml[..d]
        .rfind("<w:r>")
        .or_else(|| xml[..d].rfind("<w:r "))
        .unwrap();
    let end = d + xml[d..].find("</w:r>").unwrap() + "</w:r>".len();
    xml[start..end].to_string()
}

#[test]
fn a_match_next_to_a_picture_leaves_its_run_byte_identical_and_a_picture_is_never_matched() {
    let body = r#"<w:p><w:r><w:t>Hello world</w:t></w:r></w:p><w:p><w:r><w:t>x</w:t></w:r></w:p>"#;
    let input = mini(body);
    let one = gated(
        &input,
        &insert_image(&input, 0, "Hello world", 5, &png())
            .expect("insert")
            .edited,
    );
    let pic = PIC_CH.to_string();
    let two = gated(
        &one,
        &merge_paragraphs(&one, 0, "Hello", &pic)
            .expect("merge")
            .edited,
    );
    let doc = gated(
        &two,
        &merge_paragraphs(&two, 0, &format!("Hello{pic}"), " world")
            .expect("merge")
            .edited,
    );
    let text = format!("Hello{pic} world");
    let before = picture_run(&doc);
    // "Hello" ends at the picture, " wo" starts right after it, "o￼ " holds it.
    let (out, c) = replaced(&doc, &[m(0, &text, &[(0, 5), (4, 7), (6, 9)])], "Q");
    assert_eq!(
        c,
        ReplaceCounts {
            replaced: 2,
            skipped_tracked: 0,
            skipped_other: 1
        }
    );
    assert_eq!(picture_run(&out), before);
    assert_eq!(
        texts(&out),
        "QQrld\nx",
        "the picture has no text of its own here"
    );
}

#[test]
fn tracked_matches_are_skipped_and_counted_and_their_paragraph_kept() {
    // "Sửa đo[ạn] này": the match runs into a tracked insertion; paragraph 1 is plain.
    let p0 = "Sửa đoạn này";
    let p1 = "Một đoạn khác";
    let input = mini(&format!(
        "<w:p>{}{}{}</w:p><w:p>{}</w:p>",
        r("Sửa đo"),
        ins(1, "ạn"),
        r(" này"),
        r(p1)
    ));
    let before = part_text(&input, "word/document.xml");
    let first = before[before.find("<w:p>").unwrap()..before.find("</w:p>").unwrap()].to_string();
    let (out, c) = replaced(
        &input,
        &[m(0, p0, &all(p0, "đoạn")), m(1, p1, &all(p1, "đoạn"))],
        "phần",
    );
    assert_eq!(
        c,
        ReplaceCounts {
            replaced: 1,
            skipped_tracked: 1,
            skipped_other: 0
        }
    );
    let xml = part_text(&out, "word/document.xml");
    assert!(xml.contains(&first), "the tracked paragraph changed: {xml}");
    assert!(texts(&out).ends_with("Một phần khác"));
}

#[test]
fn nothing_replaced_writes_nothing_and_bad_text_is_refused() {
    let p0 = "Sửa đoạn này";
    let input = mini(&format!(
        "<w:p>{}{}{}</w:p>",
        r("Sửa đo"),
        ins(1, "ạn"),
        r(" này")
    ));
    let (edited, c) = replace_matches(&input, &[m(0, p0, &all(p0, "đoạn"))], "phần").unwrap();
    assert!(edited.is_none());
    assert_eq!(c.skipped_tracked, 1);
    // A match wholly inside a tracked insertion is left alone too (typing there is not).
    let inside = mini(&format!("<w:p>{}{}</w:p>", r("Sửa "), ins(2, "đoạn này")));
    let (edited, c) = replace_matches(&inside, &[m(0, p0, &all(p0, "đoạn"))], "phần").unwrap();
    assert!(edited.is_none());
    assert_eq!(c.skipped_tracked, 1);
    assert_eq!(
        replace_matches(&input, &[m(0, p0, &[(4, 8)])], "a\nb").err(),
        Some(ParaRefusal::BadText.into())
    );
    // A paragraph read differently from the file (stale view) is refused, not guessed.
    let (edited, c) = replace_matches(&input, &[m(0, "Sửa khác", &[(4, 8)])], "x").unwrap();
    assert!(edited.is_none());
    assert_eq!(c.replaced, 0);
}
