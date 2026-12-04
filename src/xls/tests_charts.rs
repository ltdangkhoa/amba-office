//! Charts inside `.xls` files (X2P-F4c): BIFF chart substreams become DrawingML chart parts
//! of the twin, drawn by the grid and kept by a save.

use serde_json::json;

use super::chart::{self, Grouping, Kind};
use super::records::Records;
use super::test_writer::*;
use super::test_writer_art::*;
use super::*;
use crate::display::Item;
use crate::edit::edit_xls_bytes;
use crate::numfmt::Locale;
use crate::text::FontLibrary;
use crate::xlsx::ops::Op;
use crate::xlsx::test_support::part_text;
use crate::xlsx::view::{sheet_layout, SheetChart, ViewWorkbook};

fn drawn_at(xlsx: Vec<u8>, index: usize) -> Vec<SheetChart> {
    let wb = ViewWorkbook::from_bytes(xlsx).unwrap();
    let sheet = wb.sheet_at(index).unwrap();
    wb.sheet_charts(
        index,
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
fn a_chart_substream_reads_into_groups_series_and_axes() {
    let bytes: Vec<u8> = column_chart_records().concat();
    let recs: Vec<_> = Records::new(&bytes, 0).map(Result::unwrap).collect();
    let c = chart::read(&recs[1..], &|_| Some("S!$A$1:$A$3".into()));
    assert_eq!(c.groups.len(), 1);
    assert_eq!(
        c.groups[0].kind,
        Kind::Bar {
            horizontal: false,
            grouping: Grouping::Standard,
            gap: 150,
            overlap: 0
        }
    );
    assert_eq!(c.series.len(), 2);
    assert_eq!(c.series[1].name_text.as_deref(), Some("Chi phí"));
    assert_eq!(c.series[0].fill, Some(chart::Fill::Solid(Some(0xFF0000))));
    assert_eq!(c.series[1].fill, Some(chart::Fill::Solid(None)));
    assert_eq!(c.title_text(), Some("Kết quả"));
    assert_eq!(c.legend, Some("r"));
    let value = c.axes.iter().find(|a| a.kind == 1).unwrap();
    assert!(value.gridlines);
    assert_eq!(value.title.as_ref().unwrap().text.as_deref(), Some("Đồng"));
}

#[test]
fn an_embedded_chart_reaches_the_twin_as_a_chart_part() {
    let c = convert(&column_chart_book()).unwrap();
    assert_eq!(c.report.shapes_left, 0);
    let d = part_text(&c.xlsx, "xl/drawings/drawing1.xml");
    assert!(
        d.contains("<xdr:graphicFrame") && d.contains("r:id=\"rIdC1\""),
        "{d}"
    );
    assert!(d.contains("<xdr:from><xdr:col>4</xdr:col>"));
    let x = part_text(&c.xlsx, "xl/charts/chart1.xml");
    assert!(
        x.contains("<c:barDir val=\"col\"/><c:grouping val=\"clustered\"/>"),
        "{x}"
    );
    assert!(x.contains("<c:f>'Biểu đồ'!$B$1:$B$3</c:f>"), "{x}");
    assert!(x.contains("<c:f>'Biểu đồ'!$A$1:$A$3</c:f>"));
    assert!(x.contains("<c:v>Doanh thu</c:v>") && x.contains("FF0000"));
    assert!(x.contains("<a:t>Kết quả</a:t>") && x.contains("<a:t>Đồng</a:t>"));
    assert!(x.contains("<c:legendPos val=\"r\"/>") && x.contains("<c:majorGridlines/>"));
    let rels = part_text(&c.xlsx, "xl/drawings/_rels/drawing1.xml.rels");
    assert!(rels.contains("Target=\"../charts/chart1.xml\""), "{rels}");
    assert!(part_text(&c.xlsx, "[Content_Types].xml").contains("/xl/charts/chart1.xml"));
}

#[test]
fn a_varied_pie_keeps_its_point_colour_and_shows_its_data_labels() {
    let bytes: Vec<u8> = pie_chart_records().concat();
    let recs: Vec<_> = Records::new(&bytes, 0).map(Result::unwrap).collect();
    let c = chart::read(&recs[1..], &|_| Some("S!$A$1:$A$3".into()));
    assert!(c.groups[0].varied);
    let l = c.series[0].labels.unwrap();
    assert!(l.value && l.percent && !l.category, "{l:?}");
    assert_eq!(l.position, Some("outEnd"));
    assert_eq!(
        c.series[0].points,
        [(2, chart::Fill::Solid(Some(0x008000)))]
    );

    let x = part_text(
        &convert(&pie_chart_book()).unwrap().xlsx,
        "xl/charts/chart1.xml",
    );
    assert!(x.contains("<c:pieChart><c:varyColors val=\"1\"/>"), "{x}");
    assert!(
        x.contains("<c:dPt><c:idx val=\"2\"/><c:spPr><a:solidFill><a:srgbClr val=\"008000\"/>"),
        "{x}"
    );
    assert!(
        x.contains("<c:dLblPos val=\"outEnd\"/>")
            && x.contains("<c:showVal val=\"1\"/>")
            && x.contains("<c:showPercent val=\"1\"/>"),
        "{x}"
    );

    let d = drawn_at(convert(&pie_chart_book()).unwrap().xlsx, 0);
    let mut fills: Vec<u32> = d[0]
        .list
        .items
        .iter()
        .filter_map(|i| match i {
            Item::FillPath { color, .. } => Some(color.0),
            _ => None,
        })
        .collect();
    fills.sort_unstable();
    fills.dedup();
    assert!(fills.len() >= 3, "{fills:x?}");
    let text = text_of(&d[0]);
    assert!(text.contains("17%") && text.contains("30"), "{text}");
}

#[test]
fn the_grid_draws_the_chart_and_a_save_keeps_it() {
    let d = drawn_at(convert(&column_chart_book()).unwrap().xlsx, 0);
    assert_eq!(d.len(), 1, "{d:?}");
    assert_eq!((d[0].kind, d[0].native), ("chart", true));
    let text = text_of(&d[0]);
    assert!(text.contains("Kết quả") && text.contains("Q2"), "{text}");
    assert!(
        text.contains("Doanh thu") && text.contains("Chi phí"),
        "{text}"
    );

    let ops: Vec<Op> = serde_json::from_value(json!([
        {"op": "set_cells", "sheet": "Biểu đồ", "cells": [{"ref": "B2", "value": 25}]}
    ]))
    .unwrap();
    let saved = edit_xls_bytes(&column_chart_book(), &ops).unwrap();
    let again = drawn_at(convert(&saved.bytes).unwrap().xlsx, 0);
    assert_eq!(again.len(), 1);
    assert!(again[0].native && text_of(&again[0]).contains("Kết quả"));
}

#[test]
fn a_drawing_continued_after_obj_txo_and_chart_eof_is_read_whole() {
    let c = convert(&continued_drawing_book()).unwrap();
    assert_eq!((c.report.pictures, c.report.shapes_left), (3, 0));
    let d = drawn_at(c.xlsx, 0);
    assert_eq!(d.len(), 3, "{d:?}");
    assert_eq!(text_of(&d[0]), "Ghi chú");
    assert!(d[1..].iter().all(|s| s.kind == "chart" && s.native));
}

#[test]
fn a_chart_without_series_draws_its_blank_area() {
    let mut recs = column_chart_records();
    // Drop both series blocks: SERIES … its END (12 records each, after BOF, CHART, BEGIN).
    recs.drain(3..27);
    assert_eq!(recs[3][..2], 0x1041u16.to_le_bytes());
    let bytes: Vec<u8> = recs.concat();
    let parsed: Vec<_> = Records::new(&bytes, 0).map(Result::unwrap).collect();
    let c = chart::read(&parsed[1..], &|_| None);
    assert!(c.series.is_empty() && c.groups.len() == 1);
    let x = chart_out::chart_xml(&c, &[0; 56]);
    assert!(
        x.contains("<c:barChart>") && !x.contains("surfaceChart"),
        "{x}"
    );
}

#[test]
fn a_chart_sheet_becomes_a_sheet_holding_its_chart() {
    let mut g = standard_globals();
    g.push(rec(0x01AE, &B::new().u16(2).u16(0x0401).0));
    g.push(rec(0x0017, &B::new().u16(1).u16(0).u16(0).u16(0).0));
    let data = sheet(
        "Số liệu",
        (0..3).map(|r| number(r, 1, 15, f64::from(r))).collect(),
    );
    let recs = column_chart_records();
    let mut chart_sheet = sheet("Biểu đồ 1", recs[1..recs.len() - 1].to_vec());
    chart_sheet.kind = 2;
    let c = convert(&xls(&g, &[data, chart_sheet])).unwrap();
    assert!(c.report.emptied_sheets.is_empty());
    let x = part_text(&c.xlsx, "xl/charts/chart1.xml");
    assert!(x.contains("<c:barChart>") && x.contains("Kết quả"), "{x}");
    assert!(x.contains("<c:f>'Số liệu'!$B$1:$B$3</c:f>"), "{x}");
    let d = drawn_at(c.xlsx, 1);
    assert_eq!(d.len(), 1);
    assert!(d[0].native);
}
