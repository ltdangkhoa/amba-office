use std::io::Write;
use std::path::Path;
use std::sync::{Arc, Mutex};

use amba_office::numfmt::Locale;
use amba_office::offcrypto::{lock_new, lock_of, Method};
use amba_office::xls::test_writer::sample_book;

use crate::edits::{edit_cells, save_copy, undo, CellInput};
use crate::edits_tests::{book, Desk};
use crate::error::{Kind, OfficeError};
use crate::unlock::{unlock_file, Password};
use crate::views;
use crate::Result;

fn locked(password: &str) -> Vec<u8> {
    lock_new(&sample_book(), Method::CryptoApi, password).unwrap()
}

fn open(d: &Desk, name: &str, bytes: &[u8]) -> String {
    d.office.files.add(&d.put(name, bytes)).unwrap().id
}

fn tabs(d: &Desk, id: &str) -> Result<usize> {
    views::tabs(&d.office, id).map(|t| t.sheets.len())
}

fn type_in(d: &Desk, id: &str, value: &str, base: &str) -> Result<crate::edits::Edited> {
    let sheet = views::tabs(&d.office, id)?.sheets[0].name.clone();
    let cell = CellInput {
        row: 9,
        value: value.into(),
        ..CellInput::default()
    };
    edit_cells(&d.office, id, &sheet, vec![cell], base, Locale::EnUs)
}

#[test]
fn a_locked_file_opens_with_its_password_only() {
    let d = Desk::new();
    let id = open(&d, "a.xls", &locked("one-studio"));
    let refused = |r: Result<usize>| r.unwrap_err();
    let e = refused(tabs(&d, &id));
    assert_eq!((e.kind, e.code.as_str()), (Kind::Invalid, "password"));
    let e = unlock_file(&d.office, &id, &"wrong".into(), 0).unwrap_err();
    assert_eq!(e.code, "crypto_wrong_password");
    assert_eq!(refused(tabs(&d, &id)).code, "password");
    unlock_file(&d.office, &id, &"one-studio".into(), 0).unwrap();
    assert_eq!(tabs(&d, &id).unwrap(), 2);
}

#[test]
fn an_unlocked_file_stays_protected_when_it_is_saved() {
    let d = Desk::new();
    let before = locked("two-studio");
    let id = open(&d, "a.xls", &before);
    unlock_file(&d.office, &id, &"two-studio".into(), 0).unwrap();
    let base = d.version(&id);
    let done = type_in(&d, &id, "new", &base).unwrap();
    let path = d.dir.path().join("a.xls");
    assert!(lock_of(&std::fs::read(&path).unwrap()).is_some());
    undo(
        &d.office,
        &id,
        &done.revision_id.unwrap(),
        &done.file_version,
    )
    .unwrap();
    assert!(std::fs::read(&path).unwrap() == before);
}

/// The key is kept as long as an open file needs it, not longer.
#[test]
fn a_closed_file_asks_for_its_password_again() {
    let d = Desk::new();
    let id = open(&d, "a.xls", &locked("three-studio"));
    let other = open(&d, "other.xls", &sample_book());
    unlock_file(&d.office, &id, &"three-studio".into(), 0).unwrap();
    d.office.close(&other);
    assert!(tabs(&d, &id).is_ok());
    // The copy has the same protection: it opens with the same key.
    let copy = save_copy(&d.office, &id, &d.dir.path().join("b.xls")).unwrap();
    d.office.close(&id);
    assert!(tabs(&d, &copy.id).is_ok());
    let base = d.version(&copy.id);
    type_in(&d, &copy.id, "new", &base).unwrap();
    d.office.close(&copy.id);
    for name in ["a.xls", "b.xls"] {
        let again = d.office.files.add(&d.dir.path().join(name)).unwrap().id;
        assert_eq!(tabs(&d, &again).unwrap_err().code, "password", "{name}");
    }
}

