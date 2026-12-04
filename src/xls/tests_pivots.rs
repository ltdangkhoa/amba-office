//! Pivot tables in .xls (X2P-P3): listed in the twin, moved by row and column edits around
//! them, their sources following the data, refused inside, and checked by the gate.

use serde_json::json;

use super::pivots::{self, Listed, Source};
use super::test_writer::*;
use super::*;
use crate::edit::{edit_xls_bytes, edit_xls_with};
use crate::xlsx::ops::Op;
use crate::xlsx::read::{Formulas, Value as V, Workbook};

fn ops(v: serde_json::Value) -> Vec<Op> {
    serde_json::from_value(v).expect("ops")
}

fn listed(xls: &[u8]) -> Vec<Listed> {
    pivots::read(&workbook(xls).unwrap()).unwrap()
}

fn one(xls: &[u8]) -> (String, Source) {
    let l = listed(xls);
    assert_eq!(l.len(), 1, "{l:?}");
    (l[0].location.clone(), l[0].source.clone())
}

fn range(sheet: &str, area: &str) -> Source {
    Source::Range {
        sheet: sheet.into(),
        area: area.into(),
    }
}

/// The records of a sheet other than SxView, as bytes (they must never change).
fn view_records(xls: &[u8], sheet: &str) -> Vec<(u16, Vec<u8>)> {
    let s = workbook(xls).unwrap();
    let g = substream(&s, 0).unwrap();
    let b = g
        .iter()
        .filter(|r| r.id == 0x0085)
        .find(|r| sheet_name(r.body(&s)).as_deref() == Some(sheet))
        .unwrap();
    let at = u32::from_le_bytes(b.body(&s)[..4].try_into().unwrap()) as usize;
    substream(&s, at)
        .unwrap()
        .iter()
        .filter(|r| pivots::VIEW_RECORDS.contains(&r.id))
        .map(|r| (r.id, r.body(&s).to_vec()))
        .collect()
}

#[test]
fn the_twin_and_inspect_name_the_pivot() {
    let c = convert(&pivot_book()).unwrap();
    assert_eq!(c.report.pivots, 1);
    let v = crate::xlsx::Workbook::open(c.xlsx)
        .unwrap()
        .inspect(None)
        .unwrap();
    let p = &v["pivot_tables"][0];
    assert_eq!(p["name"], json!("Doanh thu"));
    assert_eq!(p["sheet"], json!("Pivot"));
    assert_eq!(p["location"], json!("B4:C7"));
    assert_eq!(p["source"], json!("'Data'!A1:B5"));
    assert_eq!(p["values"], json!(["Sum of Amount"]));
}

#[test]
fn a_row_above_and_a_column_left_move_the_pivot_and_its_cells() {
    let input = pivot_book();
    let before = view_records(&input, "Pivot");
    let e = edit_xls_bytes(
        &input,
        &ops(json!([{ "op": "insert_rows", "sheet": "Pivot", "before": 2, "count": 2 }])),
    )
    .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(one(&e.bytes), ("B6:C9".into(), range("Data", "A1:B5")));
    assert_eq!(view_records(&e.bytes, "Pivot"), before);
    let wb = Workbook::from_bytes(convert(&e.bytes).unwrap().xlsx).unwrap();
    let sh = wb.sheet("Pivot", Formulas::Cached).unwrap();
    assert!(matches!(sh.cell(8, 2).map(|c| c.value), Some(V::Number(n)) if n == 106.0));
    assert_eq!(pivots::of_twin(&e.twin.bytes), listed(&e.bytes));

    let e = edit_xls_bytes(
        &input,
        &ops(json!([{ "op": "insert_cols", "sheet": "Pivot", "before": "A", "count": 1 }])),
    )
    .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(one(&e.bytes).0, "C4:D7");
    // A row deleted above, and rows inserted below or right of it, leave it whole.
    let e = edit_xls_bytes(
        &input,
        &ops(json!([
            { "op": "delete_rows", "sheet": "Pivot", "from": 2, "count": 1 },
            { "op": "insert_rows", "sheet": "Pivot", "before": 7, "count": 3 },
            { "op": "insert_cols", "sheet": "Pivot", "before": "D", "count": 1 }
        ])),
    )
    .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(one(&e.bytes).0, "B3:C6");
}

#[test]
fn an_edit_inside_the_pivot_is_refused_with_a_reason() {
    let input = pivot_book();
    for op in [
        json!({ "op": "insert_rows", "sheet": "Pivot", "before": 5, "count": 1 }),
        json!({ "op": "delete_rows", "sheet": "Pivot", "from": 7, "count": 2 }),
        json!({ "op": "insert_cols", "sheet": "Pivot", "before": "C", "count": 1 }),
        json!({ "op": "delete_cols", "sheet": "Pivot", "from": "A", "count": 2 }),
    ] {
        let e = edit_xls_bytes(&input, &ops(json!([op.clone()])))
            .err()
            .unwrap_or_else(|| panic!("{op} was saved"));
        assert_eq!(e.code, "xls_structure_unsupported", "{op}: {}", e.reason);
        assert!(e.reason.contains("bảng tổng hợp"), "{op}: {}", e.reason);
        assert!(e.reason.contains("Doanh thu"), "{op}: {}", e.reason);
    }
}

