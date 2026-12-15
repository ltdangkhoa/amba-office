//! Threaded comments: a reply turns a note into a thread, the parts Excel expects, the round
//! trip through `read_threads` / `read_notes`, resolve, edit, delete, the gate on every batch,
//! and `set_cells.notes` of the `workbook` vocabulary.

use serde_json::{json, Map, Value};

use crate::verifier::checks::package_issues;
use crate::verifier::package::read_all;
use crate::xlsx::op_table_v2;
use crate::xlsx::test_support::{parts, run, small_book, try_run};
use crate::xlsx::threads::CommentThread;
use crate::xlsx::Workbook;

fn threads(bytes: &[u8]) -> Vec<CommentThread> {
    let mut wb = Workbook::open(bytes.to_vec()).unwrap();
    let part = wb.sheet_part("Data").unwrap();
    wb.read_threads(&part).unwrap()
}

fn text(bytes: &[u8], name: &str) -> String {
    String::from_utf8(
        parts(bytes)
            .remove(name)
            .unwrap_or_else(|| panic!("no part {name}")),
    )
    .unwrap()
}

fn valid(bytes: &[u8]) {
    let issues = package_issues(&read_all(bytes).unwrap());
    assert!(issues.is_empty(), "{issues:?}");
    calamine::open_workbook_from_rs::<calamine::Xlsx<_>, _>(std::io::Cursor::new(bytes.to_vec()))
        .unwrap();
}

fn note(input: &[u8], cell: &str, body: &str, by: &str) -> Vec<u8> {
    run(
        input,
        json!([{ "op": "set_comment", "sheet": "Data", "cell": cell, "text": body, "author": by }]),
    )
    .0
    .bytes
}

fn reply(input: &[u8], cell: &str, body: &str, by: &str) -> Vec<u8> {
    run(input, json!([{ "op": "reply_comment", "sheet": "Data", "cell": cell, "text": body, "author": by, "at": "2026-12-10T09:00:00.00" }])).0.bytes
}

#[test]
fn a_reply_turns_the_note_into_a_thread_with_the_parts_excel_expects() {
    let noted = note(&small_book(), "B3", "Check with the bank", "Owner");
    let one = reply(&noted, "B3", "Matches the statement", "AMBA · Analyst");
    let two = reply(&one, "B3", "Thanks", "Owner");
    let t = threads(&two);
    assert_eq!(t.len(), 1);
    assert_eq!((t[0].row, t[0].col, t[0].done), (2, 1, false));
    let said: Vec<(&str, &str)> = t[0]
        .entries
        .iter()
        .map(|e| (e.author.as_str(), e.text.as_str()))
        .collect();
    assert_eq!(
        said,
        [
            ("Owner", "Check with the bank"),
            ("AMBA · Analyst", "Matches the statement"),
            ("Owner", "Thanks")
        ]
    );

    let tc = text(&two, "xl/threadedComments/threadedComment1.xml");
    assert_eq!(tc.matches("<threadedComment ").count(), 3, "{tc}");
    assert_eq!(tc.matches("parentId=").count(), 2, "{tc}");
    let persons = text(&two, "xl/persons/person.xml");
    assert_eq!(persons.matches("<person ").count(), 2, "{persons}");
    let ct = text(&two, "[Content_Types].xml");
    assert!(
        ct.contains("threadedcomments+xml") && ct.contains("person+xml"),
        "{ct}"
    );
    assert!(
        text(&two, "xl/worksheets/_rels/sheet1.xml.rels").contains("relationships/threadedComment")
    );
    assert!(text(&two, "xl/_rels/workbook.xml.rels").contains("relationships/person"));
    // The legacy note stands for the thread and still reads as the first comment.
    let legacy = text(&two, "xl/comments1.xml");
    assert!(
        legacy.contains("tc={") && legacy.contains("Thanks"),
        "{legacy}"
    );
    let mut wb = Workbook::open(two.clone()).unwrap();
    let part = wb.sheet_part("Data").unwrap();
    let n = wb.read_notes(&part).unwrap();
    assert_eq!(
        (n.comments[0].author.as_str(), n.comments[0].text.as_str()),
        ("Owner", "Check with the bank")
    );
    valid(&two);
}

