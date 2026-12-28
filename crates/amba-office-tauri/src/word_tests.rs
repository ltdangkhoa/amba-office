use std::path::Path;
use std::time::Duration;

use amba_office_qa::fixtures::{compound, documents, pictures, write};
use amba_office_session::document_text::ParaTarget;
use amba_office_session::{lock, PageUpdate, Version};
use serde_json::{json, Value};

use crate::edits::{save_copy, undo, Written, MAX_PICTURE};
use crate::edits_tests::Desk;
use crate::error::{Kind, OfficeError};
use crate::newer_copy::copy_as_newer;
use crate::unlock::unlock_file;
use crate::watch::Report;
use crate::word::{self, View};
use crate::word_ask;
use crate::word_edits::{edit, insert_picture, At, WordEdit};
use crate::{Office, Result};

/// A write of the file `id`, which the page read as `base`: the new version and the change to
/// undo.
pub(crate) type Save = Box<dyn Fn(&Office, &str, &str) -> Result<(String, String)> + Sync>;

/// A kind of write, the fixture it is made in, and the write.
pub(crate) type Case = (&'static str, &'static str, Save);

pub(crate) fn read(path: &Path) -> Vec<u8> {
    std::fs::read(path).unwrap()
}

/// Writes the fixture `kind` as the file `name` and opens it. Answers its id and version.
pub(crate) fn open(d: &Desk, kind: &str, name: &str) -> (String, String) {
    let path = d.dir.path().join(name);
    write(kind, &path).expect("a fixture").unwrap();
    let id = d.office.files.add_any(&path).unwrap().id;
    (id, version(&path))
}

fn version(path: &Path) -> String {
    Version::of_file(path).unwrap().to_string()
}

/// The files in the folder of the test and the copies that are kept, without the store's lock.
fn left(d: &Desk) -> (usize, usize) {
    let entries = |dir: &Path| std::fs::read_dir(dir).map_or(0, |e| e.count());
    let store = d.dir.path().join("app/revisions");
    let folders = std::fs::read_dir(&store).into_iter().flatten().flatten();
    let kept = folders.filter(|e| e.path().is_dir());
    // A copy is two files.
    let kept = kept.map(|e| entries(&e.path())).sum::<usize>() / 2;
    // Without the app's own folder.
    (entries(d.dir.path()) - 1, kept)
}

/// What holds for every kind of write of a document or a deck called `name`: it is one change;
/// undo puts back the same bytes and undo of that the new ones; a file that another program
/// changed is left as it is; and so is one that somebody else is writing.
pub(crate) fn check_saves(name: &str, cases: &[Case]) {
    for (what, kind, save) in cases {
        let d = Desk::new();
        let (id, base) = open(&d, kind, name);
        let path = d.dir.path().join(name);
        let before = read(&path);
        let (now, change) = save(&d.office, &id, &base).unwrap_or_else(|e| panic!("{what}: {e:?}"));
        let after = read(&path);
        assert!(after != before, "{what}");
        assert_eq!(now, version(&path), "{what}");
        assert_eq!(left(&d), (1, 1), "{what}");
        let back = undo(&d.office, &id, &change, &now).unwrap();
        assert!(read(&path) == before, "{what}: undone byte for byte");
        let again = back.revision_id.unwrap();
        undo(&d.office, &id, &again, &back.file_version).unwrap();
        assert!(read(&path) == after, "{what}: done again");
        assert_eq!(d.reports(), [], "{what}");

        let d = Desk::new();
        let (id, base) = open(&d, kind, name);
        let path = d.put(name, b"of another program");
        let e = save(&d.office, &id, &base).unwrap_err();
        let now = version(&path);
        assert_eq!(
            (e.kind, e.current_version),
            (Kind::Conflict, Some(now)),
            "{what}"
        );
        assert!(read(&path) == b"of another program", "{what}");
        assert_eq!(left(&d), (1, 0), "{what}");
    }
    // Each waits a moment for the other writer, so all of them at once.
    std::thread::scope(|threads| {
        for (what, kind, save) in cases {
            threads.spawn(move || {
                let d = Desk::new();
                let (id, base) = open(&d, kind, name);
                let path = d.dir.path().join(name);
                let before = read(&path);
                let held = lock::lock_within(&path, Duration::ZERO).unwrap();
                let e = std::thread::scope(|other| {
                    let (s, id, base) = (&d.office, &id, &base);
                    let write = other.spawn(move || save(s, id, base).unwrap_err());
                    write.join().unwrap()
                });
                drop(held);
                assert_eq!((e.kind, &*e.code), (Kind::Busy, "busy"), "{what}: {e:?}");
                assert!(read(&path) == before, "{what}");
                assert_eq!(left(&d), (1, 0), "{what}");
            });
        }
    });
}

/// An edit as the page sends it.
fn ask(edit: Value) -> WordEdit {
    serde_json::from_value(edit).unwrap()
}

fn change(d: &Desk, id: &str, what: Value, base: &str) -> Result<Written> {
    edit(&d.office, id, ask(what), base, &None)
}

