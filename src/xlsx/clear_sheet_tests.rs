//! Deleting every row or column of a sheet empties it in one edit.

use std::time::Instant;

use rust_xlsxwriter::{Chart, ChartType, Format, Image, Note, Table, Workbook as Writer};
use serde_json::json;

use super::*;
use crate::xlsx::test_support::{model, part_text, parts, run, try_run};

const SHEET: &str = "xl/worksheets/sheet1.xml";

/// `S`: 2,000 rows of values, a table over A1:C50, a merge, a picture, a chart, a note, a
/// column width and style and a row height; `T` refers to `S!A2`.
fn book() -> Vec<u8> {
    let mut wb = Writer::new();
    let s = wb.add_worksheet().set_name("S").unwrap();
    for r in 0..2000u32 {
        for c in 0..3u16 {
            s.write_number(r + 1, c, (r * 3 + c as u32) as f64).unwrap();
        }
    }
    s.add_table(0, 0, 49, 2, &Table::new()).unwrap();
    s.merge_range(60, 5, 61, 6, "merged", &Format::new())
        .unwrap();
    let png = {
        let mut img = tiny_skia::Pixmap::new(4, 4).expect("pixmap");
        img.fill(tiny_skia::Color::from_rgba8(0xE0, 0x20, 0x20, 0xFF));
        img.encode_png().expect("png")
    };
    s.insert_image(3, 8, &Image::new_from_buffer(&png).unwrap())
        .unwrap();
    let mut chart = Chart::new(ChartType::Column);
    chart.add_series().set_values("S!$B$2:$B$10");
    s.insert_chart(10, 8, &chart).unwrap();
    s.insert_note(70, 1, &Note::new("a note")).unwrap();
    s.set_column_width(4, 30).unwrap();
    s.set_column_format(5, &Format::new().set_bold()).unwrap();
    s.set_row_height(80, 40).unwrap();
    let t = wb.add_worksheet().set_name("T").unwrap();
    t.write_formula(0, 0, "=S!A2*2").unwrap();
    t.write_string(1, 0, "stays").unwrap();
    wb.save_to_buffer().unwrap()
}

fn assert_empty(out: &[u8]) {
    let xml = part_text(out, SHEET);
    assert!(!xml.contains("<row"), "{xml}");
    assert!(!xml.contains("<cols"), "{xml}");
    assert!(!xml.contains("<mergeCell"), "{xml}");
    assert!(!xml.contains("tablePart"), "{xml}");
    let p = parts(out);
    assert!(
        !p.keys().any(|k| k.starts_with("xl/tables/")),
        "{:?}",
        p.keys()
    );
    assert!(
        !p.keys().any(|k| k.starts_with("xl/charts/chart")),
        "{:?}",
        p.keys()
    );
    let drawing = p
        .iter()
        .find(|(k, _)| k.starts_with("xl/drawings/drawing"))
        .map(|(_, v)| String::from_utf8_lossy(v).to_string())
        .unwrap_or_default();
    assert!(!drawing.contains("CellAnchor"), "{drawing}");
    let m = model(out);
    assert!(m.sheet("S").unwrap().cells.is_empty());
    assert_eq!(m.sheet("S").unwrap().comments, Vec::<String>::new());
}

#[test]
fn deleting_every_row_empties_the_sheet_in_one_edit() {
    let src = book();
    let t = Instant::now();
    let (out, _) = run(
        &src,
        json!([{"op":"delete_rows","sheet":"S","from":1,"count":1048576,"allow_ref_errors":true}]),
    );
    assert!(t.elapsed().as_millis() < 10_000);
    assert_empty(&out.bytes);
    // References to the sheet's cells become #REF!, as in Excel; other sheets keep their cells.
    let m = model(&out.bytes);
    let t2 = crate::xlsx::test_support::formula(&m, "T", "A1");
    assert!(t2.contains("#REF!"), "{t2}");
    assert_eq!(crate::xlsx::test_support::value(&m, "T", "A2"), "stays");
}

#[test]
fn deleting_every_column_empties_the_sheet_too() {
    let (out, _) = run(
        &book(),
        json!([{"op":"delete_cols","sheet":"S","from":"A","count":16384,"allow_ref_errors":true}]),
    );
    assert_empty(&out.bytes);
}

#[test]
fn clearing_a_referenced_sheet_needs_allow_ref_errors() {
    let e = try_run(
        &book(),
        json!([{"op":"delete_rows","sheet":"S","from":1,"count":1048576}]),
    )
    .err()
    .unwrap();
    assert!(e.contains("#REF!"), "{e}");
}

#[test]
fn a_partial_delete_still_takes_the_row_path() {
    assert!(covers_sheet(Axis::Row, 0, 1_048_576));
    assert!(covers_sheet(Axis::Col, 0, 16_384));
    assert!(!covers_sheet(Axis::Row, 1, 1_048_575));
    assert!(!covers_sheet(Axis::Col, 0, 16_383));
    let e = try_run(
        &book(),
        json!([{"op":"delete_rows","sheet":"S","from":2,"count":1048575,"allow_ref_errors":true}]),
    )
    .err()
    .unwrap();
    assert!(e.contains("out of range"), "{e}");
}
