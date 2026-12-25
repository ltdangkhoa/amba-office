//! Emptied cells, and what is refused: outside the sheet, too much at once, a part of an array.

use rust_xlsxwriter::{Format, Workbook};

use super::*;
use crate::test_store::{refusal, Desk};
use crate::{Actor, OpsOptions, Precondition, WriteMeta};

fn area(first_row: u32, first_col: u32, last_row: u32, last_col: u32) -> CellArea {
    CellArea {
        first_row,
        first_col,
        last_row,
        last_col,
    }
}

/// A1:B5 bold numbers, C1 spills to C5, an array of the old kind in E1:E3, G1 reads A1.
fn book() -> Vec<u8> {
    let mut wb = Workbook::new();
    let s = wb.add_worksheet().set_name("Data").unwrap();
    let bold = Format::new().set_bold();
    for r in 0..5 {
        for c in 0..2 {
            s.write_number_with_format(r, c, f64::from(r) + 1.0, &bold)
                .unwrap();
        }
        s.write_number(r, 2, f64::from(r) + 1.0).unwrap();
    }
    s.write_dynamic_array_formula(0, 2, 4, 2, "=SEQUENCE(5)")
        .unwrap();
    s.write_array_formula(0, 4, 2, 4, "{=A1:A3*2}").unwrap();
    s.write_formula(0, 6, "=A1+1").unwrap();
    wb.save_to_buffer().unwrap()
}

/// The displayed content of a cell: a number, or nothing.
fn number(wb: &ViewWorkbook, row: u32, col: u32) -> Option<f64> {
    use amba_office::xlsx::view::CellValue;
    match wb.sheet("Data").unwrap().cell(row, col)?.value {
        CellValue::Number(n) => Some(n),
        _ => None,
    }
}

#[test]
fn several_areas_are_emptied_in_one_step_and_keep_their_formats() {
    let d = Desk::new("a.xlsx", book());
    let areas = [area(0, 0, 1, 1), area(3, 1, 4, 1)];
    let ops = plan_clear(&d.view(), "Data", &areas).unwrap();
    let saved = d.apply_and_undo(&ops);
    let left = |c| (0..5).map(|r| number(&saved, r, c)).collect::<Vec<_>>();
    assert_eq!(left(0), [None, None, Some(3.0), Some(4.0), Some(5.0)]);
    assert_eq!(left(1), [None, None, Some(3.0), None, None]);
    assert_eq!(number(&saved, 0, 6), Some(1.0), "the reader counts again");
    let before = d.view();
    let style = |wb: &ViewWorkbook| wb.sheet("Data").unwrap().cell(0, 0).unwrap().style;
    assert_eq!(style(&saved), style(&before));
}

#[test]
fn a_spill_goes_with_its_first_cell_only() {
    let d = Desk::new("a.xlsx", book());
    let wb = d.view();
    // One result, some of them, and results beside other cells.
    for part in [area(2, 2, 2, 2), area(1, 2, 4, 2), area(1, 0, 6, 3)] {
        let e = refusal(plan_clear(&wb, "Data", &[area(0, 0, 0, 0), part]));
        assert_eq!(e.0, "spill_part", "{part:?}");
    }
    for whole in [area(0, 2, 0, 2), area(0, 0, 2, 2), area(0, 2, 4, 2)] {
        let d = Desk::new("a.xlsx", book());
        let saved = d.apply_and_undo(&plan_clear(&wb, "Data", &[whole]).unwrap());
        for r in 0..5 {
            assert_eq!(number(&saved, r, 2), None, "{whole:?}: row {r}");
        }
    }
    // The results in one area and the first cell in another one.
    let both = [area(1, 2, 4, 2), area(0, 2, 0, 2)];
    assert!(plan_clear(&wb, "Data", &both).is_ok());
}

#[test]
fn a_part_of_an_old_array_is_refused_by_the_write() {
    let d = Desk::new("a.xlsx", book());
    let ops = plan_clear(&d.view(), "Data", &[area(1, 4, 1, 4)]).unwrap();
    let meta = WriteMeta::new(&Actor::Owner, "grid");
    let base = Precondition::Version(d.version());
    let options = OpsOptions::default();
    let e = d
        .session
        .apply_ops(&d.target, &ops, &base, options, &meta)
        .unwrap_err();
    assert!(e.to_string().contains("array"), "{e}");
    d.assert_untouched();
}

#[test]
fn refusals_have_their_code() {
    let wb = ViewWorkbook::from_bytes(book()).unwrap();
    let one = area(0, 0, 0, 0);
    for (sheet, areas, code) in [
        ("Data", vec![], "no_cells"),
        ("Data", vec![one; 65], "too_many_cells"),
        ("Data", vec![area(0, 0, 999_999, 5)], "too_many_cells"),
        ("Data", vec![area(3, 0, 2, 0)], "outside_sheet"),
        ("Data", vec![area(0, 0, MAX_ROWS, 0)], "outside_sheet"),
        ("Data", vec![area(0, 0, 0, MAX_COLS)], "outside_sheet"),
        ("None", vec![one], "no_sheet"),
    ] {
        assert_eq!(refusal(plan_clear(&wb, sheet, &areas)).0, code);
    }
}
