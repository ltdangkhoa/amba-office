//! Column widths, row heights and frozen panes saved into `.xls` (BIN2).

use serde_json::json;

use super::layout_out::{self as lo, Col, Row};
use super::test_writer::*;
use super::*;
use crate::edit::edit_xls_bytes;
use crate::xlsx::ops::Op;

fn ops(v: serde_json::Value) -> Vec<Op> {
    serde_json::from_value(v).expect("ops")
}

/// `Sổ` with DEFCOLWIDTH, a COLINFO for B (outline level 1), ROW records for rows 1-2 (row 2
/// 30 pt), cells, WINDOW2 and a SELECTION; `Data` untouched.
fn book() -> Vec<u8> {
    let row = |r: u16, h: u16, grbit: u32| {
        rec(
            0x0208,
            &B::new()
                .u16(r)
                .u16(0)
                .u16(2)
                .u16(h)
                .u16(0)
                .u16(0)
                .u32(grbit)
                .0,
        )
    };
    let main = vec![
        rec(0x0225, &B::new().u16(0).u16(255).0),
        rec(0x0055, &B::new().u16(8).0),
        rec(
            0x007D,
            &B::new()
                .u16(1)
                .u16(1)
                .u16(12 * 256)
                .u16(15)
                .u16(0x0102)
                .u16(0)
                .0,
        ),
        rec(0x0200, &B::new().u32(0).u32(2).u16(0).u16(2).u16(0).0),
        row(0, 255, 0x000F_0100),
        row(1, 600, 0x000F_0140),
        number(0, 0, 15, 1.0),
        number(0, 1, 15, 2.0),
        number(1, 0, 15, 3.0),
        rec(
            0x023E,
            &B::new()
                .u16(0x06B6)
                .u16(0)
                .u16(0)
                .u32(0x40)
                .u16(0)
                .u16(0)
                .u32(0)
                .0,
        ),
        rec(
            0x001D,
            &B::new()
                .u8(3)
                .u16(0)
                .u16(0)
                .u16(0)
                .u16(1)
                .u16(0)
                .u16(0)
                .u8(0)
                .u8(0)
                .0,
        ),
    ];
    let mut g = standard_globals();
    g.push(sst(&["x"]));
    xls(
        &g,
        &[
            sheet("Sổ", main),
            sheet("Data", vec![number(0, 0, 15, 7.0)]),
        ],
    )
}

fn layout(bytes: &[u8], sheet: usize) -> lo::Layout {
    let x = convert(bytes).unwrap().xlsx;
    lo::of_sheet(&x, Some(&format!("xl/worksheets/sheet{}.xml", sheet + 1)))
}

fn ids(bytes: &[u8], sheet: usize) -> Vec<u16> {
    let s = workbook(bytes).unwrap();
    let g = substream(&s, 0).unwrap();
    let at = g.iter().filter(|r| r.id == 0x0085).nth(sheet).unwrap();
    let at = u32::from_le_bytes(at.body(&s)[..4].try_into().unwrap()) as usize;
    substream(&s, at).unwrap().iter().map(|r| r.id).collect()
}

#[test]
fn widths_heights_and_freeze_save_into_the_xls() {
    let original = book();
    let before = layout(&original, 0);
    assert_eq!(before.cols[&1].width, 12.0);
    assert_eq!(before.rows[&1].height, Some(30.0));
    let mut batch = ops(json!([
        { "op": "set_col_width", "sheet": "Sổ", "cols": { "A": 20.5, "B": 15 } },
        { "op": "set_freeze", "sheet": "Sổ", "rows": 1, "cols": 1 }
    ]));
    batch.push(Op::SetRowHeight {
        sheet: "Sổ".into(),
        rows: [(1, Some(24.0)), (2, None), (5, Some(40.0))].into(),
    });
    let edited = edit_xls_bytes(&original, &batch).unwrap_or_else(|e| panic!("{e}"));
    let after = layout(&edited.bytes, 0);
    assert_eq!(
        after.cols[&0],
        Col {
            width: 20.5,
            style: 15,
            hidden: false
        }
    ); // xlsx default 0 → cell XF 15
    assert_eq!(after.cols[&1].width, 15.0);
    assert_eq!(
        after.rows.get(&0),
        Some(&Row {
            height: Some(24.0),
            hidden: false,
            style: None
        })
    );
    assert_eq!(after.rows.get(&1), None, "row 2 back to automatic");
    assert_eq!(after.rows[&4].height, Some(40.0));
    assert_eq!(after.frozen, Some((1, 1)));
    // B keeps its outline level; the frozen sheet has a PANE and no stale SELECTION.
    let s = workbook(&edited.bytes).unwrap();
    let info = s
        .windows(6)
        .position(|w| w[..4] == [0x7D, 0, 12, 0] && w[4..6] == [1, 0])
        .map(|i| u16::from_le_bytes([s[i + 12], s[i + 13]]));
    assert_eq!(info, Some(0x0102));
    let main = ids(&edited.bytes, 0);
    assert!(main.contains(&0x0041) && !main.contains(&0x001D));
    // The other sheet is copied as it was.
    assert_eq!(ids(&edited.bytes, 1), ids(&original, 1));
    assert_eq!(layout(&edited.bytes, 1), layout(&original, 1));
}

