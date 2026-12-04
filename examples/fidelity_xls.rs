//! Engine of `pnpm run fidelity:xls` (X2P-E1): the canvas grid's inputs for the first sheets
//! of one real spreadsheet (.xls through our reader, .xlsx/.xlsm as is), plus the copies the
//! reference renderer prints.
//!
//! ```text
//! cargo run -p amba-office --example fidelity_xls -- prepare FILE OUT_DIR PREFIX
//!     [--like PREFIX.json] [--print] [--sheets 3] [--max-w 1250] [--max-h 640]
//! ```
//!
//! Per compared sheet it writes, as `fidelity_corpus` does for the synthetic corpus, the sheet
//! layout JSON and the binary tiles around A1, and lists the cells of the compared range with
//! their display text, format code and style. The range starts at A1 and ends where the
//! sheet's content ends or the grid would no longer fit `max-w` × `max-h` CSS pixels (inside
//! the harness viewport and one A3 landscape page at 100 %).
//!
//! `--like` takes the sheets (by name) and ranges of an earlier run, so the grid of x2t's
//! xlsx twin of an .xls file is compared over the same cells as ours. `--print` also writes,
//! per sheet, the workbook as the reference should print it: other sheets hidden, print area
//! = the compared range, A3 landscape at 100 %, no headers or footers, with printed gridlines
//! (`.print.xlsx`) and, for sheets without screen gridlines, without (`.nogrid.xlsx`).
//!
//! Prints one JSON line: `{"sheets": [...]}` or `{"error": "..."}`.

use std::io::{Cursor, Read, Write};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};

use amba_office::evaluator::{evaluate_workbook, SheetGrid, Val};
use amba_office::numfmt::{builtin_code, Locale};
use amba_office::text::FontLibrary;
use amba_office::xlsx::tile_codec::{
    decode_tile, encode_tile, DecodedStyle, DecodedValue, CELL_CF, CELL_FORMULA,
};
use amba_office::xlsx::view::{
    col_width_px, row_height_px, sheet_layout, CellValue, SheetKind, SheetLayout, SheetState,
    ViewSheet, ViewWorkbook,
};
use serde_json::{json, Value};

/// Tile size of the TS tile client (`tileClient.ts` defaults).
const TILE_ROWS: u32 = 200;
const TILE_COLS: u32 = 30;
/// Workbooks with more cells than this are not recalculated.
const MAX_RECALC_CELLS: usize = 300_000;

struct Opts {
    like: Option<Value>,
    print: bool,
    sheets: usize,
    max_w: f64,
    max_h: f64,
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let flag = |name: &str| {
        args.iter()
            .position(|a| a == name)
            .and_then(|i| args.get(i + 1))
    };
    let (Some("prepare"), Some(file), Some(out), Some(prefix)) = (
        args.first().map(String::as_str),
        args.get(1),
        args.get(2),
        args.get(3),
    ) else {
        eprintln!("usage: fidelity_xls prepare FILE OUT_DIR PREFIX [--like JSON] [--print] [--sheets N] [--max-w PX] [--max-h PX]");
        std::process::exit(2);
    };
    let opts = Opts {
        like: flag("--like").map(|p| {
            serde_json::from_slice(&std::fs::read(p).expect("--like file")).expect("--like JSON")
        }),
        print: args.iter().any(|a| a == "--print"),
        sheets: flag("--sheets").and_then(|v| v.parse().ok()).unwrap_or(3),
        max_w: flag("--max-w")
            .and_then(|v| v.parse().ok())
            .unwrap_or(1250.0),
        max_h: flag("--max-h")
            .and_then(|v| v.parse().ok())
            .unwrap_or(640.0),
    };
    std::panic::set_hook(Box::new(|_| {}));
    let result = catch_unwind(AssertUnwindSafe(|| {
        prepare(Path::new(file), Path::new(out), prefix, &opts)
    }))
    .unwrap_or_else(|p| {
        let msg = p
            .downcast_ref::<&str>()
            .map(|s| s.to_string())
            .or_else(|| p.downcast_ref::<String>().cloned())
            .unwrap_or_default();
        Err(format!("panic: {msg}"))
    });
    let line = match result {
        Ok(v) => v,
        Err(e) => json!({ "error": e }),
    };
    std::fs::write(
        PathBuf::from(out).join(format!("{prefix}.json")),
        line.to_string(),
    )
    .expect("write result");
    println!("{line}");
}

