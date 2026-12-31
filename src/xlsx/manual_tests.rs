//! Workbooks that are calculated by hand: what an edit calculates, what waits, and the calculation that
//! ends the wait. Both ways to edit, the splice and the engine, are to leave the same.

use serde_json::{json, Value};

use crate::clock::LocalTime;
use crate::edit::{edit_at, Edited};
use crate::gate::verify_xlsx_edit;
use crate::gate_cells::verify_linked_patch;
use crate::verifier::package::Package;
use crate::xlsx::cell_patch::edit_linked_cells_fast;
use crate::xlsx::ops::parse_ops;
use crate::xlsx::test_support::part_text;
use crate::xlsx::view::ViewWorkbook;

const HAND: &str = r#"<calcPr calcId="191029" calcMode="manual"/>"#;

/// Three sheets. `Data`: numbers in A1:A3, B1 their sum and C1 twice that. `Far` reads `Data`. `Own`
/// reads nothing but its own cell.
fn book(calc: &str) -> Vec<u8> {
    let sheet = |cells: &str| {
        format!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData>{cells}</sheetData></worksheet>"#
        )
    };
    let mut wb = rust_xlsxwriter::Workbook::new();
    for name in ["Data", "Far", "Own"] {
        let ws = wb.add_worksheet().set_name(name).unwrap();
        ws.write_string(9, 9, "x").unwrap();
    }
    let mut p = Package::open(wb.save_to_buffer().unwrap()).unwrap();
    let data = r#"<row r="1"><c r="A1"><v>1</v></c><c r="B1"><f>SUM(A1:A3)</f><v>6</v></c><c r="C1"><f>B1*2</f><v>12</v></c><c r="D1" t="e"><f>1/(A1-1)</f><v>#DIV/0!</v></c></row><row r="2"><c r="A2"><v>2</v></c></row><row r="3"><c r="A3"><v>3</v></c></row><row r="5"><c r="A5"><v>9</v></c></row>"#;
    let far = r#"<row r="1"><c r="A1"><f>Data!C1+1</f><v>13</v></c><c r="B1"><v>4</v></c></row>"#;
    let own = r#"<row r="1"><c r="A1"><v>5</v></c><c r="B1"><f>A1+1</f><v>6</v></c></row>"#;
    for (i, cells) in [data, far, own].into_iter().enumerate() {
        p.write(
            &format!("xl/worksheets/sheet{}.xml", i + 1),
            sheet(cells).into_bytes(),
        );
    }
    let xml = p.read_str("xl/workbook.xml").unwrap();
    let (from, to) = (
        xml.find("<calcPr").unwrap(),
        xml.find("</workbook>").unwrap(),
    );
    let xml = format!("{}{calc}{}", &xml[..from], &xml[to..]);
    p.write("xl/workbook.xml", xml.into_bytes());
    p.save().unwrap()
}

fn set(sheet: &str, cells: Value) -> Value {
    json!([{ "op": "set_cells", "sheet": sheet, "cells": cells }])
}

/// The edit by the engine, checked.
fn engine(bytes: &[u8], ops: &Value) -> Edited {
    let e = edit_at(bytes, &parse_ops(ops).unwrap(), false, None, |_| Ok(())).unwrap();
    let gate = verify_xlsx_edit(bytes, &e.bytes, &e.scope);
    assert!(gate.ok, "{:?}", gate.problems);
    e
}

/// The edit by both ways, which agree.
fn both(bytes: &[u8], ops: &Value) -> Edited {
    let e = engine(bytes, ops);
    let ops = parse_ops(ops).unwrap();
    let fast = edit_linked_cells_fast(bytes, &ops, None).unwrap();
    let fast = fast.expect("taken by the splice");
    let gate = verify_linked_patch(bytes, &fast.bytes, &fast.patch, &ops);
    assert!(gate.ok, "{:?}", gate.problems);
    assert_eq!(values(&fast.bytes), values(&e.bytes));
    assert_eq!(fast.recalc.values_wait, e.recalc.values_wait);
    assert_eq!(waits(&fast.bytes), waits(&e.bytes));
    e
}

