//! Row and column edits on `.xlsb` sheets with pictures, charts and tables (BIN32): anchors,
//! chart series and table ranges follow the cells, the binary index goes, and the gate
//! rejects any of them left behind.

use serde_json::json;

use super::objects_out;
use super::save::entries;
use super::test_writer::*;
use crate::edit::{edit_xlsb_bytes, edit_xlsb_with};
use crate::verifier::refs::{Axis, RefEdit};
use crate::xlsx::ops::Op;

const S1: &str = "Doanh thu";
const MS_REL: &str = "http://schemas.microsoft.com/office/2006/relationships";

/// [`sample`] with [`objects`] on its first sheet and a binary index.
fn book() -> Vec<u8> {
    let mut s1 = sample_sheet1();
    let mut rels = Vec::new();
    let mut extra = objects(&mut s1, &mut rels);
    rels.push((
        "rId9".into(),
        format!("{MS_REL}/xlBinaryIndex"),
        "binaryIndex1.bin".into(),
    ));
    let base = package(
        &workbook_part(&sample_book()),
        &styles_part(&sample_styles()),
        Some(&sst_part(&SAMPLE_STRINGS)),
        &[sheet_part(&s1), sheet_part(&sample_sheet2())],
    );
    let mut parts = entries(&base).expect("the sample package");
    object_types(
        &mut parts[0].1,
        "<Override PartName=\"/xl/worksheets/binaryIndex1.bin\" ContentType=\"application/vnd.ms-excel.binIndexWs\"/>",
    );
    extra.push(("xl/worksheets/binaryIndex1.bin".into(), vec![0x95, 0x04, 0]));
    extra.push((
        "xl/worksheets/_rels/sheet1.bin.rels".into(),
        rels_part(&rels),
    ));
    parts.extend(extra);
    zip_parts(&parts)
}

fn ops(v: serde_json::Value) -> Vec<Op> {
    serde_json::from_value(v).expect("ops")
}

fn part(bytes: &[u8], name: &str) -> Option<Vec<u8>> {
    entries(bytes)
        .unwrap()
        .into_iter()
        .find(|e| e.0 == name)
        .map(|e| e.1)
}

fn text(bytes: &[u8], name: &str) -> String {
    String::from_utf8(part(bytes, name).unwrap()).unwrap()
}

fn table_range(bytes: &[u8]) -> [u32; 4] {
    let t = part(bytes, "xl/tables/table1.bin").unwrap();
    // Record type 0x0157 (two bytes) and a one-byte length.
    let u = |i: usize| u32::from_le_bytes(t[3 + i..7 + i].try_into().unwrap());
    [u(0), u(4), u(8), u(12)]
}

fn refusal(book: &[u8], v: serde_json::Value) -> String {
    match edit_xlsb_bytes(book, &ops(v)) {
        Ok(_) => panic!("the edit saved"),
        Err(e) => format!("{}: {}", e.code, e.reason),
    }
}

#[test]
fn inserting_a_row_moves_pictures_charts_and_tables() {
    let book = book();
    let out = edit_xlsb_bytes(
        &book,
        &ops(json!([{ "op": "insert_rows", "sheet": S1, "before": 3, "count": 1 }])),
    )
    .unwrap_or_else(|e| panic!("{}: {}", e.code, e.reason))
    .bytes;
    let d = text(&out, "xl/drawings/drawing1.xml");
    assert_eq!(
        d,
        drawing(&[anchor(1, 5, "<xdr:pic/>"), anchor(7, 12, FRAME),])
    );
    assert_eq!(
        text(&out, "xl/charts/chart1.xml"),
        chart("'Doanh thu'!$B$2:$B$5")
    );
    assert_eq!(table_range(&out), [0, 4, 0, 1]);
    // The binary index goes with its relationship and content type.
    assert!(part(&out, "xl/worksheets/binaryIndex1.bin").is_none());
    let r = text(&out, "xl/worksheets/_rels/sheet1.bin.rels");
    assert!(!r.contains("xlBinaryIndex") && r.contains("drawing1.xml"));
    assert!(!text(&out, "[Content_Types].xml").contains("binaryIndex1"));
    // Unrelated parts stay byte-identical.
    for p in [
        "xl/drawings/_rels/drawing1.xml.rels",
        "xl/worksheets/sheet2.bin",
    ] {
        assert_eq!(part(&out, p), part(&book, p), "{p}");
    }
}