fn prepare(file: &Path, out: &Path, prefix: &str, opts: &Opts) -> Result<Value, String> {
    std::fs::create_dir_all(out).map_err(|e| e.to_string())?;
    let bytes = std::fs::read(file).map_err(|e| e.to_string())?;
    let is_xls = file
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("xls"));
    let (xlsx, report) = if is_xls {
        let c = amba_office::xls::convert(&bytes).map_err(|e| format!("xls: {}", e.code()))?;
        let report = json!({ "pictures": c.report.pictures, "shapesLeft": c.report.shapes_left, "unsupported": c.report.unsupported.len() });
        (c.xlsx, report)
    } else {
        (bytes, Value::Null)
    };
    let wb = ViewWorkbook::from_bytes(xlsx.clone()).map_err(|e| format!("open: {e}"))?;
    let table = wb
        .style_table(Locale::EnUs)
        .map_err(|e| format!("styles: {e}"))?;
    let fonts = FontLibrary::bundled();

    // (sheet index, forced range) of the sheets to compare.
    let picks: Vec<(usize, Option<(u32, u32)>)> = match &opts.like {
        Some(like) => like["sheets"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|s| {
                let i = wb.sheet_index(s["name"].as_str()?)?;
                Some((
                    i,
                    Some((s["lastRow"].as_u64()? as u32, s["lastCol"].as_u64()? as u32)),
                ))
            })
            .collect(),
        None => wb
            .sheets()
            .iter()
            .enumerate()
            .filter(|(_, s)| s.kind == SheetKind::Worksheet && s.state == SheetState::Visible)
            .map(|(i, _)| (i, None))
            .collect(),
    };

    let mut sheets = Vec::new();
    for (index, forced) in picks {
        if sheets.len() >= opts.sheets {
            break;
        }
        let sheet = wb
            .sheet_at(index)
            .map_err(|e| format!("sheet {index}: {e}"))?;
        let layout = sheet_layout(&sheet);
        let Some((last_row, last_col)) =
            forced.or_else(|| fit_range(&layout, opts.max_w, opts.max_h))
        else {
            continue;
        };
        let name = wb.sheet_names()[index].clone();
        let tag = format!("{prefix}-s{}", sheets.len());

        let mut lj = serde_json::to_value(&layout).map_err(|e| e.to_string())?;
        let obj = lj.as_object_mut().ok_or("layout is not an object")?;
        obj.insert("sheetNames".into(), json!([name]));
        obj.insert("sheetIndex".into(), json!(0));
        obj.insert("date1904".into(), json!(wb.date1904()));
        // Compared at 100 %, like the printed reference.
        obj.insert("zoom".into(), Value::Null);
        write(
            out,
            &format!("{tag}.layout.json"),
            &serde_json::to_vec(&lj).map_err(|e| e.to_string())?,
        )?;

        let mut tiles = Vec::new();
        for tr in 0..2u32 {
            for tc in 0..5u32 {
                let (row, col) = (tr * TILE_ROWS, tc * TILE_COLS);
                let file = format!("{tag}.tile-{row}-{col}.bin");
                write(
                    out,
                    &file,
                    &encode_tile(
                        &sheet,
                        &table,
                        0,
                        row..row + TILE_ROWS,
                        col..col + TILE_COLS,
                    ),
                )?;
                tiles.push(json!({ "row": row, "col": col, "rows": TILE_ROWS, "cols": TILE_COLS, "file": file }));
            }
        }

        let tile = decode_tile(&encode_tile(
            &sheet,
            &table,
            0,
            0..last_row + 1,
            0..last_col + 1,
        ))
        .map_err(|e| format!("decode: {e}"))?;
        let styles: Vec<Value> = tile.styles.iter().map(style_json).collect();
        let cells: Vec<Value> = tile
            .cells
            .iter()
            .filter(|c| {
                let s = &tile.styles[c.style as usize];
                c.value != DecodedValue::Empty || s.fill.is_some() || has_border(s)
            })
            .map(|c| {
                let xf = sheet.cell(c.row, c.col).map(|tc| tc.style).unwrap_or(0);
                let (id, custom) = wb.style_num_fmt(xf);
                let code = custom
                    .map(str::to_string)
                    .or_else(|| builtin_code(id, Locale::EnUs).map(str::to_string));
                let kind = match &c.value {
                    DecodedValue::Empty => "empty",
                    DecodedValue::Number(_) => "number",
                    DecodedValue::Text(_) => "text",
                    DecodedValue::Bool(_) => "bool",
                    DecodedValue::Error(_) => "error",
                };
                let text = c.text.clone().unwrap_or_default();
                json!({
                    "row": c.row, "col": c.col, "kind": kind, "text": text, "s": c.style,
                    "numFmtId": id, "code": code,
                    "formula": c.flags & CELL_FORMULA != 0, "cf": c.flags & CELL_CF != 0,
                    "fill": c.fill.map(|(at, ch)| json!({ "at": at, "char": ch.to_string() })),
                })
            })
            .collect();

        let hidden_rows: Vec<u32> = (0..=last_row).filter(|&r| sheet.row_hidden(r)).collect();
        let hidden_cols: Vec<u32> = (0..=last_col).filter(|&c| sheet.col_hidden(c)).collect();
        let cf: Vec<[u32; 4]> = sheet
            .conditional_formats()
            .iter()
            .flat_map(|f| {
                f.ranges.iter().map(|r| {
                    [
                        r.first_row - 1,
                        r.first_col - 1,
                        r.last_row - 1,
                        r.last_col - 1,
                    ]
                })
            })
            .collect();
        let charts = wb
            .sheet_charts(index, &layout, &fonts, Locale::EnUs)
            .unwrap_or_default();
        // The answer of `spreadsheet_sheet_charts`, display lists included.
        let served: Vec<Value> = charts
            .iter()
            .map(|c| {
                let mut v = json!(c);
                v["list"] = json!(base64(&amba_office::display::encode(&c.list)));
                v
            })
            .collect();
        write(
            out,
            &format!("{tag}.charts.json"),
            &serde_json::to_vec(&json!({ "charts": served })).map_err(|e| e.to_string())?,
        )?;
        let ours = |kind: &str| charts.iter().filter(|c| c.kind == kind && c.native).count();

        let mut entry = json!({
            "index": index, "name": name, "lastRow": last_row, "lastCol": last_col,
            "gridlines": layout.show_grid_lines, "layout": format!("{tag}.layout.json"), "tiles": tiles,
            "styles": styles, "cells": cells, "hiddenRows": hidden_rows, "hiddenCols": hidden_cols,
            "merges": layout.merges, "cf": cf,
            "drawings": drawings(&xlsx, wb.sheets()[index].part.as_deref()),
            "charts": format!("{tag}.charts.json"), "ourCharts": ours("chart"),
            "ourPictures": ours("picture"), "ourShapes": ours("shape"),
            "recalc": recalc(&wb, &sheet, last_row, last_col),
        });
        if opts.print {
            let range = (last_row, last_col);
            write(
                out,
                &format!("{tag}.print.xlsx"),
                &printable(&xlsx, index, &name, range, true)?,
            )?;
            entry["print"] = json!(format!("{tag}.print.xlsx"));
            if !layout.show_grid_lines {
                write(
                    out,
                    &format!("{tag}.nogrid.xlsx"),
                    &printable(&xlsx, index, &name, range, false)?,
                )?;
                entry["printNoGrid"] = json!(format!("{tag}.nogrid.xlsx"));
            }
        }
        sheets.push(entry);
    }
    Ok(json!({ "sheets": sheets, "report": report }))
}

