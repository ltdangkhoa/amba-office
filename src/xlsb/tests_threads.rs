//! Threaded comments saved into `.xlsb`: a reply turns a plain note into a thread (the
//! parts are created), replies, edits, resolve and reopen on an existing thread, delete,
//! every save through the binary gate, and what still refuses.

use serde_json::json;

use super::save::entries;
use super::test_writer::*;
use super::tests_rich::{book_with, noted_book, ops, part, save, REL, S2};
use crate::xlsx::threads::CommentThread;

const SHEET_RELS: &str = "xl/worksheets/_rels/sheet2.bin.rels";
const THREAD: &str = "xl/threadedComments/threadedComment1.xml";
const PERSONS: &str = "xl/persons/person.xml";
const BOOK_RELS: &str = "xl/_rels/workbook.bin.rels";
const TYPES: &str = "[Content_Types].xml";
const TOP: &str = "{5C2D3A10-1B2C-4D3E-8F90-A1B2C3D4E5F6}";

fn text(bytes: &[u8], name: &str) -> String {
    String::from_utf8(part(bytes, name)).unwrap()
}

fn has(bytes: &[u8], name: &str) -> bool {
    entries(bytes).unwrap().iter().any(|e| e.0 == name)
}

/// The threads of sheet `S2` and its legacy notes (cell, author, text) as stored, read back
/// through the converter.
fn read_back(bytes: &[u8]) -> (Vec<CommentThread>, Vec<super::notes_out::Key>) {
    let twin = super::convert(bytes).unwrap().xlsx;
    let mut wb = crate::xlsx::Workbook::open(twin.clone()).unwrap();
    let part = wb.sheet_part(S2).unwrap();
    let threads = wb.read_threads(&part).unwrap();
    let notes = super::notes_out::keys(&wb.read_legacy_notes(&part).unwrap().comments);
    let issues = crate::verifier::checks::package_issues(
        &crate::verifier::package::read_all(&twin).unwrap(),
    );
    assert!(issues.is_empty(), "{issues:?}");
    (threads, notes)
}

fn entry(author: &str, text: &str) -> (String, String) {
    (author.into(), text.into())
}

fn entries_of(t: &CommentThread) -> Vec<(String, String)> {
    t.entries
        .iter()
        .map(|e| (e.author.clone(), e.text.clone()))
        .collect()
}

fn calamine_opens(bytes: &[u8]) {
    use calamine::Reader;
    let mut wb = calamine::Xlsb::new(std::io::Cursor::new(bytes.to_vec())).unwrap();
    for name in wb.sheet_names() {
        wb.worksheet_range(&name).unwrap();
    }
}

/// "Chi tiết" with a thread on A2 the way Excel writes one: the thread part related from
/// the sheet, the persons part from the workbook, both with overrides, and the legacy note
/// authored `tc={id}`.
fn threaded_book() -> Vec<u8> {
    let rels = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{REL}/comments" Target="../comments1.bin"/><Relationship Id="rId2" Type="http://schemas.microsoft.com/office/2017/10/relationships/threadedComment" Target="../threadedComments/threadedComment1.xml"/><Relationship Id="rId3" Type="{REL}/vmlDrawing" Target="../drawings/vmlDrawing1.vml"/></Relationships>"#
    );
    let thread = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><ThreadedComments xmlns="http://schemas.microsoft.com/office/spreadsheetml/2018/threadedcomments" xmlns:x="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><threadedComment ref="A2" dT="2026-11-30T08:00:00.00" personId="{{P1}}" id="{TOP}"><text>Số liệu tạm</text></threadedComment></ThreadedComments>"#
    );
    let persons = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><personList xmlns="http://schemas.microsoft.com/office/spreadsheetml/2018/threadedcomments" xmlns:x="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><person displayName="Kế toán" id="{P1}" userId="Kế toán" providerId="None"/></personList>"#;
    let author = format!("tc={TOP}");
    let fallback = "[Threaded comment]\n\nComment:\n    Số liệu tạm";
    let mut s2 = sample_sheet2();
    s2.tail = vec![rec(0x0227, &B::new().wide("rId3").0)];
    let vml = crate::xlsx::notes::new_vml(&crate::xlsx::notes::shape_xml(1025, 1, 0));
    let base = book_with(
        s2,
        &[
            ("xl/drawings/vmlDrawing1.vml".into(), vml.into_bytes()),
            (SHEET_RELS.into(), rels.into_bytes()),
            (
                "xl/comments1.bin".into(),
                comments_part(&author, (1, 0), fallback),
            ),
            (THREAD.into(), thread.into_bytes()),
            (PERSONS.into(), persons.as_bytes().to_vec()),
        ],
    );
    let mut parts = entries(&base).unwrap();
    for (name, data) in parts.iter_mut() {
        let s = String::from_utf8_lossy(data).into_owned();
        if name == TYPES {
            let extra = r#"<Override PartName="/xl/comments1.bin" ContentType="application/vnd.ms-excel.comments"/><Override PartName="/xl/threadedComments/threadedComment1.xml" ContentType="application/vnd.ms-excel.threadedcomments+xml"/><Override PartName="/xl/persons/person.xml" ContentType="application/vnd.ms-excel.person+xml"/></Types>"#;
            *data = s.replace("</Types>", extra).into_bytes();
        } else if name == BOOK_RELS {
            let extra = r#"<Relationship Id="rId90" Type="http://schemas.microsoft.com/office/2017/10/relationships/person" Target="persons/person.xml"/></Relationships>"#;
            *data = s.replace("</Relationships>", extra).into_bytes();
        }
    }
    zip_parts(&parts)
}

