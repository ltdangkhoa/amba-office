//! Formulas with signs that are easy to leave out: `%` after a reference, exponents, braces, `@`, a
//! blank between two ranges. A value that is saved after an edit is the spreadsheet's own, or the one
//! the file had; never the value of a formula without the sign.
//!
//! ```text
//! cargo test -p amba-office --test formula_signs
//! ```

use amba_office::edit::edit_xlsx_bytes;
use amba_office::evaluator::{evaluate_formula, SheetGrid};
use amba_office::verifier::package::Package;
use amba_office::xlsx::cell_patch::edit_cells_fast;
use amba_office::xlsx::ops::parse_ops;
use amba_office::xlsx::view::{CellValue, ViewWorkbook};
use serde_json::{json, Value};

const SHEET: &str = "xl/worksheets/sheet1.xml";

/// A formula, its value with 5 in A1 and with 10. B1 is 2, A2 is 1 and A3 is 2.
const CALCULATED: &[(&str, f64, f64)] = &[
    ("A1%", 0.05, 0.1),
    ("(A1+B1)%", 0.07, 0.12),
    ("SUM(A1:A3)%", 0.08, 0.13),
    ("A1%%", 0.0005, 0.001),
    ("5%%*A1", 0.0025, 0.005),
    ("-A1%", -0.05, -0.1),
    ("A1%^2", 0.0025, 0.01),
    ("-A1%^2", 0.0025, 0.01),
    ("2^A1%", 1.0352649238413776, 1.0717734625362931),
    ("B1*A1%", 0.1, 0.2),
    ("A1 %", 0.05, 0.1),
    ("SUM(A1%,B1)", 2.05, 2.1),
    ("IF(A1%>0.07,1,0)", 0.0, 1.0),
    ("SUMPRODUCT(A1:A3%)", 0.08, 0.13),
    ("SUMPRODUCT(2*A1:A3^2)", 60.0, 210.0),
    ("SUMPRODUCT(-A1:A3^2)", 30.0, 105.0),
    ("SUMPRODUCT(A1:A3^2*2)", 60.0, 210.0),
    ("1E3*A1", 5000.0, 10000.0),
    ("A1*2.5E-1", 1.25, 2.5),
    ("SUM({1,2,3},A1)", 11.0, 16.0),
    ("SUM({1;2;3})+A1", 11.0, 16.0),
    ("SUM(A1,{1,2},{3})", 11.0, 16.0),
    ("@INDEX(A1:A3,1)", 5.0, 10.0),
    // What is not read stands where it is not needed.
    ("IF(A1>0,A1*2,[1]Data!B2)", 10.0, 20.0),
    (
        "IF(A1>0,A1,LOOKUP(A1,{0,60,70},{\"F\",\"D\",\"C\"}))",
        5.0,
        10.0,
    ),
    ("IF(A1<0,VLOOKUP(A1,[1]Prices!$A:$B,2,0),A1)", 5.0, 10.0),
    ("IF(A1<0,SUM(@A1:A3),A1)", 5.0, 10.0),
    ("IFERROR(A1/B9*[1]P!C2,A1)", 5.0, 10.0),
    ("IF(A1>0,A1,Gone[6\"])", 5.0, 10.0),
    ("@A1+1", 6.0, 11.0),
    ("@SUM(A1:A3)", 8.0, 13.0),
];

/// Formulas this crate does not calculate, with a value the file may have. It stays.
const KEPT: &[(&str, f64)] = &[
    ("MATCH(A1,{5,10},0)", 1.0),
    ("SUM(A1:A3*{1;0;0})", 5.0),
    ("SUM({1,2}*A1)", 15.0),
    ("SUM(A1:A3 A2:A4)", 3.0),
    ("SUM(@A1:A3)", 5.0),
    ("SUM(A1:A3)+[1]Data!A1", 9.0),
    ("SUM(Lost[Amount],A1)", 9.0),
    ("SUM(Jan:Dec!A1)", 9.0),
    // Other workbooks.
    ("[1]Data!A1", 9.0),
    ("[1]Data!A1*A1%", 9.0),
    ("SUM([1]Data!A1:A9)", 9.0),
    ("SUM(A1,[1]Data!A1)", 9.0),
    ("SUM(A1,'[1]My data'!A1)", 9.0),
    // This workbook has a sheet of that name.
    ("'[1]Data'!A1", 9.0),
    ("SUM('[1]Data'!A1:A3)", 9.0),
    // Brackets with a quote, or with an escaped bracket, in a name.
    ("IF(A1>0,Lost[5\"],Gone[6\"])", 9.0),
    ("IF(A1>0,Lost['],1'[],7)", 9.0),
    ("SUMIF([1]Data!A1:A9,A1,[1]Data!B1:B9)", 9.0),
    // The branch that is taken is the one that is not read.
    ("IF(A1>0,[1]Data!B2,A1)", 3.0),
    ("IF(A1<0,1,LOOKUP(A1,{0,60,70},{7,8,9}))", 7.0),
    ("IFERROR(A1*[1]P!C2,0)", 4.0),
    ("SUM(A1,{1,\"2\"})", 6.0),
    ("MONTH(DATE(2000+A1:A3,1,1))", 1.0),
];

