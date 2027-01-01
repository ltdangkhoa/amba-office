//! A resize: what is written and what is not touched, the view after it, undo, and what happens
//! when the file changed, someone else is writing, or the write fails or is killed.

use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};
use std::sync::Arc;

use amba_office::xlsx::view::{CellValue, ViewWorkbook};
use rust_xlsxwriter::{FilterCondition, Formula, Workbook};

use super::*;
use crate::atomic::fault;
use crate::plan_sizes::shown_heights;
use crate::test_store::{assert_sound, host_session, refusal, Desk};
use crate::{Actor, Limits, SessionEvent, StoreError};

fn book() -> Vec<u8> {
    let mut wb = Workbook::new();
    for name in ["Data", "Other"] {
        let s = wb.add_worksheet().set_name(name).unwrap();
        for r in 0..6 {
            s.write_number(r, 0, f64::from(r)).unwrap();
            s.write_formula(r, 1, "=A1+1").unwrap();
        }
    }
    wb.save_to_buffer().unwrap()
}

const WIDER: ColSize = ColSize {
    col: 1,
    width: 30.0,
};

fn row(row: u32, height: Option<f64>) -> RowSize {
    RowSize { row, height }
}

fn grid() -> WriteMeta<'static> {
    WriteMeta::new(&Actor::Owner, "grid").with_stamp("An")
}

/// Column B wider and row 3 taller, as the owner who saw `base`.
fn resize(d: &Desk, base: &Version) -> Result<ResizeOutcome, SessionError> {
    let rows = [row(2, Some(40.0))];
    d.session
        .resize(&d.target, "Data", &[WIDER], &rows, base, &grid())
}

fn undo(d: &Desk, out: &ResizeOutcome) {
    let rev = out.write.recorded.revision().unwrap();
    d.session
        .undo(&d.target, rev, &d.version(), &grid())
        .unwrap();
    assert!(d.bytes() == d.original, "byte for byte");
}

fn sizes(wb: &ViewWorkbook) -> (f64, f64) {
    let s = wb.sheet("Data").unwrap();
    (s.col_width(1), s.row_height(2))
}

/// Whether column B and row 3 are hidden.
fn hidden_lines(wb: &ViewWorkbook) -> (bool, bool) {
    let s = wb.sheet("Data").unwrap();
    (s.col_hidden(1), s.row_hidden(2))
}

/// The name and the compressed bytes of every entry.
fn entries(bytes: &[u8]) -> Vec<(String, Vec<u8>)> {
    let mut a = ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut all = Vec::new();
    for i in 0..a.len() {
        let mut f = a.by_index_raw(i).unwrap();
        let mut v = Vec::new();
        f.read_to_end(&mut v).unwrap();
        all.push((f.name().unwrap().to_string(), v));
    }
    all
}

#[test]
fn only_the_sheet_changes_the_view_stays_open_and_undo_is_byte_for_byte() {
    let d = Desk::new("a.xlsx", book());
    let other = d.view().sheet("Other").unwrap();
    let before = d.view().sheet("Data").unwrap();
    let out = resize(&d, &d.version()).unwrap();
    assert!(out.write.report.fast);
    assert_eq!(out.write.version, Some(d.version()));
    assert_eq!(out.previous_cols, [before.col_width(1)]);
    assert_eq!(out.previous_rows, [None]);
    assert_eq!(
        out.write.report.applied,
        ["Data: set 1 column width(s)", "Data: set 1 row height(s)"]
    );
    d.check(1);

    let (old, new) = (entries(&d.original), entries(&d.bytes()));
    let changed: Vec<&str> = old
        .iter()
        .zip(&new)
        .filter(|(a, b)| a != b)
        .map(|(a, _)| a.0.as_str())
        .collect();
    assert_eq!(old.len(), new.len());
    assert_eq!(changed, ["xl/worksheets/sheet1.xml", "docProps/core.xml"]);

    // The open view has the new sizes, and its other sheet was not read again.
    let kept = d.session.views().cached(&d.path).unwrap();
    assert!(Arc::ptr_eq(&other, &kept.sheet("Other").unwrap()));
    assert_eq!(sizes(&kept), (30.0, 40.0));
    let read = ViewWorkbook::from_bytes(d.bytes()).unwrap();
    assert_eq!(sizes(&read), (30.0, 40.0));

    undo(&d, &out);
    d.check(2);
    assert_ne!(sizes(&d.view()).0, 30.0);
}

