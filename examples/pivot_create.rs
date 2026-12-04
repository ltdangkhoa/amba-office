//! X2P-P2A external-reader proof for created pivots (driven by
//! `scripts/office-fidelity/pivot-create.mjs`).
//!
//! - `pivot_create gen <dir>` writes one `.xlsx` per case of the test matrix (a pivot created
//!   by the engine on the synthetic source book).
//! - `pivot_create cmp <ours.xlsx> <other.xlsx|.ods>` prints one JSON line: whether the other
//!   file still holds pivot tables with the same structure (name, rows, columns, values,
//!   filters; `.xlsx` only) and how many of the pivot sheet's cells calamine reads the same
//!   in both files.

use std::collections::BTreeMap;
use std::io::Cursor;

use amba_office::edit::edit_xlsx_bytes;
use amba_office::xlsx::ops::parse_ops;
use amba_office::xlsx::pivot::fixture::source_book;
use amba_office::xlsx::Workbook;
use calamine::{open_workbook_auto_from_rs, Data, Reader};
use serde_json::{json, Value};

fn cases() -> Vec<(&'static str, Value)> {
    let rows = |r: Value| json!({"row_fields": r, "values": ["Amount"]});
    let mut v = vec![
        ("sum", rows(json!(["Region"]))),
        (
            "row_col",
            json!({"row_fields": ["Region"], "col_fields": ["Product"], "values": ["Amount"]}),
        ),
        (
            "two_values",
            json!({"row_fields": ["Region"], "values": ["Amount", "count:Amount"]}),
        ),
        ("months", rows(json!(["Date:months"]))),
        (
            "filter",
            json!({"row_fields": ["Product"], "values": ["Amount"], "filters": ["Region"]}),
        ),
    ];
    for l in ["compact", "outline", "tabular"] {
        let name = match l {
            "compact" => "layout_compact",
            "outline" => "layout_outline",
            _ => "layout_tabular",
        };
        v.push((
            name,
            json!({"row_fields": ["Region", "Product"], "values": ["Amount"], "layout": l}),
        ));
    }
    v
}

fn text(d: &Data) -> String {
    match d {
        Data::Float(f) => format!("{f}"),
        Data::Int(i) => format!("{i}"),
        Data::String(s) => s.clone(),
        Data::Empty => String::new(),
        other => other.to_string(),
    }
}

/// Every non-empty cell of `sheet` as calamine reads it.
fn cells(bytes: &[u8], sheet: &str) -> Result<BTreeMap<(u32, u32), String>, String> {
    let mut book =
        open_workbook_auto_from_rs(Cursor::new(bytes.to_vec())).map_err(|e| e.to_string())?;
    let range = book.worksheet_range(sheet).map_err(|e| e.to_string())?;
    let (r0, c0) = range.start().unwrap_or((0, 0));
    let mut out = BTreeMap::new();
    for (r, c, d) in range.cells() {
        let t = text(d);
        if !t.is_empty() {
            out.insert((r0 + r as u32, c0 + c as u32), t);
        }
    }
    Ok(out)
}

/// The pivots' structure without their location (a converter may move nothing, but this is
/// about fields).
fn structure(bytes: &[u8]) -> Result<Vec<Value>, String> {
    let mut wb = Workbook::open(bytes.to_vec())?;
    Ok(wb
        .describe_pivots()?
        .into_iter()
        .map(|p| {
            json!({
                "sheet": p["sheet"], "name": p["name"], "rows": p["rows"],
                "columns": p["columns"], "values": p["values"], "filters": p["filters"],
            })
        })
        .collect())
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    match args.get(1).map(String::as_str) {
        Some("gen") => {
            let dir = std::path::Path::new(&args[2]);
            std::fs::create_dir_all(dir).unwrap();
            for (name, spec) in cases() {
                let op = json!({"op": "create_pivot", "source": "Data!A1:D9", "pivot": spec});
                let ops = parse_ops(&json!([op])).unwrap();
                let out = edit_xlsx_bytes(&source_book(), &ops).unwrap();
                std::fs::write(dir.join(format!("{name}.xlsx")), out.bytes).unwrap();
                println!("{name}");
            }
        }
        Some("cmp") => {
            let ours = std::fs::read(&args[2]).unwrap();
            let other = std::fs::read(&args[3]).unwrap();
            let s = structure(&ours).unwrap();
            let sheet = s[0]["sheet"].as_str().unwrap_or("Pivot").to_string();
            let a = cells(&ours, &sheet).unwrap();
            let report = match cells(&other, &sheet) {
                Ok(b) => {
                    let diff: Vec<String> = a
                        .iter()
                        .filter(|(k, v)| b.get(k) != Some(v))
                        .map(|(k, v)| format!("{:?} {v} → {:?}", k, b.get(k)))
                        .take(5)
                        .collect();
                    let same = a.len() - a.iter().filter(|(k, v)| b.get(k) != Some(v)).count();
                    json!({"cells": a.len(), "same": same, "extra": b.len().saturating_sub(same), "diff": diff})
                }
                Err(e) => json!({"error": e}),
            };
            let pivot = if args[3].ends_with(".xlsx") {
                match structure(&other) {
                    Ok(o) => json!({"pivots": o.len(), "same_structure": o == s}),
                    Err(e) => json!({"error": e}),
                }
            } else {
                Value::Null
            };
            println!("{}", json!({"calamine": report, "pivot": pivot}));
        }
        _ => eprintln!("usage: pivot_create gen <dir> | cmp <ours.xlsx> <other>"),
    }
}
