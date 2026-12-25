//! Sizes written, hidden, shown again and undone, and what is refused.

use rust_xlsxwriter::Workbook;

use super::*;
use crate::test_store::{refusal, Desk};

fn book() -> Vec<u8> {
    let mut wb = Workbook::new();
    let s = wb.add_worksheet().set_name("Data").unwrap();
    for r in 0..6 {
        s.write_number(r, 0, f64::from(r)).unwrap();
    }
    s.set_column_width(1, 20).unwrap();
    s.set_column_hidden(2).unwrap();
    s.set_row_height(1, 30).unwrap();
    s.set_row_hidden(2).unwrap();
    wb.save_to_buffer().unwrap()
}

fn col(col: u32, width: f64) -> ColSize {
    ColSize { col, width }
}

fn row(row: u32, height: Option<f64>) -> RowSize {
    RowSize { row, height }
}

#[test]
fn sizes_are_written_and_the_ones_before_are_told() {
    let d = Desk::new("a.xlsx", book());
    let wb = d.view();
    let before = wb.sheet("Data").unwrap();
    let cols = [col(1, 0.0), col(2, 12.5)];
    let rows = [row(0, Some(40.0)), row(1, None), row(2, Some(22.0))];
    let plan = plan_sizes(&wb, "Data", &cols, &rows).unwrap();
    assert_eq!(plan.previous_cols, [before.col_width(1), 0.0]);
    assert_eq!(plan.previous_rows, [None, Some(30.0), Some(0.0)]);

    let saved = d.apply_and_undo(&plan.ops);
    let s = saved.sheet("Data").unwrap();
    assert!(s.col_hidden(1) && !s.col_hidden(2));
    assert_eq!(s.col_width(2), 12.5);
    let shown = shown_heights(&saved, "Data", &rows).unwrap();
    assert_eq!((shown[0], shown[2]), (40.0, 22.0));
    assert!(shown[1] > 0.0 && shown[1] < 30.0, "fits its content");
    let hidden = shown_heights(&wb, "Data", &[row(2, None)]).unwrap();
    assert_eq!(hidden, [0.0]);
}

#[test]
fn the_default_size_is_one_step() {
    let d = Desk::new("a.xlsx", book());
    let ops = plan_default_size(&d.view(), "Data", Some(25.0), Some(14.0)).unwrap();
    let saved = d.apply_and_undo(&ops);
    let s = saved.sheet("Data").unwrap();
    assert_eq!((s.row_height(5_000), s.col_width(9_000)), (25.0, 14.0));
}

#[test]
fn refusals_have_their_code_and_text() {
    let nan = f64::NAN;
    let many = vec![row(0, None); MAX_RESIZE + 1];
    for (cols, rows, code, text) in [
        (vec![], vec![], "no_lines", "no column or row to resize"),
        (
            vec![],
            many,
            "too_many_lines",
            "at most 20000 columns and rows per resize",
        ),
        (
            vec![col(0, 255.5)],
            vec![],
            "bad_size",
            "column 0 width 255.5 out of range 0–255",
        ),
        (
            vec![col(0, nan)],
            vec![],
            "bad_size",
            "column 0 width NaN out of range 0–255",
        ),
        (
            vec![col(MAX_COLS, 1.0)],
            vec![],
            "bad_size",
            "column 16384 width 1 out of range 0–255",
        ),
        (
            vec![],
            vec![row(3, Some(-1.0))],
            "bad_size",
            "row 3 height Some(-1.0) out of range 0–409",
        ),
        (
            vec![],
            vec![row(MAX_ROWS, None)],
            "bad_size",
            "row 1048576 height None out of range 0–409",
        ),
    ] {
        let e = refusal(check_sizes(&cols, &rows));
        assert_eq!(e, (code.into(), text.into()));
    }
    for (height, width, code, text) in [
        (
            None,
            None,
            "no_lines",
            "no default row height or column width to set",
        ),
        (
            Some(0.0),
            None,
            "bad_size",
            "default row height Some(0.0) out of range (0, 409]",
        ),
        (
            None,
            Some(256.0),
            "bad_size",
            "default column width Some(256.0) out of range (0, 255]",
        ),
    ] {
        let e = refusal(default_size_op("Data", height, width));
        assert_eq!(e, (code.into(), text.into()));
    }
    let wb = ViewWorkbook::from_bytes(book()).unwrap();
    let none = refusal(plan_sizes(&wb, "None", &[col(0, 1.0)], &[]));
    assert_eq!(none.1, "no sheet named None");
    assert_eq!(
        refusal(plan_default_size(&wb, "None", Some(9.0), None)),
        none
    );
}
