//! A list over dated, priced and percent cells: the dropdown shows them as the cells do, and
//! picking writes the underlying number.

use crate::verifier::package::Package;
use rust_xlsxwriter::{Format, Workbook as Writer};

use super::*;

#[test]
fn list_items_keep_the_number_format_of_the_source_cells() {
    let mut w = Writer::new();
    let ws = w.add_worksheet().set_name("S").unwrap();
    let date = Format::new().set_num_format("dd/mm/yyyy");
    let money = Format::new().set_num_format("#,##0.00");
    let pct = Format::new().set_num_format("0%");
    ws.write_number_with_format(0, 7, 46027.0, &date).unwrap();
    ws.write_number_with_format(1, 7, 1200.5, &money).unwrap();
    ws.write_number_with_format(2, 7, 0.25, &pct).unwrap();
    ws.write_string(3, 7, "Plain").unwrap();
    ws.write_number(4, 7, 7.0).unwrap();
    let mut p = Package::open(w.save_to_buffer().unwrap()).unwrap();
    let part = "xl/worksheets/sheet1.xml";
    let xml = String::from_utf8(p.read(part).unwrap()).unwrap();
    let rule = r#"<dataValidations count="1"><dataValidation type="list" sqref="A1"><formula1>$H$1:$H$5</formula1></dataValidation></dataValidations>"#;
    let xml = if xml.contains("<pageMargins") {
        xml.replace("<pageMargins", &format!("{rule}<pageMargins"))
    } else {
        xml.replace("</worksheet>", &format!("{rule}</worksheet>"))
    };
    p.write(part, xml.into_bytes());
    let wb = ViewWorkbook::from_bytes(p.save().unwrap()).unwrap();
    let v = wb.validation_list("S", 0, 0).unwrap().unwrap();
    assert_eq!(v.items, ["05/01/2026", "1,200.50", "25%", "Plain", "7"]);
    assert_eq!(v.values, ["46027", "1200.5", "0.25", "Plain", "7"]);
    // Numbers follow the grid's language.
    let vi = wb
        .validation_list_in("S", 0, 0, crate::numfmt::Locale::ViVn)
        .unwrap()
        .unwrap();
    assert_eq!(vi.items[1], "1.200,50");
    // The whole-source check matches a shown text or a written value.
    let has = |v: &str| wb.validation_list_contains("S", 0, 0, v).unwrap().unwrap();
    assert!(
        has("05/01/2026") && has("46027"),
        "a date by its text or serial"
    );
    assert!(
        has("1,200.50") && has("1200.5"),
        "a price by its text or value"
    );
    assert!(has("25%") && has("0.25") && has("plain") && has("7"));
    assert!(has("1200.50"), "the same number typed otherwise");
    assert!(!has("1200.51") && !has("46028"));
    let vi_has = |v: &str| {
        wb.validation_list_contains_in("S", 0, 0, v, crate::numfmt::Locale::ViVn)
            .unwrap()
            .unwrap()
    };
    assert!(vi_has("1.200,50") && vi_has("1200.5") && !vi_has("1.200"));
}

/// A list with the number 12.345 and the text `12,345`: in vi-VN both show the same, and typing it gives
/// the text.
#[test]
fn a_text_of_a_list_that_looks_like_one_of_its_numbers_is_accepted() {
    let has = |with_text: bool| {
        let mut w = Writer::new();
        let ws = w.add_worksheet().set_name("S").unwrap();
        ws.write_number(0, 7, 12.345).unwrap();
        ws.write_string(1, 7, if with_text { "12,345" } else { "x" })
            .unwrap();
        let list = rust_xlsxwriter::DataValidation::new()
            .allow_list_formula(rust_xlsxwriter::Formula::new("=$H$1:$H$2"));
        ws.add_data_validation(0, 0, 0, 0, &list).unwrap();
        let wb = ViewWorkbook::from_bytes(w.save_to_buffer().unwrap()).unwrap();
        let vi = crate::numfmt::Locale::ViVn;
        wb.validation_list_contains_in("S", 0, 0, "12,345", vi)
            .unwrap()
    };
    assert_eq!((has(true), has(false)), (Some(true), Some(false)));
}

/// In vi-VN 12.345 is shown as `12,345` and typed as `12.3450`; both `12.345` and `12,345` are
/// typed for 12345.
#[test]
fn a_decimal_number_of_a_list_is_picked_and_checked_by_its_value() {
    let mut w = Writer::new();
    let ws = w.add_worksheet().set_name("S").unwrap();
    let pct = Format::new().set_num_format("0.000%");
    ws.write_number(0, 7, 12.345).unwrap();
    ws.write_number(1, 7, -999.125).unwrap();
    ws.write_number_with_format(2, 7, 0.12345, &pct).unwrap();
    ws.write_number(3, 7, 1234.0).unwrap();
    let list = rust_xlsxwriter::DataValidation::new()
        .allow_list_formula(rust_xlsxwriter::Formula::new("=$H$1:$H$4"));
    ws.add_data_validation(0, 0, 1, 0, &list).unwrap();
    // A2 is a text cell: what is typed there stays as it is.
    ws.write_blank(1, 0, &Format::new().set_num_format("@"))
        .unwrap();
    let wb = ViewWorkbook::from_bytes(w.save_to_buffer().unwrap()).unwrap();
    let vi = crate::numfmt::Locale::ViVn;
    let v = wb.validation_list_in("S", 0, 0, vi).unwrap().unwrap();
    assert_eq!(v.items, ["12,345", "-999,125", "12,345%", "1234"]);
    assert_eq!(v.values, ["12.3450", "-999.1250", "0.12345", "1234"]);
    let en = wb.validation_list("S", 0, 0).unwrap().unwrap();
    assert_eq!(en.values, ["12.345", "-999.125", "0.12345", "1234"]);
    let has = |v: &str| {
        wb.validation_list_contains_in("S", 0, 0, v, vi)
            .unwrap()
            .unwrap()
    };
    for typed in [
        "12.3450",
        "12,3450",
        "-999.1250",
        "12.3450%",
        "0.12345",
        "1.234",
    ] {
        assert!(has(typed), "{typed}");
    }
    for typed in ["12.345", "12,345", "12345", "12.346", "12,345%"] {
        assert!(!has(typed), "{typed}");
    }
    assert_eq!(
        wb.validation_list_contains("S", 0, 0, "12.345").unwrap(),
        Some(true)
    );
    let text = wb.validation_list_in("S", 1, 0, vi).unwrap().unwrap();
    assert_eq!(text.items, v.items);
    assert_eq!(text.values, ["12.345", "-999.125", "0.12345", "1234"]);
    let has = |v: &str| {
        wb.validation_list_contains_in("S", 1, 0, v, vi)
            .unwrap()
            .unwrap()
    };
    assert!(has("12.345") && has("12,345") && has("1234"));
    assert!(!has("12.3450") && !has("12345") && !has("1.234"));
}