/// From character `a` of paragraph `from` to character `b` of paragraph `to`, both of
/// `EDIT_PARAS` before the page break.
fn range(from: usize, a: usize, to: usize, b: usize) -> Value {
    let text = documents::EDIT_PARAS;
    json!({
        "from": from, "fromText": text[from], "fromOffset": a,
        "to": to, "toText": text[to], "toOffset": b,
    })
}

/// Character `offset` of a paragraph before the page break.
fn at(paragraph: usize, offset: usize) -> Value {
    let expected = documents::EDIT_PARAS[paragraph];
    json!({ "paragraph": paragraph, "expected": expected, "offset": offset })
}

fn chars(text: &str) -> usize {
    text.chars().count()
}

/// What an edit answers beside the version and the change; `null` stands for anything.
pub(crate) fn says(done: &Written, expected: &Value, what: &str) {
    let answer = serde_json::to_value(done).unwrap();
    let mut answer = answer.as_object().unwrap().clone();
    assert!(answer.remove("fileVersion").unwrap().is_string(), "{what}");
    assert!(answer.remove("revisionId").is_some(), "{what}");
    let expected = expected.as_object().unwrap();
    assert!(answer.keys().eq(expected.keys()), "{what}: {answer:?}");
    for (key, value) in expected.iter().filter(|(_, v)| !v.is_null()) {
        assert_eq!(&answer[key], value, "{what}: {key}");
    }
}