fn base64(bytes: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for c in bytes.chunks(3) {
        let n = (u32::from(c[0]) << 16)
            | (u32::from(*c.get(1).unwrap_or(&0)) << 8)
            | u32::from(*c.get(2).unwrap_or(&0));
        for i in 0..4 {
            out.push(if i <= c.len() {
                A[(n >> (18 - 6 * i) & 63) as usize] as char
            } else {
                '='
            });
        }
    }
    out
}

fn write(out: &Path, name: &str, bytes: &[u8]) -> Result<(), String> {
    std::fs::write(out.join(name), bytes).map_err(|e| format!("{name}: {e}"))
}

/// Last row and column of the compared range: the sheet's shown content from A1, cut where
/// the grid passes `max_w` × `max_h` CSS pixels; `None` for an empty sheet.
fn fit_range(layout: &SheetLayout, max_w: f64, max_h: f64) -> Option<(u32, u32)> {
    let (last_row, last_col) = (layout.last_row?, layout.last_col?);
    let col_px = |c: u32| match layout.cols.iter().find(|r| c >= r.first && c <= r.last) {
        Some(r) if r.hidden => 0.0,
        Some(r) => col_width_px(r.size, layout.max_digit_width) as f64,
        None => layout.default_col_width_px as f64,
    };
    let row_px = |r: u32| match layout.rows.iter().find(|a| r >= a.first && r <= a.last) {
        Some(a) if a.hidden => 0.0,
        Some(a) => row_height_px(a.size),
        None if layout.rows_hidden_by_default => 0.0,
        None => row_height_px(layout.default_row_height),
    };
    let fit = |last: u32, size: &dyn Fn(u32) -> f64, max: f64| {
        let mut total = 0.0;
        let mut end = 0;
        for i in 0..=last.min(TILE_ROWS - 1) {
            total += size(i);
            if total > max && i > 0 {
                break;
            }
            end = i;
        }
        end
    };
    Some((
        fit(last_row, &row_px, max_h),
        fit(last_col, &col_px, max_w).min(TILE_COLS - 1),
    ))
}

