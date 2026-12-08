//! Row, column and sheet edits on an `.xlsb` with a pivot table (X2P-close): the table's
//! location and its cache source follow the cells, edits that cut them are refused, and the
//! gate rejects a pivot left behind.

use serde_json::json;

use super::pivots_out::{self, Location, Source};
use super::save::entries;
use super::test_pivot::{pivot, table_part, CACHE, INDEX, TABLE};
use super::test_writer::zip_parts;
use crate::edit::{edit_xlsb_bytes, edit_xlsb_with};
use crate::xlsx::ops::Op;
use crate::xlsx::read::{Formulas, Value, Workbook};

const S1: &str = "Doanh thu";
const S2: &str = "Chi tiết";

fn book() -> Vec<u8> {
    pivot()
}

fn ops(v: serde_json::Value) -> Vec<Op> {
    serde_json::from_value(v).expect("ops")
}

fn save(book: &[u8], v: serde_json::Value) -> Result<Vec<u8>, String> {
    edit_xlsb_bytes(book, &ops(v))
        .map(|e| e.bytes)
        .map_err(|e| format!("{}: {}", e.code, e.reason))
}

fn part(bytes: &[u8], name: &str) -> Vec<u8> {
    entries(bytes)
        .unwrap()
        .into_iter()
        .find(|e| e.0 == name)
        .map(|e| e.1)
        .unwrap_or_else(|| panic!("{name} missing"))
}

fn body_of(data: &[u8], rt: u16) -> Vec<u8> {
    let r = super::records::all(data)
        .unwrap()
        .into_iter()
        .find(|r| r.rt == rt)
        .expect("record");
    data[r.body].to_vec()
}

fn location_of(bytes: &[u8]) -> Location {
    pivots_out::location(&body_of(&part(bytes, TABLE), 0x013A)).expect("location")
}

fn source_of(bytes: &[u8]) -> Source {
    pivots_out::source(&body_of(&part(bytes, CACHE), 0x00BB))
}

/// The cell texts of the pivot's source range, what a refresh reads.
fn source_values(bytes: &[u8]) -> Vec<String> {
    let Source::Range { sheet, area } = source_of(bytes) else {
        panic!("a range source");
    };
    let wb = Workbook::from_bytes(super::convert(bytes).expect("convert").xlsx).unwrap();
    let s = wb.sheet(&sheet, Formulas::Cached).unwrap();
    let mut out = Vec::new();
    for r in area[0]..=area[1] {
        for c in area[2]..=area[3] {
            out.push(match s.cell(r, c).map(|c| c.value) {
                Some(Value::Number(n)) => n.to_string(),
                Some(v) => format!("{v:?}"),
                None => String::new(),
            });
        }
    }
    out
}

#[test]
fn a_row_inserted_above_the_pivot_moves_it() {
    let book = book();
    let out = save(
        &book,
        json!([{ "op": "insert_rows", "sheet": S2, "before": 2, "count": 1 }]),
    )
    .expect("saved");
    let l = location_of(&out);
    assert_eq!(l.area, [3, 6, 3, 4]);
    assert_eq!(l.heads, [3, 4, 4]);
    assert_eq!(source_of(&out), source_of(&book), "the source is elsewhere");
    assert_eq!(source_values(&out), source_values(&book));
}

#[test]
fn rows_outside_the_pivot_and_its_source_change_nothing_of_them() {
    let book = book();
    let out = save(
        &book,
        json!([
            { "op": "insert_rows", "sheet": S2, "before": 9, "count": 2 },
            { "op": "insert_cols", "sheet": S1, "before": "D", "count": 1 }
        ]),
    )
    .expect("saved");
    assert_eq!(part(&out, TABLE), part(&book, TABLE));
    assert_eq!(part(&out, CACHE), part(&book, CACHE));
    // Rows below every cell leave the sheet as it was, binary index included.
    for name in ["xl/worksheets/sheet2.bin", INDEX] {
        assert_eq!(part(&out, name), part(&book, name), "{name}");
    }
}

#[test]
fn rows_inserted_inside_the_source_grow_it_and_a_refresh_reads_the_same_values() {
    let book = book();
    let out = save(
        &book,
        json!([{ "op": "insert_rows", "sheet": S1, "before": 1, "count": 2 }]),
    )
    .expect("saved");
    assert_eq!(
        source_of(&out),
        Source::Range {
            sheet: S1.into(),
            area: [2, 6, 0, 1]
        }
    );
    assert_eq!(source_values(&out), source_values(&book));
    assert_eq!(
        location_of(&out),
        location_of(&book),
        "the table is elsewhere"
    );
    let grown = save(
        &book,
        json!([{ "op": "insert_rows", "sheet": S1, "before": 3, "count": 1 }]),
    )
    .expect("saved");
    assert!(matches!(
        source_of(&grown),
        Source::Range {
            area: [0, 5, 0, 1],
            ..
        }
    ));
}

#[test]
fn edits_that_cut_the_pivot_or_delete_its_source_are_refused() {
    let book = book();
    for (v, why) in [
        (
            json!([{ "op": "insert_rows", "sheet": S2, "before": 5, "count": 1 }]),
            "cuts the pivot table `PivotTable1`",
        ),
        (
            json!([{ "op": "delete_cols", "sheet": S2, "from": "E", "count": 1 }]),
            "cuts the pivot table",
        ),
        (
            json!([{ "op": "delete_cols", "sheet": S1, "from": "A", "count": 2, "allow_ref_errors": true }]),
            "the source of a pivot table",
        ),
        (
            json!([{ "op": "delete_sheet", "name": S1, "allow_ref_errors": true }]),
            "holds the source of a pivot table",
        ),
    ] {
        let err = save(&book, v.clone()).expect_err("refused");
        assert!(err.starts_with("xlsb_structure_unsupported"), "{v}: {err}");
        assert!(err.contains(why), "{v}: {err}");
    }
}

#[test]
fn renaming_the_source_sheet_renames_the_source() {
    let book = book();
    let out = save(
        &book,
        json!([{ "op": "rename_sheet", "from": S1, "to": "Nguồn" }]),
    )
    .expect("saved");
    assert_eq!(
        source_of(&out),
        Source::Range {
            sheet: "Nguồn".into(),
            area: [0, 4, 0, 1]
        }
    );
    assert_eq!(part(&out, TABLE), part(&book, TABLE));
}

#[test]
fn the_gate_rejects_a_pivot_left_behind_or_moved_wrong() {
    let book = book();
    let insert = ops(json!([{ "op": "insert_rows", "sheet": S2, "before": 2, "count": 1 }]));
    let wrong = table_part("PivotTable1", [4, 7, 3, 4], [4, 5, 4], 0);
    for bad in [part(&book, TABLE), wrong] {
        let r = edit_xlsb_with(
            &book,
            &insert,
            |_| Ok(()),
            |bytes| {
                let mut parts = entries(bytes).unwrap();
                parts
                    .iter_mut()
                    .filter(|p| p.0 == TABLE)
                    .for_each(|p| p.1 = bad.clone());
                *bytes = zip_parts(&parts);
            },
        );
        let e = r.err().expect("rejected");
        assert_eq!(e.code, "gate_bin_rejected");
        assert!(e.reason.contains("pivots:"), "{}", e.reason);
    }
}
