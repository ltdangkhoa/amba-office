use std::sync::LazyLock;

use amba_office::xlsx::view::ViewWorkbook;
use rust_xlsxwriter::{Table, TableColumn, Workbook};
use serde_json::{json, Value};

use crate::changes::Saved;
use crate::edits_tests::{check_writes, Change, Desk};
use crate::error::Kind;
use crate::tables::{change_table, TableChange};
use crate::Result;

/// `Data`: the table `Stock` on A1:C4 (Item, Amount, an empty Total) with `=B2*10` in C2 and
/// "next" in A5; plain cells on F1:G3 and `=SUM(Stock[Amount])` in I1.
fn book() -> Vec<u8> {
    static BOOK: LazyLock<Vec<u8>> = LazyLock::new(|| {
        let mut wb = Workbook::new();
        let s = wb.add_worksheet().set_name("Data").unwrap();
        let heads = ["Item", "Amount", "Total"].map(|h| TableColumn::new().set_header(h));
        let table = Table::new().set_name("Stock").set_columns(&heads);
        s.add_table(0, 0, 3, 2, &table).unwrap();
        for r in 1..4 {
            s.write_string(r, 0, format!("Item {r}")).unwrap();
            s.write_number(r, 1, f64::from(r)).unwrap();
        }
        s.write_formula(1, 2, "=B2*10").unwrap();
        s.write_string(4, 0, "next").unwrap();
        for (r, (name, score)) in (0..).zip([("Name", "Score"), ("x", "one"), ("y", "two")]) {
            s.write_string(r, 5, name).unwrap();
            s.write_string(r, 6, score).unwrap();
        }
        s.write_formula(0, 8, "=SUM(Stock[Amount])").unwrap();
        wb.save_to_buffer().unwrap()
    });
    BOOK.clone()
}

fn rect(first_row: u32, first_col: u32, last_row: u32, last_col: u32) -> Value {
    json!({ "firstRow": first_row, "firstCol": first_col, "lastRow": last_row, "lastCol": last_col })
}

/// Changes `Stock` as the page asks for it.
fn change(d: &Desk, id: &str, ask: Value, base: &str) -> Result<Saved> {
    let ask: TableChange = serde_json::from_value(ask).unwrap();
    change_table(&d.studio, id, "Data", "Stock", ask, base)
}

/// Every kind of change, with the tables it leaves.
const KINDS: &[(&str, &[&str], Change)] = &[
    ("add a row", &["A1:C5"], |d, id, base| {
        change(d, id, json!({ "kind": "addRow" }), base)
    }),
    ("grow by a cell", &["A1:C5"], |d, id, base| {
        change(d, id, json!({ "kind": "expand", "row": 4, "col": 0 }), base)
    }),
    ("grow by a block", &["A1:C5"], |d, id, base| {
        let ask = json!({ "kind": "expandRange", "range": rect(4, 0, 4, 2) });
        change(d, id, ask, base)
    }),
    ("fill a column", &["A1:C4"], |d, id, base| {
        let ask = json!({ "kind": "fillColumn", "row": 1, "col": 2, "overwrite": false });
        change(d, id, ask, base)
    }),
    ("insert rows", &["A1:C6"], |d, id, base| {
        let ask = json!({ "kind": "insertRows", "row": 1, "col": 1, "count": 2, "below": true });
        change(d, id, ask, base)
    }),
    ("delete rows", &["A1:C2"], |d, id, base| {
        let ask = json!({ "kind": "deleteRows", "range": rect(1, 0, 2, 0) });
        change(d, id, ask, base)
    }),
    ("insert a column", &["A1:D4"], |d, id, base| {
        let ask =
            json!({ "kind": "insertColumns", "row": 1, "col": 1, "count": 1, "right": false });
        change(d, id, ask, base)
    }),
    ("delete a column", &["A1:B4"], |d, id, base| {
        let range = rect(1, 2, 1, 2);
        let ask = json!({ "kind": "deleteColumns", "range": range, "allowRefErrors": false });
        change(d, id, ask, base)
    }),
    ("options", &["A1:C4"], |d, id, base| {
        let ask = json!({ "kind": "options", "options": { "bandedRows": false } });
        change(d, id, ask, base)
    }),
    ("create", &["A1:C4", "F1:G3"], |d, id, base| {
        let ask = json!({ "kind": "create", "range": rect(0, 5, 2, 6), "hasHeaders": true });
        change(d, id, ask, base)
    }),
    ("convert to a range", &[], |d, id, base| {
        change(d, id, json!({ "kind": "convertToRange" }), base)
    }),
    ("resize", &["A1:B5"], |d, id, base| {
        let ask = json!({ "kind": "resize", "range": rect(0, 0, 4, 1) });
        change(d, id, ask, base)
    }),
];

