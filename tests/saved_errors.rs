//! A formula whose value becomes an error is saved with that error, if a spreadsheet surely shows the
//! same one. Any other error may come from what this crate reads differently or does not know: then
//! the saved value stays.
//!
//! ```text
//! cargo test -p amba-office --test saved_errors
//! ```

use amba_office::edit::edit_xlsx_bytes;
use amba_office::evaluator::{evaluate_workbook, SheetGrid};
use amba_office::verifier::package::Package;
use amba_office::xlsx::cell_patch::edit_cells_fast;
use amba_office::xlsx::ops::parse_ops;
use amba_office::xlsx::view::{CellValue, ViewWorkbook};
use serde_json::{json, Value};

/// A1 to A3 are 1, 2, 3; column B has `formulas`, each with the type and the value the file has.
fn book(formulas: &[(&str, &str, &str)]) -> Vec<u8> {
    let mut wb = rust_xlsxwriter::Workbook::new();
    let s = wb.add_worksheet().set_name("Data").unwrap();
    s.write_number(0, 0, 1.0).unwrap();
    let mut p = Package::open(wb.save_to_buffer().unwrap()).unwrap();
    let mut rows = String::new();
    for (i, (f, t, v)) in formulas.iter().enumerate() {
        let r = i + 1;
        let a = if r < 4 {
            format!(r#"<c r="A{r}"><v>{r}</v></c>"#)
        } else {
            String::new()
        };
        rows += &format!(r#"<row r="{r}">{a}<c r="B{r}" t="{t}"><f>{f}</f><v>{v}</v></c></row>"#);
    }
    p.write(
        "xl/worksheets/sheet1.xml",
        format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData>{rows}</sheetData></worksheet>"#)
            .into_bytes(),
    );
    // As a spreadsheet saves it: the writer says that nothing was calculated.
    let x = p.read_str("xl/workbook.xml").unwrap();
    p.write(
        "xl/workbook.xml",
        x.replace("124519", "191029").into_bytes(),
    );
    p.save().unwrap()
}

/// The file after one cell is written, by the whole engine and by the splice.
fn edited(input: &[u8], cell: &Value) -> [Vec<u8>; 2] {
    let ops = json!([{ "op": "set_cells", "sheet": "Data", "cells": [cell] }]);
    let ops = parse_ops(&ops).unwrap();
    let whole = edit_xlsx_bytes(input, &ops).unwrap().bytes;
    let fast = edit_cells_fast(input, &ops).unwrap();
    [whole, fast.expect("such an edit is spliced").bytes]
}

/// The first `n` saved values of column B; an error with an exclamation mark before it.
fn column(bytes: &[u8], n: u32) -> Vec<String> {
    let wb = ViewWorkbook::from_bytes(bytes.to_vec()).unwrap();
    let s = wb.sheet("Data").unwrap();
    let show = |r| match s.cell(r, 1).map(|c| c.value) {
        Some(CellValue::Number(v)) => format!("{v}"),
        Some(CellValue::Error(e)) => format!("!{e}"),
        other => format!("{other:?}"),
    };
    (0..n).map(show).collect()
}

#[test]
fn an_error_travels_into_the_saved_values_and_leaves_them_again() {
    let input = book(&[
        ("SUM(A1:A3)", "n", "6"),
        ("B1*2", "n", "12"),
        ("IFERROR(B1,0)", "n", "6"),
        ("COUNT(A1:A3)", "n", "3"),
        ("AVERAGE(A2:A3)", "n", "2.5"),
        ("IF(A2=2,A3,A1)", "n", "3"),
        ("IF(A2=2,A1,A3)", "n", "1"),
    ]);
    let error = "!#DIV/0!";
    let after = [error, error, "0", "2", "2.5", "3", error];
    for broken in edited(&input, &json!({ "ref": "A1", "formula": "=1/0" })) {
        assert_eq!(column(&broken, 7), after);
        for back in edited(&broken, &json!({ "ref": "A1", "value": 1 })) {
            assert_eq!(column(&back, 7), ["6", "12", "6", "3", "2.5", "3", "1"]);
        }
    }
    // A cell of the file that has the error.
    for broken in edited(&input, &json!({ "ref": "A1", "value": null })) {
        assert_eq!(column(&broken, 1), ["5"]);
    }
}

#[test]
fn an_error_that_is_not_sure_leaves_the_saved_value() {
    let formulas = [
        // A function this crate does not know, and formulas that depend on it.
        ("AMORLINC(A1,A2)", "n", "7"),
        ("B1+1", "n", "8"),
        ("SUM(B1:B2)", "n", "15"),
        // Errors the file has.
        ("NOSUCH(A1)", "e", "#NAME?"),
        ("B4+1", "e", "#NAME?"),
        // 0 for this crate, perhaps not for a spreadsheet.
        ("A1/(0.3-0.1-0.2)", "n", "50000000000000"),
        // A range where this crate wants one value.
        ("LEN(CONCAT(A1:A3))", "n", "3"),
        // No match in a list that has to be in order.
        ("MATCH(A1-90,A1:A3)", "n", "2"),
    ];
    let saved = [
        "7",
        "8",
        "15",
        "!#NAME?",
        "!#NAME?",
        "50000000000000",
        "3",
        "2",
    ];
    let input = book(&formulas);
    assert_eq!(column(&input, 8), saved);
    for cell in [
        json!({ "ref": "A1", "value": 5 }),
        json!({ "ref": "H40", "value": 5 }),
    ] {
        for out in edited(&input, &cell) {
            assert_eq!(column(&out, 8), saved, "{cell}");
        }
    }
}

/// `Data`: A1 to A3 are 1, 2, 3, A4 is 0, A5 is #N/A, C5 #REF!, E1 a text; `Other`: A1 is #NUM!.
fn sure(formula: &str) -> Option<&'static str> {
    let mut g = SheetGrid::named("Data");
    for (r, n) in [(1, 1.0), (2, 2.0), (3, 3.0), (4, 0.0)] {
        g.set_number(r, 1, n);
    }
    g.set_error(5, 1, "#N/A");
    g.set_error(5, 3, "#REF!");
    g.set_text(1, 5, "x".into());
    g.set_formula(9, 9, formula.into(), None);
    let mut other = SheetGrid::named("Other");
    other.set_error(1, 1, "#NUM!");
    let mut grids = [g, other];
    evaluate_workbook(&mut grids);
    grids[0].sure_error(9, 9)
}

/// Every place that calls an error sure, and what a spreadsheet says there.
#[test]
fn sure_errors() {
    for (formula, error) in [
        // Anything over 0, an empty cell included.
        ("=1/0", "#DIV/0!"),
        ("=A1/A4", "#DIV/0!"),
        ("=A1/A8", "#DIV/0!"),
        ("=MOD(A1,A4)", "#DIV/0!"),
        // The mean of no numbers: empty cells, texts in a range.
        ("=AVERAGE(D1:D4)", "#DIV/0!"),
        ("=AVERAGE(E1:E3)", "#DIV/0!"),
        // The error a cell or the formula has.
        ("=#REF!", "#REF!"),
        ("=SUM(#REF!,A1)", "#REF!"),
        ("=A5", "#N/A"),
        ("=Other!A1", "#NUM!"),
        // Operators pass it on; the left one comes first.
        ("=-A5", "#N/A"),
        ("=A5%", "#N/A"),
        ("=A5^2", "#N/A"),
        ("=2*A5+1", "#N/A"),
        ("=A5&\"x\"", "#N/A"),
        ("=\"x\"&A5", "#N/A"),
        ("=(A5)=1", "#N/A"),
        ("=A5+1/0", "#N/A"),
        ("=1/0+A5", "#DIV/0!"),
        // So do these functions.
        ("=SUM(A1:A5)", "#N/A"),
        ("=SUM(Other!A1:A3)", "#NUM!"),
        ("=AVERAGE(A1:A5)", "#N/A"),
        ("=MIN(A1:A5)", "#N/A"),
        ("=MAX(A1:A5)", "#N/A"),
        ("=PRODUCT(A1:A5)", "#N/A"),
        ("=ABS(A5)", "#N/A"),
        ("=INT(A5)", "#N/A"),
        ("=SQRT(A5)", "#N/A"),
        ("=POWER(A5,2)", "#N/A"),
        ("=MOD(A5,2)", "#N/A"),
        ("=ROUND(A5,2)", "#N/A"),
        ("=ROUNDUP(A5,2)", "#N/A"),
        ("=ROUNDDOWN(A5,2)", "#N/A"),
        // IF: its test, or the branch that is taken.
        ("=IF(A5,1,2)", "#N/A"),
        ("=IF(A1=1,A5,2)", "#N/A"),
        ("=IF(A1=2,1,1/0)", "#DIV/0!"),
        // A lookup of an equal value that finds none.
        ("=VLOOKUP(9,A1:A3,1,0)", "#N/A"),
        ("=MATCH(9,A1:A3,0)", "#N/A"),
        // The error of the value it looks for.
        ("=VLOOKUP(A5,A1:A3,1,0)", "#N/A"),
        ("=MATCH(Other!A1,A1:A3)", "#NUM!"),
        ("=TEXT(A5,\"0\")", "#N/A"),
        // An error is not equal to a text.
        ("=1/(COUNTIF(A1:A5,\"<>x\")-5)", "#DIV/0!"),
    ] {
        assert_eq!(sure(formula).unwrap_or_default(), error, "{formula}");
    }
}

#[test]
fn errors_that_are_not_sure() {
    for formula in [
        "=IF(A1=2,A5,1)",
        "=IFERROR(A5,1)",
        "=IFERROR(A5,1/0)",
        "=IFNA(1/0,1)",
        "=ISNA(A5)",
        "=COUNT(A1:A5)",
        "=COUNT(1/0)",
        "=COUNTA(A5)",
        "=COUNTIF(A1:A5,1/0)",
        "=COUNTIF(A1:A5,\"<>x\")",
        "=SUMIF(A1:A5,\"#N/A\")",
        "=AND(A5,A1)",
        "=OR(A1,A5)",
        "=NOT(A5)",
        "=VLOOKUP(0,A1:A3,1)",
        "=XLOOKUP(A5,A1:A3,A1:A3)",
        "=VLOOKUP(1,A1:A3,A5,0)",
        "=MATCH(0,A1:A3)",
        "=INDEX(A1:A3,9)",
        "=AGGREGATE(9,6,A1:A5)",
        "=SUBTOTAL(9,A1:A5)",
        "=SUMPRODUCT(A1:A5)",
        "=SUM(A1:A5*1)",
        "=NOSUCH(A5)",
        "=LEN(A5)",
        // Which error comes first is not certain.
        "=SUM(A1:C5)",
        "=\"x\"+A5",
        "=SUM(\"x\",A5)",
        // Nearly 0.
        "=1/1E-13",
        "=MOD(1,1E-13)",
        "=IF(1E-10,1/0,2)",
        "=SQRT(-1)",
        "=AVERAGE(\"x\")",
        "=\"x\"/0",
        "=IF(1E-10=0,A5,2)",
        "=IF(A4=6.6E-34,1/0,2)",
        // A root that is a number in some spreadsheets, and an error in others.
        "=(-8)^(1/3)+A5",
        "=POWER(-8,1/3)+A5",
        // A sign that is not read behind the cell with the error.
        "=A5?",
        // The two ranges have no cell in common with the error.
        "=SUM(A1:A5 A2:A3)",
        // A circular reference.
        "=SUM(A1:I9)/0",
    ] {
        assert_eq!(sure(formula), None, "{formula}");
    }
}

/// `IFERROR` answers for an error a spreadsheet has, not for one that stands for something this crate
/// does not read: its fallback would be saved over a value.
#[test]
fn iferror_does_not_answer_for_a_gap() {
    let formulas = [
        // Gaps: a money amount, a date as text, a range for one value, nearly 0.
        ("IFERROR(\"$5\"*A1,0)", "n", "5"),
        ("IFERROR(\"1/2/2025\"+A1,0)", "n", "45660"),
        ("IFERROR(LEN(A1:A3),0)", "n", "1"),
        ("IFERROR(A1/1E-13,0)", "n", "10000000000000"),
        ("IFERROR(VLOOKUP(A1,5,1),0)", "n", "8"),
        // Errors a spreadsheet has as well: no match, a text that is no number, over 0.
        ("IFERROR(VLOOKUP(A1+90,A1:A3,1,0),0)", "n", "7"),
        ("IFERROR(\"12 pcs\"*A1,0)", "n", "7"),
        ("IFERROR(A1/A9,0)", "n", "7"),
    ];
    let input = book(&formulas);
    for out in edited(&input, &json!({ "ref": "H40", "value": 5 })) {
        let got = column(&out, 8);
        assert_eq!(
            got[..5],
            ["5", "45660", "1", "10000000000000", "8"],
            "{got:?}"
        );
        // The splice leaves formulas alone that do not depend on the edit.
        assert!(got[5..].iter().all(|v| v == "0" || v == "7"), "{got:?}");
    }
    // In a file that was never calculated all of them are.
    let mut p = Package::open(input).unwrap();
    let x = p.read_str("xl/workbook.xml").unwrap();
    p.write(
        "xl/workbook.xml",
        x.replace("191029", "124519").into_bytes(),
    );
    let ops =
        json!([{ "op": "set_cells", "sheet": "Data", "cells": [{ "ref": "H40", "value": 5 }] }]);
    let whole = &edit_xlsx_bytes(&p.save().unwrap(), &parse_ops(&ops).unwrap())
        .unwrap()
        .bytes;
    assert_eq!(column(whole, 8)[5..], ["0", "0", "0"]);
}

#[test]
fn a_gap_travels_through_cells_and_is_in_no_test() {
    use amba_office::evaluator::{evaluate_formula_result, Val};
    let mut g = SheetGrid::named("Data");
    g.set_text(1, 1, "1/2/2025".into());
    g.set_text(2, 1, "none".into());
    g.set_formula(1, 2, "=A1*2".into(), None);
    g.set_formula(2, 2, "=A2*2".into(), None);
    for (formula, value) in [
        ("=IFERROR(B1,1)", None),
        ("=IFERROR(SUM(B1,2),1)", None),
        ("=IFERROR(SUM(B1:B1),1)", None),
        ("=IFERROR(IFERROR(B1,2),1)", None),
        ("=ISERROR(B1)", None),
        ("=ISERR(B1)", None),
        ("=ISNA(B1)", None),
        ("=ISNUMBER(A1*2)", None),
        ("=IFERROR(B2,1)", Some(Val::Num(1.0))),
        ("=IFERROR(IFNA(B2,2),1)", Some(Val::Num(1.0))),
        ("=ISERROR(B2)", Some(Val::Bool(true))),
        ("=ISNA(B2)", Some(Val::Bool(false))),
        // The gap is in a branch that is not taken, or in a fallback that is not needed.
        ("=IFERROR(IF(TRUE,3,B1),1)", Some(Val::Num(3.0))),
        ("=IFERROR(3,B1)", Some(Val::Num(3.0))),
        ("=IFERROR(IFERROR(B2,1/0),4)", Some(Val::Num(4.0))),
    ] {
        assert_eq!(
            evaluate_formula_result(formula, &mut g).ok(),
            value,
            "{formula}"
        );
    }
    // The error itself is still named.
    assert_eq!(
        evaluate_formula_result("=B1+1", &mut g),
        Err(Some("#VALUE!"))
    );
}

/// The sheet of [`book`] with its cells A1 to A3 replaced by `cells`.
fn with_cells(formulas: &[(&str, &str, &str)], cells: [&str; 3]) -> Vec<u8> {
    let mut p = Package::open(book(formulas)).unwrap();
    let part = "xl/worksheets/sheet1.xml";
    let mut xml = p.read_str(part).unwrap();
    for (i, cell) in cells.iter().enumerate() {
        let r = i + 1;
        let old = format!(r#"<c r="A{r}"><v>{r}</v></c>"#);
        assert!(xml.contains(&old));
        xml = xml.replace(&old, cell);
    }
    p.write(part, xml.into_bytes());
    p.save().unwrap()
}

/// A picture in a cell is stored as an error with `vm`. What a formula makes of it is not known here.
#[test]
fn a_picture_in_a_cell_is_no_error() {
    let input = with_cells(
        &[
            ("SUM(A1:A3)", "n", "4"),
            ("IFERROR(A2,9)", "n", "8"),
            ("COUNT(A1:A3)", "n", "2"),
            ("A1+A3", "n", "4"),
        ],
        [
            r#"<c r="A1"><v>1</v></c>"#,
            r##"<c r="A2" t="e" vm="1"><v>#VALUE!</v></c>"##,
            r#"<c r="A3"><v>3</v></c>"#,
        ],
    );
    for out in edited(&input, &json!({ "ref": "A1", "value": 5 })) {
        assert_eq!(column(&out, 4), ["4", "8", "2", "8"]);
    }
}

/// Dates stored as text in ISO form (`t="d"`) are numbers for the formulas over them.
#[test]
fn dates_in_iso_form_are_calculated() {
    let formulas = [
        ("COUNT(A1:A3)", "n", "3"),
        ("MAX(A1:A3)", "n", "45660"),
        ("AVERAGE(A2:A3)+A1", "n", "0"),
    ];
    let input = with_cells(
        &formulas,
        [
            r#"<c r="A1"><v>1</v></c>"#,
            r#"<c r="A2" t="d"><v>2025-01-01</v></c>"#,
            r#"<c r="A3" t="d"><v>2025-01-03T00:00:00</v></c>"#,
        ],
    );
    for out in edited(&input, &json!({ "ref": "A1", "value": 5 })) {
        assert_eq!(column(&out, 3), ["3", "45660", "45664"]);
    }
    // A form that is not read: no value, and no division by zero.
    let input = with_cells(
        &[
            ("COUNT(A2:A3)+A1", "n", "3"),
            ("AVERAGE(A2:A3)+A1", "n", "7"),
            // For row 3, which `with_cells` fills.
            ("A1", "n", "1"),
        ],
        [
            r#"<c r="A1"><v>1</v></c>"#,
            r#"<c r="A2" t="d"><v>2025-W01</v></c>"#,
            r#"<c r="A3" t="d"><v>2025-W02</v></c>"#,
        ],
    );
    for out in edited(&input, &json!({ "ref": "A1", "value": 5 })) {
        assert_eq!(column(&out, 2), ["3", "7"]);
    }
}

/// An error in the last row of a column belongs to the column in both ways an edit is saved.
#[test]
fn an_error_in_the_last_row_belongs_to_the_whole_column() {
    let mut p = Package::open(book(&[("SUM(A:A)", "n", "3")])).unwrap();
    let part = "xl/worksheets/sheet1.xml";
    let xml = p.read_str(part).unwrap();
    let last = r##"<row r="7"><c r="A7" t="e"><v>#N/A</v></c></row></sheetData>"##;
    p.write(part, xml.replace("</sheetData>", last).into_bytes());
    let input = p.save().unwrap();
    for out in edited(&input, &json!({ "ref": "A1", "value": 5 })) {
        assert_eq!(column(&out, 1), ["!#N/A"]);
    }
}

/// The elements an array spills: why one is an error is not known.
#[test]
fn a_spilled_error_is_not_sure() {
    let mut g = SheetGrid::named("Data");
    g.set_number(1, 1, 1.0);
    g.set_text(2, 1, "1/2/2025".into());
    g.set_number(3, 1, 3.0);
    g.set_formula(1, 4, "=A1:A3*2".into(), None);
    g.set_formula(1, 6, "=D2+1".into(), None);
    g.set_formula(2, 6, "=SUM(D1:D3)".into(), None);
    g.set_formula(3, 6, "=IFERROR(D2,0)".into(), None);
    let mut grids = [g];
    evaluate_workbook(&mut grids);
    for r in 1..=3 {
        assert_eq!(grids[0].sure_error(r, 6), None, "F{r}");
        assert_eq!(grids[0].formula_value(r, 6), None, "F{r}");
    }
}

/// With a circular reference in any sheet no error is sure.
#[test]
fn a_circular_reference_in_another_sheet_leaves_the_saved_value() {
    // `Other` does not depend on the edit and is not calculated again: its saved 6 and the 2 make 8.
    assert_eq!(beside_a_circle(true, "=Other!B1+A1", "=B1+1"), ["8"]);
    // Here all is calculated, and 1/0 in it is a sure error but for the circle of its A1 and B1.
    assert_eq!(beside_a_circle(false, "=Other!C1+A1", "=B1+Data!A1"), ["7"]);
    assert_eq!(
        beside_a_circle(false, "=Other!C1+A1", "=Data!A1"),
        ["!#DIV/0!"]
    );
}

/// `Data!B1`, a `formula` saved with 7, after 2 is written into `Data!A1`. In `Other`, A1 is `first`, B1
/// reads it, C1 is 1/0, each saved with 6. `calculated`: the file says that these are the values.
fn beside_a_circle(calculated: bool, formula: &str, first: &str) -> Vec<String> {
    use rust_xlsxwriter::Formula;
    let mut wb = rust_xlsxwriter::Workbook::new();
    let s = wb.add_worksheet().set_name("Data").unwrap();
    s.write_number(0, 0, 1.0).unwrap();
    s.write_formula(0, 1, Formula::new(formula).set_result("7"))
        .unwrap();
    let s = wb.add_worksheet().set_name("Other").unwrap();
    for (c, f) in [first, "=IF(A1>0,1/0,2)", "=1/0"].iter().enumerate() {
        s.write_formula(0, c as u16, Formula::new(*f).set_result("6"))
            .unwrap();
    }
    let mut p = Package::open(wb.save_to_buffer().unwrap()).unwrap();
    let x = p.read_str("xl/workbook.xml").unwrap();
    let id = if calculated { "191029" } else { "124519" };
    p.write("xl/workbook.xml", x.replace("124519", id).into_bytes());
    let input = p.save().unwrap();
    let cell = json!({ "ref": "A1", "value": 2 });
    let ops = json!([{ "op": "set_cells", "sheet": "Data", "cells": [cell] }]);
    let out = edit_xlsx_bytes(&input, &parse_ops(&ops).unwrap()).unwrap();
    column(&out.bytes, 1)
}

/// `IFERROR` answers for a division by zero among the elements of an array, the first or another, and not
/// for a text that may be a number.
#[test]
fn iferror_over_the_elements_of_an_array() {
    use amba_office::evaluator::Val;
    let mut g = SheetGrid::named("Data");
    for (r, (a, b)) in [(1.0, 0.0), (2.0, 0.0), (3.0, 1.0)].iter().enumerate() {
        g.set_number(r + 1, 1, *a);
        g.set_number(r + 1, 2, *b);
        g.set_text(r + 1, 3, ["$5", "1/2/2025", "x"][r].into());
    }
    g.set_formula(1, 5, "=A1:A3/B1:B3".into(), None);
    g.set_formula(1, 6, "=C1:C3+1".into(), None);
    let formulas = [
        ("=IFERROR(E1,0)", Some(0.0)),
        ("=IFERROR(E2,0)", Some(0.0)),
        ("=IFERROR(E3,0)", Some(3.0)),
        ("=IFERROR(F2,0)", None),
        ("=IFERROR(SUM(A1:A3/B1:B3),0)", Some(0.0)),
        ("=IFERROR(SUM(C2:C3+1),0)", None),
    ];
    for (r, (f, _)) in formulas.iter().enumerate() {
        g.set_formula(r + 1, 8, f.to_string(), None);
    }
    // Here the first element is the date as text.
    g.set_formula(1, 7, "=C2:C3+1".into(), None);
    g.set_formula(9, 8, "=IFERROR(G1,0)".into(), None);
    let mut grids = [g];
    evaluate_workbook(&mut grids);
    for (r, (f, want)) in formulas.iter().enumerate() {
        assert_eq!(grids[0].formula_value(r + 1, 8), want.map(Val::Num), "{f}");
    }
    assert_eq!(grids[0].formula_value(9, 8), None);
    assert_eq!(grids[0].sure_error(1, 5), None);
}
