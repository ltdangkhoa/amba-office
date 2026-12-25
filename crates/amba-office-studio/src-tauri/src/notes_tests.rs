use std::sync::LazyLock;

use rust_xlsxwriter::{Note, Workbook};
use serde_json::{json, Value};

use crate::changes::Saved;
use crate::edits_tests::{check_writes, Change, Desk};
use crate::error::Kind;
use crate::views::Cell;
use crate::{notes, Result};

/// `Data`: a note on A1 and a link on A2.
fn book() -> Vec<u8> {
    static BOOK: LazyLock<Vec<u8>> = LazyLock::new(|| {
        let mut wb = Workbook::new();
        let s = wb.add_worksheet().set_name("Data").unwrap();
        s.write_number(0, 0, 1.0).unwrap();
        let note = Note::new("first")
            .set_author("Ann")
            .add_author_prefix(false);
        s.insert_note(0, 0, &note).unwrap();
        s.write_url(1, 0, "https://example.com/").unwrap();
        wb.save_to_buffer().unwrap()
    });
    BOOK.clone()
}

/// Changes the note or link of `row` in column A as the page asks for it.
fn change(d: &Desk, id: &str, row: u32, ask: Value, author: &str, base: &str) -> Result<Saved> {
    let ask = serde_json::from_value(ask).unwrap();
    notes::change(
        &d.studio,
        id,
        "Data",
        Cell { row, col: 0 },
        &ask,
        author,
        base,
    )
}

fn shown(d: &Desk, id: &str) -> Value {
    serde_json::to_value(notes::read(&d.studio, id, "Data").unwrap()).unwrap()
}

#[test]
fn every_change_of_a_note_or_a_link_is_one_step_and_stops_at_a_changed_file() {
    let kinds: &[(&str, Change)] = &[
        ("a new note", |d, id, base| {
            let ask = json!({ "kind": "setComment", "text": "second" });
            change(d, id, 2, ask, "Bob", base)
        }),
        ("a changed note", |d, id, base| {
            let ask = json!({ "kind": "setComment", "text": "changed" });
            change(d, id, 0, ask, "Bob", base)
        }),
        ("a reply", |d, id, base| {
            let ask = json!({ "kind": "reply", "text": "done" });
            change(d, id, 0, ask, "Bob", base)
        }),
        ("resolved", |d, id, base| {
            change(
                d,
                id,
                0,
                json!({ "kind": "resolve", "done": true }),
                "",
                base,
            )
        }),
        ("no note", |d, id, base| {
            change(d, id, 0, json!({ "kind": "deleteComment" }), "", base)
        }),
        ("a new link", |d, id, base| {
            let ask = json!({ "kind": "setLink", "url": "mailto:a@example.com" });
            change(d, id, 2, ask, "", base)
        }),
        ("no link", |d, id, base| {
            change(d, id, 1, json!({ "kind": "removeLink" }), "", base)
        }),
    ];
    check_writes(&book(), kinds);
}

#[test]
fn a_note_is_answered_and_resolved_under_the_given_name() {
    let d = Desk::new();
    let (id, base) = d.show("a.xlsx", &book());
    let was = shown(&d, &id);
    assert_eq!(was["comments"][0]["text"], "first");
    assert_eq!(was["comments"][0]["author"], "Ann");
    assert_eq!(was["links"][0]["url"], "https://example.com/");
    let ask = json!({ "kind": "reply", "text": "done" });
    let long = format!("  Bob {}", "x".repeat(200));
    let one = change(&d, &id, 0, ask, &long, &base).unwrap();
    let ask = json!({ "kind": "resolve", "done": true });
    change(&d, &id, 0, ask, "", &one.file_version).unwrap();
    let now = shown(&d, &id);
    let reply = &now["comments"][0]["replies"][0];
    assert_eq!(reply["text"], "done");
    let author = reply["author"].as_str().unwrap();
    assert!(author.starts_with("Bob x"), "{author}");
    assert_eq!(author.chars().count(), 60);
    assert_eq!(now["comments"][0]["done"], true);
    assert_eq!(now["comments"][0]["byAgent"], false);
}

/// The page has a text for each of these codes.
#[test]
fn what_is_refused_writes_nothing_and_says_why() {
    let d = Desk::new();
    let (id, base) = d.show("a.xlsx", &book());
    let code = |ask: Value| {
        let e = change(&d, &id, 0, ask, " ", &base).unwrap_err();
        assert_eq!(e.kind, Kind::Invalid, "{e:?}");
        e.code
    };
    assert_eq!(
        code(json!({ "kind": "setComment", "text": "x" })),
        "no_author"
    );
    assert_eq!(
        code(json!({ "kind": "setLink", "url": " " })),
        "no_link_target"
    );
    assert_eq!(
        code(json!({ "kind": "setLink", "url": "file:///etc/hosts" })),
        "link_address"
    );
    assert_eq!(d.version(&id), base);
    let e = notes::read(&d.studio, &id, "None").unwrap_err();
    assert_eq!(e.code, "no_sheet");

    let xls = amba_office::xls::test_writer::noted_picture_book(
        &amba_office::ppt::test_writer::png(),
        vec![],
    );
    let (xls, base) = d.show("b.xls", &xls);
    let ask = json!({ "kind": "resolve", "done": true });
    let e = change(&d, &xls, 1, ask, "", &base).unwrap_err();
    assert_eq!(e.code, "no_resolved_state", "{e:?}");
}

#[test]
fn a_text_file_has_no_notes() {
    let d = Desk::new();
    let (id, _) = d.show("a.csv", b"a,b\n1,2\n");
    assert_eq!(shown(&d, &id), json!({ "comments": [], "links": [] }));
}