/// Every kind of edit: its name, a fixture, the edit, the paragraphs it names, and its answer.
fn kinds() -> Vec<(&'static str, &'static str, Value, Option<ParaTarget>, Value)> {
    let text = documents::EDIT_PARAS;
    let footer = ParaTarget::Part {
        part: "word/footer1.xml".into(),
    };
    let headed = "Giới thiệu: đoạn 1 của mục này, nội dung giả lập để có nhiều trang.";
    let noted = "Văn bản có chú thích1 rồi viết tiếp.";
    let commented = "Điều 2. Hai bên giữ nhà sạch sẽ.";
    let word = |p: usize, word: &str| {
        let start = text[p].find(word).map(|b| chars(&text[p][..b])).unwrap();
        json!({ "paragraph": p, "expected": text[p], "ranges": [[start, start + chars(word)]] })
    };
    let cells = |row: [&str; 3]| row.map(|text| json!({ "text": text, "bold": true }));
    let pasted = json!({ "rows": [cells(["a", "b", "c"]), cells(["d", "e", "f"])] });
    let body = |what, fixture, edit, answer| (what, fixture, edit, None, answer);
    vec![
        body(
            "type",
            "edit-docx",
            json!({
                "kind": "type", "paragraph": 0, "expected": text[0],
                "text": "Đoạn một mới.", "caret": 12,
            }),
            json!({ "paragraph": 0, "previous": text[0], "text": "Đoạn một mới." }),
        ),
        body(
            "split",
            "edit-docx",
            json!({ "kind": "split", "at": at(0, 8) }),
            json!({ "paragraph": 0, "first": "Đoạn một", "second": " của bài kiểm tra." }),
        ),
        body(
            "type and split",
            "edit-docx",
            json!({ "kind": "split", "at": at(0, 8), "text": "Đoạn một mới.", "caret": 12 }),
            json!({ "paragraph": 0, "first": "Đoạn một", "second": " mới." }),
        ),
        body(
            "join",
            "edit-docx",
            json!({
                "kind": "join", "paragraph": 0, "expected": text[0], "expectedNext": text[1],
            }),
            json!({
                "paragraph": 0, "text": format!("{}{}", text[0], text[1]), "junction": chars(text[0]),
            }),
        ),
        body(
            "paste",
            "edit-docx",
            json!({
                "kind": "paste", "range": range(0, 4, 0, 4),
                "lines": [[{ "text": "một", "bold": true }], [{ "text": "hai" }]],
            }),
            json!({ "paragraphs": 2 }),
        ),
        body(
            "delete a break",
            "edit-docx",
            json!({
                "kind": "deleteBreak", "drop": true,
                "at": { "paragraph": 3, "expected": "", "offset": 0 },
            }),
            json!({ "paragraph": 3, "dropped": true, "text": text[3] }),
        ),
        body(
            "delete a range",
            "edit-docx",
            json!({ "kind": "deleteRange", "range": range(0, 4, 1, 4) }),
            json!({ "paragraph": 0, "text": "Đoạn hai nối vào đây.", "junction": 4 }),
        ),
        body(
            "replace",
            "edit-docx",
            json!({
                "kind": "replace", "paragraphs": [word(0, "Đoạn"), word(1, "Đoạn")], "with": "Mục",
            }),
            json!({ "replaced": 2, "skippedTracked": 0, "skippedOther": 0 }),
        ),
        body(
            "several texts",
            "edit-docx",
            json!({
                "kind": "replace", "paragraphs": [], "with": "", "places": [
                    { "paragraph": 0, "expected": text[0], "text": "Mục một.\nMục hai." },
                    { "paragraph": 1, "expected": text[1], "text": text[1] },
                    { "paragraph": 2, "expected": text[2], "text": "Mục ba.", "caret": 7 },
                ],
            }),
            json!({ "replaced": 2, "skippedTracked": 0, "skippedOther": 0 }),
        ),
        body(
            "format",
            "edit-docx",
            json!({ "kind": "format", "range": range(0, 0, 1, 4), "change": { "bold": true } }),
            json!({}),
        ),
        body(
            "list",
            "edit-docx",
            json!({ "kind": "list", "range": range(0, 0, 1, 4), "action": "bullet" }),
            json!({}),
        ),
        body(
            "review",
            "review-docx",
            json!({ "kind": "review", "action": "reject", "ids": ["101", "102"] }),
            json!({ "count": 2 }),
        ),
        body(
            "comment",
            "word-comments-docx",
            json!({
                "kind": "addComment", "text": "Rõ hơn?", "author": "Studio user",
                "range": {
                    "from": 1, "fromText": commented, "fromOffset": 0,
                    "to": 1, "toText": commented, "toOffset": 6,
                },
            }),
            json!({ "id": "3" }),
        ),
        body(
            "reply",
            "word-comments-docx",
            json!({ "kind": "replyComment", "id": "0", "text": "Xong.", "author": "Studio user" }),
            json!({ "id": "3" }),
        ),
        body(
            "resolve",
            "word-comments-docx",
            json!({ "kind": "resolveComment", "id": "0", "done": true }),
            json!({ "id": "0" }),
        ),
        body(
            "delete a comment",
            "word-comments-docx",
            json!({ "kind": "deleteComment", "id": "2" }),
            json!({ "id": "2" }),
        ),
        body(
            "note",
            "edit-docx",
            json!({ "kind": "insertNote", "at": at(0, 8), "note": "footnote" }),
            json!({ "part": "word/footnotes.xml", "note": null }),
        ),
        body(
            "delete a note",
            "word-notes-docx",
            json!({
                "kind": "deleteNoteRefs", "paragraph": 1, "expected": noted,
                "text": noted.replace('1', ""),
            }),
            json!({ "caret": 20 }),
        ),
        body(
            "table",
            "edit-docx",
            json!({ "kind": "insertTable", "at": at(0, 8), "rows": 2, "cols": 3 }),
            json!({ "caretParagraph": 1 }),
        ),
        body(
            "pasted table",
            "edit-docx",
            json!({ "kind": "insertTable", "at": at(0, 8), "pasted": pasted }),
            json!({ "caretParagraph": 1 }),
        ),
        body(
            "cells",
            "table-docx",
            json!({ "kind": "pasteCells", "table": 0, "row": 2, "col": 1, "pasted": pasted }),
            json!({ "rows": 4, "cols": 3, "addedRows": 1, "clippedCols": 1, "clippedRows": 0 }),
        ),
        body(
            "edit a table",
            "table-docx",
            json!({
                "kind": "editTable",
                "edit": { "kind": "insertRows", "table": 0, "at": 0, "count": 1, "side": "below" },
            }),
            json!({ "rows": 4, "cols": 3 }),
        ),
        body(
            "page break",
            "edit-docx",
            json!({ "kind": "insertPageBreak", "at": at(0, 8) }),
            json!({ "caretParagraph": null }),
        ),
        body(
            "page setup",
            "edit-docx",
            json!({ "kind": "pageSetup", "setup": { "size": "A5" } }),
            json!({ "count": 1 }),
        ),
        body(
            "header",
            "edit-docx",
            json!({ "kind": "addHeaderFooter", "part": "header" }),
            json!({ "part": "word/header1.xml" }),
        ),
        body(
            "title page",
            "hdr-txbx-docx",
            json!({ "kind": "titlePage", "on": true }),
            json!({ "parts": null }),
        ),
        (
            "page number",
            "hdr-txbx-docx",
            json!({
                "kind": "insertPageField", "field": "pageOfTotal", "prefix": "Trang ",
                "at": {
                    "paragraph": 0, "expected": documents::HDR_FOOTER,
                    "offset": chars(documents::HDR_FOOTER),
                },
            }),
            Some(footer),
            json!({}),
        ),
        body(
            "update the contents",
            "toc-docx",
            json!({ "kind": "updateToc" }),
            json!({ "count": 1 }),
        ),
        body(
            "insert contents",
            "headings-docx",
            json!({
                "kind": "insertToc",
                "at": { "paragraph": 1, "expected": headed, "offset": 0 },
            }),
            json!({ "count": null }),
        ),
    ]
}

fn picture_at(paragraph: u32, offset: usize) -> At {
    At {
        paragraph,
        expected: documents::EDIT_PARAS[paragraph as usize].into(),
        offset,
    }
}

#[test]
fn every_edit_is_one_change_and_stops_at_a_changed_or_busy_file() {
    let step = |saved: Written| (saved.file_version, saved.revision_id.expect("a change"));
    let mut cases: Vec<Case> = Vec::new();
    for (what, fixture, edit_json, target, answer) in kinds() {
        cases.push((
            what,
            fixture,
            Box::new(move |s, id, base| {
                let done = edit(s, id, ask(edit_json.clone()), base, &target)?;
                says(&done, &answer, what);
                Ok(step(done))
            }),
        ));
    }
    cases.push((
        "picture",
        "edit-docx",
        Box::new(move |s, id, base| {
            let png = pictures::solid_png([30, 90, 200]).unwrap();
            let done = insert_picture(s, id, &picture_at(0, 8), &png, base, &None)?;
            says(
                &done,
                &json!({ "index": 0, "paragraph": 1, "caretParagraph": 2 }),
                "picture",
            );
            Ok(step(done))
        }),
    ));
    check_saves("a.docx", &cases);
}

