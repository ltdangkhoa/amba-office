//! Office-art shapes and groups on `.xls` worksheets (X2P-F4c): groups with their members'
//! child coordinates, preset and freeform shapes, palette colours, drawn by the grid and kept
//! by a save.

use serde_json::json;

use super::test_writer_art::shape_group_book;
use super::*;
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

#[test]
fn a_group_its_members_and_office_art_shapes_reach_the_twin() {
    let c = convert(&shape_group_book()).unwrap();
    assert_eq!((c.report.pictures, c.report.shapes_left), (3, 0));
    let d = part_text(&c.xlsx, "xl/drawings/drawing1.xml");
    let group = d.find("<xdr:grpSp>").expect(&d);
    assert!(d[group..].contains("<a:chOff x=\"0\" y=\"0\"/><a:chExt cx=\"1000\" cy=\"1000\"/>"));
    // The rectangle in the group's space, filled with palette colour 10.
    assert!(
        d.contains("<a:off x=\"0\" y=\"0\"/><a:ext cx=\"600\" cy=\"500\"/>"),
        "{d}"
    );
    assert!(d.contains("<a:srgbClr val=\"FF0000\"/>"), "{d}");
    // The arrow: a connector with a blue line and a tail end.
    assert!(d.contains("<xdr:cxnSp") && d.contains("<a:tailEnd type=\"triangle\"/>"));
    assert!(d.contains("<a:off x=\"100\" y=\"600\"/><a:ext cx=\"800\" cy=\"300\"/>"));
    assert!(d.contains("prst=\"callout1\"") && d.contains("<a:t>Mũi tên</a:t>"));
    assert!(
        d.contains("<a:path w=\"100\" h=\"100\"><a:moveTo><a:pt x=\"0\" y=\"0\"/></a:moveTo><a:lnTo><a:pt x=\"100\" y=\"0\"/></a:lnTo><a:lnTo><a:pt x=\"50\" y=\"100\"/></a:lnTo></a:path>"),
        "{d}"
    );
    // Back to front: group, text box, freeform.
    let at = |s: &str| d.find(s).unwrap();
    assert!(at("<xdr:grpSp>") < at("Mũi tên") && at("Mũi tên") < at("custGeom"));
}

#[test]
fn inspect_lists_the_charts_and_counts_the_shapes() {
    let twin = convert(&super::test_writer_art::column_chart_book())
        .unwrap()
        .xlsx;
    let v = crate::xlsx::Workbook::open(twin)
        .unwrap()
        .inspect(None)
        .unwrap();
    let c = &v["charts"][0];
    assert_eq!(c["types"], json!(["bar"]));
    assert_eq!(
        (c["series_count"].clone(), c["anchor"].clone()),
        (json!(2), json!("E2:K16"))
    );
    assert_eq!(c["title"], "Kết quả");
    assert_eq!(v["sheets"][0]["charts"], 1);
    assert_eq!(v["sheets"][0]["shapes"], 0);

    let twin = convert(&shape_group_book()).unwrap().xlsx;
    let v = crate::xlsx::Workbook::open(twin)
        .unwrap()
        .inspect(None)
        .unwrap();
    assert_eq!(v["sheets"][0]["shapes"], 3);
}

#[test]
fn the_grid_draws_the_group_and_a_save_keeps_it() {
    let d = drawn(convert(&shape_group_book()).unwrap().xlsx);
    assert_eq!(d.len(), 3, "{d:?}");
    assert!(d
        .iter()
        .all(|s| s.kind == "shape" && !s.list.items.is_empty()));
    assert_eq!((d[0].from.col, d[0].from.row), (1, 1));

    let ops: Vec<Op> = serde_json::from_value(json!([
        {"op": "set_cells", "sheet": "Hình khối", "cells": [{"ref": "A2", "value": 2}]}
    ]))
    .unwrap();
    let saved = edit_xls_bytes(&shape_group_book(), &ops).unwrap();
    let again = drawn(convert(&saved.bytes).unwrap().xlsx);
    assert_eq!(again.len(), 3);
}
