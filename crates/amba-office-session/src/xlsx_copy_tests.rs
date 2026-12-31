//! Copies of older files as `.xlsx`: nothing is replaced, and nothing is left after an error.

use amba_office::offcrypto::{lock_new, Method};
use amba_office::xls::test_writer::{number, ole, sheet, standard_globals, stream};
use amba_office::{ods, xls, xlsb};

use super::*;
use crate::atomic::fault;
use crate::test_store::{assert_sound, refusal, Desk};
use crate::{Actor, Recorded, Stage};

fn target(d: &Desk, name: &str) -> Target {
    Target::new(d.dir.path().join(name), name)
}

fn copy(d: &Desk, to: &str, unprotected: bool) -> Result<XlsxCopy, SessionError> {
    let meta = WriteMeta::new(&Actor::Owner, "copy");
    let o = CopyOptions::default().with_unprotected(unprotected);
    d.session.copy_as_xlsx(&d.target, &target(d, to), o, &meta)
}

/// The original is as it was and nothing else is in the folder.
fn assert_alone(d: &Desk) {
    assert!(d.bytes() == d.original);
    assert_eq!(d.names(), [d.path.file_name().unwrap().to_str().unwrap()]);
    assert!(d.host.kept.lock().unwrap().is_empty());
}

#[test]
fn every_older_format_gets_a_copy_beside_it() {
    let books = [
        ("a.xls", xls::test_writer::sample_book()),
        ("a.xlsb", xlsb::test_writer::sample()),
        ("a.ods", ods::test_writer::sample_book()),
    ];
    for (name, bytes) in books {
        let d = Desk::new(name, bytes);
        let out = copy(&d, "b.xlsx", false).unwrap();
        assert_eq!(out.written.recorded, Recorded::NewFile);
        assert!(!out.macros_dropped, "{name}");
        let path = d.dir.path().join("b.xlsx");
        assert_sound(&path);
        // What the views show of the original.
        let ext = name.rsplit('.').next().unwrap();
        let shown = legacy_sheet::to_xlsx(ext, &d.original).unwrap();
        assert!(std::fs::read(&path).unwrap() == shown, "{name}");
        assert!(d.bytes() == d.original);
        assert_eq!(d.names(), [name, "b.xlsx"]);
        assert_eq!(d.host.told(), ["intent", "written"]);
    }
}

#[test]
fn a_file_that_is_there_is_never_replaced() {
    let d = Desk::new("a.xls", xls::test_writer::sample_book());
    let there = d.dir.file("b.xlsx", b"mine");
    let refused = copy(&d, "b.xlsx", false);
    assert!(matches!(refused, Err(SessionError::Conflict { .. })));
    assert_eq!(std::fs::read(&there).unwrap(), b"mine");

    // Another program makes the file while the copy is worked out, with and without links.
    for links in [true, false] {
        std::fs::remove_file(&there).unwrap();
        let path = there.clone();
        fault::on_rename(move || std::fs::write(path, b"theirs").unwrap());
        if !links {
            fault::no_links();
        }
        let refused = copy(&d, "b.xlsx", false);
        assert!(matches!(refused, Err(SessionError::Conflict { .. })));
        assert_eq!(std::fs::read(&there).unwrap(), b"theirs");
        assert_eq!(d.names(), ["a.xls", "b.xlsx"]);
    }
}

#[test]
fn nothing_is_left_after_an_error() {
    let d = Desk::new("a.xls", xls::test_writer::sample_book());
    let full = |r: Result<XlsxCopy, SessionError>| match r {
        Err(SessionError::Failed { stage, .. }) => assert_eq!(stage, Stage::Write),
        other => panic!("{other:?}"),
    };
    fault::fill_disk();
    full(copy(&d, "b.xlsx", false));
    assert_alone(&d);
    // On a disk without links the file is written under its own name.
    fault::no_links();
    fault::on_rename(fault::fill_disk);
    full(copy(&d, "b.xlsx", false));
    assert_alone(&d);

    let broken = Desk::new("a.ods", b"<?xml version=\"1.0\"?><office:document/>".into());
    match copy(&broken, "b.xlsx", false) {
        Err(SessionError::Open(e)) => assert_eq!(e.code(), Some("ods_flat_xml")),
        other => panic!("{other:?}"),
    }
    assert_alone(&broken);
}

