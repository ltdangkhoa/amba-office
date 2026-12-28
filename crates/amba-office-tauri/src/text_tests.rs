use super::*;
use crate::changes::{change_lines, clear, paste};
use crate::edits::undo;
use crate::edits_tests::Desk;
use crate::replace::{matches, replace};
use amba_office::numfmt::Locale;
use serde_json::{from_value, json};

const FROM: &[u8] = "Tên;Số\r\n001;1,5\r\n".as_bytes();

fn read(d: &Desk) -> String {
    let bytes = std::fs::read(d.dir.path().join("a.csv")).unwrap();
    String::from_utf8(bytes).unwrap()
}

#[test]
fn the_commands_of_a_sheet_write_text_and_are_undone() {
    let block = |v| from_value::<Block>(v).unwrap();
    let area = |r0: u32, c0: u32, r1: u32, c1: u32| json!({ "firstRow": r0, "firstCol": c0, "lastRow": r1, "lastCol": c1 });
    type Write = Box<dyn Fn(&Desk, &str, &str) -> Result<Saved>>;
    let writes: Vec<(&str, Write)> = vec![
        (
            "Tên;Số\r\n001;1,5\r\n;=A1\r\n",
            Box::new(move |d, id, base| {
                let cells = json!([{ "row": 2, "col": 1, "value": "=A1", "from": [0, 0] }]);
                let b = block(json!({ "cells": cells }));
                Ok(paste(&d.office, id, "Sheet 1", &b, base, Locale::ViVn)?.saved)
            }),
        ),
        (
            "Tên;Số\r\n;001\r\n",
            Box::new(move |d, id, base| {
                let mut cut = area(1, 0, 1, 0);
                cut["sheet"] = json!("Sheet 1");
                let cells = json!([{ "row": 1, "col": 1, "value": "001", "raw": 1.0 }]);
                let b = block(json!({ "cells": cells, "cut": cut }));
                Ok(paste(&d.office, id, "Sheet 1", &b, base, Locale::ViVn)?.saved)
            }),
        ),
        (
            "Tên;\r\n001;\r\n",
            Box::new(move |d, id, base| {
                let areas = from_value::<Vec<CellArea>>(json!([area(0, 1, 1_048_575, 1)]));
                clear(&d.office, id, "Sheet 1", &areas.unwrap(), base)
            }),
        ),
        (
            "Tên;Số\r\n\r\n001;1,5\r\n",
            Box::new(|d, id, base| {
                let l = json!({ "axis": "rows", "action": "insert", "at": 1, "count": 1 });
                change_lines(&d.office, id, "Sheet 1", from_value(l).unwrap(), base)
            }),
        ),
        (
            "Số\r\n1,5\r\n",
            Box::new(|d, id, base| {
                let l = json!({ "axis": "cols", "action": "delete", "at": 0, "count": 1 });
                change_lines(&d.office, id, "Sheet 1", from_value(l).unwrap(), base)
            }),
        ),
        (
            "Tên;Số\r\n9;1,5\r\n",
            Box::new(|d, id, base| {
                let r = json!({ "find": "001", "with": "9", "options": {}, "cell": null });
                let r = from_value(r).unwrap();
                let done = replace(&d.office, id, "Sheet 1", &r, base, Locale::ViVn)?;
                assert_eq!(done.count.replaced, 1);
                Ok(done.saved)
            }),
        ),
    ];
    for (want, write) in writes {
        let d = Desk::new();
        let (id, base) = d.show("a.csv", FROM);
        let saved = write(&d, &id, &base).unwrap();
        assert_eq!(read(&d), want);
        // Not on a version that is gone.
        assert_eq!(write(&d, &id, &base).unwrap_err().code, "conflict");
        let revision = saved.revision_id.unwrap();
        undo(&d.office, &id, &revision, &saved.file_version).unwrap();
        assert_eq!(read(&d).as_bytes(), FROM);
    }
}

#[test]
fn it_is_searched_for_a_replace() {
    let d = Desk::new();
    let (id, _) = d.show("a.csv", FROM);
    let found = matches(
        &d.office,
        &id,
        "Sheet 1",
        "1",
        &Default::default(),
        Locale::EnUs,
    );
    assert_eq!(found.unwrap().cells, [1, 0, 1, 1]);
}

#[test]
fn what_a_text_file_cannot_hold_is_refused() {
    let d = Desk::new();
    let (id, base) = d.show("a.csv", FROM);
    let freeze = crate::changes::apply(&d.office, &id, &[], &base);
    assert_eq!(freeze.unwrap_err().code, "not_in_text");
    assert_eq!(read(&d).as_bytes(), FROM);
}

#[test]
fn it_is_read_as_the_language_or_the_person_says() {
    let d = Desk::new();
    let (id, base) = d.show("a.csv", b"\x93\x8C|1\n");
    for (language, want) in [
        (None, "windows-1258"),
        (Some("ja"), "shift_jis"),
        // Not read here: it stays as it was.
        (Some("zh-TW"), "shift_jis"),
        (Some("en"), "windows-1252"),
        (Some("vi-VN"), "windows-1258"),
    ] {
        for_language(&d.office, language);
        assert_eq!(format(&d.office, &id).unwrap().encoding, want);
    }
    let shown = read_as(&d.office, &id, Some("shift_jis"), Some('|')).unwrap();
    let shown = serde_json::to_value(shown).unwrap();
    assert_eq!(shown["encoding"], "shift_jis");
    assert_eq!(
        (&shown["delimiter"], &shown["encodingChosen"]),
        (&json!("|"), &json!(true))
    );
    let e = read_as(&d.office, &id, Some("klingon"), None).unwrap_err();
    assert_eq!(e.code, "unknown_encoding");
    // The page read it another way.
    let e = convert(&d.office, &id, "utf-8", &base).unwrap_err();
    assert_eq!(e.code, "conflict");
    let done = convert(&d.office, &id, "utf-8", &d.version(&id)).unwrap();
    assert_eq!(read(&d), "\u{feff}東|1\n");
    let done = serde_json::to_value(done).unwrap();
    assert_eq!(done["fileVersion"], d.version(&id));
    assert_eq!(
        (&done["encoding"], &done["delimiter"]),
        (&json!("utf-8"), &json!("|"))
    );
}