/// Another program that saves a file moves it away for a moment.
#[test]
fn a_file_out_of_reach_keeps_its_key_when_another_is_closed() {
    let d = Desk::new();
    let s = &d.office;
    let id = open(&d, "a.xls", &locked("four-studio"));
    unlock_file(s, &id, &"four-studio".into(), 0).unwrap();
    let copy = save_copy(s, &id, &d.dir.path().join("b.xls")).unwrap().id;
    let away = |name: &str| {
        let (at, to) = (d.dir.path().join(name), d.dir.path().join("away"));
        std::fs::rename(&at, &to).unwrap();
        move || std::fs::rename(&to, &at).unwrap()
    };
    let reads = |id: &str| {
        s.session.close(&s.files.target(id).unwrap());
        tabs(&d, id).unwrap();
    };
    let other = open(&d, "other.xls", &sample_book());
    let back = away("a.xls");
    s.close(&other);
    back();
    reads(&id);
    // Of the copy nobody asked yet whether it has a password.
    let back = away("b.xls");
    s.close(&id);
    back();
    reads(&copy);
    s.close(&copy);
    let again = s.files.add(&d.dir.path().join("a.xls")).unwrap().id;
    assert_eq!(tabs(&d, &again).unwrap_err().code, "password");
}

#[derive(Clone, Default)]
struct Log(Arc<Mutex<Vec<u8>>>);

impl Write for Log {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// Every file below `folder`. The one that holds the undo folder is locked while the app runs, and Windows
/// lets nobody read it then: it has to be empty.
pub(crate) fn files_in(folder: &Path) -> Vec<Vec<u8>> {
    let mut all = Vec::new();
    for entry in std::fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            all.extend(files_in(&path));
        } else if path.file_name().is_some_and(|name| name == ".lock") {
            assert_eq!(path.metadata().unwrap().len(), 0);
        } else {
            all.push(std::fs::read(path).unwrap());
        }
    }
    all
}

fn has(bytes: &[u8], text: &str) -> bool {
    let wide: Vec<u8> = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let find = |part: &[u8]| bytes.windows(part.len()).any(|w| w == part);
    find(text.as_bytes()) || find(&wide)
}

#[test]
fn the_password_is_in_no_log_error_or_file() {
    said_nowhere("a.xls", locked);
}

#[test]
fn the_password_of_a_package_is_in_no_log_error_or_file() {
    said_nowhere("a.xlsx", |password| {
        amba_office::encrypted::test_writer::lock_new(&book(12, "old"), password, true).unwrap()
    });
}

fn said_nowhere(name: &str, locked: impl Fn(&str) -> Vec<u8>) {
    const RIGHT: &str = "Right-Studio-4711";
    const WRONG: &str = "Wrong-Studio-0815";
    let d = Desk::new();
    let log = Log::default();
    let writer = log.clone();
    let listener = tracing_subscriber::fmt()
        .with_max_level(tracing::Level::TRACE)
        .with_writer(move || writer.clone())
        .finish();
    let mut errors: Vec<OfficeError> = Vec::new();
    tracing::subscriber::with_default(listener, || {
        tracing::trace!("the log is heard");
        let id = open(&d, name, &locked(RIGHT));
        errors.extend(tabs(&d, &id).err());
        errors.extend(unlock_file(&d.office, &id, &WRONG.into(), 0).err());
        unlock_file(&d.office, &id, &RIGHT.into(), 0).unwrap();
        let base = d.version(&id);
        type_in(&d, &id, "new", &base).unwrap();
        errors.extend(type_in(&d, &id, "late", &base).err());
        // A file of another kind, and one that is not there.
        let plain = open(&d, "b.xlsx", b"no workbook");
        errors.extend(unlock_file(&d.office, &plain, &RIGHT.into(), 0).err());
        errors.extend(unlock_file(&d.office, "none", &RIGHT.into(), 0).err());
        d.office.close(&id);
        tracing::trace!("{:?}", Password::from(RIGHT));
    });
    assert!(errors.len() >= 4, "{errors:?}");
    let log = log.0.lock().unwrap().clone();
    assert!(has(&log, "the log is heard"));
    let mut seen = files_in(d.dir.path());
    assert!(seen.len() > 2, "the undo copy is there");
    seen.push(log);
    seen.push(format!("{errors:?}").into_bytes());
    seen.push(serde_json::to_vec(&errors).unwrap());
    for bytes in seen {
        assert!(!has(&bytes, RIGHT) && !has(&bytes, WRONG));
    }
}
