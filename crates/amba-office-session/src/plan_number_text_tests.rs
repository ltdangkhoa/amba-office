//! Numbers stored as text that become numbers, and those that are left alone.

use amba_office::numfmt::FormatOptions;
use amba_office::xlsx::view::CellValue;
use rust_xlsxwriter::{Format, Workbook};

use super::*;
use crate::test_store::{refusal, Desk};

fn area(first_row: u32, last_row: u32, col: u32) -> CellArea {
    CellArea {
        first_row,
        first_col: col,
        last_row,
        last_col: col,
    }
}

/// Column A: `Mã`, `007` in the format of texts, `1.234,5`, `15%`, `12` in `0.00`, `x`, the number 3;
/// B1 sums them.
fn book() -> Vec<u8> {
    let mut wb = Workbook::new();
    let s = wb.add_worksheet().set_name("Data").unwrap();
    s.write_string(0, 0, "Mã").unwrap();
    let text = Format::new().set_num_format("@");
    s.write_string_with_format(1, 0, "007", &text).unwrap();
    s.write_string(2, 0, "1.234,5").unwrap();
    s.write_string(3, 0, "15%").unwrap();
    let fixed = Format::new().set_num_format("0.00");
    s.write_string_with_format(4, 0, "12", &fixed).unwrap();
    s.write_string(5, 0, "x").unwrap();
    s.write_number(6, 0, 3).unwrap();
    s.write_formula(0, 1, "=SUM(A1:A7)").unwrap();
    wb.save_to_buffer().unwrap()
}

/// Column A as it is stored, each with its format.
fn column(wb: &ViewWorkbook) -> Vec<(String, String)> {
    let (sheet, table) = (
        wb.sheet("Data").unwrap(),
        wb.style_table(Locale::ViVn).unwrap(),
    );
    let of = |r| {
        let c = sheet.cell(r, 0).unwrap();
        let value = match c.value {
            CellValue::Number(n) => format!("{n}"),
            CellValue::Text(t) => format!("'{t}"),
            other => format!("{other:?}"),
        };
        (value, table.num_format(c.style).code().to_string())
    };
    (0..7).map(of).collect()
}

#[test]
fn texts_become_the_numbers_they_read_as_in_one_step() {
    let d = Desk::new("a.xlsx", book());
    let areas = [area(0, 6, 0), area(1, 2, 0)];
    let ops = plan_to_numbers(&d.view(), "Data", &areas, Locale::ViVn).unwrap();
    let saved = d.apply_and_undo(&ops);
    let all = column(&saved);
    let all: Vec<_> = all.iter().map(|(v, f)| (v.as_str(), f.as_str())).collect();
    assert_eq!(
        all,
        [
            ("'Mã", "General"),
            ("7", "General"),
            ("1234.5", "#,##0.0"),
            ("0.15", "0%"),
            ("12", "0.00"),
            ("'x", "General"),
            ("3", "General"),
        ]
    );
    let sheet = saved.sheet("Data").unwrap();
    assert_eq!(sheet.cell(0, 1).unwrap().value, CellValue::Number(1256.65));
}

#[test]
fn ignored_numbers_are_told_no_more() {
    let d = Desk::new("a.xlsx", book());
    let ops = plan_ignore_number_texts(&d.view(), "Data", &[area(1, 1, 0), area(3, 5, 0)]).unwrap();
    let saved = d.apply_and_undo(&ops);
    let sheet = saved.sheet("Data").unwrap();
    let opts = FormatOptions {
        locale: Locale::ViVn,
        ..Default::default()
    };
    let told: Vec<u32> = (0..7)
        .filter(|r| {
            let cell = sheet.cell(*r, 0).unwrap();
            sheet.number_stored_as_text(&cell, &opts).is_some()
        })
        .collect();
    assert_eq!(told, [2]);
    let none = plan_to_numbers(&saved, "Data", &[area(3, 6, 0)], Locale::ViVn);
    assert_eq!(refusal(none).0, "no_number_texts");
}

#[test]
fn what_cannot_be_planned_is_refused() {
    let d = Desk::new("a.xlsx", book());
    let wb = d.view();
    let plan = |sheet: &str, areas: &[CellArea]| {
        let numbers = refusal(plan_to_numbers(&wb, sheet, areas, Locale::EnUs)).0;
        assert_eq!(
            numbers,
            refusal(plan_ignore_number_texts(&wb, sheet, areas)).0
        );
        numbers
    };
    assert_eq!(plan("Data", &[]), "no_cells");
    assert_eq!(plan("Data", &[area(0, MAX_ROWS, 0)]), "outside_sheet");
    assert_eq!(plan("None", &[area(0, 1, 0)]), "no_sheet");
}
