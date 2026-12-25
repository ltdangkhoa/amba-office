//! Resize Table (`resize_table`).

use rust_xlsxwriter::{Table, TableColumn, Workbook as Writer};
use serde_json::{json, Value};

use crate::xlsx::test_support::*;

/// Sheet Data: table Sales on A1:B4 (Item, Qty 1..3), "Price" in C1 and 5 in C2..C4,
/// `=SUM(Sales[Qty])` in E1; table Other on A8:B9.
fn book() -> Vec<u8> {
    let mut wb = Writer::new();
    let s = wb.add_worksheet().set_name("Data").unwrap();
    for r in 1..4u32 {
        s.write_string(r, 0, format!("Item {r}")).unwrap();
        s.write_number(r, 1, f64::from(r)).unwrap();
        s.write_number(r, 2, 5.0).unwrap();
    }
    s.write_string(0, 2, "Price").unwrap();
    s.write_formula(0, 4, "=SUM(Sales[Qty])").unwrap();
    let cols = ["Item", "Qty"].map(|h| TableColumn::new().set_header(h));
    s.add_table(
        0,
        0,
        3,
        1,
        &Table::new().set_name("Sales").set_columns(&cols),
    )
    .unwrap();
    let cols = ["K", "V"].map(|h| TableColumn::new().set_header(h));
    s.add_table(
        7,
        0,
        8,
        1,
        &Table::new().set_name("Other").set_columns(&cols),
    )
    .unwrap();
    wb.save_to_buffer().unwrap()
}

fn resize(r: &str) -> Value {
    json!([{ "op": "resize_table", "table": "Sales", "ref": r }])
}

fn refused(r: &str) -> String {
    try_run(&book(), resize(r)).err().expect("refused")
}

#[test]
fn rows_and_a_new_column_named_by_its_header() {
    let out = run(&book(), resize("A1:C6")).0.bytes;
    let t = part_text(&out, "xl/tables/table1.xml");
    assert!(t.contains(r#"ref="A1:C6""#), "{t}");
    assert!(t.contains(r#"<autoFilter ref="A1:C6""#), "{t}");
    assert!(t.contains(r#"<tableColumns count="3">"#), "{t}");
    assert!(t.contains(r#"name="Price""#), "{t}");
    let m = model(&out);
    assert_eq!(value(&m, "Data", "C1"), "Price");
}

#[test]
fn an_empty_header_gets_column_n_and_a_dropped_column_ref_errors() {
    let out = run(
        &book(),
        json!([
            { "op": "set_cells", "sheet": "Data", "cells": [{ "ref": "C1", "value": null }] },
            { "op": "resize_table", "table": "Sales", "ref": "A1:C4" },
            { "op": "resize_table", "table": "Sales", "ref": "A1:A4" }
        ]),
    );
    let out = out.0.bytes;
    let t = part_text(&out, "xl/tables/table1.xml");
    assert!(t.contains(r#"ref="A1:A4""#), "{t}");
    assert!(t.contains(r#"<tableColumns count="1">"#), "{t}");
    let m = model(&out);
    assert_eq!(value(&m, "Data", "C1"), "Column1");
    assert_eq!(formula(&m, "Data", "E1"), "SUM(#REF!)");
}

#[test]
fn the_header_row_overlaps_and_data_rows_are_checked() {
    assert!(refused("A2:B4").contains("keep its header row on row 1"));
    assert!(refused("A1:B9").contains("overlap table 'Other'"));
    assert!(refused("D1:E4").contains("must overlap it"));
    assert!(refused("A1:B1").contains("at least one data row"));
}

/// The formulas over the table have the numbers of its new rows, on this sheet and on another.
#[test]
fn formulas_over_a_resized_table_are_calculated() {
    let mut wb = Writer::new();
    let s = wb.add_worksheet().set_name("Data").unwrap();
    for r in 1..=4u32 {
        s.write_number(r, 1, f64::from(r)).unwrap();
    }
    let cols = ["Item", "Qty"].map(|h| TableColumn::new().set_header(h));
    let table = Table::new().set_name("Sales").set_columns(&cols);
    s.add_table(0, 0, 3, 1, &table).unwrap();
    let sum = || rust_xlsxwriter::Formula::new("=SUM(Sales[Qty])").set_result("6");
    s.write_formula(0, 3, sum()).unwrap();
    let t = wb.add_worksheet().set_name("Report").unwrap();
    t.write_formula(0, 0, sum()).unwrap();
    let out = run(&wb.save_to_buffer().unwrap(), resize("A1:B5")).0.bytes;
    for (sheet, cell) in [("sheet1", "D1"), ("sheet2", "A1")] {
        let part = format!("xl/worksheets/{sheet}.xml");
        assert_eq!(saved_value(&out, &part, cell), "10", "{sheet}");
    }
    assert!(part_text(&out, "xl/workbook.xml").contains(r#"fullCalcOnLoad="1""#));
}
