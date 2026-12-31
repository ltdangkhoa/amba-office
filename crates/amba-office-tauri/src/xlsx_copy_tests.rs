use std::path::Path;

use amba_office::numfmt::Locale;
use amba_office::offcrypto::{lock_new, lock_of, Method};
use amba_office::{ods, xls, xlsb};
use amba_office_session::legacy_sheet;

use crate::edits_tests::Desk;
use crate::files::ReadOnly;
use crate::unlock::unlock_file;
use crate::views;
use crate::xlsx_copy::{copy_as_ods, copy_as_xlsx};

fn read(path: &Path) -> Vec<u8> {
    std::fs::read(path).unwrap()
}

#[test]
fn an_older_file_is_copied_as_xlsx_and_the_copy_opens() {
    let books = [
        ("a.xls", xls::test_writer::sample_book()),
        ("a.xlsb", xlsb::test_writer::sample()),
        ("a.ods", ods::test_writer::sample_book()),
    ];
    for (name, bytes) in books {
        let d = Desk::new();
        let (id, _) = d.show(name, &bytes);
        let to = d.dir.path().join("b.xlsx");
        let done = copy_as_xlsx(&d.office, &id, &to, false, Locale::EnUs).unwrap();
        assert_eq!(
            (done.file.name.as_str(), done.file.read_only),
            ("b.xlsx", None)
        );
        assert!(!done.macros_dropped, "{name}");
        let format = name.rsplit('.').next().unwrap();
        assert!(
            read(&to) == legacy_sheet::to_xlsx(format, &bytes).unwrap(),
            "{name}"
        );
        assert!(read(&d.dir.path().join(name)) == bytes, "{name}");
        let names = |id: &str| {
            let tabs = views::tabs(&d.office, id).unwrap();
            tabs.sheets.into_iter().map(|s| s.name).collect::<Vec<_>>()
        };
        assert_eq!(names(&done.file.id), names(&id), "{name}");
    }
}

#[test]
fn a_copy_replaces_nothing() {
    let d = Desk::new();
    let (id, _) = d.show("a.xls", &xls::test_writer::sample_book());
    let there = d.put("b.xlsx", b"mine");
    // With and without the ending typed.
    for to in ["b.xlsx", "b"] {
        let e =
            copy_as_xlsx(&d.office, &id, &d.dir.path().join(to), false, Locale::EnUs).unwrap_err();
        assert_eq!(e.code, "exists", "{to}");
        assert_eq!(read(&there), b"mine");
    }
    let done = copy_as_xlsx(
        &d.office,
        &id,
        &d.dir.path().join("Budget 1.2"),
        false,
        Locale::EnUs,
    )
    .unwrap();
    assert_eq!(done.file.name, "Budget 1.2.xlsx");
}

#[test]
fn a_newer_file_has_no_such_copy() {
    let d = Desk::new();
    let (id, _) = d.show("a.xlsx", &crate::edits_tests::book(1, "x"));
    let e = copy_as_xlsx(
        &d.office,
        &id,
        &d.dir.path().join("b.xlsx"),
        false,
        Locale::EnUs,
    )
    .unwrap_err();
    assert_eq!(e.code, "unsupported_type");
}

#[test]
fn a_copy_without_the_password_is_agreed_to_first() {
    let d = Desk::new();
    let locked = lock_new(
        &xls::test_writer::sample_book(),
        Method::CryptoApi,
        "copy-studio",
    )
    .unwrap();
    let id = d.office.files.add(&d.put("a.xls", &locked)).unwrap().id;
    unlock_file(&d.office, &id, &"copy-studio".into(), 0).unwrap();
    let to = d.dir.path().join("b.xlsx");
    let e = copy_as_xlsx(&d.office, &id, &to, false, Locale::EnUs).unwrap_err();
    assert_eq!(e.code, "crypto_copy_unprotected");
    assert!(!to.exists());
    let done = copy_as_xlsx(&d.office, &id, &to, true, Locale::EnUs).unwrap();
    assert_eq!(
        views::tabs(&d.office, &done.file.id).unwrap().sheets.len(),
        2
    );
    assert!(lock_of(&read(&d.dir.path().join("a.xls"))).is_some());
}

/// Shown, not edited: the copy is what can be edited.
#[test]
fn an_ods_file_opens_read_only() {
    let d = Desk::new();
    let info = d
        .office
        .files
        .add(&d.put("a.ods", &ods::test_writer::sample_book()));
    assert_eq!(info.unwrap().read_only, Some(ReadOnly::Format));
}

#[test]
fn a_delimited_file_is_copied_as_ods_and_nothing_is_replaced() {
    let d = Desk::new();
    let (id, _) = d.show("a.csv", "Mã;Tiền\n007;1,5\n".as_bytes());
    let to = |name: &str| d.dir.path().join(name);
    let made = copy_as_ods(&d.office, &id, &to("b"), Locale::ViVn).unwrap();
    assert_eq!((made.name.as_str(), made.format.as_str()), ("b.ods", "ods"));
    let book = ods::to_xlsx(&read(&to("b.ods"))).unwrap();
    let book = amba_office::xlsx::view::ViewWorkbook::from_bytes(book).unwrap();
    let sheet = book.sheet_at(0).unwrap();
    let cells = sheet.cells_in(1..2, 0..2).map(|c| format!("{:?}", c.value));
    assert_eq!(cells.collect::<Vec<_>>(), ["Text(\"007\")", "Number(1.5)"]);
    let e = copy_as_ods(&d.office, &id, &to("b.ods"), Locale::ViVn).unwrap_err();
    assert_eq!(e.code, "exists");
    let (book, _) = d.show("c.xlsx", &crate::edits_tests::book(1, "x"));
    let e = copy_as_ods(&d.office, &book, &to("d.ods"), Locale::ViVn).unwrap_err();
    assert_eq!(e.code, "unsupported_type");
}
