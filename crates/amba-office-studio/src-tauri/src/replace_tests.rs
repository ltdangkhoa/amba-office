use std::sync::LazyLock;

use amba_office::numfmt::Locale;
use amba_office::xlsx::view::{CellValue, ViewWorkbook};
use rust_xlsxwriter::{Formula, Workbook};
use serde_json::{json, Value};

use crate::edits_tests::{check_writes, Desk};
use crate::error::Kind;
use crate::replace::{matches, replace, Count, Replace, Replaced};
use crate::Result;

/// `Data`: A1:A3 "north", "North 2", "south"; B1 = 12, B2 = B1*2. `Other`: A1 "north".
fn book() -> Vec<u8> {
    static BOOK: LazyLock<Vec<u8>> = LazyLock::new(|| {
        let mut wb = Workbook::new();
        let s = wb.add_worksheet().set_name("Data").unwrap();
        for (r, text) in (0..).zip(["north", "North 2", "south"]) {
            s.write_string(r, 0, text).unwrap();
        }
        s.write_number(0, 1, 12.0).unwrap();
        let double = Formula::new("=B1*2").set_result("24");
        s.write_formula(1, 1, double).unwrap();
        let s = wb.add_worksheet().set_name("Other").unwrap();
        s.write_string(0, 0, "north").unwrap();
        wb.save_to_buffer().unwrap()
    });
    BOOK.clone()
}

/// Replaces on `Data` what the page asks for: `ask` over an ordinary replace of every match.
fn change(d: &Desk, id: &str, ask: Value, base: &str) -> Result<Replaced> {
    let mut all = json!({ "find": "north", "with": "East", "options": {}, "cell": null });
    let ask = ask.as_object().unwrap().clone();
    all.as_object_mut().unwrap().extend(ask);
    let ask: Replace = serde_json::from_value(all).unwrap();
    replace(&d.studio, id, "Data", &ask, base, Locale::EnUs)
}

/// The shown texts of A1:A3 of `Data` and of A1 of `Other`.
fn texts(d: &Desk) -> Vec<String> {
    let bytes = std::fs::read(d.dir.path().join("a.xlsx")).unwrap();
    let wb = ViewWorkbook::from_bytes(bytes).unwrap();
    let cells = [("Data", 0), ("Data", 1), ("Data", 2), ("Other", 0)];
    let shown = |(sheet, row)| match wb.sheet(sheet).unwrap().cell(row, 0).unwrap().value {
        CellValue::Text(t) => t.to_string(),
        other => panic!("{other:?}"),
    };
    cells.map(shown).to_vec()
}

#[test]
fn every_replace_is_one_step_and_stops_at_a_changed_file() {
    check_writes(
        &book(),
        &[
            ("one cell", |d, id, base| {
                let cell = json!({ "row": 1, "col": 0 });
                Ok(change(d, id, json!({ "cell": cell }), base)?.saved)
            }),
            ("a sheet", |d, id, base| {
                Ok(change(d, id, json!({}), base)?.saved)
            }),
            ("the workbook", |d, id, base| {
                let options = json!({ "within": "workbook" });
                Ok(change(d, id, json!({ "options": options }), base)?.saved)
            }),
            ("a formula", |d, id, base| {
                let ask = json!({ "find": "*2", "with": "*3" });
                Ok(change(d, id, ask, base)?.saved)
            }),
        ],
    );
}

#[test]
fn a_replace_visits_the_cells_its_search_shows() {
    let d = Desk::new();
    let (id, base) = d.show("a.xlsx", &book());
    let found = |options: Value| {
        let options = serde_json::from_value(options).unwrap();
        let m = matches(&d.studio, &id, "Data", "north", &options, Locale::EnUs).unwrap();
        (m.cells, m.total)
    };
    assert_eq!(found(json!({})), (vec![0, 0, 1, 0], 2));
    assert_eq!(found(json!({ "matchCase": true })), (vec![0, 0], 1));
    let everywhere = json!({ "within": "workbook" });
    assert_eq!(found(everywhere.clone()), (vec![0, 0, 1, 0], 3));
    assert_eq!(d.version(&id), base);

    let done = change(&d, &id, json!({ "options": everywhere }), &base).unwrap();
    let count = Count {
        replaced: 3,
        ..Count::default()
    };
    assert_eq!(done.count, count);
    assert_eq!(texts(&d), ["East", "East 2", "south", "East"]);
    let page = serde_json::to_value(&done).unwrap();
    assert_eq!(page["replaced"], json!(3));
    assert_eq!(page["fileVersion"], json!(d.version(&id)));
}

/// The page keeps no step for it.
#[test]
fn a_replace_that_changes_no_cell_writes_nothing() {
    let d = Desk::new();
    let (id, base) = d.show("a.xlsx", &book());
    let gone = change(&d, &id, json!({ "find": "west" }), &base).unwrap();
    assert_eq!(gone.saved.revision_id, None);
    assert_eq!(gone.saved.file_version, base);
    assert_eq!(gone.count, Count::default());
    // The new formula would not be one.
    let ask = json!({ "find": "*2", "with": "*(" });
    let left = change(&d, &id, ask, &base).unwrap();
    assert_eq!((left.count.replaced, left.count.skipped), (0, 1));
    assert_eq!(left.saved.revision_id, None);
    assert_eq!(d.version(&id), base);
    // But not on a file that is another one by now.
    let e = change(&d, &id, json!({ "find": "west" }), "1:1").unwrap_err();
    assert_eq!(e.kind, Kind::Conflict);
}

/// The page has a text for each of these codes.
#[test]
fn what_a_replace_refuses() {
    let d = Desk::new();
    let (id, base) = d.show("a.xlsx", &book());
    let e = change(&d, &id, json!({ "find": "" }), &base).unwrap_err();
    assert_eq!((e.kind, e.code.as_str()), (Kind::Invalid, "empty_query"));
    let none = serde_json::from_value(json!({})).unwrap();
    let e = matches(&d.studio, &id, "Gone", "north", &none, Locale::EnUs).unwrap_err();
    assert_eq!((e.kind, e.code.as_str()), (Kind::Invalid, "no_sheet"));
    assert_eq!(d.version(&id), base);

    // The type is asked first: nothing of such a file is read.
    let csv = d.studio.files.add(&d.put("a.csv", b"north,1\n")).unwrap();
    let found = matches(&d.studio, &csv.id, "a", "north", &none, Locale::EnUs);
    for e in [
        found.unwrap_err(),
        change(&d, &csv.id, json!({}), "1:1").unwrap_err(),
    ] {
        assert_eq!((e.kind, e.code.as_str()), (Kind::Invalid, "file_type"));
    }
}
