//! A cut that holds a whole spilled range: the formula moves, and the cells it filled are its
//! results at the new place too, not values that somebody typed. Every batch goes through the
//! verification gate, and the saved bytes are read again.

use serde_json::{json, Value};

use super::super::test_support::*;
use crate::xlsx::view::{CellValue, ViewWorkbook};

/// S: `=SEQUENCE(5)` in C1 fills C1:C5, `=C1#` in E1 fills E1:E5, `=SUM(C1:C5)` in A1,
/// `=SUM(C1#)` in A2, an old-style array `{=A9:A11*2}` in I1:I3. T: `=SUM(S!C1:C5)` in A1.
fn book() -> Vec<u8> {
    let mut wb = rust_xlsxwriter::Workbook::new();
    let s = wb.add_worksheet().set_name("S").unwrap();
    s.write_number(8, 0, 1.0).unwrap();
    s.write_array_formula(0, 8, 2, 8, "=A9:A11*2").unwrap();
    let t = wb.add_worksheet().set_name("T").unwrap();
    t.write_number(8, 0, 1.0).unwrap();
    let ops = json!([
        { "op": "set_cells", "sheet": "S", "cells": [{ "ref": "C1", "formula": "=SEQUENCE(5)" }] },
        { "op": "set_cells", "sheet": "S", "cells": [
            { "ref": "E1", "formula": "=C1#" },
            { "ref": "A1", "formula": "=SUM(C1:C5)" },
            { "ref": "A2", "formula": "=SUM(C1#)" },
        ]},
        { "op": "set_cells", "sheet": "T", "cells": [{ "ref": "A1", "formula": "=SUM(S!C1:C5)" }] },
    ]);
    run(&wb.save_to_buffer().unwrap(), ops).0.bytes
}

/// The batch of a cut of S!`range` to `to`, without cells to paste: the engine carries arrays.
/// `rest` is what of the source the target does not cover.
fn cut(range: &str, to_sheet: &str, to: &str, rest: &str, cells: Value) -> Value {
    let mut ops = vec![json!({
        "op": "move_references", "sheet": "S", "range": range, "to_sheet": to_sheet, "to": to
    })];
    if cells.as_array().is_some_and(|c| !c.is_empty()) {
        ops.push(json!({ "op": "set_cells", "sheet": to_sheet, "cells": cells }));
    }
    ops.push(json!({ "op": "clear_cells", "sheet": "S", "range": rest }));
    Value::Array(ops)
}

fn show(v: Option<CellValue<'_>>) -> String {
    match v {
        Some(CellValue::Number(n)) => n.to_string(),
        Some(CellValue::Text(t)) => t.to_string(),
        Some(CellValue::Error(e)) => e.to_string(),
        Some(CellValue::Bool(b)) => b.to_string(),
        _ => String::new(),
    }
}

/// The stored values of `n` cells down from (`row`, `col`).
fn down(bytes: &[u8], sheet: &str, (row, col): (u32, u32), n: u32) -> Vec<String> {
    let v = ViewWorkbook::from_bytes(bytes.to_vec()).unwrap();
    let s = v.sheet(sheet).unwrap();
    (row..row + n)
        .map(|r| show(s.cell(r, col).map(|c| c.value)))
        .collect()
}

fn formula_at(bytes: &[u8], sheet: &str, row: u32, col: u32) -> Option<String> {
    let v = ViewWorkbook::from_bytes(bytes.to_vec()).unwrap();
    let s = v.sheet(sheet).unwrap();
    s.cell(row, col)?.formula.map(|f| f.into_owned())
}

fn spills(bytes: &[u8], sheet: &str) -> Vec<(u32, u32, u32, u32)> {
    let v = ViewWorkbook::from_bytes(bytes.to_vec()).unwrap();
    let all = v.spill_ranges(sheet).unwrap();
    all.iter()
        .map(|s| (s.first_row, s.first_col, s.last_row, s.last_col))
        .collect()
}

const FIVE: [&str; 5] = ["1", "2", "3", "4", "5"];
const NONE: [&str; 5] = [""; 5];