#[test]
fn a_reply_on_a_plain_note_creates_the_thread_parts() {
    let book = noted_book();
    assert!(!has(&book, THREAD) && !has(&book, PERSONS));
    let out = save(
        &book,
        json!([{ "op": "reply_comment", "sheet": S2, "cell": "A2", "text": "Đã kiểm", "author": "Thủ quỹ", "at": "2026-12-12T09:00:00.00" }]),
    );
    let (threads, notes) = read_back(&out);
    assert_eq!(threads.len(), 1);
    assert_eq!(
        entries_of(&threads[0]),
        vec![entry("Kế toán", "Số liệu tạm"), entry("Thủ quỹ", "Đã kiểm")]
    );
    assert!(!threads[0].done);
    // The legacy note stands for the thread, tied to it by author and id.
    assert_eq!(notes.len(), 1);
    assert!(notes[0].2.starts_with("tc={"), "{:?}", notes[0]);
    assert!(notes[0].3.contains("Đã kiểm"));
    let guid = super::notes_out::thread_guid(&notes[0].2).unwrap();
    let comments = part(&out, "xl/comments1.bin");
    assert!(
        comments.windows(16).any(|w| w == guid),
        "the note carries the thread id"
    );
    // The parts, relationships and content types Excel expects.
    assert!(text(&out, THREAD).contains("parentId="));
    assert!(text(&out, PERSONS).contains("displayName=\"Thủ quỹ\""));
    assert!(text(&out, SHEET_RELS).contains("relationships/threadedComment"));
    assert!(text(&out, BOOK_RELS).contains("relationships/person"));
    let types = text(&out, TYPES);
    assert!(types.contains(r#"PartName="/xl/threadedComments/threadedComment1.xml" ContentType="application/vnd.ms-excel.threadedcomments+xml""#));
    assert!(types.contains(
        r#"PartName="/xl/persons/person.xml" ContentType="application/vnd.ms-excel.person+xml""#
    ));
    // Untouched parts keep their bytes (the sheet gains the note drawing it lacked, as
    // for any note save).
    for name in [
        "xl/worksheets/sheet1.bin",
        "xl/styles.bin",
        "xl/workbook.bin",
        "xl/sharedStrings.bin",
    ] {
        assert_eq!(part(&out, name), part(&book, name), "{name}");
    }
    calamine_opens(&out);
}

#[test]
fn resolve_and_reopen_persist_in_the_xlsb() {
    let book = save(
        &noted_book(),
        json!([{ "op": "resolve_comment", "sheet": S2, "cell": "A2", "done": true }]),
    );
    let (threads, _) = read_back(&book);
    assert!(threads[0].done);
    assert!(text(&book, THREAD).contains("done=\"1\""));
    let open = save(
        &book,
        json!([{ "op": "resolve_comment", "sheet": S2, "cell": "A2", "done": false }]),
    );
    let (threads, _) = read_back(&open);
    assert!(!threads[0].done);
    assert!(!text(&open, THREAD).contains("done="));
    // Only the thread part changed.
    for (name, data) in entries(&book).unwrap() {
        if name != THREAD {
            assert_eq!(part(&open, &name), data, "{name}");
        }
    }
}

#[test]
fn an_excel_thread_takes_replies_edits_resolve_and_delete() {
    let book = threaded_book();
    let (threads, notes) = read_back(&book);
    assert_eq!(
        entries_of(&threads[0]),
        vec![entry("Kế toán", "Số liệu tạm")]
    );
    assert_eq!(notes[0].2, format!("tc={TOP}"));
    let out = save(
        &book,
        json!([
            { "op": "reply_comment", "sheet": S2, "cell": "A2", "text": "Đã đối chiếu", "author": "Thủ quỹ" },
            { "op": "resolve_comment", "sheet": S2, "cell": "A2" },
        ]),
    );
    let (threads, notes) = read_back(&out);
    assert_eq!(
        entries_of(&threads[0]),
        vec![
            entry("Kế toán", "Số liệu tạm"),
            entry("Thủ quỹ", "Đã đối chiếu")
        ]
    );
    assert!(threads[0].done);
    assert_eq!(notes.len(), 1);
    assert_eq!(
        notes[0].2,
        format!("tc={TOP}"),
        "the note still stands for the thread"
    );
    assert!(notes[0].3.contains("Đã đối chiếu"), "{}", notes[0].3);
    // The thread and persons parts are replaced in place; no new entry.
    let names =
        |b: &[u8]| -> Vec<String> { entries(b).unwrap().into_iter().map(|e| e.0).collect() };
    assert_eq!(names(&out), names(&book));
    assert_eq!(part(&out, SHEET_RELS), part(&book, SHEET_RELS));
    assert_eq!(part(&out, BOOK_RELS), part(&book, BOOK_RELS));
    assert!(text(&out, THREAD).contains(&format!("id=\"{TOP}\"")));
    // Edit the first comment: the replies stay.
    let out = save(
        &out,
        json!([{ "op": "set_comment", "sheet": S2, "cell": "A2", "text": "Số liệu chốt", "author": "Kế toán" }]),
    );
    let (threads, _) = read_back(&out);
    assert_eq!(
        entries_of(&threads[0]),
        vec![
            entry("Kế toán", "Số liệu chốt"),
            entry("Thủ quỹ", "Đã đối chiếu")
        ]
    );
    // Delete: the thread part, its relationship and override go.
    let out = save(
        &out,
        json!([{ "op": "delete_comment", "sheet": S2, "cell": "A2" }]),
    );
    let (threads, notes) = read_back(&out);
    assert!(threads.is_empty() && notes.is_empty());
    assert!(!has(&out, THREAD));
    assert!(!text(&out, SHEET_RELS).contains("threadedComment"));
    assert!(!text(&out, TYPES).contains("threadedComment1.xml"));
    calamine_opens(&out);
}

#[test]
fn row_edits_on_a_threaded_sheet_still_refuse_with_the_reason() {
    let e = crate::edit::edit_xlsb_bytes(
        &threaded_book(),
        &ops(json!([{ "op": "insert_rows", "sheet": S2, "before": 1, "count": 1 }])),
    )
    .err()
    .unwrap();
    assert!(e.reason.contains("threaded comments"), "{}", e.reason);
}

#[test]
fn an_unreadable_thread_part_refuses_note_edits() {
    let mut parts = entries(&threaded_book()).unwrap();
    parts.iter_mut().find(|p| p.0 == THREAD).unwrap().1 = b"<ThreadedComments".to_vec();
    let e = crate::edit::edit_xlsb_bytes(
        &zip_parts(&parts),
        &ops(json!([{ "op": "reply_comment", "sheet": S2, "cell": "A2", "text": "x", "author": "y" }])),
    )
    .err()
    .unwrap();
    assert_eq!(e.code, "xlsb_edit_unsupported", "{}", e.reason);
    assert!(e.reason.contains("cannot be read"), "{}", e.reason);
}

#[test]
fn the_gate_rejects_a_thread_part_that_lost_a_reply() {
    let r = crate::edit::edit_xlsb_with(
        &threaded_book(),
        &ops(
            json!([{ "op": "reply_comment", "sheet": S2, "cell": "A2", "text": "Đã đối chiếu", "author": "Thủ quỹ" }]),
        ),
        |_| Ok(()),
        |bytes| {
            let mut parts = entries(bytes).unwrap();
            let p = parts.iter_mut().find(|p| p.0 == THREAD).unwrap();
            let s = String::from_utf8(p.1.clone()).unwrap();
            p.1 = s.replace("Đã đối chiếu", "Khác").into_bytes();
            *bytes = zip_parts(&parts);
        },
    );
    assert_eq!(r.err().unwrap().code, "gate_bin_rejected");
}
