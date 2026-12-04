//! Sheet columns inserted or deleted through an Excel table (F-x-fix-table).

use serde_json::json;

use super::super::test_support::*;

fn table_xml(bytes: &[u8]) -> String {
    part_text(bytes, "xl/tables/table1.xml")
}

#[test]
fn insert_column_inside_a_table_adds_a_named_column() {
    let input = corpus("sales_ledger.xlsx");
    let (out, report) = run(
        &input,
        json!([{ "op": "insert_cols", "sheet": "Ledger", "before": "C", "count": 2 }]),
    );
    assert!(report.problems.is_empty(), "{:?}", report.problems);
    let t = table_xml(&out.bytes);
    assert!(t.contains(r#"ref="A1:H202""#), "{t}");
    assert!(t.contains(r#"<autoFilter ref="A1:H201"/>"#), "{t}");
    assert!(t.contains(r#"<tableColumns count="8">"#), "{t}");
    let names: Vec<&str> = t
        .split("<tableColumn ")
        .skip(1)
        .filter_map(|s| s.split("name=\"").nth(1)?.split('"').next())
        .collect();
    assert_eq!(
        names,
        [
            "Date",
            "Region",
            "Column1",
            "Column2",
            "Product",
            "Qty",
            "Unit price",
            "Amount"
        ]
    );
    let m = model(&out.bytes);
    assert_eq!(value(&m, "Ledger", "C1"), "Column1");
    assert_eq!(value(&m, "Ledger", "D1"), "Column2");
    assert_eq!(value(&m, "Ledger", "E1"), "Product");
    // The model drops spaces in formulas.
    assert_eq!(
        formula(&m, "Ledger", "H2"),
        "SalesTbl[[#ThisRow],[Qty]]*SalesTbl[[#ThisRow],[Unitprice]]"
    );
    assert_eq!(formula(&m, "Analysis", "B1"), "SUM(SalesTbl[Amount])");
}

#[test]
fn delete_column_inside_a_table_drops_it_and_its_references() {
    let input = corpus("sales_ledger.xlsx");
    let (out, report) = run(
        &input,
        json!([{ "op": "delete_cols", "sheet": "Ledger", "from": "D", "allow_ref_errors": true }]),
    );
    assert!(report.problems.is_empty(), "{:?}", report.problems);
    let t = table_xml(&out.bytes);
    assert!(t.contains(r#"ref="A1:E202""#), "{t}");
    assert!(t.contains(r#"<tableColumns count="5">"#), "{t}");
    assert!(!t.contains(r#"name="Qty""#), "{t}");
    // The calculated column keeps its formula, with the deleted column as #REF!.
    assert!(
        t.contains("#REF!*SalesTbl[[#This Row],[Unit price]]"),
        "{t}"
    );
    let m = model(&out.bytes);
    assert_eq!(
        formula(&m, "Ledger", "E2"),
        "#REF!*SalesTbl[[#ThisRow],[Unitprice]]"
    );
    // The totals row's own bare reference to the Amount column stays.
    assert_eq!(formula(&m, "Ledger", "E202"), "SUBTOTAL(109,[Amount])");
}

#[test]
fn deleting_a_column_refuses_new_ref_errors_unless_allowed() {
    let input = corpus("sales_ledger.xlsx");
    let e = try_run(
        &input,
        json!([{ "op": "delete_cols", "sheet": "Ledger", "from": "D" }]),
    )
    .err()
    .unwrap();
    assert!(e.contains("#REF!"), "{e}");
    // A column nothing refers to by name goes without a question.
    let (out, report) = run(
        &input,
        json!([{ "op": "delete_cols", "sheet": "Ledger", "from": "C" }]),
    );
    assert!(report.problems.is_empty(), "{:?}", report.problems);
    assert!(!table_xml(&out.bytes).contains(r#"name="Product""#));
}

#[test]
fn deleting_every_column_of_a_table_deletes_the_table() {
    // Analysis!D4 spills UNIQUE(Ledger!B2:B201), which the deletion turns into #REF!.
    let (input, _) = run(
        &corpus("sales_ledger.xlsx"),
        json!([{ "op": "set_cells", "sheet": "Analysis", "cells": [{ "ref": "D4", "value": 1 }] }]),
    );
    let (out, report) = run(
        &input.bytes,
        json!([{ "op": "delete_cols", "sheet": "Ledger", "from": "A", "count": 6, "allow_ref_errors": true }]),
    );
    assert!(report.problems.is_empty(), "{:?}", report.problems);
    let p = parts(&out.bytes);
    assert!(!p.contains_key("xl/tables/table1.xml"));
    let sheet = part_text(&out.bytes, "xl/worksheets/sheet1.xml");
    assert!(!sheet.contains("tablePart"), "{sheet}");
    let m = model(&out.bytes);
    assert_eq!(formula(&m, "Analysis", "B1"), "SUM(#REF!)");
}

#[test]
fn filter_columns_of_a_table_follow_the_edit() {
    let input = corpus("sales_ledger.xlsx");
    let (filtered, _) = run(
        &input,
        json!([{ "op": "set_auto_filter", "sheet": "Ledger", "table": "SalesTbl", "range": "A1:F201",
                 "set": [{ "col": 4, "values": ["1200"], "blank": false }] }]),
    );
    let t = table_xml(&filtered.bytes);
    assert!(t.contains(r#"<filterColumn colId="4">"#), "{t}");
    let (out, _) = run(
        &filtered.bytes,
        json!([{ "op": "insert_cols", "sheet": "Ledger", "before": "B" }]),
    );
    assert!(table_xml(&out.bytes).contains(r#"<filterColumn colId="5">"#));
    let (out, _) = run(
        &filtered.bytes,
        json!([{ "op": "delete_cols", "sheet": "Ledger", "from": "E", "allow_ref_errors": true }]),
    );
    assert!(!table_xml(&out.bytes).contains("filterColumn"));
    let (out, _) = run(
        &filtered.bytes,
        json!([{ "op": "delete_cols", "sheet": "Ledger", "from": "C" }]),
    );
    assert!(table_xml(&out.bytes).contains(r#"<filterColumn colId="3">"#));
}

#[test]
fn deleting_the_first_column_under_a_merged_title_passes_the_verifier() {
    // x-edit-sweep so-quy A50: A1:F2 merged over a table; the shrunk merge's new anchor (an
    // empty covered cell before) was reported as an unexpected cell.
    let mut wb = rust_xlsxwriter::Workbook::new();
    let s = wb.add_worksheet().set_name("Sổ quỹ").unwrap();
    let fill = rust_xlsxwriter::Format::new().set_background_color("#DDEEFF");
    s.merge_range(0, 0, 1, 3, "SỔ QUỸ", &fill).unwrap();
    for (c, h) in ["Ngày", "Thu", "Chi", "Tồn"].iter().enumerate() {
        s.write_string(3, c as u16, *h).unwrap();
    }
    for r in 4..8u32 {
        for c in 0..4u16 {
            s.write_number(r, c, f64::from(r) + f64::from(c)).unwrap();
        }
    }
    s.add_table(3, 0, 7, 3, &rust_xlsxwriter::Table::new())
        .unwrap();
    let input = wb.save_to_buffer().unwrap();
    let (out, report) = run(
        &input,
        json!([{ "op": "delete_cols", "sheet": "Sổ quỹ", "from": "A" }]),
    );
    assert!(report.problems.is_empty(), "{:?}", report.problems);
    let m = model(&out.bytes);
    assert!(m.sheet("Sổ quỹ").unwrap().merges.contains("A1:C2"));
    assert_eq!(value(&m, "Sổ quỹ", "A4"), "Thu");
}
