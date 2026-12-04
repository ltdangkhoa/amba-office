//! BIN16: comments edited, inserted and deleted, saved back into the `.doc` and checked by the
//! binary gate.

use super::super::test_writer::{comments_doc, notes_doc, stories_doc, write};
use super::tests::{edit_body, edit_part, part};
use super::*;
use crate::docx::owner_comment::{add_comment, delete_comment, set_comment_done, Byline};
use crate::docx::owner_format::Span;
use crate::edit_docx::edit_doc_with;
use crate::ods::dom::{self, Element};

fn fixture() -> Vec<u8> {
    write(&comments_doc())
}

fn docx(doc: &[u8]) -> Vec<u8> {
    crate::doc::convert(doc).unwrap().docx
}

/// Runs a docx edit of the twin through the app's save path (docx gate, `.doc` writer,
/// binary gate).
fn through(
    doc: &[u8],
    f: impl Fn(&[u8]) -> Result<crate::edit_docx::DocEdited, String>,
) -> Result<Vec<u8>, String> {
    edit_doc_with(doc, |twin: &[u8]| f(twin), |_| {})
        .map(|s| s.bytes)
        .map_err(|e| e.to_string())
}

const BY: Byline = Byline {
    author: "Hà",
    date: "2026-11-30T09:15:00Z",
};

/// A comment on characters `from..to` of body paragraph `index` (reading `text`).
fn add(doc: &[u8], index: u32, text: &str, from: usize, to: usize, what: &str) -> Vec<u8> {
    let span = Span {
        from: index,
        from_text: text.into(),
        from_offset: from,
        to: index,
        to_text: text.into(),
        to_offset: to,
    };
    through(doc, |t| {
        add_comment(t, &span, what, &BY)
            .map(|w| w.edited)
            .map_err(|e| format!("{e:?}"))
    })
    .unwrap_or_else(|e| panic!("{e}"))
}

/// Saves a raw edit of the twin through the gate.
fn raw(doc: &[u8], edited: Vec<u8>) -> Vec<u8> {
    let s = save(doc, &edited).unwrap_or_else(|e| panic!("{e}"));
    let g = gate::verify_save(doc, &edited, &s.bytes);
    assert!(g.ok, "{:?}", g.problems);
    s.bytes
}

fn text_of(e: &Element, s: &mut String) {
    for k in e.elements() {
        if k.name == "w:t" {
            s.push_str(&k.text());
        } else {
            text_of(k, s);
        }
    }
}

/// Each comment of the file read back, in reference order: author, initials, text and the
/// body text its range covers.
fn comments(doc: &[u8]) -> Vec<(String, String, String, String)> {
    let d = docx(doc);
    let body = dom::parse(part(&d, "word/document.xml").as_bytes()).unwrap();
    // Walk the body in order: the text inside each open range, and the reference order.
    fn walk(
        e: &Element,
        open: &mut Vec<(String, String)>,
        done: &mut Vec<(String, String)>,
        order: &mut Vec<String>,
    ) {
        for k in e.elements() {
            let id = k.attr("w:id").unwrap_or_default().to_string();
            match k.name.as_str() {
                "w:commentRangeStart" => open.push((id, String::new())),
                "w:commentRangeEnd" => {
                    if let Some(i) = open.iter().position(|o| o.0 == id) {
                        done.push(open.remove(i));
                    }
                }
                "w:commentReference" => order.push(id),
                "w:t" => open.iter_mut().for_each(|o| o.1.push_str(&k.text())),
                _ => walk(k, open, done, order),
            }
        }
    }
    let (mut open, mut done, mut order) = (Vec::new(), Vec::new(), Vec::new());
    walk(&body, &mut open, &mut done, &mut order);
    let xml = dom::parse(part(&d, "word/comments.xml").as_bytes()).unwrap();
    order
        .iter()
        .map(|id| {
            let c = xml.elements().find(|c| c.attr("w:id") == Some(id)).unwrap();
            let mut t = String::new();
            text_of(c, &mut t);
            let range = done
                .iter()
                .find(|d| &d.0 == id)
                .map(|d| d.1.clone())
                .unwrap_or_default();
            let a = |n| c.attr(n).unwrap_or_default().to_string();
            (a("w:author"), a("w:initials"), t, range)
        })
        .collect()
}

fn c(a: &str, i: &str, t: &str, r: &str) -> (String, String, String, String) {
    (a.into(), i.into(), t.into(), r.into())
}

fn footnote_story(doc: &[u8]) -> String {
    part(&docx(doc), "word/footnotes.xml")
}

#[test]
fn the_fixture_reads_two_comments() {
    assert_eq!(
        comments(&fixture()),
        vec![
            c("Lan", "L", "Cần kiểm tra số liệu.", "ghi chú"),
            c("Minh", "M", "Ai viết đoạn này?", ""),
        ]
    );
}

#[test]
fn the_text_of_an_existing_comment_is_edited() {
    let doc = fixture();
    let edited = edit_part(&docx(&doc), "word/comments.xml", |x| {
        x.replace("Ai viết đoạn này?", "Ai viết đoạn này, năm nào?")
    });
    let out = raw(&doc, edited);
    assert_eq!(
        comments(&out)[1],
        c("Minh", "M", "Ai viết đoạn này, năm nào?", "")
    );
    assert_eq!(comments(&out)[0], comments(&doc)[0]);
    assert_eq!(footnote_story(&out), footnote_story(&doc));
}

