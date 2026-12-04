//! Cell tables with drawings and notes (BIN22): cell edits where other records sit between
//! the cell records, row/column edits that move notes and drawing anchors, and the gate on
//! a damaged INDEX.

use serde_json::json;

use super::test_writer::*;
use super::*;
use crate::edit::edit_xls_bytes;
use crate::xlsx::ops::Op;
use crate::xlsx::read::{Formulas, Value as V, Workbook};

fn ops(v: serde_json::Value) -> Vec<Op> {
    serde_json::from_value(v).expect("ops")
}

fn reopen(bytes: &[u8]) -> Workbook {
    Workbook::from_bytes(convert(bytes).expect("convert").xlsx).expect("xlsx")
}

fn number_at(wb: &Workbook, row: u32, col: u32) -> Option<f64> {
    let s = wb.sheet("Sổ", Formulas::Cached).unwrap();
    match s.cell(row, col)?.value {
        V::Number(n) => Some(n),
        _ => None,
    }
}

/// A note's text box: TXO and its two CONTINUE records (text, then formatting runs).
fn text_box(text: &str) -> Vec<Vec<u8>> {
    vec![
        rec(
            0x01B6,
            &B::new()
                .u16(0x0212)
                .raw(&[0; 8])
                .u16(text.len() as u16)
                .u16(16)
                .raw(&[0; 4])
                .0,
        ),
        rec(0x003C, &B::new().u8(0).raw(text.as_bytes()).0),
        rec(0x003C, &[0; 16]),
    ]
}

fn drawing_obj() -> Vec<Vec<u8>> {
    vec![
        rec(0x00EC, &[0x0F, 0, 2, 0xF0, 0, 0, 0, 0]),
        rec(
            0x005D,
            &B::new()
                .u16(0x15)
                .u16(0x12)
                .u16(0x19)
                .u16(1)
                .u16(0x4011)
                .raw(&[0; 12])
                .u16(0)
                .u16(0)
                .0,
        ),
    ]
}

fn sheet_stream(out: &[u8]) -> Vec<(u16, Vec<u8>)> {
    let s = workbook(out).unwrap();
    let g = substream(&s, 0).unwrap();
    let b = g.iter().find(|r| r.id == 0x0085).unwrap();
    let at = u32::from_le_bytes(b.body(&s)[..4].try_into().unwrap()) as usize;
    substream(&s, at)
        .unwrap()
        .iter()
        .map(|r| (r.id, r.body(&s).to_vec()))
        .collect()
}

#[test]
fn a_text_box_after_the_cells_is_not_part_of_the_cell_table() {
    let mut records = vec![number(0, 0, 15, 1.0), number(1, 0, 15, 2.0)];
    records.extend(drawing_obj());
    records.extend(text_box("ghi chú"));
    let input = xls(&standard_globals(), &[sheet("Sổ", records)]);
    let set =
        ops(json!([{ "op": "set_cells", "sheet": "Sổ", "cells": [{ "ref": "B1", "value": 5 }] }]));
    let out = edit_xls_bytes(&input, &set)
        .unwrap_or_else(|e| panic!("{e}"))
        .bytes;
    let wb = reopen(&out);
    assert_eq!(number_at(&wb, 0, 1), Some(5.0));
    let ids: Vec<u16> = sheet_stream(&out).iter().map(|r| r.0).collect();
    let txo = ids.iter().position(|&id| id == 0x01B6).unwrap();
    assert_eq!(&ids[txo..txo + 3], [0x01B6, 0x003C, 0x003C]);
}

#[test]
fn cells_on_both_sides_of_a_drawing_are_rebuilt_and_the_drawing_follows_them() {
    let set =
        ops(json!([{ "op": "set_cells", "sheet": "Sổ", "cells": [{ "ref": "B2", "value": 7 }] }]));
    let out = edit_xls_bytes(&interleaved_book(), &set)
        .unwrap_or_else(|e| panic!("{e}"))
        .bytes;
    let wb = reopen(&out);
    assert_eq!(number_at(&wb, 0, 0), Some(1.0));
    assert_eq!(number_at(&wb, 1, 1), Some(7.0));
    assert_eq!(number_at(&wb, 40, 0), Some(2.0));
    let ids: Vec<u16> = sheet_stream(&out).iter().map(|r| r.0).collect();
    let last_cell = ids.iter().rposition(|&id| id == 0x0203).unwrap();
    let drawing = ids.iter().position(|&id| id == 0x00EC).unwrap();
    assert!(drawing > last_cell, "{ids:04X?}");
}

