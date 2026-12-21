use std::sync::Arc;

use serde_json::json;

use super::{ViewSheet, ViewWorkbook};
use crate::xlsx::cell_patch::edit_cells_fast;
use crate::xlsx::cell_patch::tests::{long_book, Extra};
use crate::xlsx::ops::parse_ops;

fn cells(s: &ViewSheet) -> Vec<String> {
    let mut out = Vec::new();
    for r in 0..40 {
        for c in 0..12 {
            if let Some(t) = s.cell(r, c) {
                out.push(format!(
                    "{r},{c}: {} {:?} {:?}",
                    t.style, t.value, t.formula
                ));
            }
        }
    }
    out
}

#[test]
fn the_view_after_a_cell_splice_equals_a_fresh_parse() {
    let extra = Extra {
        other: Some(
            r#"<row r="1"><c r="A1" t="s"><v>3</v></c><c r="B1"><v>7</v></c></row>"#.into(),
        ),
        ..Default::default()
    };
    let input = long_book(20, &extra);
    let dir = std::env::temp_dir().join(format!("amba-cells-hook-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("book.xlsx");
    std::fs::write(&path, &input).unwrap();
    let view = ViewWorkbook::open(&path).unwrap();
    let before = view.sheet_at(0).unwrap();
    let other = view.sheet_at(1).unwrap();

    let ops = parse_ops(&json!([{ "op": "set_cells", "sheet": "Data", "cells": [
        { "ref": "D5", "value": 10 }, { "ref": "B6", "value": "a new code" },
        { "ref": "I3", "formula": "H3*2" }, { "ref": "C25", "value": 1.5 }
    ], "style": { "num_format": "0.00" } }]))
    .unwrap();
    let fast = edit_cells_fast(&input, &ops).unwrap().unwrap();
    std::fs::write(&path, &fast.bytes).unwrap();

    let patched = view.with_sheet_cells_at(&path, 0).unwrap();
    let fresh = ViewWorkbook::open(&path).unwrap();
    // The other sheet is kept, the edited one parsed again.
    assert!(Arc::ptr_eq(&other, &patched.sheet_at(1).unwrap()));
    let edited = patched.sheet_at(0).unwrap();
    assert!(!Arc::ptr_eq(&before, &edited));
    for i in 0..2 {
        assert_eq!(
            cells(&patched.sheet_at(i).unwrap()),
            cells(&fresh.sheet_at(i).unwrap()),
            "sheet {i}"
        );
    }
    assert_eq!(cells(&edited), cells(&fresh.sheet_at(0).unwrap()));
    assert_ne!(cells(&before), cells(&edited));
    assert_eq!(patched.shared_strings().len(), fresh.shared_strings().len());
    assert_eq!(patched.xf_num_fmt_ids(), fresh.xf_num_fmt_ids());
    assert_eq!(patched.num_fmt_codes(), fresh.num_fmt_codes());
    let _ = std::fs::remove_dir_all(&dir);
}
