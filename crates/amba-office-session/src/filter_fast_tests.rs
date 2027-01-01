//! The filter of a sheet of more than 32 MB of text: what is written and what is not touched,
//! the view after it, undo, and what happens when the file changed, someone else is writing, or
//! the write fails or is killed.

use std::fmt::Write as _;
use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};
use std::sync::LazyLock;

use amba_office::numfmt::Locale;
use amba_office::verifier::package::{read_all, Package};
use amba_office::xlsx::filter_patch::FAST_FILTER_MIN_BYTES;
use amba_office::xlsx::view::ViewWorkbook;
use rust_xlsxwriter::Workbook;

use super::*;
use crate::atomic::fault;
use crate::plan_filter::{filter_op, Day, FilterAction};
use crate::test_store::{assert_sound, host_session, Desk};
use crate::{Actor, BusyPhase, Holder, Limits, OpsOptions, SessionEvent, Stage, StoreError};

const SHEET: &str = "xl/worksheets/sheet1.xml";
const ROWS: u32 = 1_100;

/// `Data`: a name (A or B in turn) and a number in each row; `Other`: one number.
fn small_book() -> Vec<u8> {
    let mut wb = Workbook::new();
    let s = wb.add_worksheet().set_name("Data").unwrap();
    s.write_string(0, 0, "Name").unwrap();
    s.write_string(0, 1, "Qty").unwrap();
    for r in 1..ROWS {
        s.write_string(r, 0, if r % 2 == 0 { "A" } else { "B" })
            .unwrap();
        s.write_number(r, 1, f64::from(r)).unwrap();
    }
    s.autofilter(0, 0, ROWS - 1, 1).unwrap();
    let o = wb.add_worksheet().set_name("Other").unwrap();
    o.write_number(0, 0, 1.0).unwrap();
    wb.save_to_buffer().unwrap()
}

/// [`small_book`] with a long note at the end of each row, together past the size the engine
/// is asked to parse.
fn large_book() -> Vec<u8> {
    static BOOK: LazyLock<Vec<u8>> = LazyLock::new(|| {
        // Numbered: the same words over and over shrink so far that the package is refused.
        let note: String = (0..300)
            .map(|n| format!("{n} {}", "note ".repeat(20)))
            .collect();
        let mut p = Package::open(small_book()).unwrap();
        let old = p.read_str(SHEET).unwrap();
        let mut xml = String::with_capacity(40 << 20);
        for (i, row) in old.split("</row>").enumerate() {
            if i > 0 {
                write!(
                    xml,
                    r#"<c r="C{i}" t="inlineStr"><is><t>{note}</t></is></c></row>"#
                )
                .unwrap();
            }
            xml.push_str(row);
        }
        assert!(xml.len() as u64 >= FAST_FILTER_MIN_BYTES);
        p.write(SHEET, xml.into_bytes());
        p.save().unwrap()
    });
    BOOK.clone()
}

fn grid() -> WriteMeta<'static> {
    WriteMeta::new(&Actor::Owner, "grid").with_stamp("An")
}

/// Shows the rows named `name` only.
fn only(wb: &ViewWorkbook, name: &str) -> Op {
    let day = Day {
        year: 2026,
        month: 1,
        day: 2,
    };
    let set = FilterAction::Set {
        col: 0,
        values: vec![name.into()],
        blank: false,
        dates: vec![],
    };
    filter_op(wb, "Data", None, &set, Locale::EnUs, day).unwrap()
}

fn filter(d: &Desk, op: &Op, base: &Version) -> Result<Option<FilterOutcome>, SessionError> {
    d.session.filter_large_sheet(&d.target, op, base, &grid())
}

/// Filters the large book by name A as the owner who has it open.
fn filter_a(d: &Desk) -> Result<FilterOutcome, SessionError> {
    let op = only(&d.view(), "A");
    filter(d, &op, &d.version()).map(|out| out.expect("a large sheet"))
}

fn hidden(wb: &ViewWorkbook) -> Vec<u32> {
    let s = wb.sheet("Data").unwrap();
    (0..ROWS).filter(|r| s.row_hidden(*r)).collect()
}

fn odd_rows() -> Vec<u32> {
    (1..ROWS).filter(|r| r % 2 == 1).collect()
}

fn undo(d: &Desk, out: &FilterOutcome) {
    let rev = out.write.recorded.revision().unwrap();
    let done = d
        .session
        .undo(&d.target, rev, &d.version(), &grid())
        .unwrap();
    assert_eq!(done.version, Some(d.version()));
    assert!(d.bytes() == d.original, "byte for byte");
}

