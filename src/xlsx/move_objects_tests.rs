//! What moves with the cells of a cut (F-x-cut2): each test runs the batch the owner's paste
//! sends (`move_references`, the moved cells, the emptied source) through the engine and the
//! verification gate, which replays the move.

use rust_xlsxwriter::{
    ConditionalFormatFormula, DataValidation, DocProperties, ExcelDateTime, Format, Note, Table,
    Workbook as Writer,
};
use serde_json::{json, Value};

use super::super::test_support::*;

/// S: A1:A3 = 1..3, B1:B3 = 10..30; a conditional format on A1:A10 (`A1>B1`), a list
/// validation on A1:A3, a note on A2, a link on A3, a table on D1:E3, a legacy array on
/// G1:G2, a dynamic array on H1, and `SUM(A:A)` in J1. T is empty.
fn book() -> Vec<u8> {
    let mut wb = Writer::new();
    let created = ExcelDateTime::from_ymd(2026, 1, 1).unwrap();
    wb.set_properties(&DocProperties::new().set_creation_datetime(&created));
    let s = wb.add_worksheet().set_name("S").unwrap();
    for r in 0..3u32 {
        s.write_number(r, 0, f64::from(r + 1)).unwrap();
        s.write_number(r, 1, f64::from(r + 1) * 10.0).unwrap();
    }
    let rule = ConditionalFormatFormula::new()
        .set_rule("=A1>B1")
        .set_format(Format::new().set_bold());
    s.add_conditional_format(0, 0, 9, 0, &rule).unwrap();
    s.add_data_validation(
        0,
        0,
        2,
        0,
        &DataValidation::new()
            .allow_list_strings(&["1", "2", "3"])
            .unwrap(),
    )
    .unwrap();
    s.insert_note(1, 0, &Note::new("check me").set_author("QA"))
        .unwrap();
    s.write_url(2, 0, "https://example.com/").unwrap();
    s.write_string(0, 3, "K").unwrap();
    s.write_string(0, 4, "V").unwrap();
    s.write_number(1, 3, 1.0).unwrap();
    s.write_number(2, 3, 2.0).unwrap();
    s.add_table(0, 3, 2, 4, &Table::new()).unwrap();
    s.write_array_formula(0, 6, 1, 6, "=A1:A2*2").unwrap();
    s.write_dynamic_array_formula(0, 7, 0, 7, "=SUM(A1:A3)")
        .unwrap();
    s.write_formula(0, 9, "=SUM(A:A)").unwrap();
    wb.add_worksheet().set_name("T").unwrap();
    wb.save_to_buffer().unwrap()
}

/// The batch of a cut of `range` on `sheet` landing at `to` on `to_sheet`; `cells` are the
/// written destination cells (A1, value).
fn cut(sheet: &str, range: &str, to_sheet: &str, to: &str, cells: &[(&str, f64)]) -> Value {
    let specs: Vec<Value> = cells
        .iter()
        .map(|(at, v)| json!({ "ref": at, "value": v }))
        .collect();
    let mut ops = vec![
        json!({ "op": "move_references", "sheet": sheet, "range": range, "to_sheet": to_sheet, "to": to }),
    ];
    if !specs.is_empty() {
        ops.push(json!({ "op": "set_cells", "sheet": to_sheet, "cells": specs }));
    }
    ops.push(json!({ "op": "clear_cells", "sheet": sheet, "range": range }));
    Value::Array(ops)
}

fn sheet_xml(bytes: &[u8], n: u32) -> String {
    part_text(bytes, &format!("xl/worksheets/sheet{n}.xml"))
}