#[test]
fn a_comment_is_inserted_with_its_range_and_new_author() {
    let doc = fixture();
    // "Mở đầu" opens with the new comment, on "đầu": it becomes the first comment.
    let out = add(&doc, 0, "Mở đầu", 3, 6, "Nguồn ở đâu?");
    assert_eq!(
        comments(&out),
        vec![
            c("Hà", "H", "Nguồn ở đâu?", "đầu"),
            c("Lan", "L", "Cần kiểm tra số liệu.", "ghi chú"),
            c("Minh", "M", "Ai viết đoạn này?", ""),
        ]
    );
    assert_eq!(footnote_story(&out), footnote_story(&doc));
    // A second comment by the same author, at a caret after the others.
    let out = add(&out, 3, "Hết", 3, 3, "Xong.");
    let all = comments(&out);
    assert_eq!(all.len(), 4);
    assert_eq!(all[3], c("Hà", "H", "Xong.", ""));
}

#[test]
fn a_comment_is_deleted_and_the_others_keep_their_ranges() {
    let doc = fixture();
    let out = through(&doc, |t| {
        delete_comment(t, "1")
            .map(|w| w.edited)
            .map_err(|e| format!("{e:?}"))
    })
    .unwrap();
    assert_eq!(
        comments(&out),
        vec![c("Lan", "L", "Cần kiểm tra số liệu.", "ghi chú")]
    );
    // Then the first one is deleted too: the last comment of a file stays.
    let err = through(&out, |t| {
        delete_comment(t, "0")
            .map(|w| w.edited)
            .map_err(|e| format!("{e:?}"))
    })
    .unwrap_err();
    assert!(err.contains("doc_comment_unsupported"), "{err}");
}

#[test]
fn typing_inside_a_comment_range_moves_its_marks() {
    let doc = fixture();
    let edited = edit_body(&docx(&doc), |x| x.replace("ghi chú", "ghi chú này"));
    let out = raw(&doc, edited);
    assert_eq!(comments(&out)[0].3, "ghi chú này");
    let edited = edit_body(&docx(&out), |x| x.replace("Đoạn có ", "Một đoạn có "));
    let out = raw(&out, edited);
    assert_eq!(comments(&out)[0].3, "ghi chú này");
    assert_eq!(comments(&out)[1], comments(&doc)[1]);
}

#[test]
fn unchanged_comments_keep_the_original_bytes() {
    let doc = fixture();
    let s = save(&doc, &docx(&doc)).unwrap();
    assert!(s.report.unchanged);
    assert_eq!(s.bytes, doc);
}

#[test]
fn the_first_comment_and_resolved_comments_are_refused() {
    let first = write(&notes_doc());
    let span = Span {
        from: 0,
        from_text: "Mở đầu".into(),
        from_offset: 0,
        to: 0,
        to_text: "Mở đầu".into(),
        to_offset: 2,
    };
    let err = through(&first, |t| {
        add_comment(t, &span, "Mới", &BY)
            .map(|w| w.edited)
            .map_err(|e| format!("{e:?}"))
    })
    .unwrap_err();
    assert!(err.contains("doc_comment_unsupported"), "{err}");
    let err = through(&fixture(), |t| {
        set_comment_done(t, "0", true)
            .map(|w| w.edited)
            .map_err(|e| format!("{e:?}"))
    })
    .unwrap_err();
    assert!(err.contains("resolved comments"), "{err}");
}

#[test]
fn typing_beside_a_comment_with_fields_elsewhere_saves() {
    // The stories fixture: typing in the paragraph that holds the comment.
    let doc = write(&stories_doc());
    let edited = edit_body(&docx(&doc), |x| x.replace("Đoạn có ", "Đoạn này có "));
    let out = raw(&doc, edited);
    assert_eq!(comments(&out)[0].3, "ghi chú");
}

#[test]
fn comment_tables_keep_tags_and_add_authors() {
    let doc = fixture();
    let out = add(&doc, 2, "Câu hỏi", 0, 3, "Rõ hơn?");
    let f = crate::cfb::Compound::open(&out, &crate::cfb::Limits::default()).unwrap();
    let st = streams(&f).unwrap();
    let fib = Fib::parse(&st.wd).unwrap();
    use crate::doc::fib::pair as fp;
    let atrd = comments::atrds(&st.table, fib.pair(fp::PLCFAND_REF));
    let tags: Vec<i32> = atrd
        .iter()
        .map(|a| crate::doc::plc::i32_at(a, 26).unwrap())
        .collect();
    // Lan's range keeps tag 1; the new ranged comment gets the next one; Minh has none.
    assert_eq!(tags, vec![1, 2, -1]);
    let (fc, lcb) = fib.pair(fp::GRP_XST_ATN_OWNERS);
    let owners = &st.table[fc as usize..(fc + lcb) as usize];
    let names: Vec<u16> = owners
        .chunks(2)
        .map(|b| u16::from_le_bytes([b[0], b[1]]))
        .collect();
    assert!(String::from_utf16_lossy(&names).ends_with("Hà"));
}