#[test]
fn a_filter_changes_the_sheet_alone_the_view_stays_open_and_undo_is_byte_for_byte() {
    let d = Desk::new("a.xlsx", large_book());
    let out = filter_a(&d).unwrap();
    assert!(out.write.report.fast);
    assert_eq!(out.write.version, Some(d.version()));
    assert_eq!(out.view, Some(SheetRefresh::Patched));
    d.check(1);

    let (old, new) = (
        read_all(&d.original).unwrap(),
        read_all(&d.bytes()).unwrap(),
    );
    assert_eq!(
        old.keys().collect::<Vec<_>>(),
        new.keys().collect::<Vec<_>>()
    );
    let changed: Vec<&str> = old
        .iter()
        .filter(|(name, part)| new[*name] != **part)
        .map(|(name, _)| name.as_str())
        .collect();
    assert_eq!(changed, ["docProps/core.xml", "xl/workbook.xml", SHEET]);

    let kept = d.session.views().cached(&d.path).unwrap();
    assert_eq!(hidden(&kept), odd_rows());
    let read = ViewWorkbook::from_bytes(d.bytes()).unwrap();
    assert_eq!(hidden(&read), odd_rows());
    let shown = kept.auto_filter("Data").unwrap().unwrap();
    assert_eq!(shown.columns[0].values, ["A"]);

    undo(&d, &out);
    d.check(2);
    assert!(hidden(&d.view()).is_empty());
}

#[test]
fn a_file_that_is_not_open_is_not_opened() {
    let d = Desk::new("a.xlsx", large_book());
    let op = only(&d.view(), "A");
    d.session.views().invalidate(&d.path);
    let out = filter(&d, &op, &d.version()).unwrap().unwrap();
    assert_eq!(out.view, None);
    assert!(d.session.views().cached(&d.path).is_none());
    assert_eq!(hidden(&d.view()), odd_rows());
    d.check(1);
}

/// What is left to the engine writes nothing and tells nobody; the engine's write follows.
#[test]
fn a_smaller_sheet_is_left_to_the_engine() {
    let d = Desk::new("a.xlsx", small_book());
    let op = only(&d.view(), "A");
    let base = d.version();
    assert!(filter(&d, &op, &base).unwrap().is_none());
    assert!(d.host.told().iter().all(|e| *e != "intent"));
    d.assert_untouched();
    let any = Precondition::Version(base);
    let o = OpsOptions::default();
    let out = d.session.apply_ops(&d.target, &[op], &any, o, &grid());
    out.unwrap();
    assert_eq!(hidden(&d.view()), odd_rows());
    d.check(1);

    let old = Desk::new("a.xls", amba_office::xls::test_writer::sample_book());
    let op = only(&ViewWorkbook::from_bytes(small_book()).unwrap(), "A");
    assert!(filter(&old, &op, &old.version()).unwrap().is_none());
    old.assert_untouched();
}

/// The file is written, then its view cannot be carried over.
#[cfg(unix)]
#[test]
fn a_view_that_cannot_be_kept_is_read_again() {
    use std::os::unix::fs::PermissionsExt;
    let d = Desk::new("a.xlsx", large_book());
    let allow = |p: &std::path::Path, mode| {
        std::fs::set_permissions(p, std::fs::Permissions::from_mode(mode)).unwrap()
    };
    // Nobody may open the new file for a moment: patching the view fails.
    let path = d.path.clone();
    fault::on_renamed(move || allow(&path, 0o000));
    let out = filter_a(&d).unwrap();
    assert_eq!(out.view, None);
    assert_eq!(out.write.version, Some(d.version()), "written all the same");
    assert!(
        d.session.views().cached(&d.path).is_none(),
        "the old view is gone"
    );
    allow(&d.path, 0o644);
    assert_eq!(hidden(&d.view()), odd_rows(), "the new file is shown");
    d.check(1);
    undo(&d, &out);
    assert!(hidden(&d.view()).is_empty());
}

/// The same on Windows, where another program opens the new file at once and lets nobody read it.
#[cfg(windows)]
#[test]
fn a_view_that_cannot_be_kept_is_read_again() {
    use std::{cell::RefCell, rc::Rc};
    let d = Desk::new("a.xlsx", large_book());
    let held = Rc::new(RefCell::new(None));
    let (holder, path) = (held.clone(), d.path.clone());
    fault::on_renamed(move || {
        holder.replace(Some(crate::test_dir::hold(&path, 0)));
    });
    let out = filter_a(&d).unwrap();
    assert_eq!(out.view, None);
    assert_eq!(out.write.version, Some(d.version()), "written all the same");
    assert!(
        d.session.views().cached(&d.path).is_none(),
        "the old view is gone"
    );
    held.take();
    assert_eq!(hidden(&d.view()), odd_rows(), "the new file is shown");
    d.check(1);
    undo(&d, &out);
    assert!(hidden(&d.view()).is_empty());
}

