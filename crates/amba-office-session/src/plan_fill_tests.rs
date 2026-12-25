//! Fills as operations, and the codes and texts of their refusals, which apps show and choose
//! messages by.

use amba_office::xlsx::test_support::small_book;

use super::*;
use crate::test_store::{refusal, Desk};

fn area(first_row: u32, last_row: u32, first_col: u32, last_col: u32) -> CellArea {
    CellArea {
        first_row,
        first_col,
        last_row,
        last_col,
    }
}

fn cell(value: Value) -> RawCell {
    RawCell::new(0, 0, value)
}

/// `Data`: A2:A5 `Item 1`…, B2:B5 10…40, C2:C5 2.5 with a format, D2:D5 `=B*C`.
#[test]
fn a_fill_is_one_write_and_undone_in_one_step() {
    let d = Desk::new("a.xlsx", small_book());
    let wb = d.view();
    let plan = plan_fill(&wb, "Data", area(3, 4, 0, 3), area(3, 12, 0, 3), false).unwrap();
    assert_eq!((plan.before.len(), plan.after.len()), (32, 32));
    let saved = d.apply_and_undo(&plan.ops);
    let s = saved.sheet("Data").unwrap();
    let at = |row, col| raw_of(&s, row, col);
    assert_eq!(at(12, 0).value, json!("Item 12"));
    assert_eq!(at(12, 1).value, json!(120.0));
    assert_eq!(at(12, 3).formula.as_deref(), Some("B13*C13"));
    assert_eq!(at(12, 3).style, at(4, 3).style);
}

/// The cells from before, written back, give the cells their contents and formats again.
#[test]
fn the_cells_of_a_plan_can_be_put_back() {
    let bytes = small_book();
    let wb = ViewWorkbook::from_bytes(bytes.clone()).unwrap();
    let plan = plan_fill(&wb, "Data", area(4, 4, 1, 1), area(4, 4, 1, 3), true).unwrap();
    let filled = amba_office::edit::edit_xlsx_bytes(&bytes, &plan.ops).unwrap();
    let wb = ViewWorkbook::from_bytes(filled.bytes.clone()).unwrap();
    assert_eq!(raw_of(&wb.sheet("Data").unwrap(), 4, 3).value, json!(42.0));
    let back = plan_put(&wb, "Data", &plan.before).unwrap();
    let back = amba_office::edit::edit_xlsx_bytes(&filled.bytes, &back).unwrap();
    let wb = ViewWorkbook::from_bytes(back.bytes).unwrap();
    let s = wb.sheet("Data").unwrap();
    for c in &plan.before {
        let now = raw_of(&s, c.row, c.col);
        assert_eq!((&now.formula, now.style), (&c.formula, c.style));
        assert!(c.formula.is_some() || now.value == c.value);
    }
}

#[test]
fn a_preview_shows_the_far_end_and_the_mode() {
    let wb = ViewWorkbook::from_bytes(small_book()).unwrap();
    let show = |s, t, toggle| {
        let p = preview_fill(&wb, "Data", s, t, toggle, Locale::EnUs).unwrap();
        (p.text, p.mode)
    };
    let (two, down) = (area(1, 2, 1, 1), area(1, 4, 1, 1));
    assert_eq!(
        show(two, down, false),
        (Some("40".into()), Some(FillMode::Series))
    );
    assert_eq!(
        show(two, down, true),
        (Some("20".into()), Some(FillMode::Copy))
    );
    let formula = show(area(1, 1, 3, 3), area(1, 3, 3, 3), false);
    assert_eq!(formula, (Some("=B4*C4".into()), None));
}

#[test]
fn refusals_have_their_code_and_text() {
    let wb = ViewWorkbook::from_bytes(small_book()).unwrap();
    let one = area(0, 0, 0, 0);
    for (sheet, source, target, want) in [
        (
            "None",
            one,
            area(0, 1, 0, 0),
            ("no_sheet", "no sheet named None"),
        ),
        (
            "Data",
            area(2, 1, 0, 0),
            area(2, 5, 0, 0),
            ("fill_range", "empty fill range"),
        ),
        (
            "Data",
            one,
            area(0, 2, 0, 2),
            (
                "fill_range",
                "the fill range must extend the source in one direction",
            ),
        ),
        (
            "Data",
            one,
            area(0, 50_001, 0, 0),
            ("fill_range", "fill at most 50000 cells at once"),
        ),
    ] {
        let want = (want.0.to_string(), want.1.to_string());
        assert_eq!(refusal(plan_fill(&wb, sheet, source, target, false)), want);
        assert_eq!(
            refusal(preview_fill(
                &wb,
                sheet,
                source,
                target,
                false,
                Locale::EnUs
            )),
            want
        );
    }
    let put = |sheet, cells: &[RawCell]| refusal(plan_put(&wb, sheet, cells));
    for (got, want) in [
        (put("Data", &[]), ("no_cells", "no cell to write")),
        (
            put("Data", &vec![cell(json!(1)); MAX_PUT_CELLS + 1]),
            ("too_many_cells", "at most 60000 cells per write"),
        ),
        (
            put("Data", &[cell(json!([1]))]),
            (
                "cell_value",
                "a cell value is null, a number, a text or a bool",
            ),
        ),
        (
            put("None", &[cell(json!(1))]),
            ("no_sheet", "no sheet named None"),
        ),
    ] {
        assert_eq!((got.0.as_str(), got.1.as_str()), want);
    }
}

