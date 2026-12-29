//! Packages with a password: the page's reads and writes of them, and what is on the disk.

use std::time::{Duration, Instant};

use amba_office::encrypted::{is_encrypted, test_writer::lock_new};
use amba_office::numfmt::Locale;
use amba_office_qa::fixtures::locked::QA_PASSWORD;
use serde_json::json;

use crate::changes::sheet_delete_preview;
use crate::edits::{edit_cells, save_copy, undo, CellInput};
use crate::edits_tests::{book, Desk};
use crate::error::Kind;
use crate::unlock::{cancel, has_password, unlock_file};
use crate::unlock_tests::files_in;
use crate::word_tests::{open, read};
use crate::xlsx_copy::copy_as_xlsx;
use crate::{notes, pivots, slide_edits, slides, views, word, word_edits, Office, Result};

/// The file as its pane first reads it.
fn show(s: &Office, id: &str, name: &str) -> Result<()> {
    if name.ends_with("docx") {
        word::layout(s, id, false, None, false).map(drop)
    } else if name.ends_with("pptx") {
        slides::layout(s, id, "en").map(drop)
    } else {
        views::tabs(s, id).map(drop)
    }
}

/// Writes something new into the file: its version and the change to undo.
fn write(s: &Office, id: &str, name: &str, base: &str) -> (String, String) {
    if name.ends_with("docx") {
        let edit = json!({ "kind": "split", "at": { "paragraph": 0, "expected": "Đoạn một của bài kiểm tra.", "offset": 8 } });
        let edit = serde_json::from_value(edit).unwrap();
        let done = word_edits::edit(s, id, edit, base, &None).unwrap();
        let done = serde_json::to_value(done).unwrap();
        let text = |key: &str| done[key].as_str().unwrap().to_string();
        return (text("fileVersion"), text("revisionId"));
    }
    if name.ends_with("pptx") {
        let edit = json!({ "kind": "slides", "ops": [{ "kind": "add", "after": 1 }] });
        let edit = serde_json::from_value(edit).unwrap();
        let done = serde_json::to_value(slide_edits::edit(s, id, edit, base).unwrap()).unwrap();
        let text = |key: &str| done[key].as_str().unwrap().to_string();
        return (text("fileVersion"), text("revisionId"));
    }
    let sheet = views::tabs(s, id).unwrap().sheets[0].name.clone();
    let cell = CellInput {
        row: 9,
        value: "new".into(),
        ..CellInput::default()
    };
    let done = edit_cells(s, id, &sheet, vec![cell], base, Locale::EnUs).unwrap();
    (done.file_version, done.revision_id.unwrap())
}

#[test]
fn every_kind_opens_with_its_password_and_keeps_it() {
    for (kind, name) in [
        ("locked-grid-xlsx", "a.xlsx"),
        ("locked-standard-grid-xlsx", "b.xlsx"),
        ("locked-edit-docx", "a.docx"),
        ("locked-standard-edit-docx", "b.docx"),
        ("locked-deck-pptx", "a.pptx"),
        ("locked-xlsb-sample", "a.xlsb"),
    ] {
        let d = Desk::new();
        let s = &d.office;
        let (id, base) = open(&d, kind, name);
        let path = d.dir.path().join(name);
        let before = read(&path);
        let asks = |what: &str| {
            let e = show(s, &id, name).unwrap_err();
            assert_eq!(
                (e.kind, &*e.code),
                (Kind::Invalid, "password"),
                "{name}: {what}"
            );
        };
        asks("first");
        let e = unlock_file(s, &id, &"other".into(), 1).unwrap_err();
        assert_eq!(e.code, "crypto_wrong_password", "{name}");
        asks("after a wrong one");
        assert!(!has_password(s, &id).unwrap(), "{name}: not opened yet");
        unlock_file(s, &id, &QA_PASSWORD.into(), 2).unwrap();
        show(s, &id, name).unwrap();
        assert!(has_password(s, &id).unwrap(), "{name}");

        let (version, change) = write(s, &id, name, &base);
        assert!(
            read(&path) != before && is_encrypted(&read(&path)),
            "{name}"
        );
        assert!(has_password(s, &id).unwrap(), "{name}: after a save");
        let copy = save_copy(s, &id, &d.dir.path().join(format!("copy-{name}"))).unwrap();
        show(s, &copy.id, name).unwrap();
        assert!(has_password(s, &copy.id).unwrap(), "{name}: the copy");
        s.close(&copy.id);
        undo(s, &id, &change, &version).unwrap();
        assert!(read(&path) == before, "{name}: undone byte for byte");
        for file in files_in(d.dir.path()) {
            assert!(
                !file.starts_with(b"PK"),
                "{name}: a plain copy is on the disk"
            );
        }

        s.close(&id);
        let again = s.files.add(&path).unwrap().id;
        let e = show(s, &again, name).unwrap_err();
        assert_eq!(e.code, "password", "{name}: opened again");
    }
}

