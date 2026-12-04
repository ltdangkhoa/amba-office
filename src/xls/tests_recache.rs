//! Fresh cached results after an edit (BIN2): formulas that depend on an edited cell, on the
//! same sheet and on another one, are saved with the recalculated value, and RecalcId asks
//! Excel to recalculate on load.

use serde_json::json;

use super::test_writer::*;
use super::*;
use crate::edit::edit_xls_bytes;
use crate::xlsx::ops::Op;
use crate::xlsx::read::{Formulas, Value as V, Workbook};

const REL: u16 = 0xC000;

fn ref_(row: u16, col: u16) -> Vec<u8> {
    B::new().u8(0x24).u16(row).u16(col | REL).0
}

/// `Sổ`: A1 "x", B1 = 2, C1 = B1&"x" cached "2x", B2 = 3, B3 = SUM(B1:B2) cached 5.
/// `Tổng`: A1 "x", B1 = Sổ!B3*2 cached 10. Globals carry a RecalcId from Excel's engine.
/// Each sheet starts with a shared string: x2t skips the cells before the first one in a
/// sheet without ROW records.
fn book(recalc_id: bool) -> Vec<u8> {
    let mut g = standard_globals();
    g.push(rec(0x01AE, &B::new().u16(2).u16(0x0401).0));
    g.push(rec(
        0x0017,
        &B::new().u16(2).u16(0).u16(0).u16(0).u16(0).u16(1).u16(1).0,
    ));
    g.push(sst(&["x"]));
    g.push(rec(0x00FF, &B::new().u16(8).u32(0).u16(0).u16(0).0));
    if recalc_id {
        g.push(rec(0x01C1, &B::new().u16(0x01C1).u16(0).u32(152_511).0));
    }
    let sum = [
        B::new().u8(0x25).u16(0).u16(1).u16(1 | REL).u16(1 | REL).0,
        vec![0x19, 0x10, 0, 0],
    ]
    .concat();
    let concat = [
        ref_(0, 1),
        B::new().u8(0x17).u8(1).u8(0).raw(b"x").0,
        vec![0x08],
    ]
    .concat();
    let text = [0, 0, 0, 0, 0, 0, 0xFF, 0xFF];
    let other = [
        B::new().u8(0x3A).u16(0).u16(2).u16(1 | REL).0,
        B::new().u8(0x1E).u16(2).0,
        vec![0x05],
    ]
    .concat();
    xls(
        &g,
        &[
            sheet(
                "Sổ",
                vec![
                    label_sst(0, 0, 15, 0),
                    number(0, 1, 15, 2.0),
                    formula_raw(0, 2, 15, &text, 0, &concat),
                    rec(0x0207, &B::new().u16(2).u8(0).raw(b"2x").0),
                    number(1, 1, 15, 3.0),
                    formula(2, 1, 15, 5.0, &sum),
                ],
            ),
            sheet(
                "Tổng",
                vec![label_sst(0, 0, 15, 0), formula(0, 1, 15, 10.0, &other)],
            ),
        ],
    )
}

fn set_b1(v: f64) -> Vec<Op> {
    serde_json::from_value(json!([{
        "op": "set_cells", "sheet": "Sổ", "cells": [{ "ref": "B1", "value": v }]
    }]))
    .unwrap()
}

fn shown(bytes: &[u8], sheet: &str, row: u32, col: u32) -> String {
    let wb = Workbook::from_bytes(convert(bytes).unwrap().xlsx).unwrap();
    let s = wb.sheet(sheet, Formulas::Cached).unwrap();
    let c = s.cell(row, col).expect("cell");
    assert!(
        c.formula.is_some(),
        "{sheet} ({row},{col}) lost its formula"
    );
    match c.value {
        V::Number(n) => n.to_string(),
        V::Text(t) => t.to_string(),
        other => format!("{other:?}"),
    }
}

/// The RecalcId `dwBuild` of a saved file, if it has one.
fn recalc_build(bytes: &[u8]) -> Option<u32> {
    let s = workbook(bytes).unwrap();
    let g = substream(&s, 0).unwrap();
    g.iter()
        .find(|r| r.id == 0x01C1)
        .map(|r| u32::from_le_bytes(r.body(&s)[4..8].try_into().unwrap()))
}

#[test]
fn dependent_formulas_get_fresh_cached_results() {
    let original = book(true);
    assert_eq!(shown(&original, "Sổ", 2, 1), "5");
    let edited = edit_xls_bytes(&original, &set_b1(10.0)).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(shown(&edited.bytes, "Sổ", 2, 1), "13");
    assert_eq!(shown(&edited.bytes, "Sổ", 0, 2), "10x");
    assert_eq!(shown(&edited.bytes, "Tổng", 0, 1), "26");
    assert_eq!(edited.report.formulas_recached, 3);
    assert_eq!(edited.report.sheets_rebuilt, 2);
}