#[test]
fn a_dimensions_record_inside_the_cell_table_is_still_refused() {
    let records = vec![
        number(0, 0, 15, 1.0),
        rec(0x0200, &[0; 14]),
        number(1, 0, 15, 2.0),
    ];
    let input = xls(&standard_globals(), &[sheet("Sổ", records)]);
    let set =
        ops(json!([{ "op": "set_cells", "sheet": "Sổ", "cells": [{ "ref": "B1", "value": 5 }] }]));
    let e = edit_xls_bytes(&input, &set).err().expect("refused");
    assert_eq!(e.code, "xls_edit_unsupported");
    assert!(e.reason.contains("0x0200"), "{}", e.reason);
}

/// The picture book (shapes on rows 1–4, 1–3 and 7–8) with a note on B2.
fn noted_pictures(extra: Vec<Vec<u8>>) -> Vec<u8> {
    noted_picture_book(&crate::ppt::test_writer::png(), extra)
}

fn notes(out: &[u8]) -> Vec<(u16, u16)> {
    sheet_stream(out)
        .iter()
        .filter(|r| r.0 == 0x001C)
        .map(|r| {
            let b = &r.1;
            (
                u16::from_le_bytes([b[0], b[1]]),
                u16::from_le_bytes([b[2], b[3]]),
            )
        })
        .collect()
}

fn pictures(out: &[u8]) -> Vec<[u32; 4]> {
    let xlsx = convert(out).unwrap().xlsx;
    crate::gate_bin_drawing::picture_cells(&xlsx).unwrap()["Hình"].clone()
}

#[test]
fn a_note_and_pictures_follow_an_inserted_row_and_column() {
    let input = noted_pictures(vec![]);
    assert_eq!(pictures(&input), [[1, 1, 3, 4], [5, 1, 6, 3], [1, 7, 2, 8]]);
    let out = edit_xls_bytes(
        &input,
        &ops(json!([{ "op": "insert_rows", "sheet": "Hình", "before": 2, "count": 1 }])),
    )
    .unwrap_or_else(|e| panic!("{e}"))
    .bytes;
    assert_eq!(notes(&out), [(2, 1)]);
    assert_eq!(pictures(&out), [[1, 2, 3, 5], [5, 2, 6, 4], [1, 8, 2, 9]]);
    let out = edit_xls_bytes(
        &out,
        &ops(json!([{ "op": "insert_cols", "sheet": "Hình", "before": "B", "count": 2 }])),
    )
    .unwrap_or_else(|e| panic!("{e}"))
    .bytes;
    assert_eq!(notes(&out), [(2, 3)]);
    assert_eq!(pictures(&out), [[3, 2, 5, 5], [7, 2, 8, 4], [3, 8, 4, 9]]);
}

#[test]
fn deleting_rows_shrinks_a_picture_and_refuses_to_drop_a_note() {
    let input = noted_pictures(vec![]);
    let out = edit_xls_bytes(
        &input,
        &ops(json!([{ "op": "delete_rows", "sheet": "Hình", "from": 3, "count": 2 }])),
    )
    .unwrap_or_else(|e| panic!("{e}"))
    .bytes;
    assert_eq!(notes(&out), [(1, 1)]);
    assert_eq!(pictures(&out), [[1, 1, 3, 2], [5, 1, 6, 2], [1, 5, 2, 6]]);
    let e = edit_xls_bytes(
        &input,
        &ops(json!([{ "op": "delete_rows", "sheet": "Hình", "from": 2, "count": 1 }])),
    )
    .err()
    .expect("refused");
    assert_eq!(e.code, "xls_structure_unsupported");
    assert!(e.reason.contains("note on a deleted row"), "{}", e.reason);
}

#[test]
fn an_object_with_an_unknown_sub_record_is_refused() {
    // OBJ: ftCmo of a list box (object type 0x12), then a reserved sub-record (0x05), which
    // may hold a reference (BIN28 moves the known formula sub-records).
    let control = rec(
        0x005D,
        &B::new()
            .u16(0x15)
            .u16(0x12)
            .u16(0x12)
            .u16(9)
            .u16(0)
            .raw(&[0; 12])
            .u16(0x05)
            .u16(4)
            .raw(&[0; 4])
            .0,
    );
    let e = edit_xls_bytes(
        &noted_pictures(vec![control]),
        &ops(json!([{ "op": "insert_rows", "sheet": "Hình", "before": 1, "count": 1 }])),
    )
    .err()
    .expect("refused");
    assert!(e.reason.contains("form controls"), "{}", e.reason);
}

