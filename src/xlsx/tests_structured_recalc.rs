//! Tables with Vietnamese column names: totals rows (`SUBTOTAL(109,[Giá trị])`) and
//! calculated columns (`[@Số]*2`) get their values from the recalculation after an edit,
//! after `add_table_row` and `expand_table`, from the whole-package recalculation, and in the
//! viewer when the file has no cached value. Expected numbers are worked out by hand in the
//! comments.

use rust_xlsxwriter::{Formula, Table, TableColumn, TableFunction, Workbook as Writer};
use serde_json::json;

use crate::xlsx::recalc::recalc_package;
use crate::xlsx::test_support::*;
use crate::xlsx::view::{CellValue, ViewWorkbook};
use crate::xlsx::Workbook;

/// Sheet `Tables` as the app's parity fixture lays it out, every formula cached as 0 (as
/// rust_xlsxwriter leaves it):
/// - `Sales` B2:D6: Mục, Số (1..=4 on rows 3..=6), Tiền = `[@Số]*2`;
/// - `Totals` H2:I8: Nhãn, Giá trị (2..=6 on rows 3..=7), totals row 8 = SUM of Giá trị.
fn book() -> Vec<u8> {
    let mut wb = Writer::new();
    let s = wb.add_worksheet().set_name("Tables").unwrap();
    for r in 2..6u32 {
        s.write_string(r, 1, format!("Mục {}", r - 1)).unwrap();
        s.write_number(r, 2, f64::from(r - 1)).unwrap();
    }
    let sales = [
        TableColumn::new().set_header("Mục"),
        TableColumn::new().set_header("Số"),
        TableColumn::new()
            .set_header("Tiền")
            .set_formula(Formula::new("[@Số]*2")),
    ];
    s.add_table(
        1,
        1,
        5,
        3,
        &Table::new().set_name("Sales").set_columns(&sales),
    )
    .unwrap();
    for r in 2..7u32 {
        s.write_string(r, 7, format!("Dòng {r}")).unwrap();
        s.write_number(r, 8, f64::from(r)).unwrap();
    }
    let totals = [
        TableColumn::new()
            .set_header("Nhãn")
            .set_total_label("Tổng"),
        TableColumn::new()
            .set_header("Giá trị")
            .set_total_function(TableFunction::Sum),
    ];
    s.add_table(
        1,
        7,
        7,
        8,
        &Table::new()
            .set_name("Totals")
            .set_columns(&totals)
            .set_total_row(true),
    )
    .unwrap();
    wb.save_to_buffer().unwrap()
}

fn sheet(bytes: &[u8]) -> String {
    part_text(bytes, "xl/worksheets/sheet1.xml")
}

/// The `<c>` element of `at` in the sheet XML.
fn cell_xml(bytes: &[u8], at: &str) -> String {
    let s = sheet(bytes);
    let i = s
        .find(&format!("<c r=\"{at}\""))
        .unwrap_or_else(|| panic!("no {at}"));
    let end = s[i..].find("</c>").map(|e| i + e + 4).unwrap();
    s[i..end].to_string()
}

fn cached(bytes: &[u8], at: &str) -> f64 {
    let c = cell_xml(bytes, at);
    let v = c.split("<v>").nth(1).unwrap_or_else(|| panic!("{c}"));
    v.split("</v>").next().unwrap().parse().unwrap()
}

#[test]
fn the_fixture_is_what_the_app_opens() {
    let b = book();
    // As written: the 2007 this-row form, the unqualified totals reference, cached zeros.
    assert!(cell_xml(&b, "D3").contains("<f>[[#This Row],Số]*2</f><v>0</v>"));
    assert!(cell_xml(&b, "I8").contains("<f>SUBTOTAL(109,[Giá trị])</f><v>0</v>"));
}

