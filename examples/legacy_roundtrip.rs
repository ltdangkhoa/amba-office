//! Reads an Excel 97–2003 `.xls` or a Word 97–2003 `.doc`, changes one thing and saves it back
//! in the same binary format.
//!
//! ```text
//! cargo run -p amba-office --example legacy_roundtrip -- IN.xls|IN.doc [OUT]
//! ```
//!
//! The edit runs on an in-memory OOXML twin (xlsx or docx) with the usual op batch and gate;
//! only the declared change is then written back into the original binary, which a second gate
//! checks. Without `OUT` the result goes to the system temp directory.

use std::path::PathBuf;

use amba_office::docx::ops::parse_ops as parse_doc_ops;
use amba_office::edit::edit_xls_bytes;
use amba_office::edit_docx::{edit_doc_with, edit_docx_bytes};
use amba_office::xlsx::ops::parse_ops as parse_sheet_ops;
use amba_office::xlsx::read::Workbook;
use serde_json::json;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let input = args
        .first()
        .ok_or("usage: legacy_roundtrip IN.xls|IN.doc [OUT]")?;
    run(PathBuf::from(input), args.get(1).map(PathBuf::from))?;
    Ok(())
}

/// Runs the example; returns where the saved file was written.
pub fn run(input: PathBuf, out: Option<PathBuf>) -> Result<PathBuf, Box<dyn std::error::Error>> {
    let original = std::fs::read(&input)?;
    let ext = input.extension().and_then(|e| e.to_str()).unwrap_or("");
    let ext = ext.to_ascii_lowercase();
    let saved = match ext.as_str() {
        "xls" => {
            // The twin tells which sheets there are; the edit writes one cell of the first.
            let twin = amba_office::xls::convert(&original)?.xlsx;
            let sheet = Workbook::from_bytes(twin)?.sheet_names()[0].clone();
            let ops = parse_sheet_ops(&json!([
                { "op": "set_cells", "sheet": sheet, "cells": [{ "ref": "A1", "value": "Checked" }] }
            ]))?;
            let edited = edit_xls_bytes(&original, &ops)?;
            println!("{sheet}!A1 set; both gates passed: {:?}", edited.report);
            edited.bytes
        }
        "doc" => {
            let ops = parse_doc_ops(&json!([
                { "op": "insert_blocks", "blocks": ["Checked."] }
            ]))?;
            let edited = edit_doc_with(
                &original,
                |twin| edit_docx_bytes(twin, &ops, false, None, false),
                |_| {},
            )?;
            println!("paragraph added; both gates passed: {:?}", edited.report);
            edited.bytes
        }
        _ => return Err(format!("expected a .xls or .doc file, got {}", input.display()).into()),
    };
    let name = format!("amba-office-roundtrip.{ext}");
    let out = out.unwrap_or_else(|| std::env::temp_dir().join(name));
    std::fs::write(&out, &saved)?;
    println!("saved {} ({} bytes, {ext})", out.display(), saved.len());
    Ok(out)
}
