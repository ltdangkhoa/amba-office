//! The check reads without writing; accepting one value, then all, are writes that undo takes
//! back byte for byte; and what is refused.

use rust_xlsxwriter::{Formula, Workbook};

use super::*;
use crate::test_store::{refusal, Desk};
use crate::Actor;

/// `Sums`: A1 = 2, A2 = 3; B1 = A1+A2 saved as 9, B2 = A1*A2 saved right, B3 = A2*2 saved as 1.
fn book() -> Vec<u8> {
    let mut wb = Workbook::new();
    let s = wb.add_worksheet().set_name("Sums").unwrap();
    s.write_number(0, 0, 2.0).unwrap();
    s.write_number(1, 0, 3.0).unwrap();
    for (row, formula, saved) in [(0, "=A1+A2", "9"), (1, "=A1*A2", "6"), (2, "=A2*2", "1")] {
        let f = Formula::new(formula).set_result(saved);
        s.write_formula(row, 1, f).unwrap();
    }
    wb.save_to_buffer().unwrap()
}

fn meta() -> WriteMeta<'static> {
    WriteMeta::new(&Actor::Owner, "grid")
}

fn rows(d: &Desk) -> Vec<(u32, String, String)> {
    let found = d.session.check_numbers(&d.path).unwrap();
    assert_eq!(found.version, d.version());
    let diffs = found.check.diffs.into_iter();
    diffs.map(|c| (c.row, c.stored, c.fresh)).collect()
}

#[test]
fn accept_one_then_all_then_undo() {
    let d = Desk::new("a.xlsx", book());
    let wrong = |row, stored: &str, fresh: &str| (row, stored.to_string(), fresh.to_string());
    let both = [wrong(0, "9", "5"), wrong(2, "1", "6")];
    assert_eq!(rows(&d), both);
    d.assert_untouched();

    let accept = |cells: &[String]| {
        let out = d
            .session
            .accept_recalculated(&d.target, cells, &d.version(), &meta());
        out.unwrap()
    };
    let one = accept(&["Sums!B1".into()]);
    assert_eq!(one.report.recalc.updated, 1);
    let first = d.bytes();
    assert_eq!(rows(&d), both[1..]);
    let rest = accept(&[]);
    assert_eq!(rows(&d), []);
    d.check(2);
    for (out, bytes) in [(rest, &first), (one, &d.original)] {
        let rev = out.recorded.revision().unwrap();
        let undone = d.session.undo(&d.target, rev, &d.version(), &meta());
        undone.unwrap();
        assert!(d.bytes() == *bytes);
    }
}

#[test]
fn what_is_refused() {
    let d = Desk::new("a.xlsx", book());
    let accept = |t: &Target, cells: &[String], base: &Version| {
        d.session.accept_recalculated(t, cells, base, &meta())
    };
    let (code, text) = refusal(accept(&d.target, &["Sums!B2".into()], &d.version()));
    assert_eq!(code, "nothing_to_accept");
    assert_eq!(
        text,
        "no differing cell to accept: the values already match a recalculation"
    );
    let stale = accept(&d.target, &[], &Version::from("0:0"));
    assert!(
        matches!(stale, Err(SessionError::Conflict { .. })),
        "{stale:?}"
    );
    d.assert_untouched();
    for ext in ["xls", "xlsb"] {
        let old = Target::without_revisions(d.dir.path().join(format!("a.{ext}")));
        let (code, text) = refusal(accept(&old, &[], &Version::from("0:0")));
        assert_eq!(code, format!("{ext}_edit_unsupported"));
        assert_eq!(
            text,
            format!("{code}: recalculated values are not saved to .{ext} yet")
        );
    }
    let (code, text) = refusal(d.session.check_numbers(Path::new("a.csv")));
    assert_eq!(code, "file_type");
    assert_eq!(text, "only .xlsx and .xlsm files can be checked, not .csv");
    let gone = d.session.check_numbers(Path::new("/nowhere/a.xlsx"));
    assert!(matches!(gone, Err(SessionError::NotFound)), "{gone:?}");
}
