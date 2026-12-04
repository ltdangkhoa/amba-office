//! `x14:dataValidations` in the worksheet `extLst` (Excel writes it for a list on another sheet):
//! read like a classic rule, kept in place by an edit and shifted by inserted rows.

use super::super::tests::raw_book;
use super::*;

const X14_NS: &str = r#"<x14:dataValidations xmlns:xm="http://schemas.microsoft.com/office/excel/2006/main" count="1">"#;

fn x14_ext(formula: &str, sqref: &str) -> String {
    format!(
        r#"<extLst><ext uri="{{CCE6A557-97BC-4b89-ADB6-D9C93CAAB3DF}}" xmlns:x14="http://schemas.microsoft.com/office/spreadsheetml/2009/9/main">{X14_NS}<x14:dataValidation type="list" allowBlank="1" showErrorMessage="1" errorStyle="warning" error="Pick one"><x14:formula1><xm:f>{formula}</xm:f></x14:formula1><xm:sqref>{sqref}</xm:sqref></x14:dataValidation></x14:dataValidations></ext></extLst>"#
    )
}

fn txt(r: &str, t: &str) -> String {
    format!(r#"<c r="{r}" t="inlineStr"><is><t>{t}</t></is></c>"#)
}

fn values_sheet() -> String {
    format!(
        r#"<sheetData><row r="1">{}</row><row r="2">{}</row><row r="3">{}</row></sheetData>"#,
        txt("H1", "Đỏ"),
        txt("H2", "Xanh"),
        txt("H3", "Vàng")
    )
}

fn book(names: &[&str], bodies: &[String]) -> ViewWorkbook {
    let b: Vec<&str> = bodies.iter().map(String::as_str).collect();
    ViewWorkbook::from_bytes(raw_book(names, &b, |wb| wb)).unwrap()
}

#[test]
fn x14_list_on_another_sheet() {
    let first = format!("<sheetData/>{}", x14_ext("Danh!$H$1:$H$3", "B2:B20 D1"));
    let wb = book(&["Nhập", "Danh"], &[first, values_sheet()]);
    let v = wb.validation_list("Nhập", 5, 1).unwrap().unwrap();
    assert_eq!(v.items, ["Đỏ", "Xanh", "Vàng"]);
    assert!(v.allow_blank && v.show_error_message);
    assert_eq!(v.error_style, ErrorStyle::Warning);
    assert_eq!(v.error.as_deref(), Some("Pick one"));
    assert!(wb.validation_list("Nhập", 0, 3).unwrap().is_some());
    assert!(wb.validation_list("Nhập", 0, 0).unwrap().is_none());
}

#[test]
fn x14_rule_is_read_next_to_a_classic_one() {
    let classic = r#"<dataValidations count="1"><dataValidation type="list" sqref="A1"><formula1>&quot;x,y&quot;</formula1></dataValidation></dataValidations>"#;
    let body = format!("{}{classic}{}", values_sheet(), x14_ext("$H$1:$H$3", "C1"));
    let wb = book(&["S"], &[body]);
    assert_eq!(
        wb.validation_list("S", 0, 0).unwrap().unwrap().items,
        ["x", "y"]
    );
    assert_eq!(
        wb.validation_list("S", 0, 2).unwrap().unwrap().items,
        ["Đỏ", "Xanh", "Vàng"]
    );
}

mod round_trip {
    use std::io::{Cursor, Read, Write};

    use serde_json::json;

    use crate::xlsx::test_support::{part_text, run};

    const SHEET: &str = "xl/worksheets/sheet1.xml";
    const CF_EXT: &str = r#"<ext uri="{78C0D931-6437-407d-A8EE-F0AAD7539E65}" xmlns:x14="http://schemas.microsoft.com/office/spreadsheetml/2009/9/main"><x14:conditionalFormattings xmlns:xm="http://schemas.microsoft.com/office/excel/2006/main"><x14:conditionalFormatting><x14:cfRule type="dataBar" id="{00000000-0000-0000-0000-000000000001}"><x14:dataBar/></x14:cfRule><xm:sqref>D1:D5</xm:sqref></x14:conditionalFormatting></x14:conditionalFormattings></ext>"#;
    const DV_EXT: &str = r#"<ext uri="{CCE6A557-97BC-4b89-ADB6-D9C93CAAB3DF}" xmlns:x14="http://schemas.microsoft.com/office/spreadsheetml/2009/9/main"><x14:dataValidations xmlns:xm="http://schemas.microsoft.com/office/excel/2006/main" count="1"><x14:dataValidation type="list" allowBlank="1"><x14:formula1><xm:f>Lists!$A$1:$A$5</xm:f></x14:formula1><xm:sqref>B2:B20</xm:sqref></x14:dataValidation></x14:dataValidations></ext>"#;

    fn book() -> Vec<u8> {
        let mut wb = rust_xlsxwriter::Workbook::new();
        let s = wb.add_worksheet().set_name("Data").unwrap();
        s.write_string(0, 1, "Màu").unwrap();
        let l = wb.add_worksheet().set_name("Lists").unwrap();
        for (r, v) in ["Đỏ", "Xanh", "Vàng", "Tím", "Cam"].iter().enumerate() {
            l.write_string(r as u32, 0, *v).unwrap();
        }
        let bytes = wb.save_to_buffer().unwrap();
        let mut zin = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
        let mut out = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let opts = zip::write::SimpleFileOptions::default();
        for i in 0..zin.len() {
            let mut e = zin.by_index(i).unwrap();
            let name = e.name().unwrap().to_string();
            let mut data = Vec::new();
            e.read_to_end(&mut data).unwrap();
            if name == SHEET {
                let t = String::from_utf8(data).unwrap().replace(
                    "</worksheet>",
                    &format!("<extLst>{DV_EXT}{CF_EXT}</extLst></worksheet>"),
                );
                data = t.into_bytes();
            }
            out.start_file(name, opts).unwrap();
            out.write_all(&data).unwrap();
        }
        out.finish().unwrap().into_inner()
    }

    #[test]
    fn a_cell_edit_keeps_the_x14_rule_and_the_other_ext() {
        let (out, _) = run(
            &book(),
            json!([{ "op": "set_cells", "sheet": "Data", "cells": [{ "ref": "A2", "value": "x" }] }]),
        );
        let xml = part_text(&out.bytes, SHEET);
        assert!(xml.contains(DV_EXT), "{xml}");
        assert!(xml.contains(CF_EXT), "{xml}");
        assert!(!xml.contains("<dataValidations"), "no classic copy: {xml}");
    }

    #[test]
    fn inserting_rows_shifts_the_x14_range_once() {
        let (out, _) = run(
            &book(),
            json!([{ "op": "insert_rows", "sheet": "Data", "before": 3, "count": 2 }]),
        );
        let xml = part_text(&out.bytes, SHEET);
        assert!(xml.contains("<xm:sqref>B2:B22</xm:sqref>"), "{xml}");
        assert!(xml.contains("<xm:sqref>D1:D7</xm:sqref>"), "{xml}");
        assert!(xml.contains("Lists!$A$1:$A$5"), "{xml}");
        assert_eq!(xml.matches("<x14:dataValidation ").count(), 1, "{xml}");
        assert!(!xml.contains("<dataValidations"), "{xml}");
    }
}
