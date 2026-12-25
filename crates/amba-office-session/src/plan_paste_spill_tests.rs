//! A whole spilled range cut and pasted through the planner, as an app does it: the saved file
//! has the spill at the new place, and one undo gives the old file back byte for byte.

use super::*;
use crate::test_store::{refusal, Desk};
use crate::{Actor, OpsOptions, Precondition, WriteMeta};
use amba_office::xlsx::ops::parse_ops;
use amba_office::xlsx::view::CellValue;
use serde_json::json;

/// `=SEQUENCE(5)` in C1 fills C1:C5. `=SUM(C1:C5)` in A1, `=SUM(C1#)` in A2. T is empty.
fn book() -> Vec<u8> {
    let mut wb = rust_xlsxwriter::Workbook::new();
    wb.add_worksheet().set_name("S").unwrap();
    wb.add_worksheet().set_name("T").unwrap();
    let d = Desk::new("a.xlsx", wb.save_to_buffer().unwrap());
    let cells = [
        ("C1", "=SEQUENCE(5)"),
        ("A1", "=SUM(C1:C5)"),
        ("A2", "=SUM(C1#)"),
    ];
    for (at, formula) in cells {
        let ops = json!([{ "op": "set_cells", "sheet": "S", "cells": [{ "ref": at, "formula": formula }] }]);
        let meta = WriteMeta::new(&Actor::Owner, "grid");
        let ops = parse_ops(&ops).unwrap();
        d.session
            .apply_ops(
                &d.target,
                &ops,
                &Precondition::Any,
                OpsOptions::default(),
                &meta,
            )
            .unwrap();
    }
    d.bytes()
}

/// The rows from `first` to `last` of column C, cut.
fn from(first: u32, last: u32) -> CutSource {
    CutSource {
        sheet: "S".into(),
        first_row: first,
        first_col: 2,
        last_row: last,
        last_col: 2,
    }
}

/// What a grid sends for a cut of `n` cells: the formula and the shown values.
fn sent(first: u32, n: u32, row: u32, col: u32) -> Vec<PasteCell> {
    let cell = |i: u32| PasteCell {
        row: row + i,
        col,
        value: match first + i {
            0 => "=SEQUENCE(5)".into(),
            r => (r + 1).to_string(),
        },
        raw: None,
        style: None,
        style_from: Some(format!("S!C{}", first + i + 1)),
        from: None,
        numbers: None,
    };
    (0..n).map(cell).collect()
}

fn numbers(wb: &ViewWorkbook, sheet: &str, row: u32, col: u32, n: u32) -> Vec<Option<f64>> {
    let s = wb.sheet(sheet).unwrap();
    let number = |r| match s.cell(r, col).map(|c| c.value) {
        Some(CellValue::Number(n)) => Some(n),
        None | Some(CellValue::Empty) => None,
        other => panic!("row {r}: {other:?}"),
    };
    (row..row + n).map(number).collect()
}

const FIVE: [Option<f64>; 5] = [Some(1.0), Some(2.0), Some(3.0), Some(4.0), Some(5.0)];

#[test]
fn a_whole_spill_is_moved_saved_and_undone() {
    for (sheet, row, col) in [("S", 0, 6), ("T", 3, 1), ("S", 2, 2), ("S", 1, 2)] {
        let d = Desk::new("a.xlsx", book());
        let (cells, cut) = (sent(0, 5, row, col), from(0, 4));
        let p = Paste::new(sheet, &cells, Locale::EnUs).with_cut(Some(&cut));
        let ops = plan_paste(&d.view(), &p).unwrap().ops;
        // Saves, checks the package, opens it again, and undoes byte for byte.
        let saved = d.apply_and_undo(&ops);
        let at = format!("{sheet}!R{row}C{col}");
        assert_eq!(numbers(&saved, sheet, row, col, 5), FIVE, "{at}");
        let spills = saved.spill_ranges(sheet).unwrap();
        assert_eq!(spills.len(), 1, "{at}");
        let s = &spills[0];
        assert_eq!(
            (s.first_row, s.first_col, s.last_row, s.last_col),
            (row, col, row + 4, col)
        );
        assert_eq!(numbers(&saved, "S", 0, 0, 2), [Some(15.0); 2], "{at}");
        let left = if (sheet, col) == ("S", 2) { row } else { 5 };
        assert!(
            numbers(&saved, "S", 0, 2, left).iter().all(Option::is_none),
            "{at}"
        );
    }
}

#[test]
fn a_part_of_a_spill_is_not_moved() {
    for (first, last) in [(0, 0), (0, 2), (1, 4), (2, 3)] {
        let d = Desk::new("a.xlsx", book());
        let (cells, cut) = (sent(first, last - first + 1, 0, 6), from(first, last));
        let p = Paste::new("S", &cells, Locale::EnUs).with_cut(Some(&cut));
        let ops = plan_paste(&d.view(), &p).unwrap().ops;
        let base = Precondition::Version(d.version());
        let meta = WriteMeta::new(&Actor::Owner, "grid");
        let refused = d
            .session
            .apply_ops(&d.target, &ops, &base, OpsOptions::default(), &meta);
        assert!(refusal(refused).1.contains("cut refused [array]"));
        d.assert_untouched();
    }
}