#[test]
fn unfreezing_removes_the_pane_and_a_hidden_column_stays_hidden() {
    let frozen = edit_xls_bytes(
        &book(),
        &ops(json!([{ "op": "set_freeze", "sheet": "Sổ", "rows": 2, "cols": 0 }])),
    )
    .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(layout(&frozen.bytes, 0).frozen, Some((0, 2)));
    let thawed = edit_xls_bytes(
        &frozen.bytes,
        &ops(json!([
            { "op": "set_freeze", "sheet": "Sổ", "rows": 0, "cols": 0 },
            { "op": "set_col_width", "sheet": "Sổ", "cols": { "C": 0 } }
        ])),
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let l = layout(&thawed.bytes, 0);
    assert_eq!(l.frozen, None);
    assert!(l.cols[&2].hidden);
    assert!(!ids(&thawed.bytes, 0).contains(&0x0041));
}

#[test]
fn a_value_edit_leaves_the_layout_records_alone() {
    let original = book();
    let edited = edit_xls_bytes(
        &original,
        &ops(json!([{ "op": "set_cells", "sheet": "Sổ", "cells": [{ "ref": "A1", "value": 9 }] }])),
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let layout_ids = |b: &[u8]| -> Vec<u16> {
        ids(b, 0)
            .into_iter()
            .filter(|id| matches!(id, 0x007D | 0x023E | 0x0041 | 0x001D | 0x0208))
            .collect()
    };
    assert_eq!(layout_ids(&edited.bytes), layout_ids(&original));
    assert_eq!(layout(&edited.bytes, 0), layout(&original, 0));
}

#[test]
fn the_gate_rejects_a_width_the_binary_does_not_carry() {
    let r = crate::edit::edit_xls_with(
        &book(),
        &ops(json!([{ "op": "set_col_width", "sheet": "Sổ", "cols": { "A": 20.5 } }])),
        |_| Ok(()),
        |bytes| {
            // COLINFO for A..A: rewind its width to 8 characters.
            let at = bytes
                .windows(8)
                .position(|w| w == [0x7D, 0, 12, 0, 0, 0, 0, 0])
                .expect("COLINFO A");
            bytes[at + 8..at + 10].copy_from_slice(&(8u16 * 256).to_le_bytes());
        },
    );
    let err = r.err().expect("rejected");
    assert_eq!(err.code, "gate_bin_rejected");
    assert!(err.reason.contains("column widths"), "{}", err.reason);
}

#[test]
fn a_sheet_without_window2_takes_sizes_and_a_freeze() {
    let mut batch = ops(json!([{ "op": "set_col_width", "sheet": "Sổ", "cols": { "A": 22 } }]));
    batch.push(Op::SetRowHeight {
        sheet: "Sổ".into(),
        rows: [(1, Some(33.0))].into(),
    });
    let edited = edit_xls_bytes(&sample_book(), &batch).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(layout(&edited.bytes, 0).rows[&0].height, Some(33.0));
    // Its sheets have no WINDOW2: freezing adds one with the PANE.
    let freeze = ops(json!([{ "op": "set_freeze", "sheet": "Sổ", "rows": 1, "cols": 1 }]));
    let frozen = edit_xls_bytes(&edited.bytes, &freeze).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(layout(&frozen.bytes, 0).frozen, Some((1, 1)));
}

/// The records of sheet `sheet` of a saved `.xls`: (id, body).
fn sheet_records(bytes: &[u8], sheet: usize) -> Vec<(u16, Vec<u8>)> {
    let s = workbook(bytes).unwrap();
    let g = substream(&s, 0).unwrap();
    let at = g.iter().filter(|r| r.id == 0x0085).nth(sheet).unwrap();
    let at = u32::from_le_bytes(at.body(&s)[..4].try_into().unwrap()) as usize;
    substream(&s, at)
        .unwrap()
        .iter()
        .map(|r| (r.id, r.body(&s).to_vec()))
        .collect()
}

/// A whole-column and a whole-row format are written as Excel writes them: COLINFO `ixfe`
/// and ROW `ixfe` with `fGhostDirty`, both naming the twin's cell XF.
#[test]
fn column_and_row_formats_save_as_colinfo_and_row_ixfe() {
    let original = book();
    let edited = edit_xls_bytes(
        &original,
        &ops(json!([
            { "op": "set_format", "sheet": "Sổ", "range": "D:D", "style": { "bold": true } },
            { "op": "set_format", "sheet": "Sổ", "range": "8:8", "style": { "italic": true } }
        ])),
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let recs = sheet_records(&edited.bytes, 0);
    let u16_at = |b: &[u8], i: usize| u16::from_le_bytes([b[i], b[i + 1]]);
    let col = recs
        .iter()
        .find(|(id, b)| *id == 0x007D && u16_at(b, 0) <= 3 && u16_at(b, 2) >= 3)
        .expect("a COLINFO for D");
    assert_ne!(u16_at(&col.1, 6), 15, "D has a format of its own");
    let row = recs
        .iter()
        .find(|(id, b)| *id == 0x0208 && u16_at(b, 0) == 7)
        .expect("a ROW for row 8");
    let grbit = u32::from_le_bytes(row.1[12..16].try_into().unwrap());
    assert_ne!(grbit & 0x80, 0, "fGhostDirty");
    assert_ne!(grbit >> 16 & 0x0FFF, 15, "row 8 has a format of its own");
    let after = layout(&edited.bytes, 0);
    let twin = edited.twin.bytes.clone();
    let want = lo::of_sheet(&twin, Some("xl/worksheets/sheet1.xml"));
    assert_eq!(want.cols[&3].style, u16_at(&col.1, 6));
    assert_eq!(after.cols[&3].style, u16_at(&col.1, 6));
    assert_eq!(after.rows[&7].style, Some((grbit >> 16 & 0x0FFF) as u16));
}

/// Default sizes: DEFAULTROWHEIGHT with `fUnsynced`, DEFCOLWIDTH and STANDARDWIDTH, and a
/// row with an automatic height takes the new default.
#[test]
fn default_sizes_save_as_defaultrowheight_and_standardwidth() {
    let original = book();
    let edited = edit_xls_bytes(
        &original,
        &ops(json!([
            { "op": "set_default_size", "sheet": "Sổ", "row_height": 21, "col_width": 12.5 }
        ])),
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let recs = sheet_records(&edited.bytes, 0);
    let body = |id: u16| {
        let found: Vec<&Vec<u8>> = recs.iter().filter(|r| r.0 == id).map(|r| &r.1).collect();
        assert_eq!(found.len(), 1, "one record 0x{id:04X}");
        found[0].clone()
    };
    let rh = body(0x0225);
    assert_eq!(rh[0] & 0x03, 0x01, "fUnsynced, not fDyZero");
    assert_eq!(u16::from_le_bytes([rh[2], rh[3]]), 420);
    assert_eq!(body(0x0099), 3200u16.to_le_bytes().to_vec(), "12.5 × 256");
    assert_eq!(body(0x0055), 12u16.to_le_bytes().to_vec());
    for (id, b) in &recs {
        if *id == 0x0208 && b[12] & 0x40 == 0 {
            assert_eq!(
                u16::from_le_bytes([b[6], b[7]]),
                420,
                "automatic rows follow"
            );
        }
    }
    let after = layout(&edited.bytes, 0);
    assert_eq!(after.default_height, Some(21.0));
    assert_eq!(after.default_width, Some(12.5));
    assert!(after.rows.values().all(|r| r.height.is_none() || r.hidden));
}
