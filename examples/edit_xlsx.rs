//! Opens a workbook (or creates one), sets cells and a formula with an op batch, checks the
//! output with the verification gate, saves it and reads the result back.
//!
//! ```text
//! cargo run -p amba-office --example edit_xlsx -- [IN.xlsx] [OUT.xlsx]
//! ```
//!
//! Without `IN.xlsx` a small workbook is created in memory; without `OUT.xlsx` the result goes
//! to the system temp directory.

use std::path::PathBuf;

use amba_office::edit::edit_xlsx_bytes;
use amba_office::gate::verify_xlsx_edit;
use amba_office::xlsx::ops::parse_ops;
use amba_office::xlsx::read::{Formulas, Workbook};
use serde_json::json;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let out = args.get(1).map(PathBuf::from);
    run(args.first().map(PathBuf::from), out)?;
    Ok(())
}

/// Runs the example; returns where the edited workbook was written.
pub fn run(
    input: Option<PathBuf>,
    out: Option<PathBuf>,
) -> Result<PathBuf, Box<dyn std::error::Error>> {
    let original = match &input {
        Some(path) => std::fs::read(path)?,
        None => new_workbook()?,
    };
    // Sheet names come from the file; the batch edits the first sheet.
    let sheet = Workbook::from_bytes(original.clone())?.sheet_names()[0].clone();

    // An op batch is JSON, as a tool call would send it.
    let ops = parse_ops(&json!([
        { "op": "set_cells", "sheet": sheet, "cells": [
            { "ref": "A1", "value": "Item" }, { "ref": "B1", "value": "Qty" },
            { "ref": "A2", "value": "Pens" }, { "ref": "B2", "value": 12 },
            { "ref": "A3", "value": "Paper" }, { "ref": "B3", "value": 5 },
            { "ref": "A4", "value": "Total" }, { "ref": "B4", "formula": "=SUM(B2:B3)" }
        ] }
    ]))?;
    let edited = edit_xlsx_bytes(&original, &ops)?;
    edited.applied.iter().for_each(|l| println!("applied: {l}"));

    // Write only when the gate accepts the output.
    let report = verify_xlsx_edit(&original, &edited.bytes, &edited.scope);
    println!(
        "gate ok={}, {} cell(s) changed",
        report.ok,
        report.changed_cells.len()
    );
    if !report.ok {
        return Err(report.problems.join("\n").into());
    }
    let out = out.unwrap_or_else(|| std::env::temp_dir().join("amba-office-edit.xlsx"));
    std::fs::write(&out, &edited.bytes)?;
    println!("saved {}", out.display());

    // Read it back: B4 holds the formula and its recalculated cached value.
    let book = Workbook::open(&out)?;
    let read = book.sheet(&sheet, Formulas::Cached)?;
    let total = read.cell(3, 1).ok_or("B4 is empty")?;
    let shown = read.display_text(&total);
    println!(
        "{sheet}!B4 = {shown} (formula ={})",
        total.formula.unwrap_or_default()
    );
    if shown != "17" {
        return Err(format!("expected 17 in B4, read {shown}").into());
    }
    Ok(out)
}

fn new_workbook() -> Result<Vec<u8>, rust_xlsxwriter::XlsxError> {
    let mut wb = rust_xlsxwriter::Workbook::new();
    wb.add_worksheet().set_name("Sheet1")?;
    wb.save_to_buffer()
}