#[test]
fn a_whole_spill_moves_with_its_formula() {
    let out = run(&book(), cut("C1:C5", "S", "G1", "C1:C5", json!([])))
        .0
        .bytes;
    assert_eq!(formula_at(&out, "S", 0, 6).as_deref(), Some("SEQUENCE(5)"));
    assert_eq!(down(&out, "S", (0, 6), 6)[..5], FIVE);
    assert_eq!(down(&out, "S", (0, 2), 5), NONE);
    assert!(
        spills(&out, "S").contains(&(0, 6, 4, 6)),
        "{:?}",
        spills(&out, "S")
    );
    // G2:G5 are results: a shorter formula takes them away.
    let shorter = json!([{ "op": "set_cells", "sheet": "S", "cells": [{ "ref": "G1", "formula": "=SEQUENCE(2)" }] }]);
    let out = run(&out, shorter).0.bytes;
    assert_eq!(down(&out, "S", (0, 6), 5), ["1", "2", "", "", ""]);
}

#[test]
fn what_reads_a_moved_spill_follows_it() {
    for (sheet, prefix) in [("S", ""), ("T", "T!")] {
        let out = run(&book(), cut("C1:C5", sheet, "G1", "C1:C5", json!([])))
            .0
            .bytes;
        let read = |r, c| formula_at(&out, "S", r, c).unwrap_or_default();
        assert_eq!(read(0, 0), format!("SUM({prefix}G1:G5)"));
        assert_eq!(read(1, 0), format!("SUM({prefix}G1#)"));
        assert_eq!(read(0, 4), format!("{prefix}G1#"));
        assert_eq!(down(&out, "S", (0, 0), 2), ["15", "15"], "{sheet}");
        assert_eq!(down(&out, "S", (0, 4), 5), FIVE, "{sheet}");
        assert_eq!(down(&out, "T", (0, 0), 1), ["15"], "{sheet}");
    }
}

#[test]
fn a_whole_spill_moves_to_another_sheet() {
    let out = run(&book(), cut("C1:C5", "T", "G1", "C1:C5", json!([])))
        .0
        .bytes;
    assert_eq!(formula_at(&out, "T", 0, 6).as_deref(), Some("SEQUENCE(5)"));
    assert_eq!(down(&out, "T", (0, 6), 5), FIVE);
    assert_eq!(down(&out, "S", (0, 2), 5), NONE);
    assert_eq!(spills(&out, "T"), [(0, 6, 4, 6)]);
}

#[test]
fn a_whole_spill_moves_over_a_part_of_itself() {
    for (to, first, rest) in [("C3", 2, "C1:C2"), ("C2", 1, "C1:C1")] {
        let out = run(&book(), cut("C1:C5", "S", to, rest, json!([]))).0.bytes;
        assert_eq!(down(&out, "S", (first, 2), 6)[..5], FIVE, "{to}");
        assert_eq!(
            down(&out, "S", (0, 2), first),
            NONE[..first as usize],
            "{to}"
        );
        assert!(
            spills(&out, "S").contains(&(first, 2, first + 4, 2)),
            "{to}"
        );
        assert_eq!(down(&out, "S", (0, 0), 2), ["15", "15"], "{to}");
    }
    // Up again: the target is above the source.
    let low = run(&book(), cut("C1:C5", "S", "C4", "C1:C3", json!([])))
        .0
        .bytes;
    let out = run(&low, cut("C4:C8", "S", "C1", "C6:C8", json!([])))
        .0
        .bytes;
    assert_eq!(down(&out, "S", (0, 2), 8)[..5], FIVE);
    assert_eq!(down(&out, "S", (5, 2), 3), NONE[..3]);
}

#[test]
fn a_part_of_a_spill_is_refused_with_and_without_its_formula() {
    for (range, cells) in [
        ("C1:C3", json!([{ "ref": "G1", "formula": "=SEQUENCE(5)" }])),
        ("C1:C1", json!([{ "ref": "G1", "formula": "=SEQUENCE(5)" }])),
        ("C3:C4", json!([{ "ref": "G1", "value": 3 }])),
        ("C2:C5", json!([{ "ref": "G1", "value": 2 }])),
    ] {
        let e = try_run(&book(), cut(range, "S", "G1", range, cells))
            .err()
            .unwrap();
        assert!(e.contains("cut refused [array]"), "{range}: {e}");
    }
    // Something else over a part of it.
    let e = try_run(
        &book(),
        cut(
            "A9:A9",
            "S",
            "C3",
            "A9:A9",
            json!([{ "ref": "C3", "value": 1 }]),
        ),
    );
    assert!(e.err().unwrap().contains("cut refused [array]"));
}

