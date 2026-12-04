//! Engine A structural ops: insert/delete rows and columns, add/rename/delete/copy sheets.

use serde_json::json;

use super::test_support::*;

#[test]
fn insert_rows_shifts_references_everywhere() {
    let input = small_book();
    let (out, _) = run(
        &input,
        json!([{ "op": "insert_rows", "sheet": "Data", "before": 3, "count": 2 }]),
    );
    let m = model(&out.bytes);
    assert_eq!(
        formula(&m, "Data", "D8"),
        "SUM(D2:D7)",
        "total moved down and grew"
    );
    assert_eq!(formula(&m, "Data", "D5"), "B5*C5", "row 3 moved to 5");
    assert_eq!(formula(&m, "Summary", "B1"), "SUM(Data!B2:B7)");
    assert_eq!(formula(&m, "Summary", "B2"), "Data!D8");
    assert_eq!(formula(&m, "Summary", "B3"), "Data!B6*2");
    assert_eq!(
        m.defined_names["Rate"], "Data!$C$2",
        "above the insert: unchanged"
    );
    let data = m.sheet("Data").unwrap();
    assert!(data.merges.contains("A10:C10"), "{:?}", data.merges);
    assert!(
        data.cond_formats.iter().any(|c| c.starts_with("B2:B7 ")),
        "{:?}",
        data.cond_formats
    );
    assert!(
        data.validations.iter().any(|v| v.starts_with("C2:C7 ")),
        "{:?}",
        data.validations
    );
    assert_eq!(data.charts[0].series[0].2, "Data!$D$2:$D$7");
}

#[test]
fn insert_inside_excel_table_fixes_shared_formulas_and_pivot_source() {
    // TASK-412 X14: the running-total shared formula must read I100+F102 at row 102.
    let input = corpus("sales_ledger.xlsx");
    let (out, _) = run(
        &input,
        json!([
            { "op": "insert_rows", "sheet": "Ledger", "before": 101, "count": 1 },
            { "op": "copy_format", "sheet": "Ledger", "from": "A100:F100", "to": "A101:F101" },
            { "op": "set_cells", "sheet": "Ledger", "cells": [
                { "ref": "A101", "value": 46218 }, { "ref": "B101", "value": "North" }, { "ref": "C101", "value": "Payroll" },
                { "ref": "D101", "value": 4 }, { "ref": "E101", "value": 800 },
                { "ref": "F101", "formula": "SalesTbl[[#This Row],[Qty]]*SalesTbl[[#This Row],[Unit price]]" } ] }
        ]),
    );
    let m = model(&out.bytes);
    assert_eq!(formula(&m, "Ledger", "I102"), "I100+F102");
    assert_eq!(formula(&m, "Ledger", "I100"), "I99+F100");
    assert_eq!(formula(&m, "Ledger", "I202"), "I201+F202");
    assert_eq!(
        formula(&m, "Ledger", "H102"),
        "F102*Tax_Rate",
        "consistent group stays shared and shifts"
    );
    assert!(
        m.pivot_caches[0].contains("src=Ledger!A1:F202"),
        "{:?}",
        m.pivot_caches
    );
    assert!(m.sheet("Ledger").unwrap().tables[0].starts_with("SalesTbl ref=A1:F203"));
    assert_eq!(
        formula(&m, "Analysis", "B2"),
        "SUM(Ledger!D2:D202*Ledger!E2:E202)/SUM(Ledger!D2:D202){array,B2}"
    );
}

#[test]
fn delete_rows_shrinks_ranges_and_refuses_new_ref_errors() {
    let input = small_book();
    // Row 2 holds the target of the defined name Rate: deleting it would be refused too.
    let (out, _) = run(
        &input,
        json!([{ "op": "delete_rows", "sheet": "Data", "from": 3, "count": 1 }]),
    );
    let m = model(&out.bytes);
    assert_eq!(formula(&m, "Data", "D5"), "SUM(D2:D4)");
    assert_eq!(formula(&m, "Summary", "B1"), "SUM(Data!B2:B4)");
    assert_eq!(formula(&m, "Summary", "B3"), "Data!B3*2");
    assert!(m.sheet("Data").unwrap().merges.contains("A7:C7"));
    // Deleting row 4 breaks Summary!B3 (=Data!B4*2): refused unless allowed.
    let e = try_run(
        &input,
        json!([{ "op": "delete_rows", "sheet": "Data", "from": "4" }]),
    )
    .err()
    .unwrap();
    assert!(e.contains("#REF!") && e.contains("allow_ref_errors"), "{e}");
    let (out, _) = run(
        &input,
        json!([{ "op": "delete_rows", "sheet": "Data", "from": 4, "allow_ref_errors": true }]),
    );
    assert_eq!(formula(&model(&out.bytes), "Summary", "B3"), "#REF!*2");
}

#[test]
fn insert_and_delete_columns_move_widths_and_formulas() {
    let input = small_book();
    let (out, _) = run(
        &input,
        json!([{ "op": "insert_cols", "sheet": "Data", "before": "B", "count": 1 }]),
    );
    let m = model(&out.bytes);
    assert_eq!(formula(&m, "Data", "E2"), "C2*D2");
    assert_eq!(
        m.sheet("Data")
            .unwrap()
            .col_widths
            .get(&4)
            .map(String::as_str),
        Some("14.71"),
        "D width moved to E"
    );
    assert_eq!(m.defined_names["Rate"], "Data!$D$2");
    let (back, _) = run(
        &out.bytes,
        json!([{ "op": "delete_cols", "sheet": "Data", "from": "B" }]),
    );
    let b = model(&back.bytes);
    let o = model(&input);
    assert_eq!(formula(&b, "Data", "D2"), formula(&o, "Data", "D2"));
    assert_eq!(b.defined_names["Rate"], o.defined_names["Rate"]);
    assert_eq!(
        b.sheet("Data").unwrap().col_widths,
        o.sheet("Data").unwrap().col_widths
    );
}

