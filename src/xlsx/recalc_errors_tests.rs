//! A cell can hold an error value without a formula (`#N/A` typed or pasted as a value). A formula
//! that reads it gets the error: after an edit the file has what the view calculates.

use serde_json::json;

use crate::edit::edit_xlsx_bytes;
use crate::verifier::package::Package;
use crate::xlsx::cell_patch::edit_cells_fast;
use crate::xlsx::ops::parse_ops;
use crate::xlsx::test_support::saved_value;
use crate::xlsx::view::{CellValue, ViewWorkbook};

const KINDS: [&str; 7] = [
    "#NULL!", "#DIV/0!", "#VALUE!", "#REF!", "#NAME?", "#NUM!", "#N/A",
];

/// The formulas of column B, the type and the value the spreadsheet saved for each.
fn formulas(error: &str) -> Vec<(&'static str, &'static str, String)> {
    let yes = |b: bool| u8::from(b).to_string();
    vec![
        ("ISNA(A1)", "b", yes(error == "#N/A")),
        ("ISERROR(A1)", "b", yes(true)),
        ("SUM(A1:A3)", "e", error.to_string()),
        ("IFERROR(A1,\"x\")", "str", "x".to_string()),
        ("A1", "e", error.to_string()),
        ("COUNTIF(A1:A3,\"&gt;1\")", "n", "2".to_string()),
        ("COUNT(A1:A3)", "n", "2".to_string()),
        ("COUNTA(A1:A3)", "n", "3".to_string()),
        ("COUNTBLANK(A1:A3)", "n", "0".to_string()),
        ("SUMIF(A1:A3,\"&gt;2\")", "n", "3".to_string()),
        ("SUMIF(A1:A3,\"&gt;2\",A1:A3)", "n", "3".to_string()),
    ]
}

