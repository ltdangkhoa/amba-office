//! Rows, columns and cells as operations, and the codes and texts of their refusals, which apps
//! show and choose messages by.

use amba_office::xlsx::test_support::small_book;

use super::*;
use crate::test_store::{refusal, Desk};

fn area(first_row: u32, last_row: u32, first_col: u32, last_col: u32) -> CellArea {
    CellArea {
        first_row,
        first_col,
        last_row,
        last_col,
    }
}

/// The formula of `Summary!B1`, which was `SUM(Data!B2:B5)`.
fn total(wb: &ViewWorkbook) -> Option<String> {
    let s = wb.sheet("Summary").unwrap();
    s.cell(0, 1).unwrap().formula.map(|f| f.into_owned())
}

#[test]
fn a_change_is_one_write_and_undone_in_one_step() {
    use StructureAction::*;
    use StructureAxis::*;
    for (axis, action, at, count, formula) in [
        (Rows, Insert, 2, 3, "SUM(Data!B2:B8)"),
        (Rows, Delete, 1, 2, "SUM(Data!B2:B3)"),
        (Cols, Insert, 0, 1, "SUM(Data!C2:C5)"),
        (Cols, Delete, 1, 1, "SUM(#REF!)"),
    ] {
        let d = Desk::new("a.xlsx", small_book());
        let ops = plan_structure(&d.view(), "Data", axis, action, at, count).unwrap();
        let saved = d.apply_and_undo(&ops);
        assert_eq!(
            total(&saved).as_deref(),
            Some(formula),
            "{axis:?} {action:?}"
        );
    }
    let d = Desk::new("a.xlsx", small_book());
    let ops = plan_shift(&d.view(), "Data", area(1, 4, 1, 1), CellShift::Right).unwrap();
    assert_eq!(
        total(&d.apply_and_undo(&ops)).as_deref(),
        Some("SUM(Data!C2:C5)")
    );
}

#[test]
fn refusals_have_their_code_and_text() {
    use StructureAction::*;
    use StructureAxis::*;
    let wb = ViewWorkbook::from_bytes(small_book()).unwrap();
    let outside = "outside_sheet";
    for (axis, action, at, count, want) in [
        (
            Rows,
            Insert,
            0,
            0,
            (outside, "0 rows from index 0 is outside the sheet"),
        ),
        (
            Rows,
            Insert,
            MAX_ROWS,
            1,
            (outside, "1 rows from index 1048576 is outside the sheet"),
        ),
        (
            Rows,
            Delete,
            5,
            u32::MAX,
            (outside, "4294967295 rows from index 5 is outside the sheet"),
        ),
        (
            Cols,
            Delete,
            MAX_COLS - 1,
            2,
            (outside, "2 columns from index 16383 is outside the sheet"),
        ),
        (
            Rows,
            Insert,
            0,
            MAX_INSERT + 1,
            ("too_many_lines", "at most 10000 rows or columns per insert"),
        ),
    ] {
        let (code, text) = refusal(plan_structure(&wb, "Data", axis, action, at, count));
        assert_eq!((code.as_str(), text.as_str()), want);
    }
    for r in [
        area(3, 2, 0, 0),
        area(0, 0, 2, 1),
        area(0, MAX_ROWS, 0, 0),
        area(0, 0, 0, MAX_COLS),
    ] {
        let (code, text) = refusal(plan_shift(&wb, "Data", r, CellShift::Down));
        assert_eq!(
            (code.as_str(), text.as_str()),
            (outside, "the range is outside the sheet")
        );
    }
    let unknown = ("no_sheet".to_string(), "no sheet named None".to_string());
    assert_eq!(
        refusal(plan_structure(&wb, "None", Rows, Insert, 0, 1)),
        unknown
    );
    assert_eq!(
        refusal(plan_shift(&wb, "None", area(0, 0, 0, 0), CellShift::Up)),
        unknown
    );
}
