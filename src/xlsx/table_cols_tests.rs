//! Sheet columns inserted or deleted through an Excel table.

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

/// Sheet Ledger: table SalesTbl A1:D4 (Product, Qty, Unit price, Amount), Amount a calculated
/// column written as `[@Qty]*[@[Unit price]]`, which rust_xlsxwriter stores in the 2007 form
/// `[[#This Row],Qty]*[[#This Row],[Unit price]]` (no table name); F2 outside the table is
/// `SUM(SalesTbl[Qty])`.
fn unqualified_book() -> Vec<u8> {
    use rust_xlsxwriter::{Table, TableColumn, Workbook as Writer};
    let mut wb = Writer::new();
    let s = wb.add_worksheet().set_name("Ledger").unwrap();
    for (c, h) in ["Product", "Qty", "Unit price", "Amount"]
        .iter()
        .enumerate()
    {
        s.write_string(0, c as u16, *h).unwrap();
    }
    for r in 1..4u32 {
        s.write_string(r, 0, format!("P{r}")).unwrap();
        s.write_number(r, 1, f64::from(r)).unwrap();
        s.write_number(r, 2, 10.0).unwrap();
    }
    s.write_formula(1, 5, "SUM(SalesTbl[Qty])").unwrap();
    let cols = [
        TableColumn::new().set_header("Product"),
        TableColumn::new().set_header("Qty"),
        TableColumn::new().set_header("Unit price"),
        TableColumn::new()
            .set_header("Amount")
            .set_formula("[@Qty]*[@[Unit price]]"),
    ];
    let t = Table::new().set_name("SalesTbl").set_columns(&cols);
    s.add_table(0, 0, 3, 3, &t).unwrap();
    wb.save_to_buffer().unwrap()
}

#[test]
fn unqualified_this_row_references_to_a_deleted_column_become_ref_errors() {
    let input = unqualified_book();
    // The writer's form, as the fixture says.
    let sheet = part_text(&input, "xl/worksheets/sheet1.xml");
    assert!(sheet.contains("[[#This Row],Qty]"), "{sheet}");
    for ops in [
        json!([{ "op": "delete_cols", "sheet": "Ledger", "from": "B", "allow_ref_errors": true }]),
        json!([{ "op": "delete_cells", "sheet": "Ledger", "range": "B1:B4", "shift": "left", "allow_ref_errors": true }]),
    ] {
        let (out, report) = run(&input, ops.clone());
        assert!(report.problems.is_empty(), "{ops}: {:?}", report.problems);
        let t = table_xml(&out.bytes);
        assert!(!t.contains(r#"name="Qty""#), "{ops}: {t}");
        assert!(t.contains("#REF!*[[#This Row],[Unit price]]"), "{ops}: {t}");
        let m = model(&out.bytes);
        for at in ["C2", "C3", "C4"] {
            assert_eq!(
                formula(&m, "Ledger", at),
                "#REF!*[[#ThisRow],[Unitprice]]",
                "{ops}: {at}"
            );
        }
        assert_eq!(formula(&m, "Ledger", "E2"), "SUM(#REF!)", "{ops}");
    }
    // Without allow_ref_errors the new #REF! is refused, as for the qualified form.
    let e = try_run(
        &input,
        json!([{ "op": "delete_cols", "sheet": "Ledger", "from": "B" }]),
    )
    .err()
    .unwrap();
    assert!(e.contains("#REF!"), "{e}");
}

#[test]
fn unqualified_references_to_other_columns_stay_when_a_column_is_deleted() {
    let input = unqualified_book();
    // Product is named by nothing: no #REF!, and the 2007-form references stay as written.
    let (out, report) = run(
        &input,
        json!([{ "op": "delete_cols", "sheet": "Ledger", "from": "A" }]),
    );
    assert!(report.problems.is_empty(), "{:?}", report.problems);
    let m = model(&out.bytes);
    assert_eq!(
        formula(&m, "Ledger", "C2"),
        "[[#ThisRow],Qty]*[[#ThisRow],[Unitprice]]"
    );
    assert_eq!(formula(&m, "Ledger", "E2"), "SUM(SalesTbl[Qty])");
}

/// The cached `<v>` of `at` on the first sheet, and whether the cell is `t="e"`.
fn cached_first(bytes: &[u8], at: &str) -> (String, bool) {
    let xml = part_text(bytes, "xl/worksheets/sheet1.xml");
    let c = &xml[xml
        .find(&format!("<c r=\"{at}\""))
        .unwrap_or_else(|| panic!("no {at}: {xml}"))..];
    let c = &c[..c.find("</c>").unwrap_or(c.len())];
    let v = c
        .split_once("<v>")
        .and_then(|(_, v)| v.split_once("</v>"))
        .map(|(v, _)| v.to_string())
        .unwrap_or_default();
    (v, c.contains(r#"t="e""#))
}

#[test]
fn calculated_columns_and_table_sums_are_recalculated() {
    let input = unqualified_book();
    let (out, report) = run(
        &input,
        json!([{ "op": "set_cells", "sheet": "Ledger", "cells": [{ "ref": "B2", "value": 5 }] }]),
    );
    assert!(report.problems.is_empty(), "{:?}", report.problems);
    // Amount = [@Qty]*[@[Unit price]] per row; F2 = SUM(SalesTbl[Qty]).
    assert_eq!(cached_first(&out.bytes, "D2"), ("50".into(), false));
    assert_eq!(cached_first(&out.bytes, "D3"), ("20".into(), false));
    assert_eq!(cached_first(&out.bytes, "D4"), ("30".into(), false));
    assert_eq!(cached_first(&out.bytes, "F2"), ("10".into(), false));
    // The formulas themselves are kept as written.
    let m = model(&out.bytes);
    assert!(
        formula(&m, "Ledger", "D2").contains("#ThisRow"),
        "{}",
        formula(&m, "Ledger", "D2")
    );
}

#[test]
fn a_calculated_column_left_with_ref_errors_shows_ref() {
    let input = unqualified_book();
    let (out, report) = run(
        &input,
        json!([{ "op": "delete_cols", "sheet": "Ledger", "from": "B", "allow_ref_errors": true }]),
    );
    assert!(report.problems.is_empty(), "{:?}", report.problems);
    for at in ["C2", "C3", "C4"] {
        assert_eq!(cached_first(&out.bytes, at), ("#REF!".into(), true), "{at}");
    }
    // SUM(#REF!) is #REF! too.
    assert_eq!(cached_first(&out.bytes, "E2"), ("#REF!".into(), true));
}

#[test]
fn iferror_catches_a_ref_error_literal() {
    use rust_xlsxwriter::Workbook as Writer;
    let mut wb = Writer::new();
    let s = wb.add_worksheet().set_name("S").unwrap();
    s.write_number(0, 0, 1.0).unwrap();
    s.write_formula(0, 1, "=IFERROR(#REF!*2,7)").unwrap();
    s.write_formula(0, 2, "=IF(A1=1,#N/A,0)").unwrap();
    let (out, report) = run(
        &wb.save_to_buffer().unwrap(),
        json!([{ "op": "set_cells", "sheet": "S", "cells": [{ "ref": "A1", "value": 2 }] }]),
    );
    assert!(report.problems.is_empty(), "{:?}", report.problems);
    assert_eq!(cached_first(&out.bytes, "B1"), ("7".into(), false));
    assert_eq!(cached_first(&out.bytes, "C1"), ("0".into(), false));
}