/// `Data`: A1 the error, A2 and A3 numbers, D1 a number that nothing reads, column B the formulas,
/// `cached` with their values.
fn book(error: &str, cached: bool) -> Vec<u8> {
    let mut wb = rust_xlsxwriter::Workbook::new();
    let s = wb.add_worksheet().set_name("Data").unwrap();
    s.write_string(0, 0, "text").unwrap();
    let mut p = Package::open(crate::xlsx::test_support::as_saved(
        wb.save_to_buffer().unwrap(),
    ))
    .unwrap();
    let mut rows = String::new();
    for (i, (f, t, v)) in formulas(error).into_iter().enumerate() {
        let a = match i {
            0 => format!(r#"<c r="A1" t="e"><v>{error}</v></c>"#),
            1 | 2 => format!(r#"<c r="A{0}"><v>{0}</v></c>"#, i + 1),
            _ => String::new(),
        };
        let v = if cached {
            format!("<v>{v}</v>")
        } else {
            String::new()
        };
        let t = if cached && t != "n" {
            format!(r#" t="{t}""#)
        } else {
            String::new()
        };
        let d = if i == 0 {
            r#"<c r="D1"><v>1</v></c>"#
        } else {
            ""
        };
        rows += &format!(
            r#"<row r="{0}">{a}<c r="B{0}"{t}><f>{f}</f>{v}</c>{d}</row>"#,
            i + 1
        );
    }
    p.write(
        "xl/worksheets/sheet1.xml",
        format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData>{rows}</sheetData></worksheet>"#).into_bytes(),
    );
    p.save().unwrap()
}

/// What the view shows for column B.
fn viewed(bytes: Vec<u8>, rows: usize) -> Vec<String> {
    let wb = ViewWorkbook::from_bytes(bytes).unwrap();
    let s = wb.sheet("Data").unwrap();
    let text = |row| match s.cell(row, 1).unwrap().value {
        CellValue::Number(n) => format!("{n}"),
        CellValue::Bool(b) => u8::from(b).to_string(),
        CellValue::Text(t) | CellValue::Error(t) => t.to_string(),
        CellValue::Empty => String::new(),
    };
    (0..rows as u32).map(text).collect()
}

/// The value column B has after `value` is written into `at`, written whole and spliced.
fn after(input: &[u8], at: &str, value: serde_json::Value, rows: usize) -> [Vec<String>; 2] {
    let ops =
        json!([{ "op": "set_cells", "sheet": "Data", "cells": [{ "ref": at, "value": value }] }]);
    let ops = parse_ops(&ops).unwrap();
    let whole = edit_xlsx_bytes(input, &ops).unwrap().bytes;
    let fast = edit_cells_fast(input, &ops).unwrap().map(|f| f.bytes);
    [whole, fast.expect("such an edit is spliced")].map(|out| {
        let saved = |i| saved_value(&out, "xl/worksheets/sheet1.xml", &format!("B{i}"));
        (1..=rows).map(saved).collect()
    })
}

#[test]
fn a_fixed_error_is_an_error_for_the_formulas_that_read_it() {
    for error in KINDS {
        let (of, want): (Vec<_>, Vec<_>) = formulas(error).into_iter().map(|f| (f.0, f.2)).unzip();
        // The view calculates the same where the file has no values.
        assert_eq!(viewed(book(error, false), of.len()), want, "{error} {of:?}");
        let input = book(error, true);
        for (at, value) in [("D1", 7), ("A2", 2)] {
            for got in after(&input, at, json!(value), of.len()) {
                assert_eq!(got, want, "{error}, {at} written: {of:?}");
            }
        }
        // The functions that pass an error by count again: A2 is a text now.
        for got in after(&input, "A2", json!("x"), of.len()) {
            assert_eq!(got[5..], ["1", "1", "3", "0", "3", "3"], "{error} {of:?}");
        }
    }
}

/// `COUNTIF` finds the error value it names.
#[test]
fn an_error_value_is_counted_by_its_name() {
    let mut g = crate::evaluator::SheetGrid::named("Data");
    for (r, e) in [(1, "#N/A"), (2, "#REF!"), (3, "#N/A")] {
        g.set_error(r, 1, e);
    }
    let mut count = |f: &str| crate::evaluator::evaluate_formula(f, &mut g);
    assert_eq!(count("=COUNTIF(A1:A3,\"#N/A\")"), Some(2.0));
    assert_eq!(count("=COUNTIF(A1:A3,\"#n/a\")"), Some(2.0));
    assert_eq!(count("=COUNTIF(A1:A3,\"*\")"), Some(0.0));
    // "Is not" holds for every cell that is not the number 1, a cell with an error too.
    assert_eq!(count("=COUNTIF(A1:A3,\"<>1\")"), Some(3.0));
}

/// An error in the criteria range is no match, in the summed range of a row that matches it is the
/// result: then there is no number, and the saved value stays.
#[test]
fn a_conditional_sum_passes_by_only_the_errors_it_does_not_add() {
    let mut g = crate::evaluator::SheetGrid::named("Data");
    // A: 1, #N/A, 3. B: #REF!, 20, 30.
    g.set_number(1, 1, 1.0);
    g.set_error(2, 1, "#N/A");
    g.set_number(3, 1, 3.0);
    g.set_error(1, 2, "#REF!");
    g.set_number(2, 2, 20.0);
    g.set_number(3, 2, 30.0);
    let mut of = |f: &str| crate::evaluator::evaluate_formula(f, &mut g);
    assert_eq!(of("=SUMIF(A1:A3,\">2\",B1:B3)"), Some(30.0));
    assert_eq!(of("=SUMIFS(B1:B3,A1:A3,\">2\")"), Some(30.0));
    assert_eq!(of("=SUMIF(A1:A3,\"#N/A\",B1:B3)"), Some(20.0));
    assert_eq!(of("=SUMIF(A1:A3,\"<2\",B1:B3)"), None);
    assert_eq!(of("=SUMIFS(B1:B3,A1:A3,\">0\")"), None);
    assert_eq!(of("=COUNTIFS(A1:A3,\">0\")"), Some(2.0));
    assert_eq!(of("=COUNTIFS(A1:A3,\">0\",B1:B3,\">0\")"), Some(1.0));
    assert_eq!(of("=COUNT(A1:B3)"), Some(4.0));
    assert_eq!(of("=COUNTA(A1:B4)"), Some(6.0));
    assert_eq!(of("=COUNTBLANK(A1:B4)"), Some(2.0));
}

/// The other way an error comes into a file: typed or pasted over a number in our editor.
#[test]
fn a_typed_error_reaches_the_formulas_that_read_it() {
    for error in KINDS {
        let (of, want): (Vec<_>, Vec<_>) = formulas(error).into_iter().map(|f| (f.0, f.2)).unzip();
        let set = |input: &[u8], cell: serde_json::Value| {
            let ops = json!([{ "op": "set_cells", "sheet": "Data", "cells": [cell] }]);
            let ops = parse_ops(&ops).unwrap();
            let whole = edit_xlsx_bytes(input, &ops).unwrap().bytes;
            let fast = edit_cells_fast(input, &ops).unwrap();
            [whole, fast.expect("such an edit is spliced").bytes]
        };
        let first = set(&book(error, true), json!({ "ref": "A1", "value": 1 }));
        for number in first {
            assert_eq!(viewed(number.clone(), 5), ["0", "0", "6", "1", "1"]);
            let typed = json!({ "ref": "A1", "value": error, "error": true });
            for out in set(&number, typed) {
                assert_eq!(viewed(out, of.len()), want, "{error} {of:?}");
            }
        }
    }
}
