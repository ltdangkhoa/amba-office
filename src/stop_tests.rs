//! Stopping an edit and its check while they run.

use std::time::{Duration, Instant};

use super::{Stop, Stopped};
use crate::edit::edit_xlsx_bytes;
use crate::evaluator::SheetGrid;
use crate::gate::verify_xlsx_edit;
use crate::preview::Cancel;
use crate::xlsx::ops::parse_ops;

/// `rows` sums, each over all numbers above it.
fn sums(rows: u32) -> Vec<u8> {
    let mut wb = rust_xlsxwriter::Workbook::new();
    let ws = wb.add_worksheet().set_name("Data").unwrap();
    for r in 0..rows {
        ws.write(r, 0, 1.0).unwrap();
        let f = format!("SUM(A$1:A{})", r + 1);
        ws.write_formula(r, 1, f.as_str()).unwrap();
    }
    wb.save_to_buffer().unwrap()
}

#[test]
fn an_edit_and_its_check_can_be_stopped_and_then_give_nothing() {
    let book = sums(200);
    let ops = serde_json::json!([{ "op": "set_cells", "sheet": "Data",
        "cells": [{ "ref": "A1", "value": 5 }] }]);
    let ops = parse_ops(&ops).unwrap();
    let out = Stop::new().run(|| edit_xlsx_bytes(&book, &ops)).unwrap();
    let out = out.unwrap();
    let check = || verify_xlsx_edit(&book, &out.bytes, &out.scope);
    assert!(Stop::new().run(check).unwrap().ok);

    // Cancelled while it runs.
    let cancel = Cancel::new();
    let stop = Stop::new().with_cancel(cancel.clone());
    let edited = stop.run(|| {
        cancel.cancel();
        edit_xlsx_bytes(&book, &ops)
    });
    assert_eq!(edited.err(), Some(Stopped::Cancelled));
    let cancel = Cancel::new();
    let stop = Stop::new().with_cancel(cancel.clone());
    let seen = std::cell::Cell::new(true);
    let checked = stop.run(|| {
        cancel.cancel();
        let report = check();
        seen.set(report.ok);
    });
    assert_eq!(checked, Err(Stopped::Cancelled));
    assert!(!seen.get(), "a check that was stopped lets nothing through");
}

#[test]
fn formulas_are_given_up_at_the_deadline_of_a_stop() {
    let mut grid = SheetGrid::named("Data");
    let rows = 6_000;
    for r in 1..=rows {
        grid.set_number(r, 1, 1.0);
        grid.set_formula(r, 2, format!("=SUMPRODUCT(A$1:A${rows}*{r})"), None);
    }
    let start = Instant::now();
    let stop = Stop::new().with_deadline(start + Duration::from_millis(30));
    let done = stop.run(|| grid.evaluate_all());
    assert_eq!(done, Err(Stopped::TimedOut));
    assert!(grid.out_of_time());
}