fn has_border(s: &DecodedStyle) -> bool {
    s.borders.iter().any(|e| format!("{:?}", e.style) != "None")
}

fn style_json(s: &DecodedStyle) -> Value {
    json!({
        "font": s.font_name, "size": s.font_size, "bold": s.font_flags & 1 != 0, "italic": s.font_flags & 2 != 0,
        "underline": (s.font_flags >> 3) & 7 != 0, "h": s.h_align, "v": s.v_align,
        "wrap": s.align_flags & 1 != 0, "shrink": s.align_flags & 2 != 0, "indent": s.indent, "rot": s.rotation,
        "color": s.font_color.map(|c| format!("{:08x}", c.0)), "fillColor": s.fill.map(|c| format!("{:08x}", c.0)),
        "border": has_border(s),
    })
}

/// The drawing anchors of a sheet part: kind (picture, chart, shape) and the cells they span.
fn drawings(xlsx: &[u8], part: Option<&str>) -> Vec<Value> {
    let Some(part) = part else { return Vec::new() };
    let Ok(mut zip) = zip::ZipArchive::new(Cursor::new(xlsx)) else {
        return Vec::new();
    };
    let (dir, file) = part.rsplit_once('/').unwrap_or(("", part));
    let rels = read_part(&mut zip, &format!("{dir}/_rels/{file}.rels")).unwrap_or_default();
    let mut out = Vec::new();
    for rel in rels.split("<Relationship ").skip(1) {
        if !attr(rel, "Type").is_some_and(|t| t.ends_with("/drawing")) {
            continue;
        }
        let Some(target) = attr(rel, "Target") else {
            continue;
        };
        let Some(xml) = read_part(&mut zip, &resolve(dir, &target)) else {
            continue;
        };
        out.extend(anchors(&xml));
    }
    out
}