#[test]
fn page_fields_above_the_table_count_as_inside() {
    let mut g = standard_globals();
    g.extend(pivot_cache("Pivot", [20, 30, 0, 1]));
    // Two page fields on rows 3–4, a blank row 5, the table on B6:C9.
    let input = xls(&g, &[sheet("Pivot", pivot_view([5, 8, 1, 2], 2, "Lọc"))]);
    let at = |before: u32| {
        edit_xls_bytes(
            &input,
            &ops(json!([{ "op": "insert_rows", "sheet": "Pivot", "before": before, "count": 1 }])),
        )
    };
    assert!(at(4).is_err());
    assert!(at(6).is_err());
    let e = at(3).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(one(&e.bytes).0, "B7:C10");
}

#[test]
fn the_source_grows_shrinks_moves_and_follows_a_rename() {
    let input = pivot_book();
    let edit =
        |v: serde_json::Value| edit_xls_bytes(&input, &ops(v)).unwrap_or_else(|e| panic!("{e}"));
    let e = edit(json!([{ "op": "insert_rows", "sheet": "Data", "before": 3, "count": 2 }]));
    assert_eq!(one(&e.bytes), ("B4:C7".into(), range("Data", "A1:B7")));
    assert_eq!(pivots::of_twin(&e.twin.bytes), listed(&e.bytes));
    let e = edit(json!([{ "op": "delete_rows", "sheet": "Data", "from": 2, "count": 1 }]));
    assert_eq!(one(&e.bytes).1, range("Data", "A1:B4"));
    let e = edit(json!([{ "op": "insert_cols", "sheet": "Data", "before": "A", "count": 1 }]));
    assert_eq!(one(&e.bytes).1, range("Data", "B1:C5"));
    let e = edit(json!([{ "op": "rename_sheet", "from": "Data", "to": "Số liệu" }]));
    assert_eq!(one(&e.bytes).1, range("Số liệu", "A1:B5"));
    assert_eq!(pivots::of_twin(&e.twin.bytes), listed(&e.bytes));
    // Deleting the whole source is refused.
    let gone = edit_xls_bytes(
        &input,
        &ops(json!([{ "op": "delete_rows", "sheet": "Data", "from": 1, "count": 5 }])),
    )
    .err()
    .expect("refused");
    assert_eq!(gone.code, "xls_structure_unsupported");
    assert!(
        gone.reason.contains("vùng dữ liệu nguồn"),
        "{}",
        gone.reason
    );
}

/// Rewrites the output's Workbook stream with `f`, keeping the pivot cache storage.
fn tampered(f: impl Fn(&mut Vec<u8>)) -> impl Fn(&mut Vec<u8>) {
    move |bytes: &mut Vec<u8>| {
        let mut s = workbook(bytes).unwrap();
        f(&mut s);
        *bytes = ole(&s, "Workbook", &["_SX_DB_CUR"]);
    }
}

/// The offset of the first record `id` in the stream.
fn record_at(s: &[u8], id: u16) -> usize {
    let mut p = 0;
    while p + 4 <= s.len() {
        let rid = u16::from_le_bytes([s[p], s[p + 1]]);
        let len = u16::from_le_bytes([s[p + 2], s[p + 3]]) as usize;
        if rid == id {
            return p + 4;
        }
        p += 4 + len;
    }
    panic!("no record {id:#06x}");
}

#[test]
fn the_gate_rejects_a_pivot_or_source_left_behind_or_changed() {
    let insert = ops(json!([{ "op": "insert_rows", "sheet": "Pivot", "before": 2, "count": 1 }]));
    let input = pivot_book();
    let reject = |tamper: &dyn Fn(&mut Vec<u8>)| {
        edit_xls_with(&input, &insert, |_| Ok(()), |b| tamper(b))
            .err()
            .expect("rejected")
    };
    // SxView's first row put back.
    let e = reject(&tampered(|s| {
        let at = record_at(s, 0x00B0);
        s[at] = 3;
    }));
    assert_eq!(e.code, "gate_bin_rejected");
    assert!(e.reason.contains("pivot tables: expected"), "{}", e.reason);
    // Its autoformat changed: not a cell position.
    let e = reject(&tampered(|s| {
        let at = record_at(s, 0x00B0);
        s[at + 38] = 1;
    }));
    assert!(
        e.reason.contains("beyond its cell positions"),
        "{}",
        e.reason
    );
    // The source range moved although its sheet was not edited.
    let e = reject(&tampered(|s| {
        let at = record_at(s, 0x0051);
        s[at + 2] = 9;
    }));
    assert!(e.reason.contains("pivot tables: expected"), "{}", e.reason);
    // A data field record changed: the ledger keeps it.
    let e = reject(&tampered(|s| {
        let at = record_at(s, 0x00C5);
        s[at] = 7;
    }));
    assert!(e.reason.contains("ledger"), "{}", e.reason);
}

#[test]
fn the_gate_rejects_a_twin_whose_pivot_did_not_move() {
    let insert = ops(json!([{ "op": "insert_rows", "sheet": "Pivot", "before": 2, "count": 1 }]));
    let stale = |wb: &mut crate::xlsx::Workbook| {
        let original = convert(&pivot_book()).unwrap().xlsx;
        let xml = crate::verifier::package::read_all(&original).unwrap()[pivots::TWIN_PART].clone();
        wb.put_raw(pivots::TWIN_PART, xml);
        Ok(())
    };
    let e = edit_xls_with(&pivot_book(), &insert, stale, |_| {})
        .err()
        .expect("rejected");
    assert!(e.reason.contains("the twin lists"), "{}", e.reason);
}