fn waits(bytes: &[u8]) -> bool {
    ViewWorkbook::from_bytes(bytes.to_vec())
        .unwrap()
        .values_wait()
}

/// Every cell with a value: `Data!B1=6`.
fn values(bytes: &[u8]) -> Vec<String> {
    let wb = ViewWorkbook::from_bytes(bytes.to_vec()).unwrap();
    let mut out = vec![];
    for (i, name) in wb.sheet_names().iter().enumerate() {
        let sheet = wb.sheet_at(i).unwrap();
        for c in sheet.cells_in(0..20, 0..20) {
            let at = crate::xlsx::cell_name(c.row, c.col);
            out.push(format!("{name}!{at}={:?}", c.value));
        }
    }
    out
}

fn has(bytes: &[u8], cell: &str, value: &str) {
    let all = values(bytes);
    let want = format!("{cell}={value}");
    assert!(all.contains(&want), "{want} is not in {all:#?}");
}

#[test]
fn an_edit_calculates_only_what_is_typed() {
    let before = book(HAND);
    assert!(!waits(&before));
    let e = both(&before, &set("Data", json!([{ "ref": "A1", "value": 10 }])));
    assert!(e.recalc.values_wait && waits(&e.bytes));
    for (cell, old) in [
        ("Data!B1", "Number(6.0)"),
        ("Data!C1", "Number(12.0)"),
        ("Far!A1", "Number(13.0)"),
        ("Data!D1", "Error(\"#DIV/0!\")"),
    ] {
        has(&e.bytes, cell, old);
    }
    // A typed formula has its value at once, from what the cells show.
    let typed =
        json!([{ "ref": "E1", "formula": "=A1+B1" }, { "ref": "E2", "formula": "=Far!A1*2" }]);
    let e = both(&e.bytes, &set("Data", typed));
    has(&e.bytes, "Data!E1", "Number(16.0)");
    has(&e.bytes, "Data!E2", "Number(26.0)");
    has(&e.bytes, "Data!C1", "Number(12.0)");
    assert!(waits(&e.bytes));
}