#[test]
fn whole_package_recalc_fills_totals_and_calculated_columns() {
    let (out, stats) = recalc_package(book()).unwrap();
    // Tiền = Số*2: 2, 4, 6, 8; the totals row: 2+3+4+5+6 = 20.
    for (at, want) in [
        ("D3", 2.0),
        ("D4", 4.0),
        ("D5", 6.0),
        ("D6", 8.0),
        ("I8", 20.0),
    ] {
        assert_eq!(cached(&out, at), want, "{at}");
    }
    assert_eq!(stats.unresolved_total, 0, "{stats:?}");
    // The formula text stays as written.
    assert!(cell_xml(&out, "D3").contains("<f>[[#This Row],Số]*2</f>"));
    assert!(cell_xml(&out, "I8").contains("<f>SUBTOTAL(109,[Giá trị])</f>"));
}

#[test]
fn tab_then_a_typed_value_updates_the_totals_row() {
    let ops = json!([
        { "op": "add_table_row", "table": "Totals" },
        { "op": "set_cells", "sheet": "Tables", "cells": [{ "ref": "I8", "value": 100 }] },
    ]);
    let (out, _) = run(&book(), ops);
    // The totals row moved to 9; 2+3+4+5+6+100 = 120.
    assert!(cell_xml(&out.bytes, "I9").contains("SUBTOTAL(109,[Giá trị])"));
    assert_eq!(cached(&out.bytes, "I9"), 120.0);
    // A later edit of a data cell: 120 - 6 + 16 = 130.
    let ops = json!([
        { "op": "set_cells", "sheet": "Tables", "cells": [{ "ref": "I7", "value": 16 }] },
    ]);
    let (out, _) = run(&out.bytes, ops);
    assert_eq!(cached(&out.bytes, "I9"), 130.0);
}

#[test]
fn tab_then_a_typed_value_fills_the_calculated_column() {
    let ops = json!([
        { "op": "add_table_row", "table": "Sales" },
        { "op": "set_cells", "sheet": "Tables", "cells": [{ "ref": "C7", "value": 5 }] },
    ]);
    let (out, _) = run(&book(), ops);
    // New row 7: Tiền = 5*2 = 10; the rows above are computed too.
    assert_eq!(cached(&out.bytes, "D7"), 10.0);
    assert_eq!(cached(&out.bytes, "D6"), 8.0);
}