#[test]
fn table_columns_and_pivots_are_protected() {
    // Columns through a table: table_cols_tests.rs (F-x-fix-table).
    let input = corpus("sales_ledger.xlsx");
    let e = try_run(
        &input,
        json!([{ "op": "delete_rows", "sheet": "Ledger", "from": 1 }]),
    )
    .err()
    .unwrap();
    assert!(e.contains("header"), "{e}");
    let e = try_run(&input, json!([{ "op": "delete_sheet", "name": "Ledger" }]))
        .err()
        .unwrap();
    assert!(e.contains("not supported"), "{e}");
}

#[test]
fn rows_inserted_above_a_pivot_table_move_it_through_the_gate() {
    // X2P-E2: the edit moved the pivot location but the gate expected it unmoved.
    let input = corpus("sales_ledger.xlsx");
    let (out, _) = run(
        &input,
        json!([{ "op": "insert_rows", "sheet": "Pivot", "before": 2, "count": 2 }]),
    );
    let m = model(&out.bytes);
    let pivots = &m.sheet("Pivot").unwrap().pivots;
    assert!(pivots[0].contains(" loc=A5:B10 "), "{pivots:?}");
}

#[test]
fn rename_sheet_with_vietnamese_and_japanese_names() {
    let input = small_book();
    let (out, _) = run(
        &input,
        json!([
            { "op": "rename_sheet", "from": "Việt Nam", "to": "Doanh thu 2026" },
            { "op": "rename_sheet", "from": "Data", "to": "データ" }
        ]),
    );
    let m = model(&out.bytes);
    assert_eq!(formula(&m, "日本", "B1"), "'Doanh thu 2026'!B1*2");
    assert_eq!(m.defined_names["VN_Revenue"], "'Doanh thu 2026'!$B$1");
    assert_eq!(formula(&m, "Summary", "B1"), "SUM(データ!B2:B5)");
    assert_eq!(
        m.sheet("データ").unwrap().charts[0].series[0].2,
        "データ!$D$2:$D$5"
    );
    let e = try_run(
        &input,
        json!([{ "op": "rename_sheet", "from": "Data", "to": "summary" }]),
    )
    .err()
    .unwrap();
    assert!(e.contains("already exists"), "{e}");
    let e = try_run(
        &input,
        json!([{ "op": "rename_sheet", "from": "Data", "to": "Q1/Q2" }]),
    )
    .err()
    .unwrap();
    assert!(e.contains("not allowed"), "{e}");
}

#[test]
fn add_copy_and_delete_sheets() {
    let input = small_book();
    let (out, _) = run(
        &input,
        json!([
            { "op": "add_sheet", "name": "Tổng hợp" },
            { "op": "set_cells", "sheet": "Tổng hợp", "cells": [{ "ref": "A1", "formula": "='日本'!B1+Data!D6" }] },
            { "op": "copy_sheet", "from": "Data", "name": "Data (2)" },
            { "op": "delete_sheet", "name": "Summary" }
        ]),
    );
    let m = model(&out.bytes);
    let names: Vec<&str> = m.sheets.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(
        names,
        vec!["Data", "Việt Nam", "日本", "Tổng hợp", "Data (2)"]
    );
    assert_eq!(formula(&m, "Tổng hợp", "A1"), "日本!B1+Data!D6");
    let copy = m.sheet("Data (2)").unwrap();
    assert_eq!(
        copy.charts[0].series[0].2, "'Data (2)'!$D$2:$D$5",
        "copied chart points at the copy"
    );
    assert_eq!(
        m.sheet("Data").unwrap().charts[0].series[0].2,
        "Data!$D$2:$D$5"
    );
    assert_eq!(formula(&m, "Data (2)", "D6"), "SUM(D2:D5)");
    let p = parts(&out.bytes);
    assert!(
        !p.keys().any(|k| k == "xl/worksheets/sheet2.xml"),
        "deleted sheet part removed"
    );
    // Deleting a referenced sheet is refused unless #REF! errors are accepted.
    let e = try_run(
        &input,
        json!([{ "op": "delete_sheet", "name": "Việt Nam" }]),
    )
    .err()
    .unwrap();
    assert!(e.contains("#REF!"), "{e}");
    let all = json!([
        { "op": "delete_sheet", "name": "Summary", "allow_ref_errors": true },
        { "op": "delete_sheet", "name": "Data", "allow_ref_errors": true },
        { "op": "delete_sheet", "name": "Việt Nam", "allow_ref_errors": true },
        { "op": "delete_sheet", "name": "日本", "allow_ref_errors": true }
    ]);
    let e = try_run(&input, all).err().unwrap();
    assert!(e.contains("only visible sheet"), "{e}");
}

#[test]
fn financial_model_insert_row_keeps_chart_and_names_in_step() {
    // TASK-427 X5 shape: insert a row in P&L, cross-sheet formulas, names and the chart follow.
    let input = corpus("financial_model.xlsx");
    let o = model(&input);
    let (out, _) = run(
        &input,
        json!([{ "op": "insert_rows", "sheet": "P&L", "before": 6, "count": 1 }]),
    );
    let m = model(&out.bytes);
    assert_eq!(m.defined_names["NetIncome_Row"], "'P&L'!$B$10:$F$10");
    assert_ne!(
        o.defined_names["NetIncome_Row"],
        m.defined_names["NetIncome_Row"]
    );
    for ch in &m.sheet("P&L").unwrap().charts {
        for s in &ch.series {
            assert!(!s.2.contains("$9:"), "series moved: {s:?}");
        }
    }
}