#[test]
fn a_picture_is_resized_and_removed_and_each_is_undone_in_turn() {
    let d = Desk::new();
    let (id, base) = open(&d, "edit-docx", "a.docx");
    let path = d.dir.path().join("a.docx");
    let png = pictures::solid_png([30, 90, 200]).unwrap();
    let mut states = vec![read(&path)];
    let mut changes = Vec::new();
    let done = insert_picture(&d.office, &id, &picture_at(0, 8), &png, &base, &None).unwrap();
    let mut base = done.file_version;
    changes.push(done.revision_id.unwrap());
    states.push(read(&path));
    let picture = json!({ "paragraph": 1, "expected": "\u{FFFC}", "index": 0 });
    for what in [
        json!({ "kind": "resizePicture", "picture": picture, "widthPt": 144.0 }),
        json!({ "kind": "removePicture", "picture": picture }),
    ] {
        let done = change(&d, &id, what, &base).unwrap();
        says(&done, &json!({}), "picture");
        base = done.file_version;
        changes.push(done.revision_id.unwrap());
        states.push(read(&path));
    }
    for (change, state) in changes.iter().zip(&states).rev() {
        base = undo(&d.office, &id, change, &base).unwrap().file_version;
        assert!(read(&path) == *state);
    }
}

/// Types `texts` one after the other over the first paragraph, which read `read`.
fn type_on(
    d: &Desk,
    id: &str,
    read: &str,
    texts: &[&str],
    burst: Option<&str>,
    base: &str,
) -> Vec<Written> {
    let (mut read, mut base) = (read.to_string(), base.to_string());
    let mut all = Vec::new();
    for text in texts {
        let typed = json!({
            "kind": "type", "paragraph": 0, "expected": read, "text": text,
            "caret": chars(text), "burst": burst,
        });
        let done = change(d, id, typed, &base).unwrap();
        (read, base) = (text.to_string(), done.file_version.clone());
        all.push(done);
    }
    all
}

#[test]
fn a_burst_of_typing_is_one_change_for_both_formats() {
    let first = documents::EDIT_PARAS[0];
    for (kind, name, read_as) in [
        ("edit-docx", "a.docx", first),
        ("bin-doc-pages", "a.doc", "Báo cáo quý"),
    ] {
        let d = Desk::new();
        let (id, base) = open(&d, kind, name);
        let path = d.dir.path().join(name);
        let before = read(&path);
        let texts = ["Báo", "Báo cáo", "Báo cáo năm"];
        let all = type_on(&d, &id, read_as, &texts, Some("b1"), &base);
        let change = all[0].revision_id.clone().unwrap();
        let same = |s: &Written| s.revision_id.as_ref() == Some(&change);
        assert!(all.iter().all(same), "{name}");
        assert_eq!(left(&d), (1, 1), "{name}: one copy");
        let typed = read(&path);

        let back = undo(&d.office, &id, &change, &all[2].file_version).unwrap();
        assert!(read(&path) == before, "{name}: the whole burst is undone");
        let again = back.revision_id.unwrap();
        let redone = undo(&d.office, &id, &again, &back.file_version).unwrap();
        assert!(read(&path) == typed, "{name}: and done again");

        // An undo ends the burst, whatever the page calls the next one.
        let more = ["Báo cáo năm nay"];
        let next = type_on(&d, &id, texts[2], &more, Some("b1"), &redone.file_version);
        assert_ne!(next[0].revision_id.as_ref(), Some(&change), "{name}");
        assert_eq!(d.reports(), [], "{name}");
    }
}

#[test]
fn typing_without_a_burst_or_after_another_program_is_a_change_of_its_own() {
    let d = Desk::new();
    let (id, base) = open(&d, "edit-docx", "a.docx");
    let path = d.dir.path().join("a.docx");
    let first = documents::EDIT_PARAS[0];
    let two = type_on(&d, &id, first, &["Một", "Một hai"], None, &base);
    assert_ne!(two[0].revision_id, two[1].revision_id);

    let last = &two[1].file_version;
    let one = type_on(&d, &id, "Một hai", &["Ba"], Some("b1"), last);
    // The same document again, but with other bytes: another program saved it.
    let mut outside = read(&path);
    outside.extend_from_slice(b"\0");
    std::fs::write(&path, &outside).unwrap();
    let now = version(&path);
    let Ok(next) = edit(
        &d.office,
        &id,
        ask(json!({
            "kind": "type", "paragraph": 0, "expected": "Ba", "text": "Bốn", "burst": "b1",
        })),
        &now,
        &None,
    ) else {
        // A package with bytes after its end need not open. Then nothing was written.
        assert!(read(&path) == outside);
        return;
    };
    assert_ne!(next.revision_id, one[0].revision_id);
    let change = next.revision_id.unwrap();
    undo(&d.office, &id, &change, &next.file_version).unwrap();
    assert!(read(&path) == outside);
}