fn anchors(xml: &str) -> Vec<Value> {
    let mut out = Vec::new();
    let mut rest = xml;
    while let Some(start) = find_anchor(rest) {
        let body = &rest[start..];
        let end = close_of_anchor(body).unwrap_or(body.len());
        let block = &body[..end];
        let kind = if block.contains(":pic>") || block.contains(":pic ") || block.contains("<pic") {
            "picture"
        } else if block.contains("/chart\"") || block.contains(":chart ") {
            "chart"
        } else {
            "shape"
        };
        let cell = |tag: &str| -> Option<[u32; 2]> {
            let b = &block[block.find(&format!("{tag}>"))?..];
            Some([num(b, "row")?, num(b, "col")?])
        };
        out.push(json!({ "kind": kind, "from": cell("from"), "to": cell("to") }));
        rest = &body[end.min(body.len())..];
        if end == 0 {
            break;
        }
    }
    out
}

/// End (exclusive) of the anchor element starting `s`: past its `</…Anchor>` closing tag.
fn close_of_anchor(s: &str) -> Option<usize> {
    let mut from = 0;
    while let Some(i) = s[from..].find("Anchor>") {
        let at = from + i;
        let open = s[..at].rfind('<')?;
        if s[open..].starts_with("</") {
            return Some(at + 7);
        }
        from = at + 7;
    }
    None
}

fn find_anchor(s: &str) -> Option<usize> {
    ["twoCellAnchor", "oneCellAnchor", "absoluteAnchor"]
        .iter()
        .filter_map(|t| {
            let mut from = 0;
            while let Some(i) = s[from..].find(t) {
                let at = from + i;
                let open = s[..at].rfind('<')?;
                if !s[open..at].contains('/') && !s[open..at].contains('>') {
                    return Some(open);
                }
                from = at + t.len();
            }
            None
        })
        .min()
}

/// The number in the first `<…tag>N</…tag>` of `s`.
fn num(s: &str, tag: &str) -> Option<u32> {
    let open = s.find(&format!("{tag}>"))? + tag.len() + 1;
    let close = s[open..].find('<')?;
    s[open..open + close].trim().parse().ok()
}

fn attr(s: &str, name: &str) -> Option<String> {
    let i = s.find(&format!("{name}=\""))? + name.len() + 2;
    Some(s[i..i + s[i..].find('"')?].to_string())
}

fn resolve(dir: &str, target: &str) -> String {
    if let Some(abs) = target.strip_prefix('/') {
        return abs.to_string();
    }
    let mut parts: Vec<&str> = dir.split('/').filter(|p| !p.is_empty()).collect();
    for seg in target.split('/') {
        match seg {
            ".." => {
                parts.pop();
            }
            "." | "" => {}
            s => parts.push(s),
        }
    }
    parts.join("/")
}

fn read_part(zip: &mut zip::ZipArchive<Cursor<&[u8]>>, name: &str) -> Option<String> {
    let mut f = zip.by_name(name).ok()?;
    let mut s = String::new();
    f.read_to_string(&mut s).ok()?;
    Some(s)
}

