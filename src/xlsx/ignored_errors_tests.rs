use serde_json::json;

use crate::edit::edit_xlsx_bytes;
use crate::gate::verify_xlsx_edit;
use crate::numfmt::{number_in_text, FormatOptions, Locale};
use crate::verifier::package::Package;
use crate::xlsx::ops::parse_ops;
use crate::xlsx::tile_codec::{
    decode_tile, encode_tile, DecodedCell, DecodedValue, CELL_NUMBER_TEXT,
};
use crate::xlsx::view::ViewWorkbook;

const PART: &str = "xl/worksheets/sheet1.xml";

/// A1:A3 hold the texts `007`, `12,5` and `x`, B1 a formula with the text `5`, F1:F2 the texts `1` and `2`
/// that one formula spills, and D1:D2 a table whose
/// header is the text `2026` and whose one row is the text `8`.
fn book() -> Vec<u8> {
    let mut wb = rust_xlsxwriter::Workbook::new();
    let s = wb.add_worksheet().set_name("S").unwrap();
    for (r, t) in ["007", "12,5", "x"].iter().enumerate() {
        s.write_string(r as u32, 0, *t).unwrap();
    }
    let five = rust_xlsxwriter::Formula::new("LEFT(\"55\",1)").set_result("5");
    s.write_formula(0, 1, five).unwrap();
    s.write_dynamic_array_formula(0, 5, 1, 5, "=LEFT(A1:A2,1)")
        .unwrap();
    s.write_string(1, 5, "2").unwrap();
    let column = rust_xlsxwriter::TableColumn::new().set_header("2026");
    let table = rust_xlsxwriter::Table::new().set_columns(&[column]);
    s.add_table(0, 3, 1, 3, &table).unwrap();
    s.write_string(1, 3, "8").unwrap();
    wb.save_to_buffer().unwrap()
}

/// The cells whose tile says that their text is a number.
fn marked(bytes: &[u8], locale: Locale) -> Vec<(u32, u32)> {
    let wb = ViewWorkbook::from_bytes(bytes.to_vec()).unwrap();
    let (sheet, table) = (wb.sheet("S").unwrap(), wb.style_table(locale).unwrap());
    let tile = decode_tile(&encode_tile(&sheet, &table, 0, 0..10, 0..10)).unwrap();
    let text = |v: &DecodedValue| matches!(v, DecodedValue::Text(_));
    let marked = |c: &&DecodedCell| text(&c.value) && c.flags & CELL_NUMBER_TEXT != 0;
    (tile.cells.iter().filter(marked))
        .map(|c| (c.row, c.col))
        .collect()
}

fn edited(book: &[u8], range: &str) -> Vec<u8> {
    let ops = json!([{ "op": "ignore_number_text", "sheet": "S", "range": range }]);
    let e = edit_xlsx_bytes(book, &parse_ops(&ops).unwrap()).unwrap();
    let gate = verify_xlsx_edit(book, &e.bytes, &e.scope);
    assert!(gate.ok, "{:?}", gate.problems);
    e.bytes
}

fn ignored(bytes: &[u8]) -> String {
    let xml = (Package::open(bytes.to_vec()).unwrap())
        .read_str(PART)
        .unwrap();
    let from = xml.find("<ignoredErrors").unwrap();
    let to = xml.find("</ignoredErrors>").unwrap();
    assert!(to < xml.find("<tableParts").unwrap());
    xml[from..to].to_string()
}

#[test]
fn a_text_that_reads_as_a_number_is_marked_by_the_signs_of_the_person() {
    let b = book();
    assert_eq!(marked(&b, Locale::ViVn), [(0, 0), (1, 0), (1, 3)]);
    assert_eq!(marked(&b, Locale::EnUs), [(0, 0), (1, 3)]);
}

#[test]
fn ignored_cells_are_not_marked_and_their_entry_grows() {
    let one = edited(&book(), "$A$1");
    assert_eq!(marked(&one, Locale::ViVn), [(1, 0), (1, 3)]);
    let two = edited(&edited(&one, "A2:A9"), "A1");
    assert_eq!(marked(&two, Locale::ViVn), [(1, 3)]);
    let xml = ignored(&two);
    assert!(xml.contains(r#"sqref="A1 A2:A9""#), "{xml}");
}

#[test]
fn an_entry_that_ignores_more_stays() {
    let mut p = Package::open(edited(&book(), "A1")).unwrap();
    let xml = p.read_str(PART).unwrap();
    let other = xml.replace("numberStoredAsText=", "evalError=\"1\" numberStoredAsText=");
    p.write(PART, other.into_bytes());
    let after = edited(&p.save().unwrap(), "A2");
    assert_eq!(ignored(&after).matches("<ignoredError ").count(), 2);
    assert_eq!(marked(&after, Locale::ViVn), [(1, 3)]);
}

#[test]
fn what_is_a_number_in_a_text() {
    let read = |t: &str, locale| {
        let opts = FormatOptions {
            locale,
            ..Default::default()
        };
        number_in_text(t, &opts).map(|n| n.value)
    };
    for (text, en, vi) in [
        ("12", Some(12.0), Some(12.0)),
        (" 12 ", Some(12.0), Some(12.0)),
        ("0912345678", Some(912_345_678.0), Some(912_345_678.0)),
        ("1.234", Some(1.234), Some(1234.0)),
        ("1,234", Some(1234.0), Some(1.234)),
        ("15%", Some(0.15), Some(0.15)),
        ("-3", Some(-3.0), Some(-3.0)),
        ("5.000.000 đ", Some(5e6), Some(5e6)),
        ("000000000000000000012", Some(12.0), Some(12.0)),
    ] {
        assert_eq!(
            (read(text, Locale::EnUs), read(text, Locale::ViVn)),
            (en, vi),
            "{text}"
        );
    }
    for text in [
        "",
        "-",
        "e",
        "vnd",
        "(1)",
        "1/2/2026",
        "10:30",
        "1234567890123456",
        "A1",
        "1 2",
        "TRUE",
        "...",
    ] {
        assert_eq!(read(text, Locale::EnUs), None, "{text}");
    }
}