#[test]
fn a_deletion_is_taken_back_and_keeps_what_was_typed_since() {
    let d = Desk::new();
    let (id, base) = open(&d, "edit-docx", "a.docx");
    let text = documents::EDIT_PARAS;
    let delete = json!({ "kind": "deleteRange", "range": range(0, 4, 1, 4) });
    let gone = change(&d, &id, delete, &base).unwrap();
    let typed = json!({
        "kind": "type", "paragraph": 1, "expected": text[2], "text": "Đoạn ba mới.",
    });
    let typed = change(&d, &id, typed, &gone.file_version).unwrap();
    let restore = |revision: &str| {
        json!({
            "kind": "restore", "revision": revision, "paragraph": 0,
            "expected": "Đoạn hai nối vào đây.", "count": 2,
        })
    };
    let e = change(&d, &id, restore("00000009-none"), &typed.file_version).unwrap_err();
    assert_eq!((e.kind, &*e.code), (Kind::Invalid, "undo_gone"));
    let revision = gone.revision_id.unwrap();
    let back = change(&d, &id, restore(&revision), &typed.file_version).unwrap();
    says(&back, &json!({ "text": text[0] }), "restore");
    let check = |p: u32, text: &str| {
        word::check_paragraph(&d.office, &id, p, text, &back.file_version, &None).unwrap();
    };
    check(0, text[0]);
    check(1, text[1]);
    check(2, "Đoạn ba mới.");
}

#[test]
fn what_is_refused_writes_nothing_and_says_why() {
    let d = Desk::new();
    let (id, base) = open(&d, "edit-docx", "a.docx");
    let path = d.dir.path().join("a.docx");
    let before = read(&path);
    let text = documents::EDIT_PARAS;
    let refused = |what: Value| change(&d, &id, what, &base).unwrap_err();
    let typed = |expected: &str, text: &str, burst: &str| {
        refused(json!({
            "kind": "type", "paragraph": 0, "expected": expected, "text": text, "burst": burst,
        }))
    };
    // As the document editor reads it.
    let same = serde_json::to_value(typed(text[0], text[0], "b1")).unwrap();
    assert_eq!(
        (&same["kind"], &same["reason"], &same["code"]),
        (&json!("refused"), &json!("noChange"), &json!("noChange"))
    );
    assert!(same["message"].is_string() && same.get("detail").is_none());
    assert_eq!(typed("Something else", "x", "b1").kind, Kind::Refused);
    let invalid = |e: OfficeError, code: &str| {
        assert_eq!((e.kind, &*e.code), (Kind::Invalid, code), "{e:?}");
        let json = serde_json::to_value(e).unwrap();
        assert!(json.get("reason").is_none(), "{json}");
    };
    invalid(typed(text[0], "x", "not an id!"), "bad_burst");
    let comment = |text: &str, author: &str| {
        refused(json!({
            "kind": "addComment", "range": range(0, 0, 0, 4), "text": text, "author": author,
        }))
    };
    invalid(comment("Rõ hơn?", "  "), "no_author");
    invalid(comment("  ", "Studio user"), "edit");
    invalid(
        refused(json!({ "kind": "review", "action": "undo", "ids": "all" })),
        "review_request",
    );
    let e = insert_picture(&d.office, &id, &picture_at(0, 8), b"no", &base, &None).unwrap_err();
    invalid(e, "edit");
    let large = vec![0; MAX_PICTURE + 1];
    let e = insert_picture(&d.office, &id, &picture_at(0, 8), &large, &base, &None).unwrap_err();
    invalid(e, "picture_too_large");

    // Nothing to replace is not a fault, and not a write.
    let none = json!({ "kind": "replace", "paragraphs": [], "with": "x" });
    let none = change(&d, &id, none, &base).unwrap();
    assert_eq!(
        (&none.file_version, &none.revision_id),
        (&base, &None),
        "{none:?}"
    );
    says(
        &none,
        &json!({ "replaced": 0, "skippedTracked": 0, "skippedOther": 0 }),
        "replace",
    );
    // One text that does not fit, and none is written.
    let places = |second: Value| {
        json!({
            "kind": "replace", "paragraphs": [], "with": "",
            "places": [{ "paragraph": 0, "expected": text[0], "text": "Mục một." }, second],
        })
    };
    let other = json!({ "paragraph": 1, "expected": "Something else", "text": "Mục hai." });
    let gone = json!({ "paragraph": 4000, "expected": "", "text": "Mục hai." });
    for (second, paragraph, reason) in [(other, 1, "changed"), (gone, 4000, "notFound")] {
        let none = change(&d, &id, places(second), &base).unwrap();
        assert_eq!((&none.file_version, &none.revision_id), (&base, &None));
        let why = &none.done["refused"];
        assert_eq!(
            (&why["place"], &why["paragraph"], &why["reason"]),
            (&json!(1), &json!(paragraph), &json!(reason)),
            "{none:?}"
        );
        assert_eq!(none.done["replaced"], 0);
    }
    let mut both = places(json!({ "paragraph": 1, "expected": text[1], "text": "Mục hai." }));
    both["paragraphs"] = json!([{ "paragraph": 0, "expected": text[0], "ranges": [[0, 4]] }]);
    invalid(refused(both), "bad_request");
    assert!(read(&path) == before);
    assert_eq!(left(&d), (1, 0));
}