#[test]
fn other_kinds_of_files_are_refused() {
    for name in ["a.xlsx", "a.txt", "a.doc"] {
        let d = Desk::new(name, b"x".into());
        let (code, message) = refusal(copy(&d, "b.xlsx", false));
        assert_eq!(code, "unsupported_type");
        assert!(message.contains(name.trim_start_matches('a')), "{message}");
        assert_alone(&d);
    }
    let d = Desk::new("a.xls", xls::test_writer::sample_book());
    for to in ["b.xlsm", "b.xls", "b"] {
        assert_eq!(refusal(copy(&d, to, false)).0, "unsupported_type");
    }
    assert_alone(&d);
}

#[test]
fn lost_macros_and_a_lost_password_are_said() {
    let sheets = [sheet("S", vec![number(0, 0, 15, 1.0)])];
    let book = |storages: &[&str]| ole(&stream(&standard_globals(), &sheets), "Workbook", storages);
    let d = Desk::new("a.xls", book(&["_VBA_PROJECT_CUR"]));
    assert!(copy(&d, "b.xlsx", false).unwrap().macros_dropped);

    let password = "khoá-copy-1";
    let locked = lock_new(&book(&[]), Method::CryptoApi, password).unwrap();
    let d = Desk::new("a.xls", locked.clone());
    let refused = copy(&d, "b.xlsx", false).unwrap_err();
    assert_eq!(
        refused.to_string(),
        "crypto_copy_unprotected: the copy will have no password"
    );
    match copy(&d, "b.xlsx", true) {
        Err(SessionError::Open(e)) => assert_eq!(e.code(), Some("xls_encrypted")),
        other => panic!("{other:?}"),
    }
    assert_alone(&d);
    unlock::try_password(&locked, password).unwrap();
    copy(&d, "b.xlsx", true).unwrap();
    assert_sound(&d.dir.path().join("b.xlsx"));
    assert!(d.bytes() == d.original, "the original keeps its password");
}

#[test]
fn a_delimited_file_is_saved_as_a_new_ods_and_nothing_is_replaced() {
    let d = Desk::new("a.csv", "Mã,Ngày,Tiền\n007,31/12/2026,\"1.234,5\"\n".into());
    let numbers = CopyOptions::default().with_numbers(Some(NumberLocale::new(
        ',',
        Some('.'),
        DateOrder::Dmy,
        '/',
    )));
    let copy = |to: &str| {
        let meta = WriteMeta::new(&Actor::Owner, "copy");
        d.session
            .copy_as_ods(&d.target, &target(&d, to), numbers, &meta)
    };
    assert_eq!(copy("b.ods").unwrap().recorded, Recorded::NewFile);
    assert!(d.bytes() == d.original);
    let made = std::fs::read(d.dir.path().join("b.ods")).unwrap();
    let book =
        amba_office::xlsx::view::ViewWorkbook::from_bytes(ods::to_xlsx(&made).unwrap()).unwrap();
    let sheet = book.sheet_at(0).unwrap();
    let cells: Vec<String> = sheet
        .cells_in(1..2, 0..3)
        .map(|c| format!("{:?}", c.value))
        .collect();
    assert_eq!(
        cells,
        ["Text(\"007\")", "Number(46387.0)", "Number(1234.5)"]
    );
    assert!(matches!(copy("b.ods"), Err(SessionError::Conflict { .. })));
    assert_eq!(std::fs::read(d.dir.path().join("b.ods")).unwrap(), made);
    assert_eq!(refusal(copy("b.xlsx").map(|_| ())).0, "unsupported_type");
    let older = Desk::new("a.xls", xls::test_writer::sample_book());
    let meta = WriteMeta::new(&Actor::Owner, "copy");
    let made = older
        .session
        .copy_as_ods(&older.target, &target(&older, "b.ods"), numbers, &meta);
    assert_eq!(refusal(made.map(|_| ())).0, "unsupported_type");
}
