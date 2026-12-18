//! Whole-column, whole-row and whole-sheet formats as column and row styles.

use std::time::Instant;

use rust_xlsxwriter::{Format, Workbook as Writer};
use serde_json::json;

use super::*;
use crate::numfmt::Locale;
use crate::xlsx::format::cell_format;
use crate::xlsx::test_support::{part_text, run, try_run};
use crate::xlsx::view::ViewWorkbook;

const SHEET: &str = "xl/worksheets/sheet1.xml";

/// `S`: values in A1:C3, a bold row 5 (row style), a red-filled column E (column style).
fn book() -> Vec<u8> {
    let mut wb = Writer::new();
    let s = wb.add_worksheet().set_name("S").unwrap();
    for r in 0..3u32 {
        for c in 0..3u16 {
            s.write_number(r, c, (r * 3 + c as u32) as f64).unwrap();
        }
    }
    s.set_row_format(4, &Format::new().set_bold()).unwrap();
    s.set_column_format(4, &Format::new().set_background_color("FF0000"))
        .unwrap();
    wb.save_to_buffer().unwrap()
}

fn fmt(bytes: &[u8], row: u32, col: u32) -> crate::xlsx::format::CellFormat {
    let v = ViewWorkbook::from_bytes(bytes.to_vec()).unwrap();
    cell_format(&v, "S", row, col, Locale::EnUs).unwrap()
}

fn cells_in_xml(bytes: &[u8]) -> usize {
    part_text(bytes, SHEET).matches("<c ").count()
}

#[test]
fn whole_of_reads_every_whole_form() {
    assert_eq!(whole_of("B1:C1048576").unwrap(), Some(Whole::Cols(1, 2)));
    assert_eq!(whole_of("c:b").unwrap(), Some(Whole::Cols(1, 2)));
    assert_eq!(whole_of("A3:XFD4").unwrap(), Some(Whole::Rows(2, 3)));
    assert_eq!(whole_of("$3:$4").unwrap(), Some(Whole::Rows(2, 3)));
    assert_eq!(whole_of("A1:XFD1048576").unwrap(), Some(Whole::Sheet));
    assert_eq!(whole_of("A:XFD").unwrap(), Some(Whole::Sheet));
    assert_eq!(whole_of("1:1048576").unwrap(), Some(Whole::Sheet));
    assert_eq!(whole_of("A2:A1048576").unwrap(), None);
    assert_eq!(whole_of("B2:D9").unwrap(), None);
    assert!(whole_of("0:3").is_err());
}

