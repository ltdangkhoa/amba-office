//! The header row on and off (`set_table_options` `header_row`).

use rust_xlsxwriter::{Table, TableColumn, Workbook as Writer};
use serde_json::{json, Value};

use crate::xlsx::test_support::*;

/// Sheet Data: table Sales on A1:B4 (Item, Qty 1..3) and `=SUM(Sales[Qty])` in D1.
fn book() -> Vec<u8> {
    let mut wb = Writer::new();
    let s = wb.add_worksheet().set_name("Data").unwrap();
    for r in 1..4u32 {
        s.write_string(r, 0, format!("Item {r}")).unwrap();
        s.write_number(r, 1, f64::from(r)).unwrap();
    }
    s.write_formula(0, 3, "=SUM(Sales[Qty])").unwrap();
    let cols = ["Item", "Qty"].map(|h| TableColumn::new().set_header(h));
    let t = Table::new().set_name("Sales").set_columns(&cols);
    s.add_table(0, 0, 3, 1, &t).unwrap();
    wb.save_to_buffer().unwrap()
}

fn apply(input: &[u8], ops: Value) -> Vec<u8> {
    let (out, report) = run(input, ops);
    assert!(report.problems.is_empty(), "{:?}", report.problems);
    out.bytes
}

fn header(on: bool) -> Value {
    json!({ "op": "set_table_options", "table": "Sales", "header_row": on })
}

fn cached(bytes: &[u8], at: &str) -> String {
    let s = part_text(bytes, "xl/worksheets/sheet1.xml");
    let Some(i) = s.find(&format!("<c r=\"{at}\"")) else {
        return String::new();
    };
    let c = &s[i..i + s[i..].find("</c>").unwrap_or(0)];
    c.split("<v>")
        .nth(1)
        .and_then(|v| v.split("</v>").next())
        .unwrap_or_default()
        .to_string()
}

#[test]
fn header_off_clears_the_row_and_keeps_the_names() {
    let out = apply(&book(), json!([header(false)]));
    let m = model(&out);
    assert_eq!(value(&m, "Data", "A1"), "");
    assert_eq!(value(&m, "Data", "B1"), "");
    assert_eq!(value(&m, "Data", "A2"), "Item 1");
    let t = part_text(&out, "xl/tables/table1.xml");
    assert!(t.contains(r#"headerRowCount="0""#), "{t}");
    assert!(t.contains(r#"ref="A2:B4""#), "{t}");
    assert!(!t.contains("<autoFilter"), "{t}");
    assert!(t.contains(r#"name="Qty""#), "{t}");
    // The structured reference still reads the data rows.
    assert_eq!(formula(&m, "Data", "D1"), "SUM(Sales[Qty])");
    assert_eq!(cached(&out, "D1"), "6");
}

#[test]
fn header_on_takes_the_empty_row_above() {
    let out = apply(&book(), json!([header(false), header(true)]));
    let m = model(&out);
    assert_eq!(value(&m, "Data", "A1"), "Item");
    assert_eq!(value(&m, "Data", "B1"), "Qty");
    assert_eq!(value(&m, "Data", "A2"), "Item 1");
    let t = part_text(&out, "xl/tables/table1.xml");
    assert!(!t.contains("headerRowCount"), "{t}");
    assert!(t.contains(r#"ref="A1:B4""#), "{t}");
    assert!(t.contains(r#"<autoFilter ref="A1:B4""#), "{t}");
    assert_eq!(cached(&out, "D1"), "6");
}

#[test]
fn header_on_moves_the_table_down_when_the_row_above_is_taken() {
    let out = apply(
        &book(),
        json!([
            header(false),
            { "op": "set_cells", "sheet": "Data", "cells": [{ "ref": "A1", "value": "taken" }] },
            header(true)
        ]),
    );
    let m = model(&out);
    assert_eq!(value(&m, "Data", "A1"), "taken");
    assert_eq!(value(&m, "Data", "A2"), "Item");
    assert_eq!(value(&m, "Data", "B2"), "Qty");
    assert_eq!(value(&m, "Data", "A3"), "Item 1");
    assert_eq!(value(&m, "Data", "B5"), "3");
    let t = part_text(&out, "xl/tables/table1.xml");
    assert!(t.contains(r#"ref="A2:B5""#), "{t}");
    assert!(t.contains(r#"<autoFilter ref="A2:B5""#), "{t}");
    assert_eq!(cached(&out, "D1"), "6");
}

#[test]
fn header_on_at_row_one_moves_the_table_down() {
    // A headerless table starting on row 1: there is no row above.
    let out = apply(
        &book(),
        json!([
            header(false),
            { "op": "delete_rows", "sheet": "Data", "from": 1, "count": 1 },
            header(true)
        ]),
    );
    let m = model(&out);
    assert_eq!(value(&m, "Data", "A1"), "Item");
    assert_eq!(value(&m, "Data", "B1"), "Qty");
    assert_eq!(value(&m, "Data", "A2"), "Item 1");
    assert_eq!(value(&m, "Data", "B4"), "3");
    let t = part_text(&out, "xl/tables/table1.xml");
    assert!(t.contains(r#"ref="A1:B4""#), "{t}");
    assert!(!t.contains("headerRowCount"), "{t}");
}