#[test]
fn a_reply_on_a_bare_cell_starts_a_thread() {
    let out = reply(
        &small_book(),
        "C4",
        "Figure taken from the March statement",
        "AMBA · Analyst",
    );
    let t = threads(&out);
    assert_eq!(t.len(), 1);
    assert_eq!(t[0].entries.len(), 1);
    assert_eq!(
        t[0].entries[0].at.as_deref(),
        Some("2026-12-10T09:00:00.00")
    );
    assert!(text(&out, "xl/comments1.xml").contains("tc={"));
    assert!(text(&out, "xl/drawings/vmlDrawing1.vml").contains("<x:Row>3</x:Row>"));
    valid(&out);
}

#[test]
fn resolve_edit_and_delete_keep_the_thread_consistent() {
    let one = reply(
        &note(&small_book(), "B3", "Why?", "Owner"),
        "B3",
        "Rounded",
        "AMBA",
    );
    let done = run(
        &one,
        json!([{ "op": "resolve_comment", "sheet": "Data", "cell": "B3" }]),
    )
    .0
    .bytes;
    assert!(threads(&done)[0].done);
    let open = run(
        &done,
        json!([{ "op": "resolve_comment", "sheet": "Data", "cell": "B3", "done": false }]),
    )
    .0
    .bytes;
    assert!(!threads(&open)[0].done);
    // The owner edits the first comment: the replies stay.
    let edited = note(&open, "B3", "Why rounded?", "Owner");
    let t = threads(&edited);
    assert_eq!(
        (t[0].entries[0].text.as_str(), t[0].entries.len()),
        ("Why rounded?", 2)
    );
    let gone = run(
        &edited,
        json!([{ "op": "delete_comment", "sheet": "Data", "cell": "B3" }]),
    )
    .0
    .bytes;
    let names = parts(&gone);
    assert!(
        !names
            .keys()
            .any(|k| k.contains("threadedComment") || k.contains("comments")),
        "{:?}",
        names.keys()
    );
    assert!(!text(&gone, "xl/worksheets/_rels/sheet1.xml.rels").contains("threadedComment"));
    valid(&gone);
    assert!(try_run(
        &small_book(),
        json!([{ "op": "resolve_comment", "sheet": "Data", "cell": "B3" }])
    )
    .is_err());
    assert!(try_run(
        &small_book(),
        json!([{ "op": "reply_comment", "sheet": "Data", "cell": "B3", "text": "  " }])
    )
    .is_err());
}

fn no_query(_: &Map<String, Value>) -> Result<Vec<Vec<Value>>, String> {
    Ok(vec![])
}

#[test]
fn set_cells_note_lowers_to_comment_ops() {
    let ops = json!([
        {"op": "set_cells", "sheet": "Data", "cells": {"B2": 5, "C3": null}, "note": "Source: bank"},
        {"op": "set_cells", "sheet": "Data", "cells": {"E5": null}, "note": "Only a note"},
        {"op": "set_cells", "sheet": "Data", "cells": {"D4": null}, "note": ""}
    ]);
    let (engine, normalized) = op_table_v2::parse(&ops, &mut no_query).unwrap();
    let kinds: Vec<String> = engine
        .iter()
        .map(|o| {
            format!("{o:?}")
                .split(['(', ' '])
                .next()
                .unwrap()
                .to_string()
        })
        .collect();
    assert_eq!(
        kinds,
        [
            "SetCells",
            "ReplyComment",
            "ReplyComment",
            "ReplyComment",
            "DeleteComment"
        ]
    );
    assert_eq!(normalized.len(), engine.len());
    let bad =
        json!([{"op": "set_cells", "sheet": "Data", "cells": {"B2": null}, "note": {"text": "x"}}]);
    assert!(op_table_v2::parse(&bad, &mut no_query).is_err());
    // Through the engine: the value and the note land together, and the gate accepts it.
    let raw = json!([{"op": "set_cells", "sheet": "Data", "cells": {"B2": 5, "C3": null}, "note": "Source: bank"}]);
    let (ops, _) = op_table_v2::parse(&raw, &mut no_query).unwrap();
    let edited = crate::edit::edit_xlsx_bytes(&small_book(), &ops).unwrap();
    assert!(crate::gate::verify_xlsx_edit(&small_book(), &edited.bytes, &edited.scope).ok);
    let t = threads(&edited.bytes);
    assert_eq!(t.len(), 2);
    assert_eq!(t[0].entries[0].author, "AMBA");
    valid(&edited.bytes);
}