/// The JSON of the questions and answers, and a `seen` that is not the layout's.
#[test]
fn places_are_asked_of_the_layout_the_page_holds() {
    let d = Desk::new();
    let (id, base) = open(&d, "edit-docx", "a.docx");
    let s = &d.office;
    let shown = word::layout(s, &id, false, None, true).unwrap();
    let seen = serde_json::to_value(&shown).unwrap()["seen"].clone();
    let seen = seen.as_str().unwrap().to_string();
    assert!(seen != base && seen.starts_with(&base), "{seen}");
    let from = json!({ "paragraph": 0, "offset": 0, "side": "after", "page": 0 });
    let step = |seen: &str, more: Value| {
        let mut ask = json!({ "from": from, "area": "text" });
        ask.as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        word_ask::step(s, &id, seen, serde_json::from_value(ask).unwrap(), false)
    };
    let next = step(&seen, json!({ "by": "char", "dir": "forward" })).unwrap();
    let next = serde_json::to_value(next).unwrap();
    assert_eq!(next["to"]["offset"], 1, "{next}");
    for by in ["wordAt", "paragraphAt", "place"] {
        assert!(step(&seen, json!({ "by": by })).unwrap().is_some(), "{by}");
    }
    let line = json!({ "by": "line", "dir": "forward", "goalX": 100.0 });
    assert_eq!(step(&seen, line).unwrap().unwrap().to.paragraph, 1);
    for unclear in [
        json!({ "by": "char" }),
        json!({ "by": "line", "dir": "back" }),
    ] {
        assert_eq!(step(&seen, unclear).unwrap_err().code, "bad_question");
    }

    let f = shown.fragments.iter().find(|f| f.paragraph == 1).unwrap();
    let click = |seen: &str, area: &str| {
        let at = json!({
            "page": f.page, "x": f.rect.x + 1.0, "y": f.rect.y + 2.0, "area": area,
        });
        word_ask::hit(s, &id, seen, serde_json::from_value(at).unwrap(), false)
    };
    assert_eq!(click(&seen, "text").unwrap().unwrap().from.paragraph, 1);
    assert!(click(&seen, "headersAndFooters").unwrap().is_none());
    word::page(s, &id, 0, &seen, false, true).unwrap();

    // A version alone names no layout, and an update brings the next one.
    assert_eq!(click(&base, "text").unwrap_err().kind, Kind::Conflict);
    let text = documents::EDIT_PARAS;
    type_on(&d, &id, text[0], &["Đoạn một mới."], None, &base);
    let view = View {
        lines: true,
        ..View::default()
    };
    let update = serde_json::to_value(word::update(s, &id, &seen, view).unwrap()).unwrap();
    let now = update["layout"]["seen"].as_str().unwrap();
    assert!(click(now, "text").unwrap().is_some());
    assert_eq!(click(&seen, "text").unwrap_err().kind, Kind::Conflict);
}

#[test]
fn typed_text_has_its_lines_before_it_is_saved() {
    let d = Desk::new();
    let (id, base) = open(&d, "edit-docx", "a.docx");
    let path = d.dir.path().join("a.docx");
    let before = read(&path);
    word::layout(&d.office, &id, false, None, true).unwrap();
    let text = documents::EDIT_PARAS;
    let lines = |expected: &str, texts: &[&str], version: &str| {
        let ask = json!({
            "first": 0, "count": 1, "expected": [expected], "texts": texts,
            "caret": { "text": texts.len() - 1, "offset": 1 },
            "composing": { "text": 0, "start": 0, "end": 1 },
            "format": {
                "range": { "text": 0, "start": 0, "end": 1 }, "change": { "bold": true },
            },
        });
        let ask = serde_json::from_value(ask).unwrap();
        word_ask::typed_lines(&d.office, &id, version, ask, false, &None)
    };
    let one = lines(text[0], &["Đoạn một mới."], &base).unwrap();
    assert_eq!(one[..4], *b"AMBT");
    lines(text[0], &["Đoạn", "một mới."], &base).unwrap();
    let other = lines("Something else", &["x"], &base).unwrap_err();
    assert_eq!((other.kind, &*other.code), (Kind::Invalid, "typed_differs"));
    let stale = lines(text[0], &["x"], "1:2").unwrap_err();
    assert_eq!(
        (stale.kind, stale.current_version),
        (Kind::Conflict, Some(base.clone()))
    );
    assert!(read(&path) == before);
}

