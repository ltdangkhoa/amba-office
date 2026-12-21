//! `SUBTOTAL` and rows a filter hides: 1–11 skip filtered rows but count rows hidden by
//! hand, 101–111 skip both. A hidden row inside the data rows of a sheet AutoFilter or of a
//! table filter with a filtered column counts as filtered (Excel's own rule).
//!
//! Every book: A1:B6 header ("Tên", "Số") then A2:A6 = a..e, B2:B6 = 1..5; B7 = 50 (shown),
//! B8 = 100 (row 8 hidden by hand, outside the filter); D1 = SUBTOTAL(9,B2:B8),
//! D2 = SUBTOTAL(109,B2:B8). The filter keeps a, d, e: rows 3 and 4 (2 and 3) are filtered.
//! - no filter: 9 = 1+2+3+4+5+50+100 = 165, 109 = 165-100 = 65;
//! - filtered: 9 = 165-2-3 = 160, 109 = 160-100 = 60.

use rust_xlsxwriter::{Formula, Table, TableColumn, Workbook as Writer};
use serde_json::json;

use crate::xlsx::recalc::recalc_package;
use crate::xlsx::test_support::*;
use crate::xlsx::view::{CellValue, ViewWorkbook};
use crate::xlsx::Workbook;

const SHEET: &str = "xl/worksheets/sheet1.xml";
const TABLE: &str = "xl/tables/table1.xml";
/// The filter's criterion on column A, in the file.
const CRITERION: &str = r#"<filterColumn colId="0"><filters><filter val="a"/><filter val="d"/><filter val="e"/></filters></filterColumn>"#;

/// The book; `table`: A1:B6 is Excel table `T` (its own filter, no criterion), otherwise a
/// sheet AutoFilter over A1:B6 without criterion.
fn book(table: bool) -> Vec<u8> {
    let mut wb = Writer::new();
    let s = wb.add_worksheet().set_name("S").unwrap();
    for (i, t) in ["a", "b", "c", "d", "e"].iter().enumerate() {
        let r = i as u32 + 1;
        s.write_string(r, 0, *t).unwrap();
        s.write_number(r, 1, f64::from(r)).unwrap();
    }
    s.write_number(6, 1, 50.0).unwrap();
    s.write_number(7, 1, 100.0).unwrap();
    s.write_formula(0, 3, Formula::new("SUBTOTAL(9,B2:B8)"))
        .unwrap();
    s.write_formula(1, 3, Formula::new("SUBTOTAL(109,B2:B8)"))
        .unwrap();
    if table {
        let cols = [
            TableColumn::new().set_header("Tên"),
            TableColumn::new().set_header("Số"),
        ];
        s.add_table(0, 0, 5, 1, &Table::new().set_name("T").set_columns(&cols))
            .unwrap();
    } else {
        s.write_string(0, 0, "Tên").unwrap();
        s.write_string(0, 1, "Số").unwrap();
        s.autofilter(0, 0, 5, 1).unwrap();
    }
    let mut wb = Workbook::open(wb.save_to_buffer().unwrap()).unwrap();
    hide(&mut wb, &[8]);
    wb.save().unwrap()
}

/// Sets `hidden="1"` on the 1-based `rows` of the sheet XML (each row exists).
fn hide(wb: &mut Workbook, rows: &[u32]) {
    let mut text = String::from_utf8(wb.read_raw(SHEET).unwrap()).unwrap();
    for r in rows {
        let at = format!("<row r=\"{r}\"");
        assert!(text.contains(&at), "no row {r}");
        text = text.replacen(&at, &format!("{at} hidden=\"1\""), 1);
    }
    wb.put_raw(SHEET, text.into_bytes());
}