#[test]
fn a_cell_writing_save_asks_excel_to_recalculate_on_load() {
    let original = book(true);
    assert_eq!(recalc_build(&original), Some(152_511));
    let edited = edit_xls_bytes(&original, &set_b1(1.0)).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(recalc_build(&edited.bytes), Some(0));
    // A file without RecalcId gets none added: Excel recalculates it on load already.
    let bare = edit_xls_bytes(&book(false), &set_b1(1.0)).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(recalc_build(&bare.bytes), None);
}

#[test]
fn unchanged_results_keep_their_records() {
    // Same value as before: nothing to refresh, the other sheet is copied as it was.
    let edited = edit_xls_bytes(&book(true), &set_b1(2.0)).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(edited.report.formulas_recached, 0);
    assert_eq!(edited.report.sheets_rebuilt, 1);
}

#[test]
fn the_gate_rejects_a_stale_cached_result() {
    // Undo the refresh in the saved binary: the round trip no longer matches the twin.
    let original = book(true);
    let r = crate::edit::edit_xls_with(
        &original,
        &set_b1(10.0),
        |_| Ok(()),
        |bytes| {
            let at = bytes
                .windows(8)
                .position(|w| w == 13f64.to_le_bytes())
                .expect("fresh total");
            bytes[at..at + 8].copy_from_slice(&5f64.to_le_bytes());
        },
    );
    let err = r.err().expect("rejected");
    assert_eq!(err.code, "gate_bin_rejected");
    assert!(err.reason.contains("cached result"), "{}", err.reason);
}

/// ONLYOFFICE x2t as an independent reader of the refreshed results. Run with
/// `X2T=/path/to/x2t cargo test -- --ignored x2t`.
#[test]
#[ignore = "needs ONLYOFFICE x2t (X2T env var)"]
fn x2t_reads_the_fresh_cached_results() {
    let x2t = std::env::var("X2T").expect("X2T");
    let dir = std::env::temp_dir().join(format!("bin2c-x2t-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let edited = edit_xls_bytes(&book(true), &set_b1(10.0)).unwrap_or_else(|e| panic!("{e}"));
    let (input, output) = (dir.join("edited.xls"), dir.join("edited.xlsx"));
    std::fs::write(&input, &edited.bytes).unwrap();
    let status = std::process::Command::new(&x2t)
        .arg(&input)
        .arg(&output)
        .status()
        .unwrap();
    assert!(status.success(), "x2t failed");
    let wb = Workbook::from_bytes(std::fs::read(&output).unwrap()).unwrap();
    let at = |sheet: &str, row: u32, col: u32| {
        let s = wb.sheet(sheet, Formulas::Cached).unwrap();
        match s.cell(row, col).expect("cell").value {
            V::Number(n) => n.to_string(),
            V::Text(t) => t.to_string(),
            other => format!("{other:?}"),
        }
    };
    assert_eq!(at("Sổ", 2, 1), "13");
    assert_eq!(at("Sổ", 0, 2), "10x");
    assert_eq!(at("Tổng", 0, 1), "26");
    std::fs::remove_dir_all(&dir).ok();
}

/// Globals ids in order.
fn globals_ids(bytes: &[u8]) -> Vec<u16> {
    let s = workbook(bytes).unwrap();
    substream(&s, 0).unwrap().iter().map(|r| r.id).collect()
}

#[test]
fn xfcrc_and_xfext_stay_until_xfs_are_appended_then_go_together() {
    // XFCRC (frtHeader, reserved, cxfs, crc) and one XFExt for XF 15, as Excel 2007+ writes.
    let mut g = standard_globals();
    g.push(rec(
        0x087C,
        &B::new()
            .u16(0x087C)
            .raw(&[0; 10])
            .u16(0)
            .u16(19)
            .u32(0xDEAD_BEEF)
            .0,
    ));
    g.push(rec(
        0x087D,
        &B::new().u16(0x087D).raw(&[0; 14]).u16(15).u16(0).u16(0).0,
    ));
    let book = xls(
        &g,
        &[sheet("Sổ", vec![label_sst_free(), number(0, 1, 15, 2.0)])],
    );
    let has = |b: &[u8], id: u16| globals_ids(b).contains(&id);
    let value: Vec<Op> = serde_json::from_value(json!([{
        "op": "set_cells", "sheet": "Sổ", "cells": [{ "ref": "B1", "value": 3 }]
    }]))
    .unwrap();
    let kept = edit_xls_bytes(&book, &value).unwrap_or_else(|e| panic!("{e}"));
    assert!(has(&kept.bytes, 0x087C) && has(&kept.bytes, 0x087D));
    let fill: Vec<Op> = serde_json::from_value(json!([{
        "op": "set_cells", "sheet": "Sổ", "cells": [{ "ref": "B1", "value": 3 }],
        "style": { "fill": "#FF0000" }
    }]))
    .unwrap();
    let grown = edit_xls_bytes(&book, &fill).unwrap_or_else(|e| panic!("{e}"));
    assert!(grown.report.styles_added > 0);
    assert!(!has(&grown.bytes, 0x087C) && !has(&grown.bytes, 0x087D));
}

/// A sheet's first cell; the fixture has no shared strings, so a blank stands in.
fn label_sst_free() -> Vec<u8> {
    rec(0x0201, &B::new().u16(0).u16(0).u16(15).0)
}
