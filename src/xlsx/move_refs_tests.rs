//! Cut and paste re-points references (F-x-cut-refs): each test runs the batch the owner's
//! paste sends for a cut (`move_references`, the moved cells, the emptied source) through
//! the engine and the verification gate.

use rust_xlsxwriter::{
    ConditionalFormatFormula, DataValidation, DocProperties, ExcelDateTime, Format, Formula,
    Workbook as Writer,
};
use serde_json::{json, Value};

use super::super::test_support::*;
use crate::verifier::refs;

/// The cached value of a formula cell (the model leaves cached values out) on the first (S,
/// Sheet1) or second (T, Sheet2) sheet.
fn cached(bytes: &[u8], sheet: &str, at: &str) -> String {
    let n = if matches!(sheet, "S" | "Sheet1") {
        1
    } else {
        2
    };
    let xml = part_text(bytes, &format!("xl/worksheets/sheet{n}.xml"));
    let c = &xml[xml
        .find(&format!("<c r=\"{at}\""))
        .unwrap_or_else(|| panic!("no {at}"))..];
    let c = &c[..c.find("</c>").unwrap_or(c.len())];
    c.split_once("<v>")
        .and_then(|(_, v)| v.split_once("</v>"))
        .map(|(v, _)| v.to_string())
        .unwrap_or_default()
}

/// S: A1=1, A2=2 and formulas on them (absolute, mixed, whole and partial ranges), a cell
/// that reads the destination E5; T reads S across sheets; a name, a validation list and two
/// conditional formats (one absolute, one relative) on S.
fn book() -> Vec<u8> {
    let mut wb = Writer::new();
    let created = ExcelDateTime::from_ymd(2026, 1, 1).unwrap();
    wb.set_properties(&DocProperties::new().set_creation_datetime(&created));
    let s = wb.add_worksheet().set_name("S").unwrap();
    s.write_number(0, 0, 1.0).unwrap();
    s.write_number(1, 0, 2.0).unwrap();
    s.write_formula(0, 1, "=$A$1+A$2+$A2").unwrap();
    s.write_formula(0, 2, "=SUM(A1:A2)").unwrap();
    s.write_formula(1, 2, "=SUM(A1:A3)").unwrap();
    s.write_formula(0, 5, "=E5").unwrap();
    s.write_number(4, 4, 7.0).unwrap();
    s.add_data_validation(
        0,
        3,
        0,
        3,
        &DataValidation::new().allow_list_formula(Formula::new("=$A$1:$A$2")),
    )
    .unwrap();
    s.add_conditional_format(
        0,
        6,
        2,
        6,
        &ConditionalFormatFormula::new()
            .set_rule("=$A$1>0")
            .set_format(Format::new().set_bold()),
    )
    .unwrap();
    s.add_conditional_format(
        0,
        7,
        2,
        7,
        &ConditionalFormatFormula::new()
            .set_rule("=A1>0")
            .set_format(Format::new().set_bold()),
    )
    .unwrap();
    let t = wb.add_worksheet().set_name("T").unwrap();
    t.write_formula(0, 0, "=S!A1+S!$A$2").unwrap();
    t.write_formula(1, 0, "=SUM(S!A1:A2)*10").unwrap();
    wb.define_name("First", "=S!$A$1").unwrap();
    wb.save_to_buffer().unwrap()
}

/// The ops of a cut of `range` on `sheet` pasted at `to` on `to_sheet`: `cells` are the moved
/// cells as (A1 at the destination, value or `=formula` as it read at the source).
fn cut(sheet: &str, range: &str, to_sheet: &str, to: &str, cells: &[(&str, &str)]) -> Value {
    let edit = super::move_edit(sheet, range, to_sheet, to).unwrap();
    let specs: Vec<Value> = cells
        .iter()
        .map(|(at, v)| match v.strip_prefix('=') {
            Some(f) => json!({ "ref": at, "formula": refs::move_formula(f, &edit, sheet, to_sheet) }),
            None => json!({ "ref": at, "value": v.parse::<f64>().map(Value::from).unwrap_or(Value::from(*v)) }),
        })
        .collect();
    json!([
        { "op": "move_references", "sheet": sheet, "range": range, "to_sheet": to_sheet, "to": to },
        { "op": "set_cells", "sheet": to_sheet, "cells": specs },
        { "op": "clear_cells", "sheet": sheet, "range": range },
    ])
}

