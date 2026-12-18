//! Insert / delete cells with a shift (`insert_cells`, `delete_cells`): the band's cells move
//! with their formats, formulas and references, merges, rules, notes and links; everything
//! outside stays; what the shift cannot keep exact is refused. Every successful edit passes
//! the verification gate (`run`).

use rust_xlsxwriter::{
    ConditionalFormatCell, ConditionalFormatCellRule, DataValidation, Format, Note, Table,
    Workbook as Writer,
};
use serde_json::json;

use crate::xlsx::test_support::*;

/// Data: A1:A6 = 1..6 (A3 bold), B1:B6 = 10..60, formulas in C and D, a rule on A2:A5, a list
/// validation on B2:B3, a merge E1:F1, a note on A5, a link in A6; Other reads Data; the name
/// `Pick` is Data!$A$4.
fn shift_book() -> Vec<u8> {
    let mut wb = Writer::new();
    let bold = Format::new().set_bold();
    let d = wb.add_worksheet().set_name("Data").unwrap();
    for r in 0..5u32 {
        if r == 2 {
            d.write_number_with_format(r, 0, f64::from(r + 1), &bold)
                .unwrap();
        } else {
            d.write_number(r, 0, f64::from(r + 1)).unwrap();
        }
    }
    d.write_url_with_text(5, 0, "https://example.com/a6", "6")
        .unwrap();
    for r in 0..6u32 {
        d.write_number(r, 1, f64::from((r + 1) * 10)).unwrap();
    }
    d.write_formula(0, 2, "=SUM(A1:A6)").unwrap();
    d.write_formula(1, 2, "=A3*2").unwrap();
    d.write_formula(2, 2, "=SUM(A1:B6)").unwrap();
    d.write_formula(0, 3, "=A4").unwrap();
    d.merge_range(0, 4, 0, 5, "Gộp", &bold).unwrap();
    d.add_conditional_format(
        1,
        0,
        4,
        0,
        &ConditionalFormatCell::new()
            .set_rule(ConditionalFormatCellRule::GreaterThan(2))
            .set_format(Format::new().set_bold()),
    )
    .unwrap();
    d.add_data_validation(
        1,
        1,
        2,
        1,
        &DataValidation::new()
            .allow_list_strings(&["20", "30"])
            .unwrap(),
    )
    .unwrap();
    d.insert_note(4, 0, &Note::new("ghi chú A5").set_author("QA"))
        .unwrap();
    let o = wb.add_worksheet().set_name("Other").unwrap();
    o.write_formula(0, 0, "=Data!A5").unwrap();
    o.write_formula(1, 0, "=SUM(Data!A1:B2)").unwrap();
    wb.define_name("Pick", "=Data!$A$4").unwrap();
    wb.save_to_buffer().unwrap()
}

fn has_cell(m: &crate::verifier::model_xlsx::Workbook, sheet: &str, at: &str) -> bool {
    cell(m, sheet, at).is_some_and(|c| !c.value.is_empty() || c.formula.is_some())
}

