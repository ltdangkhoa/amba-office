//! `CONCAT` over a range joins every cell of it, row by row: texts and logicals too.
//!
//! ```text
//! cargo test -p amba-office --test concat
//! ```

use amba_office::edit::edit_xlsx_bytes;
use amba_office::evaluator::{evaluate_formula, evaluate_formula_result, SheetGrid, Val};
use amba_office::xlsx::cell_patch::edit_cells_fast;
use amba_office::xlsx::ops::parse_ops;
use amba_office::xlsx::view::{CellValue, ViewWorkbook};
use rust_xlsxwriter::{Formula, Workbook};
use serde_json::json;

/// Saved values after A1 becomes another text, and after an edit far away (the whole engine
/// calculates again then too).
#[test]
fn an_edit_saves_the_texts_of_the_range() {
    let formulas = [
        ("=CONCAT(A1:B3)", "NorthTRUE2.5South46000"),
        ("=CONCAT(A1:A3,\"-\",B1)", "North2.546000-TRUE"),
        ("=CONCAT(A1,\" \",B2)", "North South"),
        ("=LEN(CONCAT(A1:B3))", "22"),
    ];
    let mut wb = Workbook::new();
    let s = wb.add_worksheet().set_name("Data").unwrap();
    s.write_string(0, 0, "North").unwrap();
    s.write_boolean(0, 1, true).unwrap();
    s.write_number(1, 0, 2.5).unwrap();
    s.write_string(1, 1, "South").unwrap();
    // 9 December 2025, as a date; B3 is empty.
    s.write_number(2, 0, 46000.0).unwrap();
    for (r, (f, v)) in formulas.iter().enumerate() {
        let f = Formula::new(*f).set_result(*v);
        s.write_formula(r as u32, 3, f).unwrap();
    }
    let input = wb.save_to_buffer().unwrap();
    let mut bad = Vec::new();
    for (cell, first) in [
        (json!({ "ref": "H40", "value": 1 }), "North"),
        (json!({ "ref": "A1", "value": "Eastern" }), "Eastern"),
    ] {
        let ops = json!([{ "op": "set_cells", "sheet": "Data", "cells": [cell] }]);
        let ops = parse_ops(&ops).unwrap();
        let mut written = vec![edit_xlsx_bytes(&input, &ops).unwrap().bytes];
        written.extend(edit_cells_fast(&input, &ops).unwrap().map(|f| f.bytes));
        for out in written {
            let wb = ViewWorkbook::from_bytes(out).unwrap();
            let s = wb.sheet("Data").unwrap();
            for (r, (f, v)) in formulas.iter().enumerate() {
                let got = match s.cell(r as u32, 3).map(|c| c.value) {
                    Some(CellValue::Text(t)) => t.to_string(),
                    Some(CellValue::Number(n)) => n.to_string(),
                    other => format!("{other:?}"),
                };
                let want = match r {
                    3 => (17 + first.len()).to_string(),
                    _ => v.replace("North", first),
                };
                if got != want {
                    bad.push(format!("{f}: {got:?}, not {want:?}"));
                }
            }
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn each_kind_of_cell_has_its_text() {
    let mut g = SheetGrid::named("Data");
    g.set_text(1, 1, "a".into());
    g.set_number(1, 2, 0.1);
    g.set_bool(2, 1, false);
    g.set_number(3, 1, -1200.0);
    g.set_formula(5, 1, "=1/0".into(), None);
    g.set_formula(6, 1, "=NOSUCH(1)".into(), None);
    let mut text = |f: &str| match evaluate_formula_result(f, &mut g) {
        Ok(Val::Text(t)) => t,
        other => format!("{other:?}"),
    };
    assert_eq!(text("=CONCAT(A1:B4)"), "a0.1FALSE-1200");
    assert_eq!(text("=_xlfn.CONCAT(A1:B4)"), "a0.1FALSE-1200");
    assert_eq!(text("=CONCAT(A:B)"), "Err(Some(\"#DIV/0!\"))");
    assert_eq!(text("=CONCAT(A3:A4,TRUE,\"x\",2)"), "-1200TRUEx2");
    assert_eq!(text("=CONCAT(SORT(A1:A2))"), "aFALSE");
    // An error is the result; a cell that is not calculated leaves none.
    assert_eq!(text("=CONCAT(A1:A5)"), "Err(Some(\"#DIV/0!\"))");
    assert_eq!(text("=CONCAT(A6,A1)"), "Err(None)");
    // The older function takes no range.
    assert!(evaluate_formula("=LEN(CONCATENATE(A1:A3))", &mut g).is_none());
}