#[test]
fn conditional_formats_and_validations_split_and_follow() {
    let (out, _) = run(
        &book(),
        cut(
            "S",
            "A1:A3",
            "S",
            "C20",
            &[("C20", 1.0), ("C21", 2.0), ("C22", 3.0)],
        ),
    );
    let xml = sheet_xml(&out.bytes, 1);
    // The part left behind is re-anchored on A4; the moved part is its own rule, anchored on
    // C20 and still reading B1 (F-x-cut3).
    assert!(
        xml.contains(r#"<conditionalFormatting sqref="A4:A10">"#),
        "{xml}"
    );
    assert!(xml.contains("<formula>A4&gt;B4</formula>"), "{xml}");
    assert!(
        xml.contains(r#"<conditionalFormatting sqref="C20:C22">"#),
        "{xml}"
    );
    assert!(xml.contains("<formula>C20&gt;B1</formula>"), "{xml}");
    assert!(xml.contains(r#"sqref="C20:C22""#), "validation: {xml}");
    let m = model(&out.bytes);
    assert_eq!(formula(&m, "S", "J1"), "SUM(A:A)");
}

#[test]
fn notes_and_links_follow_and_pasted_over_ones_go() {
    let (out, _) = run(
        &book(),
        cut("S", "A2:A3", "S", "C5", &[("C5", 2.0), ("C6", 3.0)]),
    );
    let comments = part_text(&out.bytes, "xl/comments1.xml");
    assert!(comments.contains(r#"ref="C5""#), "{comments}");
    let vml = part_text(&out.bytes, "xl/drawings/vmlDrawing1.vml");
    assert!(
        vml.contains("<x:Row>4</x:Row>") && vml.contains("<x:Column>2</x:Column>"),
        "{vml}"
    );
    assert!(sheet_xml(&out.bytes, 1).contains(r#"<hyperlink ref="C6""#));
    // A cell pasted over the note's cell takes its place: the note is gone.
    let (back, _) = run(&book(), cut("S", "B1", "S", "A2", &[("A2", 10.0)]));
    assert!(!part_text(&back.bytes, "xl/worksheets/sheet1.xml").contains("legacyDrawing"));
}

#[test]
fn a_whole_table_moves_and_part_of_one_is_refused() {
    let (out, _) = run(
        &book(),
        cut("S", "D1:E3", "S", "D11", &[("D12", 1.0), ("D13", 2.0)]),
    );
    let t = part_text(&out.bytes, "xl/tables/table1.xml");
    assert!(t.contains(r#"ref="D11:E13""#), "{t}");
    let e = try_run(&book(), cut("S", "D1:D3", "S", "F11", &[]))
        .err()
        .expect("refused");
    assert!(e.contains("cut refused [table]"), "{e}");
    let e = try_run(&book(), cut("S", "D1:E3", "T", "A1", &[]))
        .err()
        .expect("refused");
    assert!(e.contains("cut refused [sheet]"), "{e}");
}

#[test]
fn arrays_move_whole_and_part_of_one_is_refused() {
    let (out, _) = run(&book(), cut("S", "G1:H2", "S", "K5", &[]));
    let xml = sheet_xml(&out.bytes, 1);
    assert!(
        xml.contains(r#"<f t="array" ref="K5:K6">A1:A2*2</f>"#),
        "{xml}"
    );
    assert!(
        xml.contains(r#"<c r="L5" cm="1""#) && xml.contains(r#"ref="L5""#),
        "{xml}"
    );
    assert!(
        !xml.contains(">A1:A2*2</f><v>2</v></c><c r=\"H1\""),
        "{xml}"
    );
    let e = try_run(&book(), cut("S", "G2", "S", "K5", &[]))
        .err()
        .expect("refused");
    assert!(e.contains("cut refused [array]"), "{e}");
    // Pasting over part of an array is refused too.
    let e = try_run(&book(), cut("S", "B1", "S", "G2", &[]))
        .err()
        .expect("refused");
    assert!(e.contains("cut refused [array]"), "{e}");
}

#[test]
fn a_move_to_another_sheet_copies_formats_and_carries_links() {
    let e = try_run(&book(), cut("S", "A1:A3", "T", "B2", &[]))
        .err()
        .expect("refused");
    assert!(
        e.contains("cut refused [sheet]"),
        "notes stay on their sheet: {e}"
    );
    let (out, _) = run(&book(), cut("S", "A3", "T", "B2", &[("B2", 3.0)]));
    let t = sheet_xml(&out.bytes, 2);
    assert!(t.contains(r#"<conditionalFormatting sqref="B2">"#), "{t}");
    assert!(t.contains("<formula>B2&gt;S!B3</formula>"), "{t}");
    assert!(t.contains(r#"<hyperlink ref="B2""#), "{t}");
    let s = sheet_xml(&out.bytes, 1);
    assert!(s.contains(r#"sqref="A1:A2 A4:A10""#), "{s}");
    assert!(!s.contains("<hyperlink "), "{s}");
}
