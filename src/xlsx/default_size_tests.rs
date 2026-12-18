//! The sheet's default row height and column width (`set_default_size`): Excel's border drag
//! with the whole sheet selected.

use rust_xlsxwriter::{Format, Workbook as Writer};
use serde_json::json;

use super::super::test_support::*;
use crate::xlsx::view::{sheet_layout, ViewWorkbook};

/// S: values in A1:C3, row 2 at 30 pt, row 3 hidden, column B 20 wide, column D hidden,
/// column E with a style and the default width.
fn book() -> Vec<u8> {
    let mut wb = Writer::new();
    let s = wb.add_worksheet().set_name("S").unwrap();
    for r in 0..3u32 {
        for c in 0..3u16 {
            s.write_number(r, c, f64::from(r * 3 + u32::from(c)))
                .unwrap();
        }
    }
    s.set_row_height(1, 30).unwrap();
    s.set_row_hidden(2).unwrap();
    s.set_column_width(1, 20).unwrap();
    s.set_column_hidden(3).unwrap();
    s.set_column_format(4, &Format::new().set_bold()).unwrap();
    wb.save_to_buffer().unwrap()
}

fn layout(bytes: &[u8]) -> crate::xlsx::view::SheetLayout {
    let wb = ViewWorkbook::from_bytes(bytes.to_vec()).unwrap();
    sheet_layout(&wb.sheet_at(0).unwrap())
}

#[test]
fn whole_sheet_row_drag_sets_the_default_row_height() {
    let (out, report) = run(
        &book(),
        json!([{ "op": "set_default_size", "sheet": "S", "row_height": 24 }]),
    );
    assert!(report.problems.is_empty(), "{:?}", report.problems);
    let xml = part_text(&out.bytes, "xl/worksheets/sheet1.xml");
    let pr = &xml[xml.find("<sheetFormatPr").unwrap()..];
    let pr = &pr[..pr.find('>').unwrap()];
    assert!(pr.contains(r#"defaultRowHeight="24""#), "{pr}");
    assert!(pr.contains(r#"customHeight="1""#), "{pr}");
    // No row keeps a height of its own; the hidden row stays hidden.
    assert!(!xml.contains(" ht="), "{xml}");
    let l = layout(&out.bytes);
    assert_eq!(l.default_row_height, 24.0);
    assert_eq!(l.rows.len(), 1, "{:?}", l.rows);
    assert!(l.rows[0].hidden && l.rows[0].first == 2);
    // The values are kept.
    assert_eq!(value(&model(&out.bytes), "S", "C3"), "8");
}

#[test]
fn whole_sheet_column_drag_sets_the_default_column_width() {
    let (out, report) = run(
        &book(),
        json!([{ "op": "set_default_size", "sheet": "S", "col_width": 12.5 }]),
    );
    assert!(report.problems.is_empty(), "{:?}", report.problems);
    let xml = part_text(&out.bytes, "xl/worksheets/sheet1.xml");
    assert!(xml.contains(r#"defaultColWidth="12.5""#), "{xml}");
    let l = layout(&out.bytes);
    assert_eq!(l.default_col_width, 12.5);
    // Every column is at the default now except the hidden one, which stays hidden.
    assert!(
        l.cols
            .iter()
            .all(|c| c.hidden && c.first == 3 && c.last == 3),
        "{:?}",
        l.cols
    );
    // Column E keeps its style.
    assert!(
        xml.contains(r#"<col min="5" max="5""#) && xml.contains("style="),
        "{xml}"
    );
    // Element order stays valid: sheetFormatPr before cols before sheetData.
    let (f, c, d) = (
        xml.find("<sheetFormatPr").unwrap(),
        xml.find("<cols>").unwrap(),
        xml.find("<sheetData").unwrap(),
    );
    assert!(f < c && c < d);
}

struct Out {
    bytes: Vec<u8>,
}

#[test]
fn both_at_once_and_a_sheet_without_sheet_format_pr() {
    let mut wb = Writer::new();
    wb.add_worksheet()
        .set_name("S")
        .unwrap()
        .write_number(0, 0, 1.0)
        .unwrap();
    let input = wb.save_to_buffer().unwrap();
    // rust_xlsxwriter always writes sheetFormatPr; drop it to test the insertion.
    let mut w = crate::xlsx::Workbook::open(input).unwrap();
    let part = "xl/worksheets/sheet1.xml";
    w.doc(part).unwrap().root.children.retain(
        |n| !matches!(n, crate::verifier::xml::Node::El(e) if e.local() == "sheetFormatPr"),
    );
    w.set_default_size(part, Some(20.0), Some(15.0)).unwrap();
    let bytes = w.save().unwrap();
    let xml = part_text(&bytes, part);
    let (f, d) = (
        xml.find("<sheetFormatPr").unwrap(),
        xml.find("<sheetData").unwrap(),
    );
    assert!(f < d, "{xml}");
    let out = Out { bytes };
    let l = layout(&out.bytes);
    assert_eq!((l.default_row_height, l.default_col_width), (20.0, 15.0));
}

#[test]
fn out_of_range_sizes_are_refused() {
    for op in [
        json!({ "op": "set_default_size", "sheet": "S", "row_height": 0 }),
        json!({ "op": "set_default_size", "sheet": "S", "row_height": 410 }),
        json!({ "op": "set_default_size", "sheet": "S", "col_width": 256 }),
        json!({ "op": "set_default_size", "sheet": "S" }),
    ] {
        assert!(try_run(&book(), json!([op.clone()])).is_err(), "{op}");
    }
}
