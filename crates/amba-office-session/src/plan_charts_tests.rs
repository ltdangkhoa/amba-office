//! What a new chart takes from the cells.

use rust_xlsxwriter::{ExcelDateTime, Format, Workbook, Worksheet};

use super::*;
use crate::test_store::{refusal, Desk};

fn area(first_row: u32, first_col: u32, last_row: u32, last_col: u32) -> CellArea {
    CellArea {
        first_row,
        first_col,
        last_row,
        last_col,
    }
}

fn plan(fill: impl Fn(&mut Worksheet), kind: &str, range: CellArea) -> Result<Op, SessionError> {
    plan_all(fill, kind, vec![range])
}

fn plan_all(
    fill: impl Fn(&mut Worksheet),
    kind: &str,
    ranges: Vec<CellArea>,
) -> Result<Op, SessionError> {
    let mut wb = Workbook::new();
    let s = wb.add_worksheet().set_name("My Data").unwrap();
    fill(s);
    let desk = Desk::new("a.xlsx", wb.save_to_buffer().unwrap());
    let chart = NewChart {
        ranges,
        kind: kind.into(),
        place: area(1, 5, 15, 12),
    };
    chart_of_cells(&desk.view(), "My Data", &chart)
}

/// The title, and each series as `name|categories|values` without the sheet.
fn shown(op: Result<Op, SessionError>) -> (String, Vec<String>) {
    let Ok(Op::AddChart { title, series, .. }) = op else {
        panic!("{op:?}");
    };
    let all = series.iter().map(|s| {
        format!("{}|{}|{}", s.name, s.categories, s.values)
            .replace("'My Data'!", "")
            .replace('$', "")
    });
    (title, all.collect())
}

/// Month, Sales, Costs in A1:C5.
fn months(s: &mut Worksheet) {
    s.write_row(0, 0, ["Month", "Sales", "Costs"]).unwrap();
    for (r, m) in ["Jan", "Feb", "Mar", "Apr"].iter().enumerate() {
        let r = r as u32 + 1;
        s.write(r, 0, *m).unwrap();
        s.write(r, 1, r * 10).unwrap();
        s.write(r, 2, r * 7).unwrap();
    }
}

#[test]
fn headers_and_names_are_read_from_one_cell_or_a_range() {
    let both = ["B1|A2:A5|B2:B5", "C1|A2:A5|C2:C5"];
    for range in [area(2, 1, 2, 1), area(0, 0, 4, 2), area(0, 0, 1_048_575, 2)] {
        let (title, series) = shown(plan(months, "column", range));
        assert_eq!(
            (title.as_str(), series),
            ("", both.map(String::from).to_vec())
        );
    }
    let Ok(Op::AddChart { anchor, size, .. }) = plan(months, "line", area(0, 0, 4, 2)) else {
        panic!()
    };
    assert_eq!((anchor.as_str(), size), ("F2", Some((8, 15))));
    // Numbers alone.
    let (_, series) = shown(plan(months, "column", area(1, 1, 4, 2)));
    assert_eq!(series, ["||B2:B5", "||C2:C5"]);
    // One series gives the title; a pie has only one.
    let (title, series) = shown(plan(months, "pie", area(0, 0, 4, 2)));
    assert_eq!((title.as_str(), series.len()), ("Sales", 1));
}

#[test]
fn a_wide_block_has_its_series_in_rows() {
    let wide = |s: &mut Worksheet| {
        // Years under an empty corner are names, not a series.
        s.write_row(0, 1, [2021, 2022, 2023, 2024]).unwrap();
        s.write(1, 0, "North").unwrap();
        s.write_row(1, 1, [1, 2, 3, 4]).unwrap();
        s.write(2, 0, "South").unwrap();
        s.write_row(2, 1, [5, 6, 7, 8]).unwrap();
    };
    let (_, series) = shown(plan(wide, "column", area(1, 1, 1, 1)));
    assert_eq!(series, ["A2|B1:E1|B2:E2", "A3|B1:E1|B3:E3"]);
}

#[test]
fn dates_name_points_and_odd_cells_do_not_drop_a_column() {
    let fill = |s: &mut Worksheet| {
        let day = Format::new().set_num_format("dd/mm/yyyy");
        s.write(0, 0, "Report").unwrap();
        s.write_row(1, 0, ["Day", "Who", "Qty", "Note"]).unwrap();
        for r in 2..8u32 {
            let d = ExcelDateTime::from_ymd(2026, 5, r as u8).unwrap();
            s.write_with_format(r, 0, &d, &day).unwrap();
            s.write(r, 1, "An").unwrap();
            s.write(r, 2, r).unwrap();
        }
        // Without a number at first, and with a word.
        s.write_blank(2, 2, &Format::new()).unwrap();
        s.write(5, 2, "n/a").unwrap();
        s.write(6, 3, "late").unwrap();
    };
    let (title, series) = shown(plan(fill, "column", area(3, 1, 3, 1)));
    assert_eq!(
        (title.as_str(), series),
        ("Qty", vec!["C2|A3:A8|C3:C8".to_string()])
    );
}

#[test]
fn a_scatter_chart_takes_its_first_numbers_as_horizontal() {
    let (_, series) = shown(plan(months, "scatter", area(0, 1, 4, 2)));
    assert_eq!(series, ["C1|B2:B5|C2:C5"]);
}

#[test]
fn cells_without_numbers_make_no_chart() {
    let none = plan(months, "column", area(0, 0, 4, 0));
    assert_eq!(refusal(none).0, "chart_no_numbers");
    let empty = plan(months, "column", area(20, 20, 20, 20));
    assert_eq!(refusal(empty).0, "chart_no_numbers");
    let many = |s: &mut Worksheet| {
        for c in 0..300u16 {
            for r in 0..301 {
                s.write(r, c, 1).unwrap();
            }
        }
    };
    assert_eq!(
        refusal(plan(many, "line", area(0, 0, 300, 299))).0,
        "chart_too_many"
    );
}

#[test]
fn ranges_side_by_side_leave_out_what_is_between() {
    let of = |ranges: &[CellArea]| plan_all(months, "column", ranges.to_vec());
    let (title, series) = shown(of(&[area(0, 2, 4, 2), area(0, 0, 4, 0)]));
    assert_eq!(
        (title.as_str(), series),
        ("Costs", vec!["C1|A2:A5|C2:C5".to_string()])
    );
    // Rows below each other are series.
    let (_, series) = shown(of(&[area(0, 0, 0, 2), area(3, 0, 3, 2)]));
    assert_eq!(series, ["A4|B1:C1|B4:C4"]);
    assert_eq!(
        refusal(of(&[area(0, 0, 4, 0), area(1, 1, 4, 1)])).0,
        "chart_ranges"
    );
}