#[test]
fn references_follow_the_moved_cells() {
    let (out, _) = run(
        &book(),
        cut("S", "A1:A2", "S", "E5", &[("E5", "1"), ("E6", "2")]),
    );
    let m = model(&out.bytes);
    assert_eq!(formula(&m, "S", "B1"), "$E$5+E$6+$E6");
    assert_eq!(formula(&m, "S", "C1"), "SUM(E5:E6)");
    assert_eq!(
        formula(&m, "S", "C2"),
        "SUM(A1:A3)",
        "a partial overlap stays"
    );
    assert_eq!(formula(&m, "S", "F1"), "#REF!", "E5 was pasted over");
    assert_eq!(formula(&m, "T", "A1"), "S!E5+S!$E$6");
    assert_eq!(formula(&m, "T", "A2"), "SUM(S!E5:E6)*10");
    assert_eq!(m.defined_names["First"], "S!$E$5");
    assert_eq!(cached(&out.bytes, "S", "B1"), "5");
    assert_eq!(cached(&out.bytes, "T", "A2"), "30");
    let s = m.sheet("S").unwrap();
    assert!(
        s.validations.iter().any(|v| v.contains("$E$5:$E$6")),
        "{:?}",
        s.validations
    );
    assert!(
        s.cond_formats.iter().any(|c| c.contains("$E$5>0")),
        "{:?}",
        s.cond_formats
    );
    assert!(
        s.cond_formats.iter().any(|c| c.contains("A1>0")),
        "relative CF stays: {:?}",
        s.cond_formats
    );
}

#[test]
fn moved_formulas_keep_pointing_at_the_same_cells() {
    // Cut B1:C1 (formulas) to S!B10: their references outside the block stay put.
    let (out, _) = run(
        &book(),
        cut(
            "S",
            "B1:C1",
            "S",
            "B10",
            &[("B10", "=$A$1+A$2+$A2"), ("C10", "=SUM(A1:A2)")],
        ),
    );
    let m = model(&out.bytes);
    assert_eq!(formula(&m, "S", "B10"), "$A$1+A$2+$A2");
    assert_eq!(formula(&m, "S", "C10"), "SUM(A1:A2)");
    assert_eq!(cached(&out.bytes, "S", "B10"), "5");
    assert!(cell(&m, "S", "B1").is_none_or(|c| c.formula.is_none()));
}

#[test]
fn a_move_to_another_sheet_qualifies_references() {
    let (out, _) = run(
        &book(),
        cut(
            "S",
            "A1:B2",
            "T",
            "D4",
            &[("D4", "1"), ("E4", "=$A$1+A$2+$A2"), ("D5", "2")],
        ),
    );
    let m = model(&out.bytes);
    assert_eq!(
        formula(&m, "T", "E4"),
        "$D$4+D$5+$D5",
        "the block moved with it"
    );
    assert_eq!(
        formula(&m, "T", "A1"),
        "T!D4+T!$D$5",
        "qualified like Excel"
    );
    assert_eq!(formula(&m, "S", "C1"), "SUM(T!D4:D5)");
    assert_eq!(m.defined_names["First"], "T!$D$4");
    assert_eq!(cached(&out.bytes, "S", "C1"), "3");
}

#[test]
fn a_partly_moved_block_keeps_references_outside_it() {
    let (out, _) = run(&book(), cut("S", "A1", "S", "A20", &[("A20", "1")]));
    let m = model(&out.bytes);
    assert_eq!(formula(&m, "S", "B1"), "$A$20+A$2+$A2");
    assert_eq!(
        formula(&m, "S", "C1"),
        "SUM(A1:A2)",
        "A1:A2 only partly moved"
    );
    assert_eq!(formula(&m, "T", "A1"), "S!A20+S!$A$2");
    assert_eq!(cached(&out.bytes, "S", "B1"), "5");
}

#[test]
fn charts_and_cross_sheet_validations_follow() {
    // tabs_book: Sheet2 reads Sheet1!A1:A3 in cells, a validation, a CF and a chart; `Total` names it.
    let input = tabs_book();
    let (out, _) = run(
        &input,
        cut(
            "Sheet1",
            "A1:A3",
            "Sheet1",
            "F2",
            &[("F2", "10"), ("F3", "20"), ("F4", "30")],
        ),
    );
    let m = model(&out.bytes);
    assert_eq!(formula(&m, "Sheet2", "A1"), "Sheet1!F2*2");
    assert_eq!(formula(&m, "Sheet2", "A2"), "SUM(Sheet1!F2:F4)");
    assert_eq!(m.defined_names["Total"], "Sheet1!$F$2:$F$4");
    let s2 = m.sheet("Sheet2").unwrap();
    assert_eq!(s2.charts[0].series[0].2, "Sheet1!$F$2:$F$4");
    assert!(
        s2.validations
            .iter()
            .any(|v| v.contains("Sheet1!$F$2:$F$4")),
        "{:?}",
        s2.validations
    );
    assert!(
        s2.cond_formats.iter().any(|c| c.contains("Sheet1!$F$2>0")),
        "{:?}",
        s2.cond_formats
    );
    assert_eq!(cached(&out.bytes, "Sheet2", "A2"), "60");
}

#[test]
fn a_move_off_the_sheet_is_refused() {
    let err = try_run(&book(), json!([{ "op": "move_references", "sheet": "S", "range": "A1:A3", "to_sheet": "S", "to": "A1048575" }]))
        .err()
        .unwrap();
    assert!(err.contains("past the end"), "{err}");
}