/// Data: 1 to 6 in A, their visible sum in C1, which Other reads. Row 3 is 40 points high.
fn summed() -> Vec<u8> {
    let mut wb = Workbook::new();
    let s = wb.add_worksheet().set_name("Data").unwrap();
    for r in 0..6 {
        s.write_number(r, 0, f64::from(r + 1)).unwrap();
    }
    s.set_row_height(2, 40.0).unwrap();
    s.set_column_width(1, 30.0).unwrap();
    s.write_formula(0, 2, Formula::new("=SUBTOTAL(109,A1:A6)").set_result("21"))
        .unwrap();
    let s = wb.add_worksheet().set_name("Other").unwrap();
    s.write_formula(0, 0, Formula::new("=Data!C1*2").set_result("42"))
        .unwrap();
    wb.save_to_buffer().unwrap()
}

/// The sum of Data and the cell of Other that reads it.
fn sums(d: &Desk) -> (String, String) {
    let wb = ViewWorkbook::from_bytes(d.bytes()).unwrap();
    let text = |sheet: &str, col| match wb.sheet(sheet).unwrap().cell(0, col).unwrap().value {
        CellValue::Number(n) => n.to_string(),
        v => panic!("{v:?}"),
    };
    (text("Data", 2), text("Other", 0))
}

#[test]
fn hidden_rows_leave_the_visible_sum_and_undo_is_byte_for_byte() {
    let d = Desk::new("a.xlsx", summed());
    let before = sizes(&d.view());
    let hide = |axis, lines, hidden| {
        (d.session)
            .hide_lines(
                &d.target,
                "Data",
                axis,
                lines,
                hidden,
                &d.version(),
                &grid(),
            )
            .unwrap()
    };
    let out = hide(StructureAxis::Rows, (2, 2), true);
    assert_eq!(out.report.applied, ["Data: hid rows 3:4"]);
    assert_eq!(out.version, Some(d.version()));
    d.check(1);
    assert_eq!(hidden_lines(&d.view()), (false, true));
    assert_eq!(sums(&d), ("14".into(), "28".into()));

    // Shown again, the row has its height and the sum its rows.
    hide(StructureAxis::Rows, (2, 2), false);
    assert_eq!(hidden_lines(&d.view()), (false, false));
    assert_eq!(sizes(&d.view()), before);
    assert_eq!(sums(&d), ("21".into(), "42".into()));

    // A hidden column changes no sum.
    let cols = hide(StructureAxis::Cols, (1, 1), true);
    assert!(cols.report.fast);
    assert_eq!(cols.report.applied, ["Data: hid columns B:B"]);
    assert_eq!(hidden_lines(&d.view()), (true, false));
    assert_eq!(sums(&d), ("21".into(), "42".into()));
    hide(StructureAxis::Cols, (1, 1), false);
    assert_eq!(hidden_lines(&d.view()), (false, false));
    assert_eq!(sizes(&d.view()), before);

    let d = Desk::new("b.xlsx", summed());
    let out = (d.session)
        .hide_lines(
            &d.target,
            "Data",
            StructureAxis::Rows,
            (2, 2),
            true,
            &d.version(),
            &grid(),
        )
        .unwrap();
    let rev = out.recorded.revision().unwrap();
    d.session
        .undo(&d.target, rev, &d.version(), &grid())
        .unwrap();
    assert!(d.bytes() == d.original, "byte for byte");
}

