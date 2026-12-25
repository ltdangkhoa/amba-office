//! The figures of a selection against a sheet whose numbers are known.

use rust_xlsxwriter::{Format, Workbook};

use super::*;
use crate::test_store::refusal;

fn area(first_row: u32, first_col: u32, last_row: u32, last_col: u32) -> CellArea {
    CellArea {
        first_row,
        first_col,
        last_row,
        last_col,
    }
}

/// A: 1 to 5, the 4 in a hidden row; B: dates of the same numbers; C: text, true, nothing.
fn book() -> ViewWorkbook {
    let mut wb = Workbook::new();
    let s = wb.add_worksheet().set_name("Data").unwrap();
    let date = Format::new().set_num_format("dd/mm/yyyy");
    for r in 0..5 {
        s.write_number(r, 0, f64::from(r) + 1.0).unwrap();
        s.write_number_with_format(r, 1, f64::from(r) + 1.0, &date)
            .unwrap();
    }
    s.write_string(0, 2, "text").unwrap();
    s.write_boolean(1, 2, true).unwrap();
    s.set_row_hidden(3).unwrap();
    ViewWorkbook::from_bytes(wb.save_to_buffer().unwrap()).unwrap()
}

fn stats(areas: &[CellArea]) -> SelectionStats {
    selection_stats(&book(), "Data", areas, Locale::EnUs).unwrap()
}

#[test]
fn numbers_count_without_hidden_rows_and_twice_in_two_areas() {
    let s = stats(&[area(0, 0, crate::MAX_ROWS - 1, 0), area(0, 0, 1, 2)]);
    // 1 2 3 5, then 1 2, the dates 1 2, a text and a boolean.
    assert_eq!((s.count, s.numeric_count), (10, 8));
    assert_eq!((s.sum, s.min, s.max), (17.0, Some(1.0), Some(5.0)));
    assert_eq!(s.average, Some(17.0 / 8.0));
    assert_eq!((s.texts.sum.as_str(), s.texts.max.as_str()), ("17", "5"));
    assert!(!s.date && !s.partial);
}

#[test]
fn dates_are_shown_as_dates_but_their_sum_is_not() {
    let s = stats(&[area(0, 1, 4, 1)]);
    assert!(s.date);
    assert_eq!(s.texts.min, "01/01/1900");
    assert_eq!(s.texts.sum, "11");
    // Beside other numbers they are plain numbers.
    let mixed = stats(&[area(0, 1, 0, 1), area(4, 0, 4, 0)]);
    assert!(!mixed.date);
    assert_eq!(mixed.texts.min, "1");
}

#[test]
fn text_alone_has_a_count_and_nothing_else() {
    let s = stats(&[area(0, 2, 4, 2)]);
    assert_eq!((s.count, s.numeric_count, s.average), (2, 0, None));
    assert_eq!(s.texts, StatTexts::default());
}

#[test]
fn refusals_have_their_code_and_text() {
    let one = area(0, 0, 0, 0);
    for (areas, code, text) in [
        (vec![], "no_cells", "select 1–64 areas"),
        (vec![one; 65], "too_many_cells", "select 1–64 areas"),
        (
            vec![area(1, 0, 0, 0)],
            "outside_sheet",
            "an area's first cell is after its last",
        ),
    ] {
        assert_eq!(refusal(check_stats(&areas)), (code.into(), text.into()));
    }
    let e = refusal(selection_stats(&book(), "None", &[one], Locale::EnUs));
    assert_eq!(e, ("no_sheet".into(), "no sheet named None".into()));
}