/// Formula cells of the compared range whose cached value differs from the engine's
/// recalculation (the whole workbook recalculated from its values, when small enough).
fn recalc(wb: &ViewWorkbook, sheet: &ViewSheet, last_row: u32, last_col: u32) -> Value {
    let formulas: Vec<(u32, u32)> = sheet
        .cells_in(0..last_row + 1, 0..last_col + 1)
        .filter(|c| c.formula.is_some())
        .map(|c| (c.row, c.col))
        .collect();
    if formulas.is_empty() {
        return json!({ "formulas": 0 });
    }
    let mut grids = Vec::new();
    let mut total = 0usize;
    let mut target = None;
    for (i, entry) in wb.sheets().iter().enumerate() {
        if entry.kind != SheetKind::Worksheet {
            continue;
        }
        let Ok(s) = wb.sheet_at(i) else { continue };
        total += s.cell_count();
        if total > MAX_RECALC_CELLS {
            return json!({ "formulas": formulas.len(), "skipped": "too many cells" });
        }
        let mut g = SheetGrid::named(&entry.name);
        for c in s.cells_in(0..u32::MAX, 0..u32::MAX) {
            let (r, k) = (c.row as usize + 1, c.col as usize + 1);
            match (c.formula, c.value) {
                (Some(f), _) => g.set_formula(r, k, format!("={f}"), None),
                (None, CellValue::Number(n)) => g.set_number(r, k, n),
                (None, CellValue::Bool(b)) => g.set_bool(r, k, b),
                (None, CellValue::Text(t)) => g.set_text(r, k, t.to_string()),
                (None, CellValue::Error(e)) => g.set_error(r, k, e),
                (None, CellValue::Empty) => {}
            }
        }
        if std::ptr::eq(s.as_ref(), sheet) {
            target = Some(grids.len());
        }
        grids.push(g);
    }
    let Some(t) = target else {
        return json!({ "formulas": formulas.len(), "skipped": "sheet not found" });
    };
    evaluate_workbook(&mut grids);
    let grid = &grids[t];
    let mut differs = Vec::new();
    let mut not_computed = 0;
    let count = formulas.len();
    for (r, c) in formulas {
        let cached = sheet.cell(r, c).map(|x| x.value);
        let (rr, cc) = (r as usize + 1, c as usize + 1);
        let same = match (grid.formula_value(rr, cc), cached) {
            (Some(Val::Num(a)), Some(CellValue::Number(b))) => {
                (a - b).abs() <= 1e-9 * b.abs().max(1.0)
            }
            (Some(Val::Text(a)), Some(CellValue::Text(b))) => a == b,
            (Some(Val::Bool(a)), Some(CellValue::Bool(b))) => a == b,
            (Some(Val::Empty), Some(CellValue::Number(b))) => b == 0.0,
            (Some(Val::Empty), Some(CellValue::Text(b))) => b.is_empty(),
            (None, Some(CellValue::Error(e))) => grid.formula_error(rr, cc) == Some(e),
            (None, _) if grid.formula_error(rr, cc).is_none() => {
                not_computed += 1;
                true
            }
            _ => false,
        };
        if !same {
            differs.push(json!([r, c]));
        }
    }
    json!({ "formulas": count, "differs": differs, "notComputed": not_computed })
}

/// The workbook as the reference should print sheet `index`: only that sheet visible, print
/// area = A1 to `range`, A3 landscape at 100 %, half-inch margins, no headers or footers.
fn printable(
    xlsx: &[u8],
    index: usize,
    name: &str,
    range: (u32, u32),
    gridlines: bool,
) -> Result<Vec<u8>, String> {
    let mut zip = zip::ZipArchive::new(Cursor::new(xlsx)).map_err(|e| e.to_string())?;
    let wb_part = "xl/workbook.xml";
    let workbook = read_part(&mut zip, wb_part).ok_or("no xl/workbook.xml")?;
    let rels = read_part(&mut zip, "xl/_rels/workbook.xml.rels").unwrap_or_default();
    let (workbook, rid) = patch_workbook(&workbook, index, name, range)?;
    let target = rels
        .split("<Relationship ")
        .find(|r| attr(r, "Id").as_deref() == Some(rid.as_str()))
        .and_then(|r| attr(r, "Target"))
        .ok_or("sheet relationship not found")?;
    let sheet_part = resolve("xl", &target);
    let sheet = read_part(&mut zip, &sheet_part).ok_or("sheet part not found")?;
    let sheet = patch_sheet(&sheet, gridlines);

    let mut out = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let deflate = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    for i in 0..zip.len() {
        let f = zip.by_index_raw(i).map_err(|e| e.to_string())?;
        let n = f.name().map_err(|e| e.to_string())?.to_string();
        if n == wb_part || n == sheet_part {
            continue;
        }
        out.raw_copy_file(f).map_err(|e| e.to_string())?;
    }
    for (n, text) in [(wb_part, workbook), (sheet_part.as_str(), sheet)] {
        out.start_file(n, deflate).map_err(|e| e.to_string())?;
        out.write_all(text.as_bytes()).map_err(|e| e.to_string())?;
    }
    Ok(out.finish().map_err(|e| e.to_string())?.into_inner())
}