#[test]
fn rows_that_a_filter_hides_stay_hidden() {
    let mut wb = Workbook::new();
    let s = wb.add_worksheet().set_name("Data").unwrap();
    for r in 0..8 {
        s.write_number(r, 0, f64::from(r % 2)).unwrap();
    }
    // Rows 2 to 6 are filtered, which hides 3 and 5; 1 and 8 are hidden by hand.
    s.autofilter(1, 0, 5, 0).unwrap();
    s.filter_column(0, &FilterCondition::new().add_list_filter(1))
        .unwrap();
    for r in [0, 7] {
        s.set_row_hidden(r).unwrap();
    }
    let d = Desk::new("a.xlsx", wb.save_to_buffer().unwrap());
    let gone = || {
        let s = d.view().sheet("Data").unwrap();
        (0..9).filter(|&r| s.row_hidden(r)).collect::<Vec<u32>>()
    };
    let show = |lines| {
        let rows = StructureAxis::Rows;
        (d.session).hide_lines(&d.target, "Data", rows, lines, false, &d.version(), &grid())
    };
    let filtered = gone();
    assert!(filtered.len() > 3 && filtered.contains(&0) && filtered.contains(&7));
    assert_eq!(refusal(show((2, 3))).0, "filtered_rows");
    assert!(d.bytes() == d.original);
    show((0, 9)).unwrap();
    d.check(1);
    let left: Vec<u32> = filtered
        .into_iter()
        .filter(|r| *r != 0 && *r != 7)
        .collect();
    assert_eq!(gone(), left);
}

#[test]
fn a_row_resized_to_nothing_leaves_the_visible_sum() {
    let d = Desk::new("a.xlsx", summed());
    let set = |height| {
        let rows = [row(2, height)];
        (d.session)
            .resize(&d.target, "Data", &[], &rows, &d.version(), &grid())
            .unwrap()
    };
    set(Some(0.0));
    assert_eq!(sums(&d), ("18".into(), "36".into()));
    set(Some(20.0));
    assert_eq!(sums(&d), ("21".into(), "42".into()));
}

#[test]
fn lines_that_are_not_there_are_not_hidden() {
    let d = Desk::new("a.xlsx", summed());
    for (sheet, axis, lines) in [
        ("None", StructureAxis::Rows, (0, 1)),
        ("Data", StructureAxis::Rows, (0, 0)),
        ("Data", StructureAxis::Cols, (16_383, 2)),
        ("Data", StructureAxis::Rows, (u32::MAX, 2)),
    ] {
        let done =
            (d.session).hide_lines(&d.target, sheet, axis, lines, true, &d.version(), &grid());
        assert!(
            matches!(done, Err(SessionError::Invalid { .. })),
            "{sheet} {lines:?}: {done:?}"
        );
    }
    assert!(d.bytes() == d.original);
}

#[test]
fn a_row_that_is_not_in_the_sheet_and_older_formats_go_through_the_engine() {
    let d = Desk::new("a.xlsx", book());
    let rows = [row(2, Some(0.0)), row(500, Some(33.0))];
    let out = d
        .session
        .resize(&d.target, "Data", &[], &rows, &d.version(), &grid())
        .unwrap();
    assert!(!out.write.report.fast);
    d.check(1);
    let shown = shown_heights(&d.view(), "Data", &rows).unwrap();
    assert_eq!(shown, [0.0, 33.0]);
    undo(&d, &out);

    for (name, bytes) in [
        ("a.xls", amba_office::xls::test_writer::sample_book()),
        ("a.xlsb", amba_office::xlsb::test_writer::sample()),
    ] {
        let d = Desk::new(name, bytes);
        let sheet = d.view().sheet_names()[0].clone();
        let out = d
            .session
            .resize(&d.target, &sheet, &[WIDER], &[], &d.version(), &grid())
            .unwrap();
        assert!(!out.write.report.fast);
        d.check(1);
        assert_eq!(d.view().sheet(&sheet).unwrap().col_width(1), 30.0);
        undo(&d, &out);
    }
}

