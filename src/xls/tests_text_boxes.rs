//! Text boxes and simple shapes on `.xls` worksheets (X2P-F4): OBJ and TXO records become
//! shapes of the twin's drawing, drawn by the grid and kept by a save.

use serde_json::json;

use super::test_writer::*;
use super::*;
use crate::display::Item;
use crate::edit::edit_xls_bytes;
use crate::numfmt::Locale;
use crate::text::FontLibrary;
use crate::xlsx::ops::Op;
use crate::xlsx::test_support::part_text;
use crate::xlsx::view::{sheet_layout, SheetChart, ViewWorkbook};

fn drawn(xlsx: Vec<u8>) -> Vec<SheetChart> {
    let wb = ViewWorkbook::from_bytes(xlsx).unwrap();
    let sheet = wb.sheet_at(0).unwrap();
    wb.sheet_charts(
        0,
        &sheet_layout(&sheet),
        &FontLibrary::bundled(),
        Locale::EnUs,
    )
    .unwrap()
}

fn text_of(c: &SheetChart) -> String {
    c.list
        .items
        .iter()
        .filter_map(|i| match i {
            Item::Glyphs(g) => Some(g.text.as_str()),
            _ => None,
        })
        .collect()
}

#[test]
fn text_boxes_and_ovals_reach_the_twin_drawing() {
    let c = convert(&text_box_book()).unwrap();
    assert_eq!((c.report.pictures, c.report.shapes_left), (2, 0));
    let d = part_text(&c.xlsx, "xl/drawings/drawing1.xml");
    assert!(d.contains("<xdr:cNvSpPr txBox=\"1\"/>"), "{d}");
    assert!(d.contains("<a:t>Xin chào</a:t>") && d.contains("<a:t>Excel 97</a:t>"));
    assert!(d.contains("algn=\"ctr\"") && d.contains("anchor=\"ctr\""));
    assert!(d.contains("CCFFFF") && d.contains("prst=\"ellipse\""));
    assert!(d.contains("<xdr:from><xdr:col>5</xdr:col>"));
}

#[test]
fn the_grid_draws_the_text_box_and_a_save_keeps_it() {
    let c = convert(&text_box_book()).unwrap();
    let d = drawn(c.xlsx);
    assert_eq!(d.len(), 2, "{d:?}");
    let tb = d.iter().find(|s| s.from.col == 5).unwrap();
    assert_eq!(tb.kind, "shape");
    assert_eq!(text_of(tb), "Xin chàoExcel 97");

    let ops: Vec<Op> = serde_json::from_value(json!([
        {"op": "set_cells", "sheet": "Ghi chú", "cells": [{"ref": "A2", "value": 2}]}
    ]))
    .unwrap();
    let saved = edit_xls_bytes(&text_box_book(), &ops).unwrap();
    let again = drawn(convert(&saved.bytes).unwrap().xlsx);
    assert_eq!(again.len(), 2);
    assert!(again.iter().any(|s| text_of(s) == "Xin chàoExcel 97"));
}