#[test]
fn whole_column_format_is_a_column_style_and_reaches_new_cells() {
    let src = book();
    let (out, _) = run(
        &src,
        json!([{"op":"set_format","sheet":"S","range":"B1:B1048576","style":{"italic":true}}]),
    );
    let out = out.bytes;
    let xml = part_text(&out, SHEET);
    assert!(
        xml.contains(r#"<col min="2" max="2" width="9.140625" style="#),
        "{xml}"
    );
    // Existing cells merge the change into their own format.
    assert!(fmt(&out, 0, 1).italic);
    // An empty cell of the column shows it, and so does a cell typed there later.
    assert!(fmt(&out, 500_000, 1).italic);
    let (typed, _) = run(
        &out,
        json!([{"op":"set_cells","sheet":"S","cells":[{"ref":"B900","value":7}]}]),
    );
    assert!(fmt(&typed.bytes, 899, 1).italic);
    // The bold row keeps bold where it crosses the column, now italic too: a cell of its own.
    let b5 = fmt(&out, 4, 1);
    assert!(b5.bold && b5.italic);
    assert!(!fmt(&out, 4, 3).italic);
    // Other columns are untouched.
    assert!(!fmt(&out, 0, 0).italic);
}

#[test]
fn whole_row_format_is_a_row_style_and_keeps_column_formats_underneath() {
    let src = book();
    let (out, _) = run(
        &src,
        json!([{"op":"set_format","sheet":"S","range":"A2:XFD2","style":{"italic":true}}]),
    );
    let out = out.bytes;
    let xml = part_text(&out, SHEET);
    assert!(xml.contains(r#"customFormat="1""#));
    assert!(fmt(&out, 1, 0).italic, "existing cell");
    assert!(fmt(&out, 1, 9000).italic, "empty cell of the row");
    // The red column E keeps its fill under the new row format.
    let e2 = fmt(&out, 1, 4);
    assert!(e2.italic);
    assert_eq!(e2.fill.as_deref(), Some("FF0000"));
    assert!(!fmt(&out, 2, 9000).italic);
    // `1:1` form, on a row that had no element.
    let (out2, _) = run(
        &src,
        json!([{"op":"set_format","sheet":"S","range":"20:21","style":{"num_format":"0.00"}}]),
    );
    assert_eq!(fmt(&out2.bytes, 20, 7).num_format, "0.00");
}

#[test]
fn whole_sheet_format_styles_every_column_and_styled_row() {
    let src = book();
    let (out, _) = run(
        &src,
        json!([{"op":"set_format","sheet":"S","range":"A1:XFD1048576","style":{"size":14}}]),
    );
    let out = out.bytes;
    for (r, c) in [(0, 0), (4, 9), (700_000, 16_000), (99, 4)] {
        assert_eq!(fmt(&out, r, c).font_size, 14.0, "({r},{c})");
    }
    // Earlier formats stay under the change.
    assert!(fmt(&out, 4, 9).bold);
    assert_eq!(fmt(&out, 99, 4).fill.as_deref(), Some("FF0000"));
    // No cell was made for an empty position.
    assert_eq!(cells_in_xml(&out), cells_in_xml(&src));
}

#[test]
fn formatting_a_to_xfd_on_ten_thousand_cells_is_fast_and_writes_no_empty_cells() {
    let mut wb = Writer::new();
    let s = wb.add_worksheet().set_name("S").unwrap();
    for r in 0..1000u32 {
        for c in 0..10u16 {
            s.write_number(r, c, 1.0).unwrap();
        }
    }
    let src = wb.save_to_buffer().unwrap();
    let t = Instant::now();
    let (out, _) = run(
        &src,
        json!([{"op":"set_format","sheet":"S","range":"A:XFD","style":{"bold":true}}]),
    );
    let ms = t.elapsed().as_millis();
    assert!(ms < 5_000, "took {ms} ms");
    assert_eq!(cells_in_xml(&out.bytes), 10_000);
    assert!(fmt(&out.bytes, 1_048_575, 16_383).bold);
    // Whole columns over the same data: still only the existing cells.
    let (cols, _) = run(
        &src,
        json!([{"op":"set_format","sheet":"S","range":"A1:XFC1048576","style":{"bold":true}}]),
    );
    assert_eq!(cells_in_xml(&cols.bytes), 10_000);
}

#[test]
fn whole_axis_formats_round_trip_as_well_formed_xml() {
    let src = book();
    let (out, _) = run(
        &src,
        json!([
            {"op":"set_format","sheet":"S","range":"C:D","style":{"fill":"00FF00"}},
            {"op":"set_format","sheet":"S","range":"7:7","style":{"bold":true}},
        ]),
    );
    let parts = crate::xlsx::test_support::parts(&out.bytes);
    for (name, bytes) in &parts {
        if name.ends_with(".xml") || name.ends_with(".rels") {
            crate::verifier::xml::parse(bytes).unwrap_or_else(|e| panic!("{name}: {e}"));
        }
    }
    // Reopened, an empty cell of the columns keeps the fill.
    let again = crate::xlsx::Workbook::open(out.bytes.clone())
        .unwrap()
        .save()
        .unwrap();
    assert_eq!(fmt(&again, 40_000, 3).fill.as_deref(), Some("00FF00"));
    let g7 = fmt(&again, 6, 2);
    assert!(g7.bold);
    assert_eq!(g7.fill.as_deref(), Some("00FF00"));
}

#[test]
fn set_cell_xf_restores_whole_axis_formats() {
    let src = book();
    // An undo that puts column E back to the default and row 5 back to its own format.
    let (out, _) = run(
        &src,
        json!([{"op":"set_cell_xf","sheet":"S","cells":[{"ref":"E:E","xf":0}]}]),
    );
    assert_eq!(fmt(&out.bytes, 300, 4).fill, None);
    let (out, _) = run(
        &src,
        json!([{"op":"set_cell_xf","sheet":"S","cells":[{"ref":"A5:XFD5","xf":0}]}]),
    );
    assert!(!fmt(&out.bytes, 4, 7).bold);
}

#[test]
fn clear_formats_on_a_whole_column_returns_it_to_the_default() {
    let src = book();
    let (out, _) = run(
        &src,
        json!([{"op":"set_format","sheet":"S","range":"E:E","style":{"replace":true}}]),
    );
    assert_eq!(fmt(&out.bytes, 30, 4).fill, None);
}

#[test]
fn format_painter_fills_whole_columns_and_rows() {
    let src = book();
    let (out, _) = run(
        &src,
        json!([
            {"op":"set_format","sheet":"S","range":"A1","style":{"italic":true}},
            {"op":"copy_format","sheet":"S","from":"A1","to":"G:H"},
        ]),
    );
    assert!(fmt(&out.bytes, 600_000, 7).italic);
    // Whole column E (red) onto column J.
    let (out, _) = run(
        &src,
        json!([{"op":"copy_format","sheet":"S","from":"E:E","to":"J:J"}]),
    );
    assert_eq!(fmt(&out.bytes, 600_000, 9).fill.as_deref(), Some("FF0000"));
    // Whole row 5 (bold) onto row 8.
    let (out, _) = run(
        &src,
        json!([{"op":"copy_format","sheet":"S","from":"5:5","to":"8:8"}]),
    );
    assert!(fmt(&out.bytes, 7, 12_000).bold);
    // A two-row pattern cannot be a column style.
    let e = try_run(
        &src,
        json!([{"op":"copy_format","sheet":"S","from":"A1:A2","to":"C:C"}]),
    )
    .err()
    .unwrap();
    assert!(e.contains("cannot fill whole columns"), "{e}");
}

#[test]
fn too_many_whole_rows_are_refused_with_a_reason() {
    let e = try_run(
        &book(),
        json!([{"op":"set_format","sheet":"S","range":"2:1048576","style":{"bold":true}}]),
    )
    .err()
    .unwrap();
    assert!(e.contains("whole rows"), "{e}");
}