#[test]
fn a_file_that_changed_is_refused() {
    let d = Desk::new("a.xlsx", large_book());
    let seen = d.version();
    let op = only(&d.view(), "B");
    let first = filter_a(&d).unwrap();
    let saved = d.bytes();
    let stale = filter(&d, &op, &seen);
    assert!(
        matches!(&stale, Err(SessionError::Conflict { current, .. }) if *current == first.write.version),
        "{stale:?}"
    );
    assert!(d.bytes() == saved);
    d.check(1);

    // Changed by a program that takes no lock, after everything was worked out.
    let d = Desk::new("a.xlsx", large_book());
    let path = d.path.clone();
    fault::on_rename(move || std::fs::write(path, b"another program").unwrap());
    let refused = filter_a(&d);
    assert!(matches!(refused, Err(SessionError::Conflict { .. })));
    assert_eq!(d.bytes(), b"another program");
    assert!(d.host.kept.lock().unwrap().is_empty());
}

#[test]
fn a_file_someone_works_on_is_busy() {
    let d = Desk::new("a.xlsx", large_book());
    let op = only(&d.view(), "A");
    let held = crate::lock::lock_within(&d.path, std::time::Duration::ZERO).unwrap();
    std::thread::scope(|s| {
        let busy = s.spawn(|| filter(&d, &op, &d.version())).join().unwrap();
        assert!(matches!(busy, Err(SessionError::Busy { .. })), "{busy:?}");
    });
    drop(held);
    d.assert_untouched();

    // An agent that takes the file while the owner waits for the lock.
    d.host.on_check(|_, phase| match phase {
        BusyPhase::InsideLock => Err(Holder::named("an agent")),
        _ => Ok(()),
    });
    let taken = filter(&d, &op, &d.version());
    assert!(matches!(taken, Err(SessionError::Busy { .. })), "{taken:?}");
    d.assert_untouched();
}

#[test]
fn an_error_before_the_replacement_leaves_the_old_file() {
    let d = Desk::new("a.xlsx", large_book());
    fault::fill_disk();
    let full = filter_a(&d);
    assert!(
        matches!(&full, Err(SessionError::Failed { stage, .. }) if *stage == Stage::Write),
        "{full:?}"
    );
    assert_eq!(d.host.abandoned.lock().unwrap().len(), 1);
    d.assert_untouched();

    // No undo copy, no write.
    let d = Desk::new("a.xlsx", large_book());
    d.host
        .on_record(|_| Err(StoreError::Failed("no space".into())));
    assert_eq!(
        filter_a(&d).unwrap_err(),
        SessionError::failed(Stage::Record, "no space")
    );
    d.assert_untouched();
}

#[cfg(unix)]
#[test]
fn the_file_keeps_its_permissions() {
    use std::os::unix::fs::PermissionsExt;
    let d = Desk::new("a.xlsx", large_book());
    let mode = || std::fs::metadata(&d.path).unwrap().permissions().mode() & 0o7777;
    for m in [0o600, 0o640, 0o444] {
        std::fs::set_permissions(&d.path, std::fs::Permissions::from_mode(m)).unwrap();
        let out = filter_a(&d).unwrap();
        assert_eq!(mode(), m, "{m:o}");
        undo(&d, &out);
        assert_eq!(mode(), m, "{m:o}");
    }
}

/// A filter that is held, and killed, by the test below.
#[test]
#[ignore = "run by a_killed_filter_leaves_a_whole_file"]
fn killed_filter() {
    let Ok(path) = std::env::var("AMBA_SESSION_KILL_FILE") else {
        return;
    };
    let after = std::env::var("AMBA_SESSION_KILL_AFTER").is_ok();
    let (session, host) = host_session(Limits::default());
    let wait = || {
        println!("\nheld");
        loop {
            std::thread::park();
        }
    };
    if after {
        host.on_event(move |e| {
            if matches!(e, SessionEvent::Written { .. }) {
                wait()
            }
        });
    } else {
        // The revision is recorded, the new bytes are in the temporary file.
        fault::on_rename(wait);
    }
    let base = Version::of_file(path.as_ref()).unwrap();
    let op = only(&session.views().get(path.as_ref()).unwrap(), "A");
    let t = Target::new(path, "a.xlsx");
    let _ = session.filter_large_sheet(&t, &op, &base, &grid());
    unreachable!("held before");
}

#[test]
fn a_killed_filter_leaves_a_whole_file() {
    for after in [false, true] {
        let d = Desk::new("a.xlsx", large_book());
        let mut child = Command::new(std::env::current_exe().unwrap());
        child
            .args(["--exact", "filter_fast::tests::killed_filter"])
            .args(["--ignored", "--nocapture"])
            .env("AMBA_SESSION_KILL_FILE", &d.path)
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        if after {
            child.env("AMBA_SESSION_KILL_AFTER", "1");
        }
        let mut child = child.spawn().unwrap();
        let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
        assert!(lines.any(|l| l.unwrap() == "held"), "the write got there");
        child.kill().unwrap();
        child.wait().unwrap();
        assert_sound(&d.path);
        if after {
            assert_eq!(hidden(&d.view()), odd_rows(), "wholly the new file");
        } else {
            assert!(d.bytes() == d.original, "wholly the old file");
        }
    }
}
