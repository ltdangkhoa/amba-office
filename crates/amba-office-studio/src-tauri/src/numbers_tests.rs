use std::sync::LazyLock;

use rust_xlsxwriter::{Formula, Workbook};
use serde_json::json;

use crate::edits_tests::{check_writes, Desk};
use crate::error::Kind;
use crate::numbers::{accept, check};

/// A1 = 2, A2 = 3; B1 = A1+A2 saved as 9, B2 = A1*A2 saved right, B3 = A2*2 saved as 1.
fn book() -> Vec<u8> {
    static BOOK: LazyLock<Vec<u8>> = LazyLock::new(|| {
        let mut wb = Workbook::new();
        let s = wb.add_worksheet().set_name("Sums").unwrap();
        s.write_number(0, 0, 2.0).unwrap();
        s.write_number(1, 0, 3.0).unwrap();
        for (r, (formula, saved)) in (0..).zip([("=A1+A2", "9"), ("=A1*A2", "6"), ("=A2*2", "1")]) {
            let f = Formula::new(formula).set_result(saved);
            s.write_formula(r, 1, f).unwrap();
        }
        wb.save_to_buffer().unwrap()
    });
    BOOK.clone()
}

#[test]
fn every_acceptance_is_one_step_and_stops_at_a_changed_file() {
    check_writes(
        &book(),
        &[
            ("one", |d, id, base| {
                accept(&d.studio, id, &["Sums!B1".into()], base)
            }),
            ("all", |d, id, base| accept(&d.studio, id, &[], base)),
        ],
    );
}

#[test]
fn a_check_reads_only_and_finds_less_after_each_acceptance() {
    let d = Desk::new();
    let (id, base) = d.show("a.xlsx", &book());
    let found = check(&d.studio, &id).unwrap();
    let page = serde_json::to_value(&found).unwrap();
    assert_eq!(page["fileVersion"], json!(base));
    assert_eq!(page["diffTotal"], json!(2));
    let first = json!({ "sheet": "Sums", "row": 0, "col": 1, "stored": "9", "fresh": "5" });
    assert_eq!(page["diffs"][0], first);
    assert_eq!(d.version(&id), base);
    let one = accept(&d.studio, &id, &["Sums!B1".into()], &base).unwrap();
    assert_eq!(one.recalculated, 1);
    let left = check(&d.studio, &id).unwrap();
    assert_eq!(left.file_version, one.file_version);
    assert_eq!(left.check.diff_total, 1);
    let rest = accept(&d.studio, &id, &[], &one.file_version).unwrap();
    assert_eq!(check(&d.studio, &id).unwrap().check.diff_total, 0);
    // Nothing is left to accept: the page has a text for it.
    let e = accept(&d.studio, &id, &[], &rest.file_version).unwrap_err();
    let is = (e.kind, e.code.as_str());
    assert_eq!(is, (Kind::Invalid, "nothing_to_accept"));

    let csv = d.studio.files.add(&d.put("a.csv", b"1,2\n")).unwrap();
    let e = check(&d.studio, &csv.id).unwrap_err();
    assert_eq!((e.kind, e.code.as_str()), (Kind::Invalid, "file_type"));
}
