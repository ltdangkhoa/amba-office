//! Synthetic workbook of the `xlsx-uncached` scenario: formulas written the way
//! openpyxl writes them, an empty `<v/>` after every `<f>` and `fullCalcOnLoad="1"`, so a
//! reader that shows cached values shows nothing. Made-up invoices and VAT returns only.
//!
//! Sheets: `Đối chiếu` (first tab) reconciles invoices against returns per month with
//! the same formula shapes as such workbooks (`SUMPRODUCT((MID(range,4,7)=$A2)*range)`,
//! `INDEX/MATCH` on a quoted sheet, `B2-C2`), totals them, and has one `GEOMEAN` (a function
//! the engine does not compute); `Hoá đơn` holds the invoices (code `HD-MM/yyyy-nn` in D,
//! amount in H, tax in J); `Tờ khai` the returns (month in A, revenue in E, tax in F).

use std::path::Path;

use amba_office::verifier::package::Package;
use rust_xlsxwriter::Workbook;
use serde_json::{json, Value};

/// Invoice code, amount, tax.
pub const INVOICES: &[(&str, f64, f64)] = &[
    ("HD-01/2023-01", 4_500_000.0, 450_000.0),
    ("HD-01/2023-02", 7_475_000.0, 747_500.0),
    ("HD-02/2023-01", 3_200_000.0, 320_000.0),
    ("HD-02/2023-02", 2_148_000.0, 214_800.0),
    ("HD-03/2023-01", 4_548_000.0, 454_800.0),
    ("HD-12/2022-07", 9_990_000.0, 999_000.0),
];
/// Month, declared revenue, declared tax.
pub const RETURNS: &[(&str, f64, f64)] = &[
    ("01/2023", 11_975_000.0, 1_197_500.0),
    ("02/2023", 5_000_000.0, 500_000.0),
    ("03/2023", 4_548_000.0, 454_800.0),
];
/// The reconciliation sheet, first tab.
pub const SHEET: &str = "Đối chiếu";
/// Row (1-based) of the `GEOMEAN` cell, in column B.
pub const UNSUPPORTED_ROW: usize = 7;

/// Reference values, computed here from the data (not by the engine): per month row (1-based
/// row 2…), B–G; then the total row.
pub fn reference() -> Vec<(usize, [f64; 6])> {
    let mut rows: Vec<(usize, [f64; 6])> = RETURNS
        .iter()
        .enumerate()
        .map(|(i, (month, revenue, tax))| {
            let mine = INVOICES.iter().filter(|(code, ..)| code.get(3..10) == Some(*month));
            let (b, e) = mine.fold((0.0, 0.0), |(b, e), (_, a, t)| (b + a, e + t));
            (i + 2, [b, *revenue, b - revenue, e, *tax, e - tax])
        })
        .collect();
    let mut total = [0.0; 6];
    for (_, v) in &rows {
        for (t, x) in total.iter_mut().zip(v) {
            *t += x;
        }
    }
    rows.push((RETURNS.len() + 2, total));
    rows
}

/// The reference as JSON for the scenario: `{ sheet, rows: { "<A1>": number }, unsupported }`.
pub fn reference_json() -> Value {
    let mut cells = serde_json::Map::new();
    for (row, vals) in reference() {
        for (i, v) in vals.iter().enumerate() {
            cells.insert(format!("{}{row}", (b'B' + i as u8) as char), json!(v));
        }
    }
    json!({ "sheet": SHEET, "cells": cells, "unsupported": format!("B{UNSUPPORTED_ROW}") })
}