#[test]
fn calculating_ends_the_wait() {
    let before = book(HAND);
    let e = both(&before, &set("Data", json!([{ "ref": "A1", "value": 10 }])));
    let done = engine(&e.bytes, &json!([{ "op": "calculate" }]));
    assert!(!done.recalc.values_wait && !waits(&done.bytes));
    for (cell, new) in [
        ("Data!B1", "Number(15.0)"),
        ("Data!C1", "Number(30.0)"),
        ("Far!A1", "Number(31.0)"),
        ("Own!B1", "Number(6.0)"),
    ] {
        has(&done.bytes, cell, new);
    }
    // The same values as in a workbook that is calculated at every edit.
    let auto = book(r#"<calcPr calcId="191029"/>"#);
    let auto = both(&auto, &set("Data", json!([{ "ref": "A1", "value": 10 }])));
    assert!(!auto.recalc.values_wait);
    assert_eq!(values(&done.bytes), values(&auto.bytes));
    // The settings are those of the file, and it stays one that is calculated by hand.
    let xml = part_text(&done.bytes, "xl/workbook.xml");
    assert!(xml.contains(r#"calcMode="manual""#) && !xml.contains("calcCompleted"));
}

#[test]
fn nothing_waits_when_no_formula_reads_the_cells() {
    let before = book(HAND);
    for (sheet, cell) in [("Data", "A5"), ("Far", "B1")] {
        let e = both(&before, &set(sheet, json!([{ "ref": cell, "value": 7 }])));
        assert!(!waits(&e.bytes), "{sheet}!{cell}");
    }
    let e = both(
        &before,
        &set("Far", json!([{ "ref": "C1", "formula": "=Data!A1+B1" }])),
    );
    has(&e.bytes, "Far!C1", "Number(5.0)");
    assert!(!waits(&e.bytes));
}

#[test]
fn changes_of_the_sheet_keep_the_values_too() {
    let before = book(HAND);
    let e = engine(
        &before,
        &json!([{ "op": "insert_rows", "sheet": "Data", "before": 2, "count": 1 }]),
    );
    has(&e.bytes, "Data!B1", "Number(6.0)");
    let e = engine(
        &before,
        &json!([{ "op": "delete_rows", "sheet": "Data", "from": 2, "count": 1 }]),
    );
    has(&e.bytes, "Data!B1", "Number(6.0)");
    assert!(waits(&e.bytes));
    let done = engine(&e.bytes, &json!([{ "op": "calculate" }]));
    has(&done.bytes, "Data!B1", "Number(4.0)");
    assert!(!waits(&done.bytes));
}

#[test]
fn the_time_is_asked_for_only_when_it_is_calculated() {
    let day = |d| LocalTime::new(2026, 12, d, 8, 0, 0);
    let edit = |bytes: &[u8], ops: Value, d| {
        let e = edit_at(bytes, &parse_ops(&ops).unwrap(), false, day(d), |_| Ok(())).unwrap();
        let gate = verify_xlsx_edit(bytes, &e.bytes, &e.scope);
        assert!(gate.ok, "{:?}", gate.problems);
        e.bytes
    };
    let typed = set("Own", json!([{ "ref": "D1", "formula": "=TODAY()" }]));
    let first = edit(&book(HAND), typed, 29);
    has(&first, "Own!D1", "Number(46385.0)");
    let later = edit(&first, set("Own", json!([{ "ref": "E9", "value": 1 }])), 30);
    has(&later, "Own!D1", "Number(46385.0)");
    let done = edit(&later, json!([{ "op": "calculate" }]), 30);
    has(&done, "Own!D1", "Number(46386.0)");
}

/// A program that saved without calculating says so in the same way.
#[test]
fn a_file_that_was_saved_uncalculated_waits() {
    let calc = r#"<calcPr calcId="191029" calcMode="manual" calcCompleted="0" calcOnSave="0"/>"#;
    let before = book(calc);
    assert!(waits(&before));
    let e = both(&before, &set("Data", json!([{ "ref": "A5", "value": 7 }])));
    assert!(waits(&e.bytes));
    // One that is calculated at every edit gets its values with the first.
    let auto = book(r#"<calcPr calcId="191029" calcCompleted="0"/>"#);
    assert!(!waits(&auto));
}

/// The check takes the change of that setting only where the workbook is calculated by hand.
#[test]
fn the_check_refuses_other_changes_of_the_settings() {
    use super::same_settings;
    let el = |s: &str| crate::verifier::xml::parse(s.as_bytes()).unwrap().root;
    let hand = el(r#"<calcPr calcId="1" calcMode="manual"/>"#);
    for (new, same) in [
        (
            r#"<calcPr calcId="1" calcMode="manual" calcCompleted="0"/>"#,
            true,
        ),
        (
            r#"<calcPr calcId="1" calcMode="manual" fullCalcOnLoad="1"/>"#,
            true,
        ),
        (r#"<calcPr calcId="1"/>"#, false),
        (r#"<calcPr calcId="2" calcMode="manual"/>"#, false),
    ] {
        assert_eq!(same_settings(&hand, &el(new)), same, "{new}");
    }
    let auto = el(r#"<calcPr calcId="1"/>"#);
    assert!(!same_settings(
        &auto,
        &el(r#"<calcPr calcId="1" calcCompleted="0"/>"#)
    ));
}

#[test]
fn a_view_with_a_clock_keeps_the_saved_day() {
    use crate::xlsx::view::CellValue;
    let saved = |calc: &str| {
        let mut p = Package::open(book(calc)).unwrap();
        let part = "xl/worksheets/sheet3.xml";
        let xml = p.read_str(part).unwrap().replace("A1+1</f>", "TODAY()</f>");
        p.write(part, xml.into_bytes());
        let day = LocalTime::new(2026, 3, 15, 12, 0, 0);
        let wb = ViewWorkbook::from_bytes(p.save().unwrap()).unwrap();
        let wb = wb.with_clock(day);
        let sheet = wb.sheet("Own").unwrap();
        match sheet.cell(0, 1).unwrap().value {
            CellValue::Number(n) => n,
            _ => panic!("no number"),
        }
    };
    assert_eq!(saved(HAND), 6.0);
    assert_eq!(saved(r#"<calcPr calcId="191029"/>"#), 46_096.0);
}
