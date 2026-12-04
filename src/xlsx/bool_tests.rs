//! F-x-bool through the engine: `t="b"` cells read as logicals, logical formula results and
//! spilled logicals are saved `t="b"`, and sorting puts logicals after texts. Every edit
//! passes the Office verifier (`run`).

use serde_json::json;

use crate::xlsx::test_support::{part_text, run};
use crate::xlsx::view::{CellValue, ViewWorkbook};

/// S!A1:A4 = 1, TRUE, 3, FALSE; B1 caches `=A1>0` as TRUE (`t="b"`).
fn book() -> Vec<u8> {
    let mut wb = rust_xlsxwriter::Workbook::new();
    let ws = wb.add_worksheet().set_name("S").unwrap();
    ws.write_number(0, 0, 1.0).unwrap();
    ws.write_boolean(1, 0, true).unwrap();
    ws.write_number(2, 0, 3.0).unwrap();
    ws.write_boolean(3, 0, false).unwrap();
    ws.write_formula(0, 1, rust_xlsxwriter::Formula::new("=A1>0").set_result("1"))
        .unwrap();
    let bytes = wb.save_to_buffer().unwrap();
    // rust_xlsxwriter caches a formula result as a number; Excel writes a logical as `t="b"`.
    patch(&bytes, |x| {
        x.replace(r#"<c r="B1"><f>"#, r#"<c r="B1" t="b"><f>"#)
    })
}

fn patch(bytes: &[u8], f: impl Fn(String) -> String) -> Vec<u8> {
    use std::io::{Read, Write};
    let mut zin = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut out = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for i in 0..zin.len() {
        let mut e = zin.by_index(i).unwrap();
        let name = e.name().unwrap().to_string();
        let mut data = Vec::new();
        e.read_to_end(&mut data).unwrap();
        if name == "xl/worksheets/sheet1.xml" {
            data = f(String::from_utf8(data).unwrap()).into_bytes();
        }
        out.start_file(name, zip::write::SimpleFileOptions::default())
            .unwrap();
        out.write_all(&data).unwrap();
    }
    out.finish().unwrap().into_inner()
}

fn set(bytes: &[u8], cells: serde_json::Value) -> Vec<u8> {
    run(
        bytes,
        json!([{ "op": "set_cells", "sheet": "S", "cells": cells }]),
    )
    .0
    .bytes
}

fn shown(bytes: &[u8], at: &str) -> String {
    let p = crate::verifier::refs::parse_cell(at).unwrap();
    let v = ViewWorkbook::from_bytes(bytes.to_vec()).unwrap();
    let s = v.sheet("S").unwrap();
    match s.cell(p.row, p.col).map(|c| c.value) {
        Some(CellValue::Number(n)) => n.to_string(),
        Some(CellValue::Text(t)) => format!("'{t}"),
        Some(CellValue::Error(e)) => e.to_string(),
        Some(CellValue::Bool(b)) => if b { "TRUE" } else { "FALSE" }.into(),
        _ => String::new(),
    }
}

#[test]
fn logical_cells_are_skipped_by_aggregates_and_results_are_saved_as_logicals() {
    let out = set(
        &book(),
        json!([
            { "ref": "C1", "formula": "=SUM(A1:A4)" },
            { "ref": "C2", "formula": "=COUNTA(A1:A4)" },
            { "ref": "C3", "formula": "=A1>2" },
            { "ref": "C4", "formula": "=SUM(TRUE,A3)" },
            { "ref": "C5", "formula": "=AND(B1,A2)" },
            { "ref": "C6", "formula": "=IF(A1>2,5)" },
            { "ref": "C7", "formula": "=B1+A2" },
        ]),
    );
    let got: Vec<String> = ["C1", "C2", "C3", "C4", "C5", "C6", "C7"]
        .iter()
        .map(|a| shown(&out, a))
        .collect();
    assert_eq!(got, ["4", "4", "FALSE", "4", "TRUE", "FALSE", "2"]);
    let xml = part_text(&out, "xl/worksheets/sheet1.xml");
    assert!(
        xml.contains(r#"<c r="C3" t="b"><f>A1&gt;2</f><v>0</v></c>"#),
        "{xml}"
    );
    assert!(
        xml.contains(r#"<c r="C5" t="b"><f>AND(B1,A2)</f><v>1</v></c>"#),
        "{xml}"
    );
    assert!(
        xml.contains(r#"<c r="B1" t="b"><f>A1&gt;0</f><v>1</v></c>"#),
        "{xml}"
    );
}

#[test]
fn a_typed_logical_is_a_logical_cell_and_formulas_over_it_follow() {
    let out = set(
        &book(),
        json!([
            { "ref": "A3", "value": true },
            { "ref": "C1", "formula": "=SUM(A1:A4)" },
            { "ref": "C2", "formula": "=COUNTIF(A1:A4,TRUE)" },
        ]),
    );
    assert_eq!(shown(&out, "A3"), "TRUE");
    assert_eq!(shown(&out, "C1"), "1");
    assert_eq!(shown(&out, "C2"), "2");
    let xml = part_text(&out, "xl/worksheets/sheet1.xml");
    assert!(xml.contains(r#"<c r="A3" t="b"><v>1</v></c>"#), "{xml}");
    // B1 (`=A1>0`) depends on A1 only and keeps its logical cache.
    assert_eq!(shown(&out, "B1"), "TRUE");
}

#[test]
fn spilled_logicals_are_saved_as_logicals() {
    let out = set(&book(), json!([{ "ref": "D1", "formula": "=A1:A4>1" }]));
    assert_eq!(
        ["D1", "D2", "D3", "D4"].map(|a| shown(&out, a)),
        ["FALSE", "TRUE", "TRUE", "TRUE"]
    );
    let xml = part_text(&out, "xl/worksheets/sheet1.xml");
    assert!(xml.contains(r#"<c r="D2" t="b"><v>1</v></c>"#), "{xml}");
    assert!(
        xml.contains(r#"t="b" cm="1"><f t="array" ref="D1:D4">A1:A4&gt;1</f><v>0</v></c>"#),
        "{xml}"
    );
}

#[test]
fn sorting_puts_logicals_after_texts() {
    let start = set(&book(), json!([{ "ref": "A5", "value": "x" }]));
    let out = run(
        &start,
        json!([{ "op": "sort_range", "sheet": "S", "range": "A1:A5", "key": "A" }]),
    )
    .0
    .bytes;
    assert_eq!(
        ["A1", "A2", "A3", "A4", "A5"].map(|a| shown(&out, a)),
        ["1", "3", "'x", "FALSE", "TRUE"]
    );
}