#[test]
fn resolve_and_reopen_a_plain_note_round_trip_and_stay_valid() {
    let noted = note(&small_book(), "C2", "Is this final?", "Owner");
    // A plain note has no resolved state: reopening it changes nothing, resolving makes a thread.
    let same = run(
        &noted,
        json!([{ "op": "resolve_comment", "sheet": "Data", "cell": "C2", "done": false }]),
    )
    .0
    .bytes;
    assert!(threads(&same).is_empty());
    let done = run(
        &noted,
        json!([{ "op": "resolve_comment", "sheet": "Data", "cell": "C2" }]),
    )
    .0
    .bytes;
    let t = threads(&done);
    assert_eq!((t.len(), t[0].done, t[0].entries.len()), (1, true, 1));
    assert_eq!(
        (
            t[0].entries[0].author.as_str(),
            t[0].entries[0].text.as_str()
        ),
        ("Owner", "Is this final?")
    );
    let tc = text(&done, "xl/threadedComments/threadedComment1.xml");
    assert!(tc.contains("done=\"1\""), "{tc}");
    valid(&done);
    let open = run(
        &done,
        json!([{ "op": "resolve_comment", "sheet": "Data", "cell": "C2", "done": false }]),
    )
    .0
    .bytes;
    assert!(!threads(&open)[0].done);
    assert!(!text(&open, "xl/threadedComments/threadedComment1.xml").contains("done="));
    valid(&open);
    // The note still reads as the owner's.
    let mut wb = Workbook::open(open).unwrap();
    let part = wb.sheet_part("Data").unwrap();
    let n = wb.read_notes(&part).unwrap().comments;
    assert_eq!((n.len(), n[0].text.as_str()), (1, "Is this final?"));
}

#[test]
fn set_cells_done_lowers_to_resolve_comment() {
    let ops = json!([
        {"op": "set_cells", "sheet": "Data", "cells": {"B3": null}, "done": true},
        {"op": "set_cells", "sheet": "Data", "cells": {"C2": null}, "note": "Checked", "done": false}
    ]);
    let (engine, _) = op_table_v2::parse(&ops, &mut no_query).unwrap();
    let kinds: Vec<String> = engine
        .iter()
        .map(|o| {
            format!("{o:?}")
                .split(['(', ' '])
                .next()
                .unwrap()
                .to_string()
        })
        .collect();
    assert_eq!(kinds, ["ResolveComment", "ReplyComment", "ResolveComment"]);
    for bad in [
        json!([{"op": "set_cells", "sheet": "Data", "cells": {"B3": null}, "done": "yes"}]),
        json!([{"op": "set_cells", "sheet": "Data", "cells": {"B3": null}, "note": "", "done": true}]),
    ] {
        assert!(op_table_v2::parse(&bad, &mut no_query).is_err(), "{bad}");
    }
    let noted = note(&small_book(), "B3", "Why?", "Owner");
    let (ops, _) =
        op_table_v2::parse(&ops.as_array().unwrap()[..1].to_vec().into(), &mut no_query).unwrap();
    let edited = crate::edit::edit_xlsx_bytes(&noted, &ops).unwrap();
    assert!(crate::gate::verify_xlsx_edit(&noted, &edited.bytes, &edited.scope).ok);
    assert!(threads(&edited.bytes)[0].done);
    valid(&edited.bytes);
}