#[test]
fn a_file_that_changed_is_refused() {
    let d = Desk::new("a.xlsx", book());
    let seen = d.version();
    let first = resize(&d, &seen).unwrap();
    let saved = d.bytes();
    let stale = resize(&d, &seen);
    assert!(
        matches!(&stale, Err(SessionError::Conflict { current, .. }) if *current == first.write.version),
        "{stale:?}"
    );
    assert!(d.bytes() == saved);
    d.check(1);

    // Changed by a program that takes no lock, after everything was worked out.
    let d = Desk::new("a.xlsx", book());
    let path = d.path.clone();
    fault::on_rename(move || std::fs::write(path, b"another program").unwrap());
    let refused = resize(&d, &d.version());
    assert!(matches!(refused, Err(SessionError::Conflict { .. })));
    assert_eq!(d.bytes(), b"another program");
    assert!(d.host.kept.lock().unwrap().is_empty());
}

#[test]
fn a_file_someone_works_on_is_busy() {
    let d = Desk::new("a.xlsx", book());
    let _held = crate::lock::lock_within(&d.path, std::time::Duration::ZERO).unwrap();
    std::thread::scope(|s| {
        let busy = s.spawn(|| resize(&d, &d.version())).join().unwrap();
        assert!(matches!(busy, Err(SessionError::Busy { .. })), "{busy:?}");
    });
    d.assert_untouched();
}

#[test]
fn an_error_before_the_replacement_leaves_the_old_file() {
    let d = Desk::new("a.xlsx", book());
    fault::fill_disk();
    let full = resize(&d, &d.version());
    let write = Stage::Write;
    assert!(
        matches!(&full, Err(SessionError::Failed { stage, .. }) if *stage == write),
        "{full:?}"
    );
    assert_eq!(d.host.abandoned.lock().unwrap().len(), 1);
    d.assert_untouched();

    // No undo copy, no write.
    let d = Desk::new("a.xlsx", book());
    d.host
        .on_record(|_| Err(StoreError::Failed("no space".into())));
    assert_eq!(
        resize(&d, &d.version()).unwrap_err(),
        SessionError::failed(Stage::Record, "no space")
    );
    d.assert_untouched();

    let bad = d
        .session
        .resize(&d.target, "None", &[WIDER], &[], &d.version(), &grid());
    assert_eq!(refusal(bad).0, "no_sheet");
    d.assert_untouched();
}

#[cfg(unix)]
#[test]
fn the_file_keeps_its_permissions() {
    use std::os::unix::fs::PermissionsExt;
    let d = Desk::new("a.xlsx", book());
    let mode = || std::fs::metadata(&d.path).unwrap().permissions().mode() & 0o7777;
    for m in [0o600, 0o640, 0o444] {
        std::fs::set_permissions(&d.path, std::fs::Permissions::from_mode(m)).unwrap();
        let out = resize(&d, &d.version()).unwrap();
        assert!(out.write.report.fast);
        assert_eq!(mode(), m, "{m:o}");
        undo(&d, &out);
        assert_eq!(mode(), m, "{m:o}");
    }
}

/// A resize that is held, and killed, by the test below.
#[test]
#[ignore = "run by a_killed_resize_leaves_a_whole_file"]
fn killed_resize() {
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
    let t = Target::new(path, "a.xlsx");
    let _ = session.resize(&t, "Data", &[WIDER], &[], &base, &grid());
    unreachable!("held before");
}

#[test]
fn a_killed_resize_leaves_a_whole_file() {
    for after in [false, true] {
        let d = Desk::new("a.xlsx", book());
        let mut child = Command::new(std::env::current_exe().unwrap());
        child
            .args(["--exact", "resize::tests::killed_resize"])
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
            assert_eq!(sizes(&d.view()).0, 30.0, "wholly the new file");
        } else {
            assert!(d.bytes() == d.original, "wholly the old file");
        }
    }
}