/// `bytes` with the filter's criterion written in `part` and rows 3 and 4 hidden.
fn filtered_in_file(bytes: Vec<u8>, part: &str) -> Vec<u8> {
    let mut wb = Workbook::open(bytes).unwrap();
    let text = String::from_utf8(wb.read_raw(part).unwrap()).unwrap();
    let with = text.replacen(
        r#"<autoFilter ref="A1:B6"/>"#,
        &format!(r#"<autoFilter ref="A1:B6">{CRITERION}</autoFilter>"#),
        1,
    );
    assert_ne!(with, text, "{text}");
    wb.put_raw(part, with.into_bytes());
    hide(&mut wb, &[3, 4]);
    wb.save().unwrap()
}

/// The cached values of D1 and D2.
fn totals(bytes: &[u8]) -> (f64, f64) {
    let s = part_text(bytes, SHEET);
    let v = |at: &str| -> f64 {
        let i = s.find(&format!("<c r=\"{at}\"")).unwrap();
        let c = &s[i..i + s[i..].find("</c>").unwrap()];
        let v = c.split("<v>").nth(1).unwrap_or_else(|| panic!("{c}"));
        v.split("</v>").next().unwrap().parse().unwrap()
    };
    (v("D1"), v("D2"))
}

#[test]
fn without_a_criterion_hidden_rows_count_as_hidden_by_hand() {
    for table in [true, false] {
        let (out, _) = recalc_package(book(table)).unwrap();
        assert_eq!(totals(&out), (165.0, 65.0), "table {table}");
        // Rows 3 and 4 hidden but no filterColumn: hidden by hand, 9 counts them.
        let mut wb = Workbook::open(book(table)).unwrap();
        hide(&mut wb, &[3, 4]);
        let (out, _) = recalc_package(wb.save().unwrap()).unwrap();
        // 109: 165 - 2 - 3 - 100 = 60.
        assert_eq!(totals(&out), (165.0, 60.0), "table {table}");
    }
}

#[test]
fn a_table_filter_in_the_file_is_skipped_by_9_and_109() {
    let (out, _) = recalc_package(filtered_in_file(book(true), TABLE)).unwrap();
    assert_eq!(totals(&out), (160.0, 60.0));
}

#[test]
fn a_sheet_autofilter_in_the_file_is_skipped_by_9_and_109() {
    let (out, _) = recalc_package(filtered_in_file(book(false), SHEET)).unwrap();
    assert_eq!(totals(&out), (160.0, 60.0));
}

#[test]
fn applying_a_filter_with_the_op_updates_the_totals() {
    let set = json!([{ "col": 0, "values": ["a", "d", "e"], "blank": false }]);
    for table in [true, false] {
        let filter = if table {
            json!({ "op": "set_auto_filter", "sheet": "S", "table": "T", "range": "A1:B6", "set": set, "hide": [3, 4] })
        } else {
            json!({ "op": "set_auto_filter", "sheet": "S", "range": "A1:B6", "set": set, "hide": [3, 4] })
        };
        let (on, _) = run(&book(table), json!([filter]));
        assert!(part_text(&on.bytes, if table { TABLE } else { SHEET }).contains(CRITERION));
        assert_eq!(totals(&on.bytes), (160.0, 60.0), "table {table}");
        // The filter removed (buttons stay on for the table), rows 3 and 4 shown again.
        let off = if table {
            json!({ "op": "set_auto_filter", "sheet": "S", "table": "T", "range": "A1:B6", "clear": [0], "show": [3, 4] })
        } else {
            json!({ "op": "set_auto_filter", "sheet": "S", "range": null, "show": [3, 4] })
        };
        let (off, _) = run(&on.bytes, json!([off]));
        assert_eq!(totals(&off.bytes), (165.0, 65.0), "table {table}");
    }
}

#[test]
fn turning_a_table_filter_off_keeps_rows_hidden_by_hand() {
    // Filtered, then the criterion cleared without showing rows 3 and 4: they are hidden by
    // hand now, so 9 counts them again (165) and 109 still skips them (60).
    let set = json!([{ "col": 0, "values": ["a", "d", "e"], "blank": false }]);
    let (on, _) = run(
        &book(true),
        json!([{ "op": "set_auto_filter", "sheet": "S", "table": "T", "range": "A1:B6", "set": set, "hide": [3, 4] }]),
    );
    let (off, _) = run(
        &on.bytes,
        json!([{ "op": "set_auto_filter", "sheet": "S", "table": "T", "range": "A1:B6", "clear": [0] }]),
    );
    assert_eq!(totals(&off.bytes), (165.0, 60.0));
}

#[test]
fn the_viewer_skips_filtered_rows_in_uncached_subtotals() {
    for (table, part) in [(true, TABLE), (false, SHEET)] {
        let bytes = filtered_in_file(book(table), part);
        let mut wb = Workbook::open(bytes).unwrap();
        let text = String::from_utf8(wb.read_raw(SHEET).unwrap()).unwrap();
        let bare = text.replace("</f><v>0</v>", "</f>");
        assert_ne!(bare, text);
        wb.put_raw(SHEET, bare.into_bytes());
        let view = ViewWorkbook::from_bytes(wb.save().unwrap()).unwrap();
        let s = view.sheet("S").unwrap();
        let num = |row: u32| match s.cell(row, 3).unwrap().value {
            CellValue::Number(n) => n,
            v => panic!("D{}: {v:?}", row + 1),
        };
        assert_eq!((num(0), num(1)), (160.0, 60.0), "table {table}");
    }
}
