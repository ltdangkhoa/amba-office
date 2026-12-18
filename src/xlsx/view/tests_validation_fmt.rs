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
    assert!(!has("1200.50") && !has("46028"));
    let vi_has = |v: &str| {
        wb.validation_list_contains_in("S", 0, 0, v, crate::numfmt::Locale::ViVn)
            .unwrap()
            .unwrap()
    };
    assert!(vi_has("1.200,50") && vi_has("1200.5") && !vi_has("1,200.50"));
}