fn esc(f: &str) -> String {
    f.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// A1 to A3 and B1 as above, the formulas in column C with their saved values.
fn book(formulas: &[(&str, f64)]) -> Vec<u8> {
    let mut wb = rust_xlsxwriter::Workbook::new();
    let s = wb.add_worksheet().set_name("Data").unwrap();
    s.write_number(0, 0, 1.0).unwrap();
    let mut p = Package::open(wb.save_to_buffer().unwrap()).unwrap();
    let mut rows = String::new();
    for (i, (f, v)) in formulas.iter().enumerate() {
        let r = i + 1;
        let given = match r {
            1 => r#"<c r="A1"><v>5</v></c><c r="B1"><v>2</v></c>"#,
            2 => r#"<c r="A2"><v>1</v></c>"#,
            3 => r#"<c r="A3"><v>2</v></c>"#,
            _ => "",
        };
        let f = esc(f);
        rows += &format!(r#"<row r="{r}">{given}<c r="C{r}"><f>{f}</f><v>{v}</v></c></row>"#);
    }
    p.write(
        SHEET,
        format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData>{rows}</sheetData></worksheet>"#)
            .into_bytes(),
    );
    p.save().unwrap()
}

/// The file after one cell is written: by the whole engine, and by the splice if it takes the edit.
fn edited(input: &[u8], cell: Value) -> Vec<Vec<u8>> {
    let ops = json!([{ "op": "set_cells", "sheet": "Data", "cells": [cell] }]);
    let ops = parse_ops(&ops).unwrap();
    let mut out = vec![edit_xlsx_bytes(input, &ops).unwrap().bytes];
    out.extend(edit_cells_fast(input, &ops).unwrap().map(|f| f.bytes));
    out
}

/// The saved values of column C that are not `want`.
fn wrong(out: Vec<u8>, formulas: &[&str], want: &[f64]) -> Vec<String> {
    let wb = ViewWorkbook::from_bytes(out).unwrap();
    let s = wb.sheet("Data").unwrap();
    let mut wrong = Vec::new();
    for (i, (f, want)) in formulas.iter().zip(want).enumerate() {
        match s.cell(i as u32, 2).map(|c| c.value) {
            Some(CellValue::Number(n)) if (n - want).abs() < 1e-12 => {}
            other => wrong.push(format!("={f}: {other:?}, not {want}")),
        }
    }
    wrong
}

#[test]
fn an_edit_saves_the_value_of_the_whole_formula() {
    let formulas: Vec<&str> = CALCULATED.iter().map(|c| c.0).collect();
    let five: Vec<f64> = CALCULATED.iter().map(|c| c.1).collect();
    let ten: Vec<f64> = CALCULATED.iter().map(|c| c.2).collect();
    let input = book(&CALCULATED.iter().map(|c| (c.0, c.1)).collect::<Vec<_>>());
    let mut bad = Vec::new();
    for out in edited(&input, json!({ "ref": "H40", "value": 1 })) {
        bad.extend(wrong(out, &formulas, &five));
    }
    for out in edited(&input, json!({ "ref": "A1", "value": 10 })) {
        bad.extend(wrong(out, &formulas, &ten));
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// The branch without the lookup is an empty text, and shows as soon as A1 is empty.
#[test]
fn an_empty_cell_empties_a_formula_with_a_lookup_that_is_not_read() {
    for formula in [
        "IF(A1=\"\",\"\",LOOKUP(A1,{0,60,70},{\"F\",\"D\",\"C\"}))",
        "IF(A1=\"\",\"\",VLOOKUP(A1,[1]Prices!$A:$B,2,0))",
    ] {
        let input = book(&[(formula, 7.0)]);
        for out in edited(&input, json!({ "ref": "A1", "value": null })) {
            let wb = ViewWorkbook::from_bytes(out).unwrap();
            let s = wb.sheet("Data").unwrap();
            let shown = s.cell(0, 2).map(|c| c.value);
            assert_eq!(shown, Some(CellValue::Text("")), "{formula}");
        }
    }
}

/// Table `Sales` in E1:F4 (Price 10, 20, 30, and Tenth, a tenth of it), formulas in column C beside
/// it, and the percentage in A1.
#[test]
fn table_references_are_calculated_with_their_signs() {
    use rust_xlsxwriter::{Formula, Table, TableColumn, Workbook};
    let formulas = [
        ("SUM(Sales[Price])", 60.0, 60.0),
        ("SUM(Sales[Price])*A1%", 3.0, 6.0),
        // In row 3, where Price is 20.
        ("Sales[[#This Row],[Price]]*A1%", 1.0, 2.0),
        ("SUM(Sales[Price])%", 0.6, 0.6),
        // Not calculated: another workbook, no such table.
        ("SUM(Sales[Price])*[1]Data!A1", 7.0, 7.0),
        ("SUM(Lost[Price])*A1%", 8.0, 8.0),
    ];
    let mut wb = Workbook::new();
    let s = wb.add_worksheet().set_name("Data").unwrap();
    s.write_number(0, 0, 5.0).unwrap();
    for r in 1..4u32 {
        s.write_number(r, 4, f64::from(r) * 10.0).unwrap();
    }
    let columns = [
        TableColumn::new().set_header("Price"),
        TableColumn::new()
            .set_header("Tenth")
            .set_formula(Formula::new("=[@Price]*10%")),
    ];
    let table = Table::new().set_name("Sales").set_columns(&columns);
    s.add_table(0, 4, 3, 5, &table).unwrap();
    for (i, (f, five, _)) in formulas.iter().enumerate() {
        let f = Formula::new(format!("={f}")).set_result(five.to_string());
        s.write_formula(i as u32, 2, f).unwrap();
    }
    let input = wb.save_to_buffer().unwrap();
    let names: Vec<&str> = formulas.iter().map(|f| f.0).collect();
    let mut bad = Vec::new();
    for (cell, want) in [
        (json!({ "ref": "H40", "value": 1 }), formulas.map(|f| f.1)),
        (json!({ "ref": "A1", "value": 10 }), formulas.map(|f| f.2)),
    ] {
        for out in edited(&input, cell) {
            let s = ViewWorkbook::from_bytes(out.clone()).unwrap();
            let s = s.sheet("Data").unwrap();
            let tenth = (1..4)
                .map(|r| s.cell(r, 5).unwrap().value)
                .collect::<Vec<_>>();
            assert_eq!(tenth, [1.0, 2.0, 3.0].map(CellValue::Number));
            bad.extend(wrong(out, &names, &want));
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn a_formula_that_is_not_calculated_keeps_its_saved_value() {
    let formulas: Vec<&str> = KEPT.iter().map(|c| c.0).collect();
    let saved: Vec<f64> = KEPT.iter().map(|c| c.1).collect();
    let input = book(KEPT);
    let mut bad = Vec::new();
    for at in ["H40", "A1"] {
        for out in edited(&input, json!({ "ref": at, "value": 10 })) {
            bad.extend(wrong(out, &formulas, &saved));
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// `=OR(A1={1,2,3})` is FALSE with 5 in A1; without its braces it is TRUE.
#[test]
fn a_new_formula_that_is_not_calculated_has_no_value() {
    let input = book(&[("A1", 5.0)]);
    for formula in ["=OR(A1={1,2,3})", "=SUM({1,2}*A1)"] {
        for out in edited(&input, json!({ "ref": "E1", "formula": formula })) {
            let xml = Package::open(out).unwrap().read_str(SHEET).unwrap();
            let at = xml.find(r#"<c r="E1""#).unwrap();
            let cell = &xml[at..at + xml[at..].find("</c>").unwrap()];
            assert!(cell.contains("<f>") || cell.contains("<f "), "{cell}");
            assert!(!cell.contains("<v>"), "{formula}: {cell}");
        }
    }
}

/// What is no formula of a spreadsheet, or none this crate reads, has no value.
#[test]
fn nothing_is_left_out_of_a_formula() {
    let mut g = SheetGrid::named("Data");
    for (r, n) in [(1, 5.0), (2, 1.0), (3, 2.0)] {
        g.set_number(r, 1, n);
    }
    let guesses: Vec<String> = [
        "=A1!=5",
        "=1.2.3-A1",
        "=IF(A1=5,\"x",
        "=A1?",
        "=A1~2",
        "=A1\u{d7}2",
        "=A1|2",
        "=A1\\2",
        "={A1}",
        "={1,2,3}",
        "=[A1]",
        "=A1]",
        "=A1 A2",
        "=A1:A3 A2:A4",
        "=SUM(A1:A3 A2:A4)",
        "=SUM(A1 A2)",
        "=@A1:A3",
        "=%A1",
        "=A1 5",
        "=1E400*0",
        "=DATE(2000+A1:A3,1,1)",
        "=COUNT({\"1\",2})",
        "=SUM({1,2}A1)",
        "=SUM({1,2)",
        "=[1",
        "=MAX(A1,{\"}\",3})",
    ]
    .iter()
    .filter_map(|f| Some(format!("{f} is {}", evaluate_formula(f, &mut g)?)))
    .collect();
    assert!(guesses.is_empty(), "{}", guesses.join("\n"));
}