/// `=$A$1:$A$9*2` in C2 is stored plain, `=SUM($A$1:$A$9*2)` in D2 as an array, and C5 is a plain total
/// whose value is not certain. A fill keeps the form of its source, and what is put back is as it was.
#[test]
fn a_fill_and_its_undo_keep_the_form_of_a_formula() {
    let bytes = crate::test_store::formulas_book();
    let wb = ViewWorkbook::from_bytes(bytes.clone()).unwrap();
    let plan = plan_fill(&wb, "S", area(1, 1, 2, 3), area(1, 5, 2, 3), false).unwrap();
    assert_eq!(plan.after.len(), 8);
    assert!(plan.after.iter().all(|c| c.plain == (c.col == 2)));
    let filled = amba_office::edit::edit_xlsx_bytes(&bytes, &plan.ops).unwrap();
    let wb = ViewWorkbook::from_bytes(filled.bytes.clone()).unwrap();
    let s = wb.sheet("S").unwrap();
    for row in 2..6 {
        assert_eq!(raw_of(&s, row, 2).value, json!(f64::from(row + 1) * 2.0));
        assert_eq!(raw_of(&s, row, 3).value, json!(90.0));
        assert!(!s.holds_array(row, 2) && s.holds_array(row, 3), "{row}");
    }
    // The cells go over the wire and back.
    let before: Vec<RawCell> =
        serde_json::from_value(serde_json::to_value(&plan.before).unwrap()).unwrap();
    assert_eq!(before, plan.before);
    let back = plan_put(&wb, "S", &before).unwrap();
    let back = amba_office::edit::edit_xlsx_bytes(&filled.bytes, &back).unwrap();
    let wb = ViewWorkbook::from_bytes(back.bytes).unwrap();
    let s = wb.sheet("S").unwrap();
    assert_eq!(
        raw_of(&s, 4, 2).formula.as_deref(),
        Some("SUM($A$1:$A$9*$A$1:$A$9)")
    );
    assert_eq!(raw_of(&s, 4, 2).value, json!(285.0), "the saved value");
    assert!(s.is_outdated(4, 2) && !s.holds_array(4, 2));
}

/// A copy of a formula whose value is not certain has none: it says so and is no blank cell. What it
/// shows is no value to put back.
#[test]
fn a_filled_formula_without_a_value_says_so() {
    let bytes = crate::test_store::formulas_book();
    let wb = ViewWorkbook::from_bytes(bytes.clone()).unwrap();
    let plan = plan_fill(&wb, "S", area(4, 4, 2, 2), area(4, 5, 2, 2), false).unwrap();
    let filled = amba_office::edit::edit_xlsx_bytes(&bytes, &plan.ops).unwrap();
    let wb = ViewWorkbook::from_bytes(filled.bytes.clone()).unwrap();
    let s = wb.sheet("S").unwrap();
    let copy = s.cell(5, 2).unwrap();
    assert_eq!(copy.formula.as_deref(), Some("SUM($A$1:$A$9*$A$1:$A$9)"));
    assert_eq!(copy.value, CellValue::Error(NOT_COMPUTED));
    let why = s.computed_cell(5, 2).and_then(|c| c.note.as_ref());
    assert!(why.is_some(), "the reason that its tip gives");
    let raw = raw_of(&s, 5, 2);
    assert_eq!(
        (&raw.value, raw.error, raw.plain),
        (&Value::Null, false, true)
    );
    let put = plan_put(&wb, "S", &[raw]).unwrap();
    let put = amba_office::edit::edit_xlsx_bytes(&filled.bytes, &put).unwrap();
    let wb = ViewWorkbook::from_bytes(put.bytes).unwrap();
    let s = wb.sheet("S").unwrap();
    assert_eq!(s.cell(5, 2).unwrap().value, CellValue::Error(NOT_COMPUTED));
}

/// An error typed as a constant is filled and put back as one, a text that reads like it as a text.
#[test]
fn an_error_constant_is_filled_and_put_back_as_an_error() {
    let ops = json!([{ "op": "set_cells", "sheet": "S", "cells": [
        { "ref": "F1", "value": "#N/A", "error": true }, { "ref": "G1", "value": "#N/A" } ] }]);
    let ops = parse_ops(&ops).unwrap();
    let bytes = crate::test_store::formulas_book();
    let bytes = amba_office::edit::edit_xlsx_bytes(&bytes, &ops)
        .unwrap()
        .bytes;
    let wb = ViewWorkbook::from_bytes(bytes.clone()).unwrap();
    let plan = plan_fill(&wb, "S", area(0, 0, 5, 6), area(0, 2, 5, 6), false).unwrap();
    assert_eq!(plan.after.len(), 4);
    let s = wb.sheet("S").unwrap();
    let first = [raw_of(&s, 0, 5), raw_of(&s, 0, 6)];
    let wire = serde_json::to_value(&first).unwrap();
    assert_eq!(serde_json::from_value::<Vec<RawCell>>(wire).unwrap(), first);
    for ops in [plan.ops, plan_put(&wb, "S", &first).unwrap()] {
        let out = amba_office::edit::edit_xlsx_bytes(&bytes, &ops)
            .unwrap()
            .bytes;
        let wb = ViewWorkbook::from_bytes(out).unwrap();
        let s = wb.sheet("S").unwrap();
        for row in 0..3 {
            let Some(error) = s.cell(row, 5) else {
                continue;
            };
            assert_eq!(error.value, CellValue::Error("#N/A"), "row {row}");
            assert_eq!(s.cell(row, 6).unwrap().value, CellValue::Text("#N/A"));
        }
    }
}