fn inline(r: &str, t: &str) -> String {
    format!(r#"<c r="{r}" t="inlineStr"><is><t>{t}</t></is></c>"#)
}

/// A formula as openpyxl writes it: no result, an empty `<v/>`.
fn uncached(r: &str, f: &str) -> String {
    format!(r#"<c r="{r}"><f>{f}</f><v/></c>"#)
}

fn reconciliation_xml() -> String {
    let mut rows = String::from(r#"<row r="1">"#);
    for (i, h) in ["Kỳ", "Doanh thu theo HĐ", "Doanh thu tờ khai", "Chênh lệch", "Thuế theo HĐ", "Thuế tờ khai", "Chênh lệch thuế"].iter().enumerate() {
        rows += &inline(&format!("{}1", (b'A' + i as u8) as char), h);
    }
    rows += "</row>";
    for (i, (month, ..)) in RETURNS.iter().enumerate() {
        let r = i + 2;
        let sp = |col: &str| format!("SUMPRODUCT((MID('Hoá đơn'!$D$2:$D$61,4,7)=$A{r})*'Hoá đơn'!${col}$2:${col}$61)");
        let im = |col: &str| format!("INDEX('Tờ khai'!${col}$2:${col}$13,MATCH($A{r},'Tờ khai'!$A$2:$A$13,0))");
        rows += &format!(
            r#"<row r="{r}">{}{}{}{}{}{}{}</row>"#,
            inline(&format!("A{r}"), month),
            uncached(&format!("B{r}"), &sp("H")),
            uncached(&format!("C{r}"), &im("E")),
            uncached(&format!("D{r}"), &format!("B{r}-C{r}")),
            uncached(&format!("E{r}"), &sp("J")),
            uncached(&format!("F{r}"), &im("F")),
            uncached(&format!("G{r}"), &format!("E{r}-F{r}")),
        );
    }
    let t = RETURNS.len() + 2;
    rows += &format!(r#"<row r="{t}">{}"#, inline(&format!("A{t}"), "Tổng"));
    for c in ['B', 'C', 'D', 'E', 'F', 'G'] {
        rows += &uncached(&format!("{c}{t}"), &format!("SUM({c}2:{c}{})", t - 1));
    }
    rows += "</row>";
    let u = UNSUPPORTED_ROW;
    rows += &format!(
        r#"<row r="{u}">{}{}</row>"#,
        inline(&format!("A{u}"), "Kiểm tra GEOMEAN"),
        uncached(&format!("B{u}"), "GEOMEAN($A2,'Tờ khai'!$A$2:$A$13,'Tờ khai'!$E$2:$E$13)"),
    );
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><dimension ref="A1:G{u}"/><sheetViews><sheetView tabSelected="1" workbookViewId="0"/></sheetViews><sheetFormatPr defaultRowHeight="15"/><cols><col min="1" max="1" width="20" customWidth="1"/><col min="2" max="7" width="18" customWidth="1"/></cols><sheetData>{rows}</sheetData><pageMargins left="0.7" right="0.7" top="0.75" bottom="0.75" header="0.3" footer="0.3"/></worksheet>"#
    )
}

pub fn uncached_xlsx(path: &Path) -> Result<(), String> {
    let x = |e: rust_xlsxwriter::XlsxError| e.to_string();
    let mut wb = Workbook::new();
    wb.add_worksheet().set_name(SHEET).map_err(x)?;
    let inv = wb.add_worksheet().set_name("Hoá đơn").map_err(x)?;
    for (c, h) in [(0, "Số HĐ"), (3, "Ngày/Mã kỳ"), (7, "Tiền chưa thuế"), (9, "Tiền thuế")] {
        inv.write_string(0, c, h).map_err(x)?;
    }
    for (i, (code, amount, tax)) in INVOICES.iter().enumerate() {
        let r = i as u32 + 1;
        inv.write_number(r, 0, f64::from(r)).map_err(x)?;
        inv.write_string(r, 3, *code).map_err(x)?;
        inv.write_number(r, 7, *amount).map_err(x)?;
        inv.write_number(r, 9, *tax).map_err(x)?;
    }
    let ret = wb.add_worksheet().set_name("Tờ khai").map_err(x)?;
    for (c, h) in [(0, "Kỳ"), (4, "Doanh thu [a]"), (5, "Thuế [b]")] {
        ret.write_string(0, c, h).map_err(x)?;
    }
    for (i, (month, revenue, tax)) in RETURNS.iter().enumerate() {
        let r = i as u32 + 1;
        ret.write_string(r, 0, *month).map_err(x)?;
        ret.write_number(r, 4, *revenue).map_err(x)?;
        ret.write_number(r, 5, *tax).map_err(x)?;
    }
    let mut p = Package::open(wb.save_to_buffer().map_err(x)?)?;
    p.write("xl/worksheets/sheet1.xml", reconciliation_xml().into_bytes());
    let book = p.read_str("xl/workbook.xml")?;
    let book = if book.contains(r#"fullCalcOnLoad="1""#) {
        book
    } else if book.contains("<calcPr ") {
        book.replacen("<calcPr ", r#"<calcPr fullCalcOnLoad="1" "#, 1)
    } else {
        book.replace("</workbook>", r#"<calcPr calcId="124519" fullCalcOnLoad="1"/></workbook>"#)
    };
    p.write("xl/workbook.xml", book.into_bytes());
    std::fs::write(path, p.save()?).map_err(|e| e.to_string())
}