#[test]
fn deleting_rows_shrinks_a_picture_on_them_and_refuses_the_header_row() {
    let book = book();
    let out = edit_xlsb_bytes(
        &book,
        &ops(json!([{ "op": "delete_rows", "sheet": S1, "from": 7, "count": 6 }])),
    )
    .unwrap_or_else(|e| panic!("{}: {}", e.code, e.reason))
    .bytes;
    let d = text(&out, "xl/drawings/drawing1.xml");
    assert!(d.contains("<xdr:row>6</xdr:row><xdr:rowOff>25400</xdr:rowOff></xdr:from><xdr:to><xdr:col>6</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>6</xdr:row>"), "{d}");
    assert_eq!(table_range(&out), table_range(&book));
    let why = refusal(
        &book,
        json!([{ "op": "delete_rows", "sheet": S1, "from": 1, "count": 1 }]),
    );
    assert!(why.contains("the header row of a table"), "{why}");
    let why = refusal(
        &book,
        json!([{ "op": "insert_cols", "sheet": S1, "before": "B", "count": 1 }]),
    );
    assert!(why.contains("columns of a table"), "{why}");
}

#[test]
fn the_gate_rejects_objects_left_behind() {
    let book = book();
    let insert = ops(json!([{ "op": "insert_rows", "sheet": S1, "before": 3, "count": 1 }]));
    for name in [
        "xl/drawings/drawing1.xml",
        "xl/charts/chart1.xml",
        "xl/tables/table1.bin",
    ] {
        let r = edit_xlsb_with(
            &book,
            &insert,
            |_| Ok(()),
            |bytes| {
                let orig = part(&book, name).unwrap();
                let mut parts = entries(bytes).unwrap();
                parts
                    .iter_mut()
                    .filter(|p| p.0 == name)
                    .for_each(|p| p.1 = orig.clone());
                *bytes = zip_parts(&parts);
            },
        );
        assert_eq!(r.err().map(|e| e.code), Some("gate_bin_rejected"), "{name}");
    }
}

#[test]
fn anchor_and_chart_text_changes_only_the_numbers() {
    let edit = RefEdit::Insert {
        sheet: S1.into(),
        axis: Axis::Col,
        at: 4,
        n: 2,
    };
    let before = drawing(&[anchor(1, 4, "<xdr:pic/>")]);
    let after = objects_out::moved_anchors(&before, &edit).unwrap();
    assert_eq!(
        after,
        before.replace("<xdr:col>6</xdr:col>", "<xdr:col>8</xdr:col>")
    );
    assert!(objects_out::anchors_follow(&before, &after, std::slice::from_ref(&edit)).is_ok());
    assert!(objects_out::anchors_follow(&before, &before, std::slice::from_ref(&edit)).is_err());
    let c = chart("Other!$E$1:$E$3");
    assert!(objects_out::moved_chart(&c, &edit).is_none());
    let c = chart("'Doanh thu'!$E$1:$F$3");
    let moved = objects_out::moved_chart(&c, &edit).unwrap();
    assert_eq!(moved, chart("'Doanh thu'!$G$1:$H$3"));
    assert!(objects_out::chart_follows(&c, &moved, &[edit]).is_ok());
}

#[test]
fn a_row_keeps_its_descent_block_when_rows_move() {
    // Excel writes BrtACBegin, BrtRwDescent, BrtACEnd before each row header.
    let block = [
        rec(0x0025, &[1, 0, 0, 0x10, 0, 0x80]),
        rec(0x0400, &[0x0B, 0]),
        mark(0x0026),
    ];
    let mut s1 = sample_sheet1();
    s1.data = s1
        .data
        .into_iter()
        .flat_map(|r| {
            let mut v = if r.first() == Some(&0) {
                block.to_vec()
            } else {
                Vec::new()
            };
            v.push(r);
            v
        })
        .collect();
    let rows = s1.data.iter().filter(|r| r.first() == Some(&0)).count();
    let book = package(
        &workbook_part(&sample_book()),
        &styles_part(&sample_styles()),
        Some(&sst_part(&SAMPLE_STRINGS)),
        &[sheet_part(&s1), sheet_part(&sample_sheet2())],
    );
    let out = edit_xlsb_bytes(
        &book,
        &ops(json!([
            { "op": "insert_rows", "sheet": S1, "before": 1, "count": 1 },
            { "op": "delete_rows", "sheet": S1, "from": 3, "count": 1 }
        ])),
    )
    .unwrap_or_else(|e| panic!("{}: {}", e.code, e.reason))
    .bytes;
    let sheet = part(&out, "xl/worksheets/sheet1.bin").unwrap();
    let kinds: Vec<u16> = super::records::all(&sheet)
        .unwrap()
        .iter()
        .map(|r| r.rt)
        .collect();
    assert_eq!(kinds.iter().filter(|&&t| t == 0x0400).count(), rows - 1);
    for (i, t) in kinds.iter().enumerate() {
        if *t == 0x0026 {
            assert_eq!(kinds[i + 1], 0x0000, "a descent block without its row");
        }
    }
}

