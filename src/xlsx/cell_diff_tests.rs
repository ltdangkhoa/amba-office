//! `cell_diff` on workbooks edited through the engine.

use serde_json::json;

use super::*;
use crate::xlsx::test_support::{as_saved, run, small_book};

fn change<'a>(d: &'a CellDiff, sheet: &str, row: u32, col: u32) -> Option<&'a CellChange> {
    d.cells
        .iter()
        .find(|c| c.sheet == sheet && c.row == row && c.col == col)
}

#[test]
fn identical_files_have_no_changes() {
    let b = small_book();
    assert_eq!(cell_diff(&b, &b).unwrap(), CellDiff::default());
}

#[test]
fn a_value_change_reports_old_and_new() {
    let pre = small_book();
    let (edited, _) = run(
        &pre,
        json!([{ "op": "set_cells", "sheet": "Data", "cells": [{ "ref": "B2", "value": 99 }] }]),
    );
    let d = cell_diff(&pre, &edited.bytes).unwrap();
    let c = change(&d, "Data", 1, 1).expect("B2 changed");
    assert_eq!(c.old.value, SnapValue::Number(10.0));
    assert_eq!(c.new.value, SnapValue::Number(99.0));
    // The dependent formula cell D2 recalculated: its cached value changed too.
    assert!(change(&d, "Data", 1, 3).is_some());
    assert!(!d.truncated && d.sheets.is_empty());
}

#[test]
fn a_formula_change_is_reported_with_the_formula() {
    let pre = small_book();
    let (edited, _) = run(
        &pre,
        json!([{ "op": "set_cells", "sheet": "Data", "cells": [{ "ref": "D2", "formula": "B2+1" }] }]),
    );
    let d = cell_diff(&pre, &edited.bytes).unwrap();
    let c = change(&d, "Data", 1, 3).unwrap();
    assert_eq!(c.old.formula.as_deref(), Some("B2*C2"));
    assert_eq!(c.new.formula.as_deref(), Some("B2+1"));
}

#[test]
fn a_style_only_change_is_reported_and_an_identical_style_is_not() {
    // The fixture's formulas carry no cached values: one edit recalculates them first.
    let (base, _) = run(
        &small_book(),
        json!([{ "op": "set_cells", "sheet": "Data", "cells": [{ "ref": "F1", "value": 1 }] }]),
    );
    let pre = base.bytes;
    let (edited, _) = run(
        &pre,
        json!([{ "op": "set_format", "sheet": "Data", "range": "A2", "style": { "bold": true } }]),
    );
    let d = cell_diff(&pre, &edited.bytes).unwrap();
    assert_eq!(d.cells.len(), 1);
    let c = &d.cells[0];
    assert_eq!((c.row, c.col), (1, 0));
    assert_eq!(c.old.value, c.new.value);
    assert_ne!(c.old.style, c.new.style);
    // Bold on a cell that is already bold changes nothing resolved.
    let (again, _) = run(
        &edited.bytes,
        json!([{ "op": "set_format", "sheet": "Data", "range": "A2", "style": { "bold": true } }]),
    );
    assert!(cell_diff(&edited.bytes, &again.bytes)
        .unwrap()
        .cells
        .is_empty());
}

#[test]
fn a_new_cell_has_an_empty_old_side() {
    let pre = small_book();
    let (edited, _) = run(
        &pre,
        json!([{ "op": "set_cells", "sheet": "Data", "cells": [{ "ref": "F10", "value": "hi" }] }]),
    );
    let d = cell_diff(&pre, &edited.bytes).unwrap();
    let c = change(&d, "Data", 9, 5).unwrap();
    assert_eq!(
        c.old,
        CellSnap {
            value: SnapValue::Empty,
            formula: None,
            style: 0
        }
    );
    assert_eq!(c.new.value, SnapValue::Text("hi".into()));
}

#[test]
fn sheets_added_and_renamed_are_sheet_level_changes() {
    let pre = as_saved(small_book());
    let (added, _) = run(&pre, json!([{ "op": "add_sheet", "name": "Extra" }]));
    let d = cell_diff(&pre, &added.bytes).unwrap();
    assert_eq!(
        d.sheets,
        vec![SheetChange::Added {
            sheet: "Extra".into()
        }]
    );
    assert!(d.cells.is_empty());

    let (renamed, _) = run(
        &pre,
        json!([{ "op": "rename_sheet", "from": "Data", "to": "Numbers" }]),
    );
    let d = cell_diff(&pre, &renamed.bytes).unwrap();
    assert!(
        d.sheets.contains(&SheetChange::Renamed {
            from: "Data".into(),
            to: "Numbers".into()
        }),
        "{:?}",
        d.sheets
    );
    assert!(!d
        .sheets
        .iter()
        .any(|s| matches!(s, SheetChange::Added { .. } | SheetChange::Removed { .. })));
    // The renamed sheet's own cells are compared under the new name, so they are not all
    // reported as changed.
    assert!(change(&d, "Numbers", 1, 1).is_none());

    let d = cell_diff(&added.bytes, &pre).unwrap();
    assert_eq!(
        d.sheets,
        vec![SheetChange::Removed {
            sheet: "Extra".into()
        }]
    );
}

#[test]
fn the_walk_stops_at_the_cap() {
    let pre = small_book();
    let rows: Vec<Vec<i64>> = (0..(MAX_CHANGES as i64 / 100 + 2))
        .map(|r| (0..100).map(|c| r * 1000 + c + 7).collect())
        .collect();
    let (edited, _) = run(
        &pre,
        json!([{ "op": "set_range", "sheet": "Summary", "start": "A1", "rows": rows }]),
    );
    let d = cell_diff(&pre, &edited.bytes).unwrap();
    assert!(d.truncated);
    assert_eq!(d.cells.len(), MAX_CHANGES);
}
