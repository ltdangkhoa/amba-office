//! BIN16: tracked changes accepted, rejected and typed, saved back into the `.doc` and checked
//! by the binary gate.

use super::super::test_writer::{revisions_doc, write};
use super::tests::{edit_body, part};
use super::*;
use crate::docx::review::{review_changes, ReviewAction, ReviewTarget};
use crate::edit_docx::edit_doc_with;

fn fixture() -> Vec<u8> {
    write(&revisions_doc())
}

fn docx(doc: &[u8]) -> Vec<u8> {
    crate::doc::convert(doc).unwrap().docx
}

/// The `w:id` of each `tag` revision of the body, in order.
fn ids(doc: &[u8], tag: &str) -> Vec<String> {
    let x = part(&docx(doc), "word/document.xml");
    let root = crate::ods::dom::parse(x.as_bytes()).unwrap();
    let mut out = Vec::new();
    fn walk(e: &crate::ods::dom::Element, tag: &str, out: &mut Vec<String>) {
        for c in e.elements() {
            if c.name == tag {
                out.push(c.attr("w:id").unwrap_or_default().to_string());
            }
            walk(c, tag, out);
        }
    }
    walk(&root, tag, &mut out);
    out
}

/// Reviews revision `id` through the app's save path (docx gate, `.doc` writer, binary gate).
fn review(doc: &[u8], action: ReviewAction, id: &str) -> Vec<u8> {
    edit_doc_with(
        doc,
        |twin: &[u8]| {
            review_changes(twin, action, &ReviewTarget::Ids(vec![id.to_string()]))
                .map(|r| r.edited)
                .map_err(|e| format!("{e:?}"))
        },
        |_| {},
    )
    .unwrap_or_else(|e| panic!("{e}"))
    .bytes
}

/// The paragraph texts of the body, with insertions in `+[..]` and deletions in `-[..]`.
fn texts(doc: &[u8]) -> Vec<String> {
    let m = crate::doc::convert(doc).unwrap();
    let x = part(&m.docx, "word/document.xml");
    let (blocks, _) = twin::body(x.as_bytes()).unwrap();
    blocks
        .iter()
        .map(|b| {
            let p = twin::para(&b.el).unwrap();
            p.runs
                .iter()
                .map(|(t, r)| {
                    let t = String::from_utf16_lossy(t);
                    match &r.rev {
                        Some(v) if v.del => format!("-[{t}]"),
                        Some(_) => format!("+[{t}]"),
                        None => t,
                    }
                })
                .collect()
        })
        .collect()
}

#[test]
fn the_fixture_reads_its_revisions() {
    let doc = fixture();
    assert_eq!(texts(&doc)[1], "Một +[thêm]-[ bớt]");
    assert_eq!(ids(&doc, "w:ins").len(), 2);
}

#[test]
fn accepting_and_rejecting_keeps_or_drops_the_runs() {
    let doc = fixture();
    let ins = ids(&doc, "w:ins");
    let a = review(&doc, ReviewAction::Accept, &ins[0]);
    assert_eq!(texts(&a)[1], "Một thêm-[ bớt]");
    assert_eq!(texts(&a)[2], "Hai +[mới]-[ cũ]");
    let del = ids(&a, "w:del");
    let b = review(&a, ReviewAction::Reject, &del[0]);
    assert_eq!(texts(&b)[1], "Một thêm bớt");
    let del = ids(&b, "w:del");
    let c = review(&b, ReviewAction::Accept, &del[0]);
    assert_eq!(texts(&c)[2], "Hai +[mới]");
    let ins = ids(&c, "w:ins");
    let d = review(&c, ReviewAction::Reject, &ins[0]);
    assert_eq!(texts(&d), vec!["Mở đầu", "Một thêm bớt", "Hai ", "Hết"]);
}

#[test]
fn tracked_typing_by_a_new_author_appends_the_author() {
    let doc = fixture();
    let base = docx(&doc);
    let edited = edit_body(&base, |x| {
        x.replacen(
            "<w:t xml:space=\"preserve\">Hết</w:t></w:r>",
            "<w:t xml:space=\"preserve\">Hết</w:t></w:r><w:ins w:id=\"90\" w:author=\"Chủ nhà\" \
             w:date=\"2026-11-29T10:15:42Z\"><w:r><w:t xml:space=\"preserve\"> rồi</w:t></w:r></w:ins>",
            1,
        )
    });
    assert_ne!(base, edited, "the fixture text was found");
    let s = save(&doc, &edited).unwrap_or_else(|e| panic!("{e}"));
    let g = gate::verify_save(&doc, &edited, &s.bytes);
    assert!(g.ok, "{:?}", g.problems);
    assert_eq!(texts(&s.bytes)[3], "Hết+[ rồi]");
    let body = part(&docx(&s.bytes), "word/document.xml");
    assert!(body.contains("w:author=\"Chủ nhà\" w:date=\"2026-11-29T10:15:00Z\""));
    assert!(body.contains("w:author=\"Minh\""));
}

#[test]
fn a_tracked_paragraph_mark_is_refused() {
    let doc = fixture();
    let base = docx(&doc);
    let edited = edit_body(&base, |x| {
        x.replacen(
            "<w:t xml:space=\"preserve\">Hết</w:t>",
            "<w:t xml:space=\"preserve\">Hết!</w:t>",
            1,
        )
        .replacen(
            "<w:p>",
            "<w:p><w:pPr><w:rPr><w:ins w:id=\"91\" w:author=\"Minh\"/></w:rPr></w:pPr>",
            1,
        )
    });
    let e = save(&doc, &edited).unwrap_err();
    assert_eq!(e.code, "doc_revision_unsupported", "{e}");
}

#[test]
fn a_dttm_round_trips() {
    let v = encode::dttm("2026-11-28T09:30");
    assert_eq!(v & !(7 << 29), crate::doc::test_stories::DTTM);
    assert_eq!(v >> 29, 6, "28 November 2026 is a Saturday");
}