#[test]
fn a_cell_save_drops_the_binary_index_and_the_gate_rejects_a_stale_one() {
    let book = book();
    let set = ops(json!([
        { "op": "set_cells", "sheet": S1, "cells": [{ "ref": "B2", "value": 7 }] }
    ]));
    let out = edit_xlsb_bytes(&book, &set)
        .unwrap_or_else(|e| panic!("{}: {}", e.code, e.reason))
        .bytes;
    assert!(part(&out, "xl/worksheets/binaryIndex1.bin").is_none());
    let r = text(&out, "xl/worksheets/_rels/sheet1.bin.rels");
    assert!(!r.contains("xlBinaryIndex") && r.contains("drawing1.xml"));
    assert!(!text(&out, "[Content_Types].xml").contains("binaryIndex1"));
    // Nothing else moves: the drawing stays byte-identical.
    let d = "xl/drawings/drawing1.xml";
    assert_eq!(part(&out, d), part(&book, d));
    // A save that keeps the index beside the re-encoded sheet is refused.
    let kept = edit_xlsb_with(
        &book,
        &set,
        |_| Ok(()),
        |bytes| {
            let index = "xl/worksheets/binaryIndex1.bin";
            let mut parts = entries(bytes).unwrap();
            parts.push((index.into(), part(&book, index).unwrap()));
            *bytes = zip_parts(&parts);
        },
    );
    assert_eq!(kept.err().map(|e| e.code), Some("gate_bin_rejected"));
}

/// [`sample`] with phonetic settings (`phonetic`, the record body) and cell metadata before
/// B4 and E4 on its first sheet.
fn with_metadata(phonetic: &[u8]) -> Vec<u8> {
    let mut s1 = sample_sheet1();
    let meta = rec(0x0031, &1u32.to_le_bytes());
    let at = |data: &[Vec<u8>], cell: &Vec<u8>| data.iter().position(|r| r == cell).unwrap();
    for cell in [error(4, 0, 0x07), real(1, 0, -3.25)] {
        let i = at(&s1.data, &cell);
        s1.data.insert(i, meta.clone());
    }
    s1.tail.push(rec(0x0219, phonetic));
    package(
        &workbook_part(&sample_book()),
        &styles_part(&sample_styles()),
        Some(&sst_part(&SAMPLE_STRINGS)),
        &[sheet_part(&s1), sheet_part(&sample_sheet2())],
    )
}

/// Record types of the first sheet; whether each cell metadata record precedes a cell.
fn metas(bytes: &[u8]) -> (usize, bool) {
    let sheet = part(bytes, "xl/worksheets/sheet1.bin").unwrap();
    let kinds: Vec<u16> = super::records::all(&sheet)
        .unwrap()
        .iter()
        .map(|r| r.rt)
        .collect();
    let n = kinds.iter().filter(|&&t| t == 0x0031).count();
    let placed = kinds
        .windows(2)
        .all(|w| w[0] != 0x0031 || matches!(w[1], 0x0001..=0x0012));
    (n, placed)
}

#[test]
fn cell_metadata_goes_with_its_cell_and_phonetic_settings_stay() {
    let phonetic = [0, 0, 3, 0, 0, 0, 1, 0, 0, 0];
    let book = with_metadata(&phonetic);
    let save = |v: serde_json::Value| {
        edit_xlsb_bytes(&book, &ops(v))
            .unwrap_or_else(|e| panic!("{}: {}", e.code, e.reason))
            .bytes
    };
    let out = save(json!([{ "op": "insert_rows", "sheet": S1, "before": 2, "count": 1 }]));
    assert_eq!(metas(&out), (2, true));
    let sheet = part(&out, "xl/worksheets/sheet1.bin").unwrap();
    let kept = rec(0x0219, &phonetic);
    assert!(sheet.windows(kept.len()).any(|w| w == kept));
    let out = save(json!([{ "op": "delete_rows", "sheet": S1, "from": 4, "count": 1 }]));
    assert_eq!(metas(&out), (0, true));
    let out = save(json!([{ "op": "delete_cols", "sheet": S1, "from": "E", "count": 1 }]));
    assert_eq!(metas(&out), (1, true));
    // A longer body would hold cell ranges, which are not moved.
    let why = refusal(
        &with_metadata(&[0; 14]),
        json!([{ "op": "insert_rows", "sheet": S1, "before": 2, "count": 1 }]),
    );
    assert!(why.contains("phonetic settings with cell ranges"), "{why}");
}
