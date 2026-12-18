//! A workbook whose shared formulas hold a non-ASCII string (`"TRÙNG"`, saved by
//! Excel and other writers) made calamine 0.26 fail ("fail to convert cell name") on that sheet,
//! and the gate rejected every write to the workbook, even to another sheet. calamine 0.39
//! reads them; the tests keep the workbook so the gate's verdicts stay pinned.

use std::io::Cursor;

use crate::verifier::package::Package;
use calamine::{open_workbook_from_rs, Reader, Xlsx};
use rust_xlsxwriter::Workbook as Writer;
use serde_json::json;

use super::test_support::*;
use crate::edit::edit_xlsx_bytes;
use crate::gate::verify_xlsx_edit;
use crate::xlsx::ops::parse_ops;

const SIM: &str = "xl/worksheets/sheet2.xml";

/// MoPhong_CTP-like sheet: shared groups E (`D-C+1`), O (`"TRÙNG"`/`"OK"`), P (`"Qua FY2023"`).
fn sim_sheet(flag: &str) -> String {
    let rows = [
        (1, 3, 3, flag, "Qua FY2023"),
        (2, 2, 1, "OK", "FY2022"),
        (1, 5, 5, flag, "Qua FY2023"),
    ];
    let mut x = String::from(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData>"#,
    );
    for (i, (c, d, e, o, p)) in rows.iter().enumerate() {
        let r = i + 1;
        let (fe, fo, fp) = if r == 1 {
            (
                r#"<f t="shared" ref="E1:E3" si="0">D1-C1+1</f>"#.to_string(),
                format!(r#"<f t="shared" ref="O1:O3" si="1">IF(E1&gt;2,&quot;{flag}&quot;,&quot;OK&quot;)</f>"#),
                r#"<f t="shared" ref="P1:P3" si="2">IF(D1&gt;2,&quot;Qua FY2023&quot;,&quot;FY2022&quot;)</f>"#
                    .to_string(),
            )
        } else {
            (
                r#"<f t="shared" si="0"/>"#.into(),
                r#"<f t="shared" si="1"/>"#.into(),
                r#"<f t="shared" si="2"/>"#.into(),
            )
        };
        x += &format!(
            r#"<row r="{r}"><c r="C{r}"><v>{c}</v></c><c r="D{r}"><v>{d}</v></c><c r="E{r}">{fe}<v>{e}</v></c><c r="O{r}" t="str">{fo}<v>{o}</v></c><c r="P{r}" t="str">{fp}<v>{p}</v></c></row>"#
        );
    }
    x + "</sheetData></worksheet>"
}

/// HoaDonRa (plain data) + MoPhong_CTP with shared formulas whose O master holds `flag`.
fn book(flag: &str) -> Vec<u8> {
    let mut wb = Writer::new();
    let h = wb.add_worksheet().set_name("HoaDonRa").unwrap();
    h.write_string(0, 0, "Số HĐ").unwrap();
    for r in 1..=4u32 {
        h.write_number(r, 0, r as f64).unwrap();
    }
    wb.add_worksheet()
        .set_name("MoPhong_CTP")
        .unwrap()
        .write_number(0, 0, 0.0)
        .unwrap();
    let mut p = Package::open(wb.save_to_buffer().unwrap()).unwrap();
    p.write(SIM, sim_sheet(flag).into_bytes());
    p.save().unwrap()
}

fn calamine_formulas(bytes: &[u8], sheet: &str) -> Result<(), String> {
    let mut wb = open_workbook_from_rs::<Xlsx<_>, _>(Cursor::new(bytes.to_vec()))
        .map_err(|e| e.to_string())?;
    wb.worksheet_formula(sheet)
        .map(|_| ())
        .map_err(|e| e.to_string())
}

#[test]
fn trigger_is_a_non_ascii_string_in_a_shared_master() {
    // calamine 0.26 failed on "TRÙNG" ("fail to convert cell name"); 0.39 reads both.
    assert!(calamine_formulas(&book("TRUNG"), "MoPhong_CTP").is_ok());
    assert!(calamine_formulas(&book("TRÙNG"), "MoPhong_CTP").is_ok());
    // Our own model expands the same groups.
    let m = model(&book("TRÙNG"));
    assert_eq!(formula(&m, "MoPhong_CTP", "O3"), r#"IF(E3>2,"TRÙNG","OK")"#);
    assert_eq!(
        formula(&m, "MoPhong_CTP", "P2"),
        r#"IF(D2>2,"Qua FY2023","FY2022")"#
    );
}

#[test]
fn a_write_to_another_sheet_succeeds_and_keeps_the_shared_formulas() {
    let input = book("TRÙNG");
    let (out, gate) = run(
        &input,
        json!([{ "op": "set_range", "sheet": "HoaDonRa", "start": "S2", "rows": [[1], [2], [3]] }]),
    );
    assert!(gate.ok, "{:?}", gate.problems);
    // calamine 0.39 reads the sheet, so the gate no longer warns that it could not.
    assert!(
        !gate.warnings.iter().any(|w| w.contains("MoPhong_CTP")),
        "{:?}",
        gate.warnings
    );
    assert_eq!(
        part_text(&out.bytes, SIM),
        part_text(&input, SIM),
        "MoPhong_CTP untouched"
    );
    assert_eq!(value(&model(&out.bytes), "HoaDonRa", "S3"), "2");
}

#[test]
fn a_write_to_the_sheet_itself_succeeds() {
    let input = book("TRÙNG");
    let (out, gate) = run(
        &input,
        json!([{ "op": "set_cells", "sheet": "MoPhong_CTP", "cells": [{ "ref": "A10", "value": "ghi chú" }] }]),
    );
    assert!(gate.ok);
    let m = model(&out.bytes);
    assert_eq!(formula(&m, "MoPhong_CTP", "O3"), r#"IF(E3>2,"TRÙNG","OK")"#);
}

#[test]
fn a_formula_change_outside_the_edit_still_rejects() {
    let input = book("TRUNG");
    let ops = parse_ops(&json!([{ "op": "set_cells", "sheet": "MoPhong_CTP", "cells": [{ "ref": "A10", "value": 1 }] }]))
        .unwrap();
    let edited = edit_xlsx_bytes(&input, &ops).unwrap();
    let mut p = Package::open(edited.bytes.clone()).unwrap();
    p.write(SIM, sim_sheet("TRÙNG").into_bytes());
    let gate = verify_xlsx_edit(&input, &p.save().unwrap(), &edited.scope);
    assert!(!gate.ok);
    // calamine 0.39 reads the tampered formulas, so the change itself is the finding (with
    // 0.26 it was "formulas of 'MoPhong_CTP' cannot be read").
    assert!(
        gate.problems
            .iter()
            .any(|e| e.contains("outside the requested change: MoPhong_CTP!O1")),
        "{:?}",
        gate.problems
    );
}

#[test]
fn fill_with_a_non_ascii_formula_writes_plain_readable_formulas() {
    let input = book("TRUNG");
    let fill = json!({ "op": "fill", "sheet": "HoaDonRa", "range": "T2:T5", "formula": r#"=IF(A2>2,"TRÙNG","OK")"# });
    let op = super::fill::to_set_range(fill.as_object().unwrap()).unwrap();
    let (out, gate) = run(&input, json!([op]));
    assert!(gate.warnings.is_empty(), "{:?}", gate.warnings);
    assert!(calamine_formulas(&out.bytes, "HoaDonRa").is_ok());
    assert!(!part_text(&out.bytes, "xl/worksheets/sheet1.xml").contains(r#"t="shared""#));
    assert_eq!(
        formula(&model(&out.bytes), "HoaDonRa", "T4"),
        r#"IF(A4>2,"TRÙNG","OK")"#
    );
}

/// The maintainer's workbook, never committed:
/// `AMBA_OFFICE_UNICODE_XLSX=/path/w.xlsx cargo test real_workbook -- --ignored`.
#[test]
#[ignore]
fn real_workbook_write_to_hoadonra() {
    let Ok(path) = std::env::var("AMBA_OFFICE_UNICODE_XLSX") else {
        return;
    };
    let input = std::fs::read(&path).unwrap();
    let rows: Vec<_> = (0..12).map(|i| json!([i])).collect();
    let (out, gate) = run(
        &input,
        json!([{ "op": "set_range", "sheet": "HoaDonRa", "start": "S2", "rows": rows }]),
    );
    eprintln!("warnings: {:?}", gate.warnings);
    let sheet = |b: &[u8]| parts(b).remove("xl/worksheets/sheet10.xml").unwrap();
    assert_eq!(
        sheet(&out.bytes),
        sheet(&input),
        "MoPhong_CTP bytes unchanged"
    );
    if let Ok(o) = std::env::var("AMBA_OFFICE_UNICODE_OUT") {
        std::fs::write(o, &out.bytes).unwrap();
    }
}