#[test]
fn a_row_typed_below_the_table_is_computed() {
    let ops = json!([
        { "op": "set_cells", "sheet": "Tables", "cells": [{ "ref": "C7", "value": 7 }] },
        { "op": "expand_table", "table": "Sales", "cell": "C7" },
    ]);
    let (out, _) = run(&book(), ops);
    assert!(part_text(&out.bytes, "xl/tables/table1.xml").contains(r#"ref="B2:D7""#));
    // 7*2 = 14.
    assert_eq!(cached(&out.bytes, "D7"), 14.0);
}

#[test]
fn every_structured_form_evaluates_after_an_edit() {
    // Formulas on the right of the tables (columns E and K).
    let ops = json!([
        { "op": "set_cells", "sheet": "Tables", "cells": [
            // 2+3+4+5+6 = 20.
            { "ref": "K2", "formula": "SUBTOTAL(109,Totals[Giá trị])" },
            // AVERAGE: 20/5 = 4.
            { "ref": "K3", "formula": "SUBTOTAL(101,Totals[Giá trị])" },
            // COUNTA of the data rows of Nhãn: 5.
            { "ref": "K4", "formula": "SUBTOTAL(103,Totals[Nhãn])" },
            // The totals row: the label (text) and the SUBTOTAL cell (20).
            { "ref": "K5", "formula": "SUM(Totals[#Totals])" },
            // 1+2+3+4 = 10.
            { "ref": "K6", "formula": "SUM(Sales[[#Data],[Số]])" },
            // Header, data and totals of Giá trị: 20 (header is text) + 20 = 40.
            { "ref": "K7", "formula": "SUM(Totals[[#All],[Giá trị]])" },
            // Table-qualified this-row on the table's row 4, beside it: Số = 2.
            { "ref": "E4", "formula": "Sales[@Số]+0" },
        ] },
    ]);
    let (out, report) = run(&book(), ops);
    assert!(report.problems.is_empty(), "{:?}", report.problems);
    for (at, want) in [
        ("K2", 20.0),
        ("K3", 4.0),
        ("K4", 5.0),
        ("K5", 20.0),
        ("K6", 10.0),
        ("K7", 40.0),
        ("E4", 2.0),
    ] {
        assert_eq!(cached(&out.bytes, at), want, "{at}");
    }
    // `[@…]` is stored as Excel stores it.
    assert!(cell_xml(&out.bytes, "E4").contains("<f>Sales[[#This Row],[Số]]+0</f>"));
}

#[test]
fn a_short_form_typed_in_a_table_is_stored_qualified() {
    let ops = json!([
        { "op": "set_cells", "sheet": "Tables", "cells": [
            // Inside Sales, row 5: Số = 3, so 3*3 = 9.
            { "ref": "D5", "formula": "[@Số]*3" },
            // Inside Totals, row 4: Giá trị = 3, so 30.
            { "ref": "H4", "formula": "=[@[Giá trị]]*10" },
        ] },
    ]);
    let (out, _) = run(&book(), ops);
    assert!(cell_xml(&out.bytes, "D5").contains("<f>Sales[[#This Row],[Số]]*3</f><v>9</v>"));
    assert!(cell_xml(&out.bytes, "H4").contains("<f>Totals[[#This Row],[Giá trị]]*10</f><v>30</v>"));
}

#[test]
fn subtotal_109_skips_hidden_rows_and_9_does_not() {
    let ops = json!([
        { "op": "set_cells", "sheet": "Tables", "cells": [
            { "ref": "K2", "formula": "SUBTOTAL(9,Totals[Giá trị])" },
        ] },
    ]);
    let (out, _) = run(&book(), ops);
    // Hide row 5 (Giá trị 4) by hand in the XML, then recalc the whole package.
    let mut wb = Workbook::open(out.bytes).unwrap();
    let part = "xl/worksheets/sheet1.xml";
    let text = String::from_utf8(wb.read_raw(part).unwrap()).unwrap();
    let hidden = text.replacen("<row r=\"5\"", "<row r=\"5\" hidden=\"1\"", 1);
    assert_ne!(hidden, text);
    wb.put_raw(part, hidden.into_bytes());
    let (out, _) = recalc_package(wb.save().unwrap()).unwrap();
    // 109: 20 - 4 = 16; 9: 20.
    assert_eq!(cached(&out, "I8"), 16.0);
    assert_eq!(cached(&out, "K2"), 20.0);
}

#[test]
fn the_viewer_computes_uncached_table_formulas_and_shows_the_short_form() {
    // The file without cached values (as openpyxl writes formulas).
    let mut wb = Workbook::open(book()).unwrap();
    let part = "xl/worksheets/sheet1.xml";
    let text = String::from_utf8(wb.read_raw(part).unwrap()).unwrap();
    wb.put_raw(part, text.replace("</f><v>0</v>", "</f>").into_bytes());
    let bytes = wb.save().unwrap();
    let view = ViewWorkbook::from_bytes(bytes).unwrap();
    let s = view.sheet("Tables").unwrap();
    let num = |row: u32, col: u32| match s.cell(row, col).unwrap().value {
        CellValue::Number(n) => n,
        v => panic!("{row},{col}: {v:?}"),
    };
    assert_eq!(num(2, 3), 2.0, "D3 = 1*2");
    assert_eq!(num(5, 3), 8.0, "D6 = 4*2");
    assert_eq!(num(7, 8), 20.0, "I8 = 2+3+4+5+6");
    // The formula as people read it.
    assert_eq!(s.cell(2, 3).unwrap().formula.as_deref(), Some("[@Số]*2"));
    assert_eq!(
        s.cell(7, 8).unwrap().formula.as_deref(),
        Some("SUBTOTAL(109,[Giá trị])")
    );
}