#[test]
fn insert_cells_shift_down_moves_the_band_and_its_references() {
    let input = shift_book();
    let before = model(&input);
    let (out, _) = run(
        &input,
        json!([{ "op": "insert_cells", "sheet": "Data", "range": "A3:A4", "shift": "down" }]),
    );
    let m = model(&out.bytes);
    // The band's cells moved down two rows (with their format), the new cells are empty.
    assert_eq!(value(&m, "Data", "A5"), "3");
    assert_eq!(
        cell(&m, "Data", "A5").unwrap().style,
        cell(&before, "Data", "A3").unwrap().style
    );
    assert_eq!(value(&m, "Data", "A7"), "5");
    assert_eq!(value(&m, "Data", "A8"), "6");
    assert!(!has_cell(&m, "Data", "A3") && !has_cell(&m, "Data", "A4"));
    // Outside the band nothing moved.
    assert_eq!(value(&m, "Data", "B3"), "30");
    assert_eq!(value(&m, "Data", "B6"), "60");
    // References: inside the band they follow (ranges grow), across it they stay.
    assert_eq!(formula(&m, "Data", "C1"), "SUM(A1:A8)");
    assert_eq!(formula(&m, "Data", "C2"), "A5*2");
    assert_eq!(formula(&m, "Data", "C3"), "SUM(A1:B6)");
    assert_eq!(formula(&m, "Data", "D1"), "A6");
    assert_eq!(formula(&m, "Other", "A1"), "Data!A7");
    assert_eq!(formula(&m, "Other", "A2"), "SUM(Data!A1:B2)");
    assert_eq!(m.defined_names["Pick"], "Data!$A$6");
    let data = m.sheet("Data").unwrap();
    assert!(
        data.cond_formats.iter().any(|c| c.starts_with("A2:A7 ")),
        "{:?}",
        data.cond_formats
    );
    assert!(
        data.validations.iter().any(|v| v.starts_with("B2:B3 ")),
        "{:?}",
        data.validations
    );
    assert!(data.merges.contains("E1:F1"), "{:?}", data.merges);
    assert!(
        data.comments.iter().any(|c| c.starts_with("A7: ")),
        "{:?}",
        data.comments
    );
    let sheet = part_text(&out.bytes, "xl/worksheets/sheet1.xml");
    assert!(sheet.contains(r#"<hyperlink ref="A8""#), "{sheet}");
    // The note's shape followed its cell (0-based row 6).
    let vml = parts(&out.bytes)
        .into_iter()
        .find(|(k, _)| k.ends_with(".vml"))
        .map(|(_, v)| String::from_utf8(v).unwrap())
        .unwrap();
    assert!(vml.contains("<x:Row>6</x:Row>"), "{vml}");
}

#[test]
fn delete_cells_shift_up_pulls_the_band_up_and_shrinks_ranges() {
    let (out, _) = run(
        &shift_book(),
        json!([{ "op": "delete_cells", "sheet": "Data", "range": "A2", "shift": "up" }]),
    );
    let m = model(&out.bytes);
    assert_eq!(value(&m, "Data", "A1"), "1");
    assert_eq!(value(&m, "Data", "A2"), "3");
    assert_eq!(value(&m, "Data", "A5"), "6");
    assert!(!has_cell(&m, "Data", "A6"));
    assert_eq!(value(&m, "Data", "B2"), "20");
    assert_eq!(formula(&m, "Data", "C1"), "SUM(A1:A5)");
    assert_eq!(formula(&m, "Data", "C2"), "A2*2");
    assert_eq!(formula(&m, "Data", "D1"), "A3");
    assert_eq!(formula(&m, "Other", "A1"), "Data!A4");
    assert_eq!(m.defined_names["Pick"], "Data!$A$3");
    let data = m.sheet("Data").unwrap();
    assert!(
        data.cond_formats.iter().any(|c| c.starts_with("A2:A4 ")),
        "{:?}",
        data.cond_formats
    );
    assert!(data.comments.iter().any(|c| c.starts_with("A4: ")));
}

#[test]
fn insert_and_delete_cells_shift_right_and_left_move_only_their_rows() {
    let input = shift_book();
    let (out, _) = run(
        &input,
        json!([{ "op": "insert_cells", "sheet": "Data", "range": "B2:B3", "shift": "right" }]),
    );
    let m = model(&out.bytes);
    assert_eq!(value(&m, "Data", "C2"), "20");
    assert_eq!(value(&m, "Data", "C3"), "30");
    assert!(!has_cell(&m, "Data", "B2") && !has_cell(&m, "Data", "B3"));
    assert_eq!(value(&m, "Data", "B4"), "40", "row 4 is outside the band");
    assert_eq!(
        formula(&m, "Data", "D2"),
        "A3*2",
        "C2 moved right, A3 stays"
    );
    assert_eq!(
        formula(&m, "Data", "D3"),
        "SUM(A1:B6)",
        "a range across the band stays"
    );
    assert_eq!(
        formula(&m, "Data", "C1"),
        "SUM(A1:A6)",
        "row 1 is outside the band"
    );
    let data = m.sheet("Data").unwrap();
    assert!(
        data.validations.iter().any(|v| v.starts_with("C2:C3 ")),
        "{:?}",
        data.validations
    );
    // And back: deleting B2:B3 shifting left restores the cells.
    let (back, _) = run(
        &out.bytes,
        json!([{ "op": "delete_cells", "sheet": "Data", "range": "B2:B3", "shift": "left" }]),
    );
    let b = model(&back.bytes);
    assert_eq!(value(&b, "Data", "B2"), "20");
    assert_eq!(formula(&b, "Data", "C2"), "A3*2");
    assert_eq!(formula(&b, "Data", "C3"), "SUM(A1:B6)");
    assert!(b
        .sheet("Data")
        .unwrap()
        .validations
        .iter()
        .any(|v| v.starts_with("B2:B3 ")));
}

#[test]
fn a_full_width_range_is_the_entire_row_or_column_edit() {
    let input = shift_book();
    let (cells, _) = run(
        &input,
        json!([{ "op": "insert_cells", "sheet": "Data", "range": "A2:XFD2", "shift": "down" }]),
    );
    let (rows, _) = run(
        &input,
        json!([{ "op": "insert_rows", "sheet": "Data", "before": 2, "count": 1 }]),
    );
    assert_eq!(
        part_text(&cells.bytes, "xl/worksheets/sheet1.xml"),
        part_text(&rows.bytes, "xl/worksheets/sheet1.xml")
    );
    let (cols, _) = run(
        &input,
        json!([{ "op": "delete_cells", "sheet": "Data", "range": "B1:B1048576", "shift": "left" }]),
    );
    let m = model(&cols.bytes);
    assert_eq!(
        formula(&m, "Data", "B1"),
        "SUM(A1:A6)",
        "column C moved left"
    );
}

#[test]
fn delete_cells_refuses_new_ref_errors_unless_allowed() {
    let input = shift_book();
    let ops = |allow: bool| json!([{ "op": "delete_cells", "sheet": "Data", "range": "A4", "shift": "up", "allow_ref_errors": allow }]);
    let err = try_run(&input, ops(false)).err().expect("refused");
    assert!(err.contains("#REF!"), "{err}");
    let (out, _) = run(&input, ops(true));
    let m = model(&out.bytes);
    assert_eq!(formula(&m, "Data", "D1"), "#REF!");
    assert_eq!(value(&m, "Data", "A4"), "5");
}

#[test]
fn the_shift_must_match_the_op() {
    for (op, shift) in [
        ("insert_cells", "up"),
        ("insert_cells", "left"),
        ("delete_cells", "down"),
        ("delete_cells", "right"),
    ] {
        let err = try_run(
            &shift_book(),
            json!([{ "op": op, "sheet": "Data", "range": "A2", "shift": shift }]),
        )
        .err()
        .expect("refused");
        assert!(err.contains("shifts cells"), "{op} {shift}: {err}");
    }
    let bad = try_run(
        &shift_book(),
        json!([{ "op": "insert_cells", "sheet": "Data", "range": "A2", "shift": "sideways" }]),
    );
    assert!(bad.is_err());
}

fn refused(input: &[u8], op: serde_json::Value, needle: &str) {
    let err = try_run(input, json!([op]))
        .err()
        .unwrap_or_else(|| panic!("{op} not refused"));
    assert!(err.contains(needle), "{op}: {err}");
}

#[test]
fn a_merge_the_shift_cuts_is_refused_one_it_moves_whole_is_not() {
    // small_book: A8:C8 is merged; shifting column B down cuts it.
    refused(
        &small_book(),
        json!({ "op": "insert_cells", "sheet": "Data", "range": "B3", "shift": "down" }),
        "merged cells A8:C8",
    );
    // Inside the band and wholly after the insert point: it moves.
    let (out, _) = run(
        &small_book(),
        json!([{ "op": "insert_cells", "sheet": "Data", "range": "A3:C3", "shift": "down" }]),
    );
    assert!(model(&out.bytes)
        .sheet("Data")
        .unwrap()
        .merges
        .contains("A9:C9"));
    // Across the insert point: refused (Excel would have to split it).
    let mut wb = Writer::new();
    let s = wb.add_worksheet().set_name("M").unwrap();
    s.merge_range(1, 0, 3, 0, "dọc", &Format::new()).unwrap();
    let book = wb.save_to_buffer().unwrap();
    refused(
        &book,
        json!({ "op": "insert_cells", "sheet": "M", "range": "A3", "shift": "down" }),
        "merged cells A2:A4",
    );
    // Delete: part of it refused, all of it fine.
    refused(
        &book,
        json!({ "op": "delete_cells", "sheet": "M", "range": "A2:A3", "shift": "up" }),
        "merged cells",
    );
    let (out, _) = run(
        &book,
        json!([{ "op": "delete_cells", "sheet": "M", "range": "A2:A4", "shift": "up" }]),
    );
    assert!(model(&out.bytes).sheet("M").unwrap().merges.is_empty());
}

#[test]
fn tables_pivots_arrays_and_spills_in_the_moving_cells_are_refused() {
    let mut wb = Writer::new();
    let s = wb.add_worksheet().set_name("T").unwrap();
    s.write_string(0, 0, "Tên").unwrap();
    s.write_string(0, 1, "Số").unwrap();
    for r in 1..3u32 {
        s.write_string(r, 0, "x").unwrap();
        s.write_number(r, 1, 1.0).unwrap();
    }
    s.add_table(0, 0, 2, 1, &Table::new()).unwrap();
    s.write_array_formula(0, 4, 1, 4, "=B2:B3*2").unwrap();
    s.write_dynamic_array_formula(0, 6, 2, 6, "=SEQUENCE(3)")
        .unwrap();
    let book = wb.save_to_buffer().unwrap();
    refused(
        &book,
        json!({ "op": "insert_cells", "sheet": "T", "range": "B2", "shift": "down" }),
        "table 'Table1'",
    );
    refused(
        &book,
        json!({ "op": "delete_cells", "sheet": "T", "range": "A3", "shift": "left" }),
        "table 'Table1'",
    );
    refused(
        &book,
        json!({ "op": "insert_cells", "sheet": "T", "range": "E2", "shift": "down" }),
        "array formula or dynamic array spill at E1:E2",
    );
    // A dynamic array spilling G1:G3: shifting row 2 alone would cut its spill.
    refused(
        &book,
        json!({ "op": "insert_cells", "sheet": "T", "range": "G2", "shift": "right" }),
        "dynamic array spill at G1:G3",
    );
    // Wholly below the band's start, an array moves with its cells.
    let (out, _) = run(
        &book,
        json!([{ "op": "insert_cells", "sheet": "T", "range": "E1", "shift": "down" }]),
    );
    let sheet = part_text(&out.bytes, "xl/worksheets/sheet1.xml");
    assert!(sheet.contains(r#"ref="E2:E3""#), "{sheet}");
    // A pivot table (sales_ledger: Pivot!A3:B8).
    refused(
        &corpus("sales_ledger.xlsx"),
        json!({ "op": "insert_cells", "sheet": "Pivot", "range": "A1:B1", "shift": "down" }),
        "pivot table at A3:B8",
    );
    refused(
        &corpus("sales_ledger.xlsx"),
        json!({ "op": "delete_cells", "sheet": "Pivot", "range": "B4", "shift": "left" }),
        "pivot table",
    );
}

#[test]
fn a_rule_or_filter_range_the_band_cuts_is_refused() {
    // small_book: a rule on B2:B5; shifting rows 3-4 right from column A cuts it.
    refused(
        &small_book(),
        json!({ "op": "insert_cells", "sheet": "Data", "range": "A3:A4", "shift": "right" }),
        "conditional format range B2:B5",
    );
    let mut wb = Writer::new();
    let s = wb.add_worksheet().set_name("R").unwrap();
    for r in 0..6u32 {
        s.write_number(r, 0, 1.0).unwrap();
        s.write_number(r, 1, 2.0).unwrap();
    }
    s.add_conditional_format(
        1,
        0,
        4,
        1,
        &ConditionalFormatCell::new()
            .set_rule(ConditionalFormatCellRule::GreaterThan(1))
            .set_format(Format::new().set_bold()),
    )
    .unwrap();
    s.add_data_validation(
        0,
        3,
        5,
        4,
        &DataValidation::new()
            .allow_whole_number(rust_xlsxwriter::DataValidationRule::Between(0, 9)),
    )
    .unwrap();
    s.autofilter(0, 6, 5, 7).unwrap();
    let book = wb.save_to_buffer().unwrap();
    refused(
        &book,
        json!({ "op": "insert_cells", "sheet": "R", "range": "A3", "shift": "down" }),
        "conditional format range A2:B5",
    );
    refused(
        &book,
        json!({ "op": "delete_cells", "sheet": "R", "range": "D2", "shift": "up" }),
        "data validation range D1:E6",
    );
    refused(
        &book,
        json!({ "op": "insert_cells", "sheet": "R", "range": "G2", "shift": "down" }),
        "autofilter range G1:H6",
    );
    // The whole rule inside the band: it grows, as Excel's.
    let (out, _) = run(
        &book,
        json!([{ "op": "insert_cells", "sheet": "R", "range": "A3:B3", "shift": "down" }]),
    );
    assert!(model(&out.bytes)
        .sheet("R")
        .unwrap()
        .cond_formats
        .iter()
        .any(|c| c.starts_with("A2:B6 ")));
}

#[test]
fn an_insert_that_pushes_data_off_the_sheet_is_refused() {
    let mut wb = Writer::new();
    let s = wb.add_worksheet().set_name("End").unwrap();
    s.write_number(1_048_575, 0, 1.0).unwrap();
    s.write_number(0, 16_383, 1.0).unwrap();
    let book = wb.save_to_buffer().unwrap();
    refused(
        &book,
        json!({ "op": "insert_cells", "sheet": "End", "range": "A1", "shift": "down" }),
        "off the end of the sheet (A1048576)",
    );
    refused(
        &book,
        json!({ "op": "insert_cells", "sheet": "End", "range": "B1", "shift": "right" }),
        "off the end of the sheet (XFD1)",
    );
    // Another column has room.
    run(
        &book,
        json!([{ "op": "insert_cells", "sheet": "End", "range": "B1", "shift": "down" }]),
    );
}

#[test]
fn ops_parse_from_json() {
    use super::CellShift;
    use crate::xlsx::ops::Op;
    let ops: Vec<Op> = serde_json::from_str(
        r#"[{"op":"insert_cells","sheet":"S","range":"B2:C3","shift":"right"},
            {"op":"delete_cells","sheet":"S","range":"B2","shift":"up","allow_ref_errors":true}]"#,
    )
    .unwrap();
    assert!(
        matches!(&ops[0], Op::InsertCells { range, shift: CellShift::Right, .. } if range == "B2:C3")
    );
    assert!(matches!(
        &ops[1],
        Op::DeleteCells {
            shift: CellShift::Up,
            allow_ref_errors: true,
            ..
        }
    ));
}

#[test]
fn references_follow_only_inside_the_band() {
    use crate::verifier::refs::{area_span, edit_formula, Axis, RefEdit};
    let e = RefEdit::ShiftCells {
        sheet: "S".into(),
        axis: Axis::Row,
        at: 2,
        n: 1,
        band: [0, 1],
        delete: false,
    };
    assert_eq!(
        edit_formula("A3+C3+SUM(A1:B5)+SUM(A1:C5)+S!B4+A:A+3:3+A1", &e, Some("S")),
        "A4+C3+SUM(A1:B6)+SUM(A1:C5)+S!B5+A:A+3:3+A1"
    );
    assert_eq!(edit_formula("S!A3+A3", &e, Some("T")), "S!A4+A3");
    let del = RefEdit::ShiftCells {
        sheet: "S".into(),
        axis: Axis::Row,
        at: 2,
        n: 1,
        band: [0, 1],
        delete: true,
    };
    assert_eq!(
        edit_formula("A3+A4+SUM(A1:A5)+C4", &del, Some("S")),
        "#REF!+A3+SUM(A1:A4)+C4"
    );
    assert_eq!(area_span("B3:D9", Axis::Col), Some((1, 3)));
    assert_eq!(area_span("C:E", Axis::Row), None);
    assert_eq!(area_span("3:5", Axis::Row), Some((2, 4)));
    assert!(e.in_band(9, 1) && !e.in_band(9, 2));
}