#[test]
fn every_change_of_a_table_is_one_step_and_stops_at_a_changed_file() {
    let kinds: Vec<_> = KINDS.iter().map(|(what, _, make)| (*what, *make)).collect();
    check_writes(&book(), &kinds);
}

#[test]
fn a_change_leaves_the_tables_it_should() {
    for (what, left, make) in KINDS {
        let d = Desk::new();
        let (id, base) = d.show("a.xlsx", &book());
        make(&d, &id, &base).unwrap();
        let bytes = std::fs::read(d.dir.path().join("a.xlsx")).unwrap();
        let wb = ViewWorkbook::from_bytes(bytes).unwrap();
        let tables = wb.tables("Data").unwrap();
        let mut ranges: Vec<_> = tables.iter().map(|t| t.range.to_a1()).collect();
        ranges.sort();
        assert_eq!(ranges, *left, "{what}");
    }
}

/// The page asks before it lets formulas break, and it knows the case by the `#REF!` in the reason.
#[test]
fn a_column_that_formulas_name_goes_only_with_consent() {
    let d = Desk::new();
    let (id, base) = d.show("a.xlsx", &book());
    let delete = |allow: bool| {
        let range = rect(1, 1, 1, 1);
        json!({ "kind": "deleteColumns", "range": range, "allowRefErrors": allow })
    };
    let e = change(&d, &id, delete(false), &base).unwrap_err();
    assert_eq!(e.kind, Kind::Invalid);
    assert!(e.message.contains("#REF!"), "{e:?}");
    assert_eq!(d.version(&id), base);
    change(&d, &id, delete(true), &base).unwrap();
}

/// The page has a text for each of these codes.
#[test]
fn what_is_refused_writes_nothing_and_says_why() {
    let d = Desk::new();
    let (id, base) = d.show("a.xlsx", &book());
    let on = |sheet: &str, table: &str, ask: Value| {
        let ask: TableChange = serde_json::from_value(ask).unwrap();
        let e = change_table(&d.studio, &id, sheet, table, ask, &base).unwrap_err();
        assert_eq!(e.kind, Kind::Invalid, "{e:?}");
        e.code
    };
    let row = json!({ "kind": "addRow" });
    assert_eq!(on("Data", "", row.clone()), "no_table");
    assert_eq!(on("Gone", "Stock", row), "no_sheet");
    let none = json!({ "kind": "options", "options": {} });
    assert_eq!(on("Data", "Stock", none), "no_option");
    let many = json!({ "kind": "insertRows", "row": 1, "col": 1, "count": 10_001, "below": true });
    assert_eq!(on("Data", "Stock", many), "too_many_lines");
    let empty = json!({ "kind": "deleteRows", "range": rect(3, 0, 2, 0) });
    assert_eq!(on("Data", "Stock", empty), "no_cells");
    let far = json!({ "kind": "expand", "row": 1_048_576, "col": 0 });
    assert_eq!(on("Data", "Stock", far), "outside_sheet");
    // Two tables may not overlap: the engine says so.
    let over = json!({ "kind": "create", "range": rect(2, 0, 6, 1), "hasHeaders": true });
    assert_eq!(on("Data", "", over), "edit");
    assert_eq!(d.version(&id), base);
}
