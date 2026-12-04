//! Writes the fidelity harness corpus (TASK-754) into a directory: per case the workbook,
//! the canvas grid's inputs exactly as the app's commands return them (sheet layout JSON,
//! binary tiles from `tile_codec`) and the engine's display text per cell.
//!
//! ```text
//! cargo run -p amba-office --features test-support --example fidelity_corpus -- OUT_DIR
//! ```
//!
//! Driven by `pnpm run fidelity` (`scripts/office-fidelity.mjs`).

use std::path::PathBuf;

use amba_office::numfmt::{builtin_code, Locale};
use amba_office::xlsx::tile_codec::{decode_tile, encode_tile, DecodedValue};
use amba_office::xlsx::view::fidelity::{fidelity_corpus, MARGIN_IN};
use amba_office::xlsx::view::{sheet_layout, ViewWorkbook};
use serde_json::{json, Value};

/// Tile size of the TS tile client (`tileClient.ts` defaults).
const TILE_ROWS: u32 = 200;
const TILE_COLS: u32 = 30;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let out = PathBuf::from(
        std::env::args()
            .nth(1)
            .ok_or("usage: fidelity_corpus OUT_DIR")?,
    );
    std::fs::create_dir_all(&out)?;
    let mut manifest = Vec::new();

    for case in fidelity_corpus() {
        std::fs::write(out.join(format!("{}.xlsx", case.name)), &case.xlsx)?;
        std::fs::write(
            out.join(format!("{}.calib.xlsx", case.name)),
            &case.calibration_xlsx,
        )?;
        let wb = ViewWorkbook::from_bytes(case.xlsx.clone())?;
        let sheet = wb.sheet_at(0)?;
        let table = wb.style_table(case.locale)?;

        let mut layout = serde_json::to_value(sheet_layout(&sheet))?;
        let obj = layout.as_object_mut().ok_or("layout is not an object")?;
        obj.insert("sheetNames".into(), json!(wb.sheet_names()));
        obj.insert("sheetIndex".into(), json!(0));
        obj.insert("date1904".into(), json!(wb.date1904()));
        std::fs::write(
            out.join(format!("{}.layout.json", case.name)),
            serde_json::to_vec_pretty(&layout)?,
        )?;

        // The tiles the canvas grid asks for around A1, prefetch included (rows 0–399,
        // columns 0–89).
        let mut tiles = Vec::new();
        for tr in 0..2u32 {
            for tc in 0..3u32 {
                let (row, col) = (tr * TILE_ROWS, tc * TILE_COLS);
                let bytes = encode_tile(
                    &sheet,
                    &table,
                    0,
                    row..row + TILE_ROWS,
                    col..col + TILE_COLS,
                );
                let file = format!("{}.tile-{row}-{col}.bin", case.name);
                std::fs::write(out.join(&file), &bytes)?;
                tiles.push(json!({ "row": row, "col": col, "rows": TILE_ROWS, "cols": TILE_COLS, "file": file }));
            }
        }

        // Display text and format code per cell of the compared range.
        let first = decode_tile(&encode_tile(
            &sheet,
            &table,
            0,
            0..case.last_row + 1,
            0..case.last_col as u32 + 1,
        ))?;
        let cells: Vec<Value> = first
            .cells
            .iter()
            .filter(|c| c.value != DecodedValue::Empty)
            .map(|c| {
                let xf = sheet.cell(c.row, c.col).map(|tc| tc.style).unwrap_or(0);
                let (id, custom) = wb.style_num_fmt(xf);
                let code = custom.map(str::to_string).or_else(|| builtin_code(id, case.locale).map(str::to_string));
                let value = match &c.value {
                    DecodedValue::Number(n) => json!(n),
                    DecodedValue::Text(s) => json!(s),
                    DecodedValue::Bool(b) => json!(b),
                    DecodedValue::Error(e) => json!(e),
                    DecodedValue::Empty => Value::Null,
                };
                let text = c.text.clone().unwrap_or_else(|| match &c.value {
                    DecodedValue::Text(s) => s.clone(),
                    other => format!("{other:?}"),
                });
                json!({ "row": c.row, "col": c.col, "value": value, "text": text, "fill": c.fill.map(|(at, ch)| json!({ "at": at, "char": ch.to_string() })), "numFmtId": id, "code": code })
            })
            .collect();

        manifest.push(json!({
            "name": case.name,
            "title": case.title,
            "locale": if case.locale == Locale::ViVn { "vi" } else { "en" },
            "lastRow": case.last_row,
            "lastCol": case.last_col,
            "gridlines": case.gridlines,
            "marginIn": MARGIN_IN,
            "xlsx": format!("{}.xlsx", case.name),
            "calibrationXlsx": format!("{}.calib.xlsx", case.name),
            "layout": format!("{}.layout.json", case.name),
            "tiles": tiles,
            "cells": cells,
        }));
    }
    std::fs::write(
        out.join("manifest.json"),
        serde_json::to_vec_pretty(&json!({ "version": 1, "cases": manifest }))?,
    )?;
    println!("wrote {} cases to {}", manifest.len(), out.display());
    Ok(())
}