/// The reads that take the file itself, not the session's view of it.
#[test]
fn an_open_workbook_is_read_whole() {
    let d = Desk::new();
    let s = &d.office;
    let plain = book(12, "old");
    let file = lock_new(&plain, QA_PASSWORD, true).unwrap();
    let info = s.files.add(&d.put("a.xlsx", &file)).unwrap();
    unlock_file(s, &info.id, &QA_PASSWORD.into(), 0).unwrap();
    let (other, _) = d.show("plain.xlsx", &plain);
    let tabs = views::tabs(s, &info.id).unwrap().sheets;
    assert_eq!(tabs[0].tab_color.as_deref(), Some("FF8000"));
    assert_eq!(tabs, views::tabs(s, &other).unwrap().sheets);
    notes::read(s, &info.id, "Data").unwrap();
    pivots::list(s, &info.id).unwrap();
    sheet_delete_preview(s, &info.id, "Other").unwrap();
}

#[test]
fn a_workbook_without_a_chosen_password_opens_without_asking() {
    let d = Desk::new();
    let (id, base) = open(&d, "locked-default-grid-xlsx", "a.xlsx");
    show(&d.office, &id, "a.xlsx").unwrap();
    assert!(!has_password(&d.office, &id).unwrap());
    write(&d.office, &id, "a.xlsx", &base);
    assert!(is_encrypted(&read(&d.dir.path().join("a.xlsx"))));
}

#[test]
fn an_xlsx_copy_without_the_password_is_agreed_to_first() {
    let d = Desk::new();
    let (id, _) = open(&d, "locked-xlsb-sample", "a.xlsb");
    unlock_file(&d.office, &id, &QA_PASSWORD.into(), 0).unwrap();
    let to = d.dir.path().join("b.xlsx");
    let e = copy_as_xlsx(&d.office, &id, &to, false, Locale::EnUs).unwrap_err();
    assert_eq!(e.code, "crypto_copy_unprotected");
    assert!(!to.exists());
    let copy = copy_as_xlsx(&d.office, &id, &to, true, Locale::EnUs)
        .unwrap()
        .file
        .id;
    assert!(!has_password(&d.office, &copy).unwrap());
}

/// The file asks for seconds of work. Cancel, a cancel that comes first and closing the file end it.
#[test]
fn a_try_stops_when_it_is_cancelled() {
    let d = Desk::new();
    let s = &d.office;
    let (id, _) = open(&d, "locked-slow-grid-xlsx", "a.xlsx");
    cancel(s, &id, 1);
    let stops: [(u32, &dyn Fn()); 3] = [
        (1, &|| {}),
        (2, &|| cancel(s, &id, 2)),
        (3, &|| s.close(&id)),
    ];
    for (attempt, stop) in stops {
        let started = Instant::now();
        let e = std::thread::scope(|other| {
            let running = other.spawn(|| unlock_file(s, &id, &QA_PASSWORD.into(), attempt));
            // A file closed before the try begins is not open, which is another answer.
            while !s.tries.has(&id) && !running.is_finished() {
                std::thread::yield_now();
            }
            std::thread::sleep(Duration::from_millis(30));
            stop();
            running.join().unwrap().unwrap_err()
        });
        assert_eq!(e.code, "crypto_cancelled", "{attempt}");
        assert!(started.elapsed() < Duration::from_secs(1), "{attempt}");
    }
}