#[test]
fn client_anchors_are_found_under_a_container_whose_length_is_wrong() {
    let mut d = B::new().u16(0x000F).u16(0xF002).u32(9999).0;
    d.extend(B::new().u16(0x000F).u16(0xF004).u32(30).0);
    d.extend(B::new().u16(0).u16(0xF010).u32(18).raw(&[7; 18]).0);
    assert_eq!(anchors::client_anchors(&d), Ok(vec![24]));
    d.truncate(d.len() - 1);
    assert!(anchors::client_anchors(&d).is_err());
}

/// Rewrites the output's Workbook stream with `f`.
fn tampered(f: impl Fn(&mut Vec<u8>)) -> impl Fn(&mut Vec<u8>) {
    move |bytes: &mut Vec<u8>| {
        let mut s = workbook(bytes).unwrap();
        f(&mut s);
        let mut w = crate::cfb::Writer::new();
        w.stream("Workbook", s);
        *bytes = w.finish().unwrap();
    }
}

#[test]
fn the_gate_rejects_a_note_or_an_anchor_left_behind() {
    let insert = ops(json!([{ "op": "insert_rows", "sheet": "Hình", "before": 2, "count": 1 }]));
    let input = noted_pictures(vec![]);
    // The moved note (row 2) put back on row 1.
    let note = tampered(|s| {
        let at = s
            .windows(8)
            .position(|w| w[..2] == [0x1C, 0] && w[4..] == [2, 0, 1, 0])
            .unwrap();
        s[at + 4] = 1;
    });
    let e = crate::edit::edit_xls_with(&input, &insert, |_| Ok(()), note)
        .err()
        .expect("rejected");
    assert_eq!(e.code, "gate_bin_rejected");
    assert!(e.reason.contains("notes at"), "{}", e.reason);
    // The first picture's top row (moved to 2) put back on row 1.
    let anchor = tampered(|s| {
        let moved = [1, 0, 0, 0, 2, 0, 0, 0, 3, 0, 0, 2, 5, 0];
        let at = s.windows(moved.len()).position(|w| w == moved).unwrap();
        s[at + 4] = 1;
    });
    let e = crate::edit::edit_xls_with(&input, &insert, |_| Ok(()), anchor)
        .err()
        .expect("rejected");
    assert!(e.reason.contains("shapes anchored"), "{}", e.reason);
    assert!(e.reason.contains("pictures on cells"), "{}", e.reason);
}

#[test]
fn an_index_the_original_had_damaged_is_no_finding_but_a_new_error_is() {
    // Data's INDEX points at offset 5, not a DBCELL; Sổ has a valid row block.
    let data = vec![biff_write::index(0, 1, 0, &[5]), number(0, 0, 15, 9.0)];
    let main = vec![
        biff_write::index(0, 1, 0, &[]),
        number(0, 0, 15, 1.0),
        biff_write::dbcell(0, &[0]),
    ];
    let input = xls(
        &standard_globals(),
        &[sheet("Sổ", main), sheet("Data", data)],
    );
    let set =
        ops(json!([{ "op": "set_cells", "sheet": "Sổ", "cells": [{ "ref": "B1", "value": 5 }] }]));
    edit_xls_bytes(&input, &set).unwrap_or_else(|e| panic!("{e}"));
    // Sổ's rebuilt INDEX pointing one byte past its DBCELL is still caught.
    let off = tampered(|s| {
        let g = substream(s, 0).unwrap();
        let b = g.iter().find(|r| r.id == 0x0085).unwrap();
        let at = u32::from_le_bytes(b.body(s)[..4].try_into().unwrap()) as usize;
        let ix = substream(s, at)
            .unwrap()
            .into_iter()
            .find(|r| r.id == 0x020B)
            .unwrap();
        s[ix.start + 20] += 1;
    });
    let e = crate::edit::edit_xls_with(&input, &set, |_| Ok(()), off)
        .err()
        .expect("rejected");
    assert!(e.reason.contains("not a DBCELL"), "{}", e.reason);
    assert_eq!(e.reason.matches("not a DBCELL").count(), 1, "{}", e.reason);
}
