//! `COUNTIF(S)`, `SUMIF(S)` and `AVERAGEIF(S)` with a percentage, a date or an amount as the
//! criterion, as an edit saves them.
//!
//! ```text
//! cargo test -p amba-office --test criteria
//! ```

use amba_office::edit::edit_xlsx_bytes;
use amba_office::evaluator::{evaluate_formula, SheetGrid};
use amba_office::xlsx::cell_patch::edit_cells_fast;
use amba_office::xlsx::ops::parse_ops;
use amba_office::xlsx::view::{CellValue, ViewWorkbook};
use rust_xlsxwriter::{Formula, Workbook};
use serde_json::json;

/// B1:B3 are 25 %, 50 % and 75 %, C1:C3 are 31 December 2024 and 1 and 2 January 2025, D1:D3 are 10, 20
/// and 40. `edits` are cells of the sheet; each formula in G comes with its saved value and the one it
/// must have after them, by both ways an edit is saved.
fn check(formulas: &[(&str, f64, f64)], edits: serde_json::Value) {
    let mut wb = Workbook::new();
    let s = wb.add_worksheet().set_name("Data").unwrap();
    for r in 0..3u32 {
        s.write_number(r, 1, 0.25 * (r + 1) as f64).unwrap();
        s.write_number(r, 2, 45657.0 + r as f64).unwrap();
        s.write_number(r, 3, [10.0, 20.0, 40.0][r as usize])
            .unwrap();
    }
    for (r, (f, saved, _)) in formulas.iter().enumerate() {
        let f = Formula::new(*f).set_result(saved.to_string());
        s.write_formula(r as u32, 6, f).unwrap();
    }
    let input = wb.save_to_buffer().unwrap();
    let ops = json!([{ "op": "set_cells", "sheet": "Data", "cells": edits }]);
    let ops = parse_ops(&ops).unwrap();
    let mut written = vec![edit_xlsx_bytes(&input, &ops).unwrap().bytes];
    written.extend(edit_cells_fast(&input, &ops).unwrap().map(|f| f.bytes));
    let mut bad = Vec::new();
    for out in written {
        let wb = ViewWorkbook::from_bytes(out).unwrap();
        let s = wb.sheet("Data").unwrap();
        for (r, (f, _, want)) in formulas.iter().enumerate() {
            match s.cell(r as u32, 6).map(|c| c.value) {
                Some(CellValue::Number(n)) if (n - want).abs() < 1e-9 => {}
                other => bad.push(format!("{f}: {other:?}, not {want}")),
            }
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// The edit makes B1 80 %, C1 1 March 2025 and D1 5.
#[test]
fn percentages_and_dates_with_the_year_first_are_calculated() {
    let formulas = [
        ("=COUNTIF(B1:B3,\">=50%\")", 2.0, 3.0),
        ("=COUNTIF(B1:B3,\"50%\")", 1.0, 1.0),
        ("=COUNTIF(B1:B3,\"<>50%\")", 2.0, 2.0),
        ("=COUNTIFS(B1:B3,\">=50%\",D1:D3,\"<30\")", 1.0, 2.0),
        ("=SUMIF(B1:B3,\">=50%\",D1:D3)", 60.0, 65.0),
        (
            "=SUMIFS(D1:D3,B1:B3,\">=50%\",B1:B3,\"<77.5%\")",
            60.0,
            60.0,
        ),
        ("=AVERAGEIF(B1:B3,\">50%\",D1:D3)", 40.0, 22.5),
        ("=AVERAGEIFS(D1:D3,B1:B3,\">= 50 %\")", 30.0, 65.0 / 3.0),
        ("=COUNTIF(C1:C3,\">=2025-01-01\")", 2.0, 3.0),
        ("=COUNTIF(C1:C3,\"2025/01/01\")", 1.0, 1.0),
        ("=SUMIF(C1:C3,\">2025-01-01\",D1:D3)", 40.0, 45.0),
        (
            "=AVERAGEIFS(D1:D3,C1:C3,\">=2025-01-01\")",
            30.0,
            65.0 / 3.0,
        ),
    ];
    let edits = json!([
        { "ref": "B1", "value": 0.8 },
        { "ref": "C1", "value": 45717 },
        { "ref": "D1", "value": 5 },
    ]);
    check(&formulas, edits);
}

/// `1,5` is one and a half in some regions, and was read as 15.
#[test]
fn a_comma_that_parts_no_thousands_keeps_the_saved_value() {
    let formulas = [
        ("=COUNTIF(D1:D3,\">1,5\")", 3.0, 3.0),
        ("=COUNTIFS(D1:D3,\"<12,50\",B1:B3,\"<50%\")", 1.0, 1.0),
        ("=SUMIF(D1:D3,\">1,5\",B1:B3)", 1.5, 1.5),
        ("=SUMIFS(B1:B3,D1:D3,\"<>1,5\")", 1.5, 1.5),
        ("=AVERAGEIF(D1:D3,\">=20,00\",C1:C3)", 45658.5, 45658.5),
        // Thousands stay what they were.
        ("=COUNTIF(D1:D3,\"<1,000\")", 3.0, 2.0),
        ("=COUNTIF(D1:D3,\"<1,234,567.5\")", 3.0, 3.0),
    ];
    check(&formulas, json!([{ "ref": "D3", "value": 2000 }]));
}

/// Which day `1/2/2025` is depends on the region, so the saved value stays: no 0 takes its place.
#[test]
fn a_criterion_that_depends_on_the_region_keeps_the_saved_value() {
    let formulas = [
        ("=COUNTIF(C1:C3,\">=1/2/2025\")", 1.0, 1.0),
        ("=COUNTIFS(C1:C3,\"<2-Jan-2025\")", 2.0, 2.0),
        ("=SUMIF(D1:D3,\">$15\")", 60.0, 60.0),
        ("=SUMIFS(D1:D3,B1:B3,\">=37,5%\")", 60.0, 60.0),
        ("=AVERAGEIF(C1:C3,\"1/1/2025\",D1:D3)", 20.0, 20.0),
        ("=AVERAGEIFS(D1:D3,D1:D3,\">$15\")", 30.0, 30.0),
        ("=100/COUNTIF(D1:D3,\">$15\")", 50.0, 50.0),
    ];
    let edits = json!([
        { "ref": "B1", "value": 0.2 },
        { "ref": "C3", "value": 45660 },
        { "ref": "D1", "value": 11 },
    ]);
    check(&formulas, edits);
    check(&formulas, json!([{ "ref": "J30", "value": 1 }]));
}

#[test]
fn texts_and_codes_compare_as_texts() {
    let mut g = SheetGrid::named("Data");
    for (r, t) in ["Day", "2025-07-15", "50%", "P-01", "12/3"]
        .iter()
        .enumerate()
    {
        g.set_text(r + 1, 1, t.to_string());
    }
    g.set_number(6, 1, 12.0);
    g.set_number(7, 1, 0.123);
    let mut n = |f: &str| evaluate_formula(f, &mut g);
    assert_eq!(n("=COUNTIF(A1:A7,\"2025-07-15\")"), Some(1.0));
    // The head of a column is neither a date nor a percentage.
    assert_eq!(n("=COUNTIF(A:A,\">=2025-07-02\")"), Some(1.0));
    assert_eq!(n("=COUNTIF(A1:A7,\"50%\")"), Some(1.0));
    assert_eq!(n("=COUNTIF(A1:A7,\"P-01\")"), Some(1.0));
    assert_eq!(n("=COUNTIF(A1:A7,\"<>P-01\")"), Some(6.0));
    assert_eq!(n("=COUNTIF(A1:A7,\">=12.3%\")"), Some(2.0));
    // The range has a number, and 12/3 may be a date.
    assert_eq!(n("=COUNTIF(A1:A5,\"12/3\")"), Some(1.0));
    assert_eq!(n("=COUNTIF(A1:A7,\"12/3\")"), None);
}

/// In a workbook that counts its days from 1904 the day 17816 is 11 October 1952. Both ways an edit is
/// saved and the view calculate with it.
#[test]
fn a_workbook_that_counts_from_1904() {
    let mut wb = Workbook::new();
    let s = wb.add_worksheet().set_name("Data").unwrap();
    s.write_number(0, 0, 1.0).unwrap();
    for (r, f) in [
        "=YEAR(A1)",
        "=DATE(1952,10,11)-A1",
        "=VALUE(TEXT(A1,\"yyyymmdd\"))",
    ]
    .iter()
    .enumerate()
    {
        s.write_formula(r as u32, 1, Formula::new(*f).set_result("7"))
            .unwrap();
    }
    let mut p =
        amba_office::verifier::package::Package::open(wb.save_to_buffer().unwrap()).unwrap();
    let x = String::from_utf8(p.read("xl/workbook.xml").unwrap()).unwrap();
    let x = x.replacen("<workbookPr", "<workbookPr date1904=\"1\"", 1);
    // As a spreadsheet saves it: the writer says that nothing was calculated.
    let x = x.replace("124519", "191029");
    p.write("xl/workbook.xml", x.into_bytes());
    let input = p.save().unwrap();
    let ops =
        json!([{ "op": "set_cells", "sheet": "Data", "cells": [{ "ref": "A1", "value": 17816 }] }]);
    let ops = parse_ops(&ops).unwrap();
    let mut written = vec![edit_xlsx_bytes(&input, &ops).unwrap().bytes];
    written.extend(edit_cells_fast(&input, &ops).unwrap().map(|f| f.bytes));
    assert_eq!(written.len(), 2);
    for out in written {
        let wb = ViewWorkbook::from_bytes(out).unwrap();
        assert!(wb.date1904());
        let s = wb.sheet("Data").unwrap();
        let value = |r| s.cell(r, 1).map(|c| c.value);
        assert_eq!(value(0), Some(CellValue::Number(1952.0)));
        assert_eq!(value(1), Some(CellValue::Number(0.0)));
        assert_eq!(value(2), Some(CellValue::Number(19521011.0)));
    }
}

/// A date in an op is the same day in a workbook that counts from 1904, whatever writes it.
#[test]
fn a_date_that_is_written_counts_from_1904_as_the_workbook_does() {
    let mut wb = Workbook::new();
    let s = wb.add_worksheet().set_name("Data").unwrap();
    s.write_string(0, 0, "Day").unwrap();
    s.write_number(1, 0, 1.0).unwrap();
    let mut p =
        amba_office::verifier::package::Package::open(wb.save_to_buffer().unwrap()).unwrap();
    let x = String::from_utf8(p.read("xl/workbook.xml").unwrap()).unwrap();
    let x = x.replacen("<workbookPr", "<workbookPr date1904=\"1\"", 1);
    p.write("xl/workbook.xml", x.into_bytes());
    let input = p.save().unwrap();
    let day = json!({ "ref": "A3", "date": "1952-10-11" });
    let set = json!([{ "op": "set_cells", "sheet": "Data", "cells": [day] }]);
    let rows =
        json!([{ "op": "append_rows", "sheet": "Data", "rows": [[{ "date": "1952-10-11" }]] }]);
    let mut written = vec![];
    for ops in [&set, &rows] {
        let ops = parse_ops(ops).unwrap();
        written.push(edit_xlsx_bytes(&input, &ops).unwrap().bytes);
    }
    let ops = parse_ops(&set).unwrap();
    let fast = edit_cells_fast(&input, &ops).unwrap().unwrap();
    let p = &fast.patch;
    let gate = amba_office::gate_cells::verify_cell_patch(
        &input,
        &fast.bytes,
        &p.part,
        &p.orig_xml,
        &p.xml,
        &ops,
        &p.recalculated,
    );
    assert!(gate.ok, "{:?}", gate.problems);
    written.push(fast.bytes);
    for (i, out) in written.into_iter().enumerate() {
        let wb = ViewWorkbook::from_bytes(out).unwrap();
        let s = wb.sheet("Data").unwrap();
        let cell = s.cell(2, 0).map(|c| c.value);
        assert_eq!(cell, Some(CellValue::Number(17816.0)), "{i}");
    }
    let old = json!([{ "op": "set_cells", "sheet": "Data", "cells": [{ "ref": "A3", "date": "1903-12-31" }] }]);
    assert!(edit_xlsx_bytes(&input, &parse_ops(&old).unwrap()).is_err());
}