/// Hides every sheet but `index`, makes it the active tab and sets its print area; returns the
/// patched XML and the sheet's relationship id.
fn patch_workbook(
    xml: &str,
    index: usize,
    name: &str,
    (last_row, last_col): (u32, u32),
) -> Result<(String, String), String> {
    let (pre, _) = root_prefix(xml, "workbook");
    let mut out = String::with_capacity(xml.len() + 200);
    let mut rid = None;
    let mut rest = xml;
    let mut n = 0;
    let tag = format!("<{pre}sheet ");
    while let Some(i) = rest.find(&tag) {
        out.push_str(&rest[..i]);
        let end = i + rest[i..].find('>').ok_or("bad <sheet>")? + 1;
        let mut el = rest[i..end].to_string();
        el = remove_attr(&el, "state");
        if n == index {
            rid = el.find(":id=\"").and_then(|i| {
                let v = i + 5;
                Some(el[v..v + el[v..].find('"')?].to_string())
            });
        } else {
            el = el.replacen(&tag, &format!("{tag}state=\"hidden\" "), 1);
        }
        out.push_str(&el);
        rest = &rest[end..];
        n += 1;
    }
    out.push_str(rest);
    let rid = rid.ok_or("sheet not found in workbook.xml")?;

    // Active tab and first visible tab.
    let mut xml = out;
    if let Some(i) = xml.find(&format!("<{pre}workbookView")) {
        let end = i + xml[i..].find('>').ok_or("bad workbookView")?;
        let el = remove_attr(&remove_attr(&xml[i..end], "activeTab"), "firstSheet");
        let el = format!(
            "{} activeTab=\"{index}\"",
            el.trim_end_matches('/').trim_end()
        );
        let close = if xml[..end].ends_with('/') { "/" } else { "" };
        xml = format!("{}{el}{close}{}", &xml[..i], &xml[end..]);
    }

    // Print area; print titles of this sheet dropped.
    let mut names = String::new();
    let mut rest = xml.as_str();
    let open = format!("<{pre}definedName ");
    let close = format!("</{pre}definedName>");
    while let Some(i) = rest.find(&open) {
        names.push_str(&rest[..i]);
        let end = i + rest[i..]
            .find(&close)
            .map(|e| e + close.len())
            .or_else(|| rest[i..].find("/>").map(|e| e + 2))
            .ok_or("bad definedName")?;
        let el = &rest[i..end];
        let builtin =
            attr(el, "name").is_some_and(|v| v == "_xlnm.Print_Area" || v == "_xlnm.Print_Titles");
        if !builtin {
            names.push_str(el);
        }
        rest = &rest[end..];
    }
    names.push_str(rest);
    let quoted = format!("'{}'", name.replace('\'', "''"));
    let area = format!(
        "<{pre}definedName name=\"_xlnm.Print_Area\" localSheetId=\"{index}\">{quoted}!$A$1:${}${}</{pre}definedName>",
        col_letters(last_col),
        last_row + 1
    );
    let xml = if let Some(i) = names.find(&format!("</{pre}definedNames>")) {
        format!("{}{area}{}", &names[..i], &names[i..])
    } else if let Some(i) = names.find(&format!("<{pre}definedNames/>")) {
        let len = format!("<{pre}definedNames/>").len();
        format!(
            "{}<{pre}definedNames>{area}</{pre}definedNames>{}",
            &names[..i],
            &names[i + len..]
        )
    } else {
        let after = [
            format!("</{pre}externalReferences>"),
            format!("</{pre}sheets>"),
        ]
        .into_iter()
        .find_map(|t| names.find(&t).map(|i| i + t.len()))
        .ok_or("no </sheets>")?;
        format!(
            "{}<{pre}definedNames>{area}</{pre}definedNames>{}",
            &names[..after],
            &names[after..]
        )
    };
    Ok((xml, rid))
}

