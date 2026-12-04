//! Edits cells of an existing workbook in place and checks the result with the
//! verification gate before it would be written.
//!
//! ```text
//! cargo run -p amba-office --example edit_with_gate
//! ```
//!
//! The input workbook is generated in memory. The example also shows the gate rejecting the
//! same output when it is checked against a scope that declares nothing.

use amba_office::edit::edit_xlsx_bytes;
use amba_office::gate::verify_xlsx_edit;
use amba_office::xlsx::ops::parse_ops;
use amba_office::xlsx::scope::EditScope;
use rust_xlsxwriter::Workbook;
use serde_json::json;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let input = sample_workbook()?;

    // An op batch is JSON, as a tool call from an agent would send it.
    let ops = parse_ops(&json!([
        { "op": "set_cells", "sheet": "Data", "cells": [
            { "ref": "B2", "value": 12 },
            { "ref": "B5", "formula": "=SUM(B2:B4)" }
        ] }
    ]))?;

    // Apply in memory. Untouched zip entries are copied raw; cached formula values are
    // recalculated.
    let edited = edit_xlsx_bytes(&input, &ops)?;
    for line in &edited.applied {
        println!("applied: {line}");
    }

    // The gate compares the output with the original plus what the batch declared.
    let report = verify_xlsx_edit(&input, &edited.bytes, &edited.scope);
    println!(
        "gate ok={} · {} of {} parts byte-identical · changed parts {:?}",
        report.ok, report.parts_identical, report.parts_total, report.parts_changed
    );
    for cell in &report.changed_cells {
        println!(
            "  changed {}!({}, {}) was {:?}",
            cell.sheet, cell.row, cell.col, cell.old_value
        );
    }
    if !report.ok {
        return Err(report.problems.join("\n").into());
    }
    // Only now would a host write `edited.bytes` (atomically, with its own revisions).

    // The same output against an empty declaration: every change is outside the scope.
    let strict = verify_xlsx_edit(&input, &edited.bytes, &EditScope::default());
    println!("against an empty scope: ok={}", strict.ok);
    for p in strict.problems.iter().take(3) {
        println!("  problem: {p}");
    }
    assert!(!strict.ok);
    Ok(())
}

fn sample_workbook() -> Result<Vec<u8>, rust_xlsxwriter::XlsxError> {
    let mut wb = Workbook::new();
    let ws = wb.add_worksheet().set_name("Data")?;
    ws.write_string(0, 0, "Item")?;
    ws.write_string(0, 1, "Qty")?;
    for (r, (item, qty)) in [("Pens", 10.0), ("Paper", 5.0), ("Clips", 30.0)]
        .iter()
        .enumerate()
    {
        ws.write_string(r as u32 + 1, 0, *item)?;
        ws.write_number(r as u32 + 1, 1, *qty)?;
    }
    // A second sheet the edit must leave byte-identical.
    wb.add_worksheet()
        .set_name("Notes")?
        .write_string(0, 0, "untouched")?;
    wb.save_to_buffer()
}
