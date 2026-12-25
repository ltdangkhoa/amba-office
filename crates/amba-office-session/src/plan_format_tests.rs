//! Each action of the format bar written and undone, and what is refused.

use rust_xlsxwriter::{Format, Workbook};
use serde_json::json;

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

/// Numbers in A1:C6, those of B as `0.0`; E1:F2 is merged.
fn book() -> Vec<u8> {
    let mut wb = Workbook::new();
    let s = wb.add_worksheet().set_name("Data").unwrap();
    let decimal = Format::new().set_num_format("0.0");
    for r in 0..6 {
        s.write_number(r, 0, f64::from(r) + 1.0).unwrap();
        s.write_number_with_format(r, 1, f64::from(r) + 1.0, &decimal)
            .unwrap();
        s.write_number(r, 2, f64::from(r) + 1.0).unwrap();
    }
    s.merge_range(0, 4, 1, 5, "merged", &Format::new()).unwrap();
    wb.save_to_buffer().unwrap()
}

fn action(v: Value) -> FormatAction {
    serde_json::from_value(v).unwrap()
}

/// `v` on `areas`, saved and undone to the same bytes. The saved file, and the values dropped.
fn done(areas: &[CellArea], v: Value) -> (ViewWorkbook, usize) {
    let d = Desk::new("a.xlsx", book());
    let plan = plan_format(&d.view(), "Data", areas, &action(v)).unwrap();
    (d.apply_and_undo(&plan.ops), plan.cleared)
}

fn format(wb: &ViewWorkbook, row: u32, col: u32) -> CellFormat {
    read_format(wb, "Data", row, col, Locale::EnUs).unwrap()
}

fn refused(areas: &[CellArea], v: Value) -> (String, String) {
    let wb = ViewWorkbook::from_bytes(book()).unwrap();
    refusal(plan_format(&wb, "Data", areas, &action(v)))
}

#[test]
fn a_style_goes_to_every_area_in_one_step() {
    let areas = [area(0, 0, 1, 0), area(4, 2, 5, 2)];
    let bold = json!({"kind": "style", "style": {"bold": true, "fill": "FFF2CC"}});
    let (wb, _) = done(&areas, bold);
    for (row, col, is) in [(1, 0, true), (4, 2, true), (2, 0, false), (4, 1, false)] {
        let f = format(&wb, row, col);
        assert_eq!((f.bold, f.fill.is_some()), (is, is), "{row},{col}");
    }
}

#[test]
fn number_formats_start_from_the_first_cell() {
    let areas = [area(0, 1, 5, 2)];
    let code = |v| format(&done(&areas, v).0, 3, 2).num_format;
    assert_eq!(code(json!({"kind": "decimals", "delta": 1})), "0.00");
    assert_eq!(code(json!({"kind": "decimals", "delta": -1})), "0");
    assert_eq!(code(json!({"kind": "thousands"})), "#,##0.0");
    let percent = code(json!({"kind": "number", "preset": "percent"}));
    assert_eq!(percent, number_code(NumberPreset::Percent));
}

#[test]
fn borders_cell_styles_the_painter_and_clearing() {
    let one = [area(0, 0, 2, 2)];
    let d = Desk::new("a.xlsx", book());
    let border = action(json!({"kind": "border", "preset": "outside", "color": "C00000"}));
    let plan = plan_format(&d.view(), "Data", &one, &border).unwrap();
    assert!(plan.ops.len() > 1 && plan.cleared == 0);
    d.apply_and_undo(&plan.ops);

    let (wb, _) = done(&one, json!({"kind": "cellStyle", "name": " good "}));
    assert_eq!(format(&wb, 1, 1).cell_style.as_deref(), Some("Good"));
    let from = json!({"firstRow": 0, "firstCol": 1, "lastRow": 0, "lastCol": 1});
    let (wb, _) = done(
        &[area(2, 2, 3, 2)],
        json!({"kind": "copyFormat", "from": from}),
    );
    assert_eq!(format(&wb, 3, 2).num_format, "0.0");
    let (wb, _) = done(&one, json!({"kind": "clear"}));
    assert_eq!(format(&wb, 1, 1).num_format, "General");
}

