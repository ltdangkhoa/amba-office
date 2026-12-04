//! A cut that moves only part of a conditional format or validation (F-x-cut3): the part
//! left behind and the moved part become two objects, each anchored on its own top-left, so
//! every cell still tests the cells it tested before. Checked by evaluating the rules per
//! cell before and after the move, through the engine and the gate's replay.

use rust_xlsxwriter::{
    ConditionalFormatDataBar, ConditionalFormatFormula, DataValidation, Format, Formula,
    Workbook as Writer,
};
use serde_json::{json, Value};

use super::super::cond_format::{matching_dxfs, parse_conditional_formats};
use super::super::test_support::*;
use crate::evaluator::Val;

/// S: A2:A5 = 1, 5, 2, 6; B1 = 3, C1 = 4; on B2:C5 the rule `$A2>B$1` (bold) and a custom
/// validation `$A2>B$1`; then a rule on H1:H3 (`H1>0`) and a data bar on J1:J5. T is empty.
fn book() -> Vec<u8> {
    let mut wb = Writer::new();
    let s = wb.add_worksheet().set_name("S").unwrap();
    for (r, v) in [(1u32, 1.0), (2, 5.0), (3, 2.0), (4, 6.0)] {
        s.write_number(r, 0, v).unwrap();
    }
    s.write_number(0, 1, 3.0).unwrap();
    s.write_number(0, 2, 4.0).unwrap();
    let rule = ConditionalFormatFormula::new()
        .set_rule("=$A2>B$1")
        .set_format(Format::new().set_bold());
    s.add_conditional_format(1, 1, 4, 2, &rule).unwrap();
    let dv = DataValidation::new().allow_custom(Formula::new("=$A2>B$1"));
    s.add_data_validation(1, 1, 4, 2, &dv).unwrap();
    let other = ConditionalFormatFormula::new()
        .set_rule("=H1>0")
        .set_format(Format::new().set_italic());
    s.add_conditional_format(0, 7, 2, 7, &other).unwrap();
    for r in 0..5u32 {
        s.write_number(r, 9, f64::from(r + 1)).unwrap();
    }
    s.add_conditional_format(0, 9, 4, 9, &ConditionalFormatDataBar::new())
        .unwrap();
    wb.add_worksheet().set_name("T").unwrap();
    wb.save_to_buffer().unwrap()
}

/// The batch of a cut of `range` on S landing at `to` on `to_sheet` (cells: A1, value).
fn cut(range: &str, to_sheet: &str, to: &str, cells: &[(&str, f64)]) -> Value {
    let specs: Vec<Value> = cells
        .iter()
        .map(|(at, v)| json!({ "ref": at, "value": v }))
        .collect();
    let mut ops = vec![
        json!({ "op": "move_references", "sheet": "S", "range": range, "to_sheet": to_sheet, "to": to }),
    ];
    if !specs.is_empty() {
        ops.push(json!({ "op": "set_cells", "sheet": to_sheet, "cells": specs }));
    }
    ops.push(json!({ "op": "clear_cells", "sheet": "S", "range": range }));
    Value::Array(ops)
}

/// Cells of sheet `n` (1-based) that a bold or italic rule highlights, among `cells`.
fn lit(bytes: &[u8], n: u32, sheet: &str, cells: &[&str]) -> Vec<String> {
    let xml = part_text(bytes, &format!("xl/worksheets/sheet{n}.xml"));
    let formats = parse_conditional_formats(xml.as_bytes());
    let m = model(bytes);
    let look = |r: u32, c: u32| {
        let at = crate::verifier::refs::fmt_cell(&crate::verifier::refs::CellRef {
            row: r - 1,
            col: c - 1,
            abs_row: false,
            abs_col: false,
        });
        value(&m, sheet, &at)
            .parse::<f64>()
            .map(Val::Num)
            .unwrap_or(Val::Empty)
    };
    cells
        .iter()
        .filter(|at| {
            let c = crate::verifier::refs::parse_cell(at).unwrap();
            !matching_dxfs(&formats, c.row + 1, c.col + 1, &look).is_empty()
        })
        .map(|s| s.to_string())
        .collect()
}

fn priorities(xml: &str) -> Vec<u32> {
    xml.match_indices("priority=\"")
        .map(|(i, _)| {
            let rest = &xml[i + 10..];
            rest[..rest.find('"').unwrap()].parse().unwrap()
        })
        .collect()
}