/// Replaces the sheet's print settings (gridlines, margins, page setup, header/footer, page
/// breaks) with the comparison's.
fn patch_sheet(xml: &str, gridlines: bool) -> String {
    let (pre, _) = root_prefix(xml, "worksheet");
    let mut xml = xml.to_string();
    for el in [
        "printOptions",
        "pageMargins",
        "pageSetup",
        "headerFooter",
        "rowBreaks",
        "colBreaks",
    ] {
        xml = remove_element(&xml, &pre, el);
    }
    xml = xml
        .replace("fitToPage=\"1\"", "fitToPage=\"0\"")
        .replace("fitToPage=\"true\"", "fitToPage=\"0\"");
    let grid = if gridlines { " gridLines=\"1\"" } else { "" };
    let setup = format!(
        "<{pre}printOptions{grid}/><{pre}pageMargins left=\"0.5\" right=\"0.5\" top=\"0.5\" bottom=\"0.5\" header=\"0\" footer=\"0\"/><{pre}pageSetup paperSize=\"8\" scale=\"100\" orientation=\"landscape\"/>"
    );
    let later = [
        "customProperties",
        "cellWatches",
        "ignoredErrors",
        "smartTags",
        "drawing",
        "legacyDrawing",
        "legacyDrawingHF",
        "drawingHF",
        "picture",
        "oleObjects",
        "controls",
        "webPublishItems",
        "tableParts",
        "extLst",
    ];
    let at = later
        .iter()
        .filter_map(|t| find_open(&xml, &pre, t))
        .min()
        .or_else(|| xml.rfind(&format!("</{pre}worksheet>")))
        .unwrap_or(xml.len());
    xml.insert_str(at, &setup);
    xml
}

/// The namespace prefix of the root element (`"x:"` or `""`).
fn root_prefix(xml: &str, root: &str) -> (String, usize) {
    let i = xml
        .find(&format!(":{root} "))
        .or_else(|| xml.find(&format!(":{root}>")));
    match i {
        Some(i) if !xml[..i].contains(&format!("<{root}")) => {
            let open = xml[..i].rfind('<').unwrap_or(0);
            (format!("{}:", &xml[open + 1..i]), open)
        }
        _ => (String::new(), xml.find(&format!("<{root}")).unwrap_or(0)),
    }
}

/// Byte offset of the first `<pre:tag` element start (not a longer name).
fn find_open(xml: &str, pre: &str, tag: &str) -> Option<usize> {
    let needle = format!("<{pre}{tag}");
    let mut from = 0;
    while let Some(i) = xml[from..].find(&needle) {
        let at = from + i;
        let next = xml[at + needle.len()..].chars().next();
        if matches!(next, Some(' ' | '/' | '>' | '\n' | '\r' | '\t')) {
            return Some(at);
        }
        from = at + needle.len();
    }
    None
}

fn remove_element(xml: &str, pre: &str, tag: &str) -> String {
    let Some(at) = find_open(xml, pre, tag) else {
        return xml.to_string();
    };
    let Some(gt) = xml[at..].find('>') else {
        return xml.to_string();
    };
    let end = if xml[..at + gt].ends_with('/') {
        at + gt + 1
    } else {
        let close = format!("</{pre}{tag}>");
        match xml[at..].find(&close) {
            Some(c) => at + c + close.len(),
            None => return xml.to_string(),
        }
    };
    remove_element(&format!("{}{}", &xml[..at], &xml[end..]), pre, tag)
}

fn remove_attr(el: &str, name: &str) -> String {
    let needle = format!(" {name}=\"");
    match el.find(&needle) {
        Some(i) => {
            let v = i + needle.len();
            let end = el[v..].find('"').map(|e| v + e + 1).unwrap_or(el.len());
            format!("{}{}", &el[..i], &el[end..])
        }
        None => el.to_string(),
    }
}

fn col_letters(c: u32) -> String {
    let mut s = String::new();
    let mut n = c + 1;
    while n > 0 {
        s.insert(0, (b'A' + ((n - 1) % 26) as u8) as char);
        n = (n - 1) / 26;
    }
    s
}