#[test]
fn a_merge_keeps_the_top_left_value_and_takes_in_merges_inside() {
    let (wb, dropped) = done(&[area(0, 0, 1, 1)], json!({"kind": "merge"}));
    assert_eq!(dropped, 3);
    let s = wb.sheet("Data").unwrap();
    assert!(s.cell(0, 0).is_some_and(|c| !c.value.is_empty()));
    for (row, col) in [(0, 1), (1, 0), (1, 1)] {
        assert!(s.cell(row, col).is_none_or(|c| c.value.is_empty()));
    }
    assert_eq!(s.merges().len(), 2);

    // A single cell beside it is left out.
    let (wb, dropped) = done(
        &[area(0, 4, 3, 5), area(5, 5, 5, 5)],
        json!({"kind": "merge"}),
    );
    assert_eq!(dropped, 0);
    let merges = wb.sheet("Data").unwrap().merges().to_vec();
    assert_eq!(merges, [area(0, 4, 3, 5).range()]);

    let (wb, _) = done(&[area(1, 5, 1, 5)], json!({"kind": "unmerge"}));
    assert!(wb.sheet("Data").unwrap().merges().is_empty());
}

#[test]
fn whole_columns_count_by_columns() {
    let all = area(0, 0, MAX_ROWS - 1, MAX_COLS - 1);
    assert!(check_format(&[all]).is_ok());
    assert!(check_format(&[area(0, 0, MAX_ROWS - 1, 11)]).is_ok());
    assert!(check_format(&[area(0, 0, 199_999, 0)]).is_ok());
    let e = refusal(check_format(&[area(0, 0, 199_999, 0), area(0, 1, 0, 1)]));
    let text = "the selection has 200001 cells; at most 200000 can be formatted at once";
    assert_eq!(e, ("too_many_cells".into(), text.into()));
}

#[test]
fn refusals_have_their_code_and_text() {
    let one = area(0, 0, 0, 0);
    let clear = || json!({"kind": "clear"});
    let style = |s: Value| json!({"kind": "style", "style": s});
    let bad = json!({"firstRow": 3, "firstCol": 0, "lastRow": 2, "lastCol": 0});
    for (areas, v, code, text) in [
        (vec![], clear(), "no_cells", "select 1–64 areas to format"),
        (
            vec![one; 65],
            clear(),
            "too_many_cells",
            "select 1–64 areas to format",
        ),
        (
            vec![area(0, 0, 0, MAX_COLS)],
            clear(),
            "outside_sheet",
            "A1:XFE1 is outside the sheet",
        ),
        (
            vec![one],
            json!({"kind": "copyFormat", "from": bad}),
            "outside_sheet",
            "A4:A3 is outside the sheet",
        ),
        (
            vec![one],
            style(json!({})),
            "bad_style",
            "nothing to format",
        ),
        (
            vec![one],
            json!({"kind": "cellStyle", "name": "None such"}),
            "no_cell_style",
            "no cell style named None such",
        ),
        (
            vec![one],
            json!({"kind": "merge"}),
            "nothing_to_merge",
            "select at least two cells to merge",
        ),
        (
            vec![area(1, 3, 2, 4)],
            json!({"kind": "merge"}),
            "merged_part",
            "D2:E3 overlaps the merged range E1:F2",
        ),
        (
            vec![one],
            json!({"kind": "unmerge"}),
            "no_merged_cells",
            "the selection has no merged cells",
        ),
    ] {
        assert_eq!(refused(&areas, v), (code.into(), text.into()));
    }
    let (code, text) = refused(&[one], style(json!({"align": 1})));
    assert!(
        code == "bad_style" && text.starts_with("bad style: "),
        "{text}"
    );

    let wb = ViewWorkbook::from_bytes(book()).unwrap();
    let e = ("no_sheet".to_string(), "no sheet named None".to_string());
    let en = Locale::EnUs;
    assert_eq!(
        refusal(plan_format(&wb, "None", &[one], &FormatAction::Clear)),
        e
    );
    assert_eq!(refusal(read_format(&wb, "None", 0, 0, en)), e);
    assert_eq!(refusal(preview_code(&wb, "None", 0, 0, "0", en)), e);
}

#[test]
fn a_code_is_shown_on_the_cell_or_on_a_sample() {
    let wb = ViewWorkbook::from_bytes(book()).unwrap();
    let of = |row| preview_code(&wb, "Data", row, 0, "0.00", Locale::EnUs).unwrap();
    assert_eq!((of(1).text.as_str(), of(1).sample), ("2.00", false));
    assert!(of(50).sample);
}