#[test]
fn a_partial_cut_down_and_right_keeps_every_cell_testing_the_same_cells() {
    let src = book();
    let grid = ["B2", "C2", "B3", "C3", "B4", "C4", "B5", "C5"];
    assert_eq!(lit(&src, 1, "S", &grid), ["B3", "C3", "B5", "C5"], "before");
    // Cut A4:C5 (A4:A5 = 2, 6 and the lower half of the rule) to D8: B4:C5 lands on E8:F9.
    let (out, _) = run(&src, cut("A4:C5", "S", "D8", &[("D8", 2.0), ("D9", 6.0)]));
    let xml = part_text(&out.bytes, "xl/worksheets/sheet1.xml");
    assert!(
        xml.contains(r#"<conditionalFormatting sqref="B2:C3">"#),
        "{xml}"
    );
    assert!(
        xml.contains(r#"<conditionalFormatting sqref="E8:F9">"#),
        "{xml}"
    );
    // E8 was B4: it read $A4 (moved to D8) and B$1 (stayed).
    assert!(xml.contains("<formula>$D8&gt;B$1</formula>"), "{xml}");
    assert_eq!(
        lit(
            &out.bytes,
            1,
            "S",
            &["B2", "C2", "B3", "C3", "E8", "F8", "E9", "F9"]
        ),
        ["B3", "C3", "E9", "F9"],
        "after: the moved cells light up as they did on B4:C5"
    );
    assert!(lit(&out.bytes, 1, "S", &["B4", "C4", "B5", "C5"]).is_empty());
    // The validation splits the same way.
    assert!(xml.contains(r#"sqref="B2:C3""#) && xml.contains(r#"sqref="E8:F9""#));
    assert!(xml.contains("<formula1>$A2&gt;B$1</formula1>"), "{xml}");
    assert!(xml.contains("<formula1>$D8&gt;B$1</formula1>"), "{xml}");
    // Priorities stay unique and in order: the copy right after its original.
    let p = priorities(&xml);
    let mut sorted = p.clone();
    sorted.sort_unstable();
    sorted.dedup();
    assert_eq!(sorted.len(), p.len(), "unique: {p:?}");
    let at = |s: &str| {
        let i = xml.find(s).unwrap();
        priorities(&xml[i..])[0]
    };
    assert_eq!(at(r#"sqref="B2:C3">"#), 1);
    assert_eq!(at(r#"sqref="E8:F9">"#), 2);
    assert_eq!(at(r#"sqref="H1:H3">"#), 3);
}

#[test]
fn a_partial_cut_to_another_sheet_leaves_a_copy_reading_the_old_cells() {
    let (out, _) = run(&book(), cut("B4:C5", "T", "B2", &[]));
    let s = part_text(&out.bytes, "xl/worksheets/sheet1.xml");
    assert!(
        s.contains(r#"<conditionalFormatting sqref="B2:C3">"#),
        "{s}"
    );
    assert_eq!(
        lit(&out.bytes, 1, "S", &["B2", "C2", "B3", "C3"]),
        ["B3", "C3"]
    );
    let t = part_text(&out.bytes, "xl/worksheets/sheet2.xml");
    assert!(
        t.contains(r#"<conditionalFormatting sqref="B2:C3">"#),
        "{t}"
    );
    // T!B2 was S!B4: it still reads S!$A4 and S!B$1.
    assert!(t.contains("<formula>S!$A4&gt;S!B$1</formula>"), "{t}");
    assert!(t.contains("<formula1>S!$A4&gt;S!B$1</formula1>"), "{t}");
}

#[test]
fn a_split_data_bar_keeps_its_x14_half_paired_under_fresh_ids() {
    let (out, _) = run(
        &book(),
        cut("J4:J5", "S", "L4", &[("L4", 4.0), ("L5", 5.0)]),
    );
    let xml = part_text(&out.bytes, "xl/worksheets/sheet1.xml");
    assert!(xml.contains("<xm:sqref>J1:J3</xm:sqref>"), "{xml}");
    assert!(xml.contains("<xm:sqref>L4:L5</xm:sqref>"), "{xml}");
    let ids: Vec<&str> = xml
        .match_indices("<x14:id>")
        .map(|(i, _)| &xml[i + 8..i + 8 + 38])
        .collect();
    assert_eq!(ids.len(), 2, "{xml}");
    assert_ne!(ids[0], ids[1]);
    for id in ids {
        assert!(
            xml.contains(&format!(r#"id="{id}""#)),
            "x14 half of {id}: {xml}"
        );
    }
    let p = priorities(&xml);
    let mut u = p.clone();
    u.sort_unstable();
    u.dedup();
    assert_eq!(u.len(), p.len(), "unique: {p:?}");
}