#[test]
fn an_old_style_array_moves_as_it_did() {
    let out = run(&book(), cut("I1:I3", "S", "K2", "I1:I3", json!([])))
        .0
        .bytes;
    let xml = part_text(&out, "xl/worksheets/sheet1.xml");
    assert!(
        xml.contains(r#"<f t="array" ref="K2:K4">A9:A11*2</f>"#),
        "{xml}"
    );
    assert_eq!(down(&out, "S", (0, 8), 3), NONE[..3]);
}

/// C3 holds a value, so C1 shows `#SPILL!` and fills nothing.
fn blocked() -> Vec<u8> {
    let ops = json!([{ "op": "set_cells", "sheet": "S", "cells": [{ "ref": "C3", "value": 77 }] }]);
    run(&book(), ops).0.bytes
}

#[test]
fn a_blocked_spill_moves_with_what_blocks_it() {
    let moved = json!([{ "ref": "G3", "value": 77 }]);
    let out = run(&blocked(), cut("C1:C5", "S", "G1", "C1:C5", moved))
        .0
        .bytes;
    assert_eq!(down(&out, "S", (0, 6), 5), ["#SPILL!", "", "77", "", ""]);
    assert_eq!(down(&out, "S", (0, 2), 5), NONE);
    // Without the value it fills the new place.
    let free = json!([{ "op": "clear_cells", "sheet": "S", "range": "G3" }]);
    assert_eq!(down(&run(&out, free).0.bytes, "S", (0, 6), 5), FIVE);
}

#[test]
fn a_blocked_formula_cut_alone_spills_where_there_is_room() {
    let out = run(&blocked(), cut("C1:C1", "S", "G1", "C1:C1", json!([])))
        .0
        .bytes;
    assert_eq!(down(&out, "S", (0, 6), 5), FIVE);
    assert_eq!(down(&out, "S", (0, 2), 5), ["", "", "77", "", ""]);
}

/// `=TAKE(…)`, which the engine does not compute, with the values another program saved: 5, 5
/// and 3 in C1:C3, and `=SUM(C1:C3)` in A1.
fn unknown() -> Vec<u8> {
    let mut wb = rust_xlsxwriter::Workbook::new();
    let s = wb.add_worksheet().set_name("S").unwrap();
    let take = rust_xlsxwriter::Formula::new("=TAKE(SORT(E1:E4,,-1),3)").set_result("5");
    s.write_dynamic_array_formula(0, 2, 2, 2, take).unwrap();
    s.write_number(1, 2, 5.0).unwrap();
    s.write_number(2, 2, 3.0).unwrap();
    let sum = rust_xlsxwriter::Formula::new("=SUM(C1:C3)").set_result("13");
    s.write_formula(0, 0, sum).unwrap();
    wb.add_worksheet().set_name("T").unwrap();
    wb.save_to_buffer().unwrap()
}

#[test]
fn a_spill_the_engine_cannot_compute_moves_with_its_values() {
    // Which are kept, so that it is marked as one to be calculated.
    for (n, sheet) in [(1, "S"), (2, "T")] {
        let out = run(&unknown(), cut("C1:C3", sheet, "G1", "C1:C3", json!([])))
            .0
            .bytes;
        let xml = part_text(&out, &format!("xl/worksheets/sheet{n}.xml"));
        assert!(xml.contains(r#"<f t="array" ref="G1:G3" ca="1">"#), "{xml}");
        assert_eq!(down(&out, sheet, (0, 6), 3), ["5", "5", "3"]);
        assert_eq!(down(&out, "S", (0, 2), 3), NONE[..3]);
        assert_eq!(down(&out, "S", (0, 0), 1), ["13"], "{sheet}");
    }
}