#[test]
fn a_document_is_shown_by_pages_and_follows_its_edits() {
    let d = Desk::new();
    let (id, _) = open(&d, "headings-docx", "a.docx");
    let s = &d.office;
    let first = word::layout(s, &id, false, Some(1), false).unwrap();
    assert!(first.partial.is_some());
    let page = |n, version: &str, lines| word::page(s, &id, n, version, false, lines);
    let drawn = page(0, &first.file_version, false).unwrap();
    assert!(amba_office::display::decode(&drawn).is_ok());
    // The rest.
    let view = View {
        partial: true,
        ..View::default()
    };
    word::update(s, &id, &first.file_version, view).unwrap();
    let whole = word::layout(s, &id, false, None, false).unwrap();
    assert!(whole.partial.is_none() && whole.page_count > 1);
    let with_lines = page(0, &whole.file_version, true).unwrap();
    assert!(with_lines.len() > page(0, &whole.file_version, false).unwrap().len());
    let none = page(whole.page_count, &whole.file_version, false).unwrap_err();
    assert_eq!((none.kind, &*none.code), (Kind::Invalid, "no_page"));

    let typed = type_on(
        &d,
        &id,
        "Giới thiệu",
        &["Mở đầu"],
        None,
        &whole.file_version,
    );
    let now = &typed[0].file_version;
    word::prepare(s, &id, now);
    let changed = word::update(s, &id, &whole.file_version, View::default()).unwrap();
    let PageUpdate::Delta { layout, .. } = &changed else {
        panic!("{changed:?}")
    };
    assert_eq!(&layout.file_version, now);
    // A page of the version before is not mixed in.
    let stale = page(0, &whole.file_version, false).unwrap_err();
    assert_eq!(
        (stale.kind, stale.current_version.as_ref()),
        (Kind::Conflict, Some(now))
    );
    assert_eq!(d.reports(), []);

    s.close(&id);
    let closed = word::layout(s, &id, false, None, false).unwrap_err();
    assert_eq!(closed.code, "closed");
    assert!(s.watch.turns().is_empty());
}

/// The name of the layout the page shows: the base of an edit at a place in its lines.
fn seen(s: &Office, id: &str) -> String {
    let shown = word::layout(s, id, false, None, true).unwrap();
    let shown = serde_json::to_value(&shown).unwrap();
    shown["seen"].as_str().unwrap().to_string()
}

#[test]
fn an_edit_at_a_place_of_the_layout_is_no_change_by_another_program() {
    let d = Desk::new();
    let (id, _) = open(&d, "edit-docx", "a.docx");
    let s = &d.office;
    let text = documents::EDIT_PARAS;
    let first = seen(s, &id);
    let typed = type_on(&d, &id, text[0], &["Đoạn một mới."], None, &first);
    assert!(
        first != typed[0].file_version && first.contains('@'),
        "{first}"
    );
    assert_eq!(d.reports(), []);
    let base = seen(s, &id);
    let kind =
        json!({ "kind": "addComment", "range": range(1, 0, 1, 4), "text": "?", "author": "An" });
    change(&d, &id, kind, &base).unwrap();
    assert_eq!(d.reports(), []);
}

/// The page read another program's change before the watcher saw it, and wrote at a place on top.
#[test]
fn another_programs_change_is_told_when_an_edit_at_a_place_came_first() {
    let d = Desk::new();
    let (id, _) = open(&d, "edit-docx", "a.docx");
    let s = &d.office;
    seen(s, &id);
    let path = d.dir.path().join("a.docx");
    write("headings-docx", &path).unwrap().unwrap();
    let base = seen(s, &id);
    let typed = type_on(&d, &id, "Giới thiệu", &["Mở đầu"], None, &base);
    let written = Version::from(&*typed[0].file_version);
    assert_eq!(d.reports(), [Report::Changed(written)]);
    assert_eq!(d.reports(), []);
}

#[test]
fn another_program_is_noticed_and_reads_hold_for_one_version() {
    let d = Desk::new();
    let (id, base) = open(&d, "edit-docx", "a.docx");
    let s = &d.office;
    word::layout(s, &id, false, None, false).unwrap();
    let text = documents::EDIT_PARAS;
    let span = || serde_json::from_value(range(0, 4, 1, 4)).unwrap();
    let found = word::check_paragraph(s, &id, 0, text[0], &base, &None).unwrap();
    assert_eq!(
        serde_json::to_value(found).unwrap(),
        json!({ "fileVersion": base, "paragraph": 0, "links": [], "fields": [] })
    );
    let found = word::check_range(s, &id, &span(), &base).unwrap();
    assert_eq!(
        serde_json::to_value(found).unwrap(),
        json!({ "fileVersion": base, "text": "Đoạn hai nối vào đây." })
    );
    word::format(s, &id, &span(), &None).unwrap();
    let setup = word::page_setup(s, &id, None, &base).unwrap();
    assert_eq!(setup.sections, 1);

    write("table-docx", &d.dir.path().join("a.docx"))
        .unwrap()
        .unwrap();
    assert_eq!(d.reports().len(), 1);
    let stale = [
        word::check_paragraph(s, &id, 0, text[0], &base, &None).unwrap_err(),
        word::check_range(s, &id, &span(), &base).unwrap_err(),
        word::page_setup(s, &id, None, &base).unwrap_err(),
    ];
    for e in stale {
        assert_eq!(e.kind, Kind::Conflict, "{e:?}");
    }
}

