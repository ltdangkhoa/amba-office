//! Numbers stored as text: the functions over a range skip them, arithmetic takes the number out of
//! them, as an edit saves it.
//!
//! ```text
//! cargo test -p amba-office --test number_texts
//! ```

use amba_office::edit::edit_xlsx_bytes;
use amba_office::xlsx::cell_patch::edit_cells_fast;
use amba_office::xlsx::ops::parse_ops;
use amba_office::xlsx::view::{CellValue, ViewWorkbook};
use rust_xlsxwriter::{Formula, Workbook};
use serde_json::json;

/// A1:A6 are the number 10, the texts "20", "1,200" and "50%", TRUE and the number 4; B1:B6 are 1.
/// Each formula (column D of the sheet `on`) with its value before and after A1 becomes 30.
fn check(on: &str, formulas: &[(&str, f64, f64)]) {
    let mut wb = Workbook::new();
    let s = wb.add_worksheet().set_name("Data").unwrap();
    s.write_number(0, 0, 10.0).unwrap();
    for (r, t) in ["20", "1,200", "50%"].iter().enumerate() {
        s.write_string(r as u32 + 1, 0, *t).unwrap();
    }
    s.write_boolean(4, 0, true).unwrap();
    s.write_number(5, 0, 4.0).unwrap();
    for r in 0..6 {
        s.write_number(r, 1, 1.0).unwrap();
    }
    if on != "Data" {
        wb.add_worksheet().set_name(on).unwrap();
    }
    let s = wb.worksheet_from_name(on).unwrap();
    for (r, (f, saved, _)) in formulas.iter().enumerate() {
        let f = Formula::new(*f).set_result(saved.to_string());
        s.write_formula(r as u32, 3, f).unwrap();
    }
    let input = wb.save_to_buffer().unwrap();
    let ops =
        json!([{ "op": "set_cells", "sheet": "Data", "cells": [{ "ref": "A1", "value": 30 }] }]);
    let ops = parse_ops(&ops).unwrap();
    let mut written = vec![edit_xlsx_bytes(&input, &ops).unwrap().bytes];
    written.extend(edit_cells_fast(&input, &ops).unwrap().map(|f| f.bytes));
    let mut bad = Vec::new();
    for out in written {
        let wb = ViewWorkbook::from_bytes(out).unwrap();
        let s = wb.sheet(on).unwrap();
        for (r, (f, _, want)) in formulas.iter().enumerate() {
            match s.cell(r as u32, 3).map(|c| c.value) {
                Some(CellValue::Number(n)) if (n - want).abs() < 1e-9 => {}
                other => bad.push(format!("{f}: {other:?}, not {want}")),
            }
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn functions_over_a_range_skip_numbers_stored_as_text() {
    check(
        "Data",
        &[
            ("=SUM(A1:A6)", 14.0, 34.0),
            ("=SUM(A1,A2,A5,A6)", 14.0, 34.0),
            ("=SUM(A:A)", 14.0, 34.0),
            ("=AVERAGE(A1:A6)", 7.0, 17.0),
            ("=MIN(A1:A6)", 4.0, 4.0),
            ("=MAX(A1:A6)", 10.0, 30.0),
            ("=COUNT(A1:A6)", 2.0, 2.0),
            ("=PRODUCT(A1:A6)", 40.0, 120.0),
            // These did so before.
            ("=SUBTOTAL(9,A1:A6)", 14.0, 34.0),
            ("=SUMIF(B1:B6,1,A1:A6)", 14.0, 34.0),
            ("=AVERAGEIF(B1:B6,1,A1:A6)", 7.0, 17.0),
            ("=SUMPRODUCT(A1:A6,B1:B6)", 14.0, 34.0),
        ],
    );
}

#[test]
fn functions_over_a_range_of_another_sheet_skip_them_too() {
    check(
        "Total",
        &[
            ("=SUM(Data!A1:A6)", 14.0, 34.0),
            ("=SUM(Data!A1,Data!A2)", 10.0, 30.0),
            ("=AVERAGE(Data!A:A)", 7.0, 17.0),
            ("=MAX(Data!A1:A6)", 10.0, 30.0),
            ("=COUNT(Data!A1:A6)", 2.0, 2.0),
            ("=Data!A1+Data!A2", 30.0, 50.0),
            ("=Data!A3*1+Data!A1", 1210.0, 1230.0),
        ],
    );
}

/// What must stay: an operator, a text typed as an argument and a function of one value read the number.
#[test]
fn arithmetic_takes_the_number_out_of_a_text() {
    check(
        "Data",
        &[
            ("=A1+A2", 30.0, 50.0),
            ("=A2*1+A1", 30.0, 50.0),
            ("=A1+A3", 1210.0, 1230.0),
            ("=A1*A4", 5.0, 15.0),
            ("=-A2+A1", -10.0, 10.0),
            ("=A1+A5", 11.0, 31.0),
            ("=SUM(\"5\",A1)", 15.0, 35.0),
            ("=SUM(A2*1,A1)", 30.0, 50.0),
            ("=SUM(TRUE,A1)", 11.0, 31.0),
            ("=ROUND(A2,0)+A1", 30.0, 50.0),
            ("=VALUE(A2)+A1", 30.0, 50.0),
            ("=SUMPRODUCT(A1:A4*1)", 1230.5, 1250.5),
            ("=SUMPRODUCT(--A1:A4)", 1230.5, 1250.5),
        ],
    );
}