#[test]
fn an_older_document_is_edited_in_its_own_format_and_copied_as_a_newer_one() {
    let d = Desk::new();
    let (id, base) = open(&d, "bin-doc-pages", "a.doc");
    let path = d.dir.path().join("a.doc");
    let before = read(&path);
    let to = |name: &str| d.dir.path().join(name);
    let copy = copy_as_newer(&d.office, &id, &to("b"), false).unwrap();
    assert_eq!((&*copy.name, &*copy.format), ("b.docx", "docx"));
    assert!(read(&to("b.docx")).starts_with(b"PK"));
    assert!(read(&path) == before);
    let layout = |id: &str| word::layout(&d.office, id, false, None, false).unwrap();
    assert_eq!(
        layout(&copy.id).paragraph_count,
        layout(&id).paragraph_count
    );

    // Each is edited on its own from here on.
    let kept = read(&to("b.docx"));
    let typed = type_on(&d, &id, "Báo cáo quý", &["Báo cáo năm"], None, &base);
    assert!(read(&path).starts_with(&[0xD0, 0xCF, 0x11, 0xE0]));
    assert!(read(&to("b.docx")) == kept);
    let base = layout(&copy.id).file_version;
    type_on(&d, &copy.id, "Báo cáo quý", &["Báo cáo tuần"], None, &base);
    let change = typed[0].revision_id.as_ref().unwrap();
    undo(&d.office, &id, change, &typed[0].file_version).unwrap();
    assert!(read(&path) == before);

    let exists = copy_as_newer(&d.office, &id, &to("b.docx"), false).unwrap_err();
    assert_eq!(exists.code, "exists");
    let newer = copy_as_newer(&d.office, &copy.id, &to("c.docx"), false).unwrap_err();
    assert_eq!(newer.code, "unsupported_type");
    assert!(!to("c.docx").exists());
    // A copy of the same type.
    let same = save_copy(&d.office, &copy.id, &to("d.docx")).unwrap();
    assert_eq!(same.name, "d.docx");
}

#[test]
fn an_older_document_with_a_password_keeps_it() {
    let d = Desk::new();
    let (id, base) = open(&d, "bin-doc-crypto", "a.doc");
    let locked = word::layout(&d.office, &id, false, None, false).unwrap_err();
    assert_eq!((locked.kind, &*locked.code), (Kind::Invalid, "password"));
    unlock_file(&d.office, &id, &compound::QA_PASSWORD.into(), 0).unwrap();
    word::layout(&d.office, &id, false, None, false).unwrap();
    type_on(&d, &id, "Báo cáo quý", &["Báo cáo năm"], None, &base);
    assert!(amba_office::offcrypto::lock_of(&read(&d.dir.path().join("a.doc"))).is_some());
    let to = d.dir.path().join("b.docx");
    let e = copy_as_newer(&d.office, &id, &to, false).unwrap_err();
    assert_eq!(e.code, "crypto_copy_unprotected");
    assert!(!to.exists());
    let copy = copy_as_newer(&d.office, &id, &to, true).unwrap();
    word::layout(&d.office, &copy.id, false, None, false).unwrap();
}

/// The older types open too. A template and a file with macros have no view yet, so neither the dialog
/// nor the command line opens one.
#[test]
fn a_person_opens_documents_and_decks_of_both_types_but_no_template() {
    let d = Desk::new();
    let files = [
        ("edit-docx", "a.DOCX", "docx"),
        ("deck-pptx", "a.pptx", "pptx"),
        ("bin-doc-pages", "a.doc", "doc"),
        ("bin-ppt-slides", "a.ppt", "ppt"),
    ];
    for (kind, name, format) in files {
        let path = d.dir.path().join(name);
        write(kind, &path).unwrap().unwrap();
        let opened = d.office.open(&[path]);
        assert!(opened.failed.is_empty(), "{opened:?}");
        let info = &opened.files[0];
        assert_eq!((&*info.format, info.read_only), (format, None));
    }
    for (kind, name) in [("edit-docx", "a.dotx"), ("deck-pptx", "a.pptm")] {
        let path = d.dir.path().join(name);
        write(kind, &path).unwrap().unwrap();
        let opened = d.office.open(&[path]);
        assert!(opened.files.is_empty());
        assert_eq!(opened.failed[0].error.code, "unsupported_format", "{name}");
    }
}

#[test]
fn a_document_of_either_type_is_saved_as_a_pdf_and_stays_as_it_is() {
    let d = Desk::new();
    for (kind, name) in [("edit-docx", "a.docx"), ("bin-doc-pages", "b.doc")] {
        let (id, base) = open(&d, kind, name);
        let to = d.dir.path().join(format!("{name}.pdf"));
        let done = word::export(&d.office, &id, false, Some("vi"), &to).unwrap();
        assert_eq!(done.name, format!("{name}.pdf"));
        assert!(read(&to).starts_with(b"%PDF-"), "{name}");
        assert_eq!(version(&d.dir.path().join(name)), base);
    }
}
