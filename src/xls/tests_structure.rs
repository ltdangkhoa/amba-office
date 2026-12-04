//! Structural edits saved into `.xls` (BIN3): rows, columns, sheets and merges, each through
//! both gates, and the refusals for references we do not own yet.

use serde_json::json;

use crate::edit::edit_xls_bytes;
use crate::xls::convert;
use crate::xls::test_writer::*;
use crate::xlsx::ops::Op;
use crate::xlsx::read::{Formulas, Workbook};

fn ops(v: serde_json::Value) -> Vec<Op> {
    serde_json::from_value(v).expect("ops")
}

fn reopen(bytes: &[u8]) -> Workbook {
    Workbook::from_bytes(convert(bytes).expect("convert").xlsx).expect("xlsx")
}

fn text(wb: &Workbook, sheet: &str, row: u32, col: u32) -> Option<String> {
    let s = wb.sheet(sheet, Formulas::Cached).unwrap();
    s.cell(row, col)
        .and_then(|c| c.formula.map(|f| f.into_owned()))
}

fn ref3d(ixti: u16, row: u16, col: u16) -> Vec<u8> {
    B::new().u8(0x3A).u16(ixti).u16(row).u16(col | 0xC000).0
}

/// `Sổ`: A1..A3 = 1, 2, 3; A4 `=SUM(A1:A3)`; B1 `=Data!A1*2`; B2:B4 the shared formula
/// `=A2*10` (and down); C1:D2 merged. `Data`: A1 7, A2 `=Sổ!A4`. Name `Rate` = `Data!$A$1`.
/// `extra_main`/`extra_data` go before each sheet's EOF.
fn book(extra_main: Vec<Vec<u8>>, extra_data: Vec<Vec<u8>>) -> Vec<u8> {
    let mut g = standard_globals();
    g.push(rec(0x01AE, &B::new().u16(2).u16(0x0401).0));
    g.push(rec(
        0x0017,
        &B::new().u16(2).u16(0).u16(0).u16(0).u16(0).u16(1).u16(1).0,
    ));
    let rate = B::new().u8(0x3A).u16(1).u16(0).u16(0).0;
    g.push(rec(
        0x0018,
        &B::new()
            .u16(0)
            .u8(0)
            .u8(4)
            .u16(rate.len() as u16)
            .u16(0)
            .u16(0)
            .u32(0)
            .u8(0)
            .raw(b"Rate")
            .raw(&rate)
            .0,
    ));
    let sum = B::new()
        .u8(0x25)
        .u16(0)
        .u16(2)
        .u16(0xC000)
        .u16(0xC000)
        .u8(0x19)
        .u8(0x10)
        .u16(0)
        .0;
    let times2 = [ref3d(1, 0, 0), vec![0x1E, 2, 0, 0x05]].concat();
    let exp = B::new().u8(0x01).u16(1).u16(1).0;
    // ptgRefN: same row, one column left; ptgInt 10; ptgMul.
    let shared = B::new()
        .u8(0x2C)
        .u16(0)
        .u16(0xC000 | 0x00FF)
        .u8(0x1E)
        .u16(10)
        .u8(0x05)
        .0;
    let shrfmla = rec(
        0x04BC,
        &B::new()
            .u16(1)
            .u16(3)
            .u8(1)
            .u8(1)
            .u8(0)
            .u8(3)
            .u16(shared.len() as u16)
            .raw(&shared)
            .0,
    );
    let mut main = vec![
        number(0, 0, 15, 1.0),
        formula(0, 1, 15, 14.0, &times2),
        number(1, 0, 15, 2.0),
        formula_raw(1, 1, 15, &20f64.to_le_bytes(), 0x0008, &exp),
        shrfmla,
        number(2, 0, 15, 3.0),
        formula_raw(2, 1, 15, &30f64.to_le_bytes(), 0x0008, &exp),
        formula(3, 0, 15, 6.0, &sum),
        formula_raw(3, 1, 15, &0f64.to_le_bytes(), 0x0008, &exp),
        rec(0x00E5, &B::new().u16(1).u16(0).u16(1).u16(2).u16(3).0),
    ];
    main.extend(extra_main);
    let mut data = vec![
        number(0, 0, 15, 7.0),
        formula(1, 0, 15, 6.0, &ref3d(0, 3, 0)),
    ];
    data.extend(extra_data);
    xls(&g, &[sheet("Sổ", main), sheet("Data", data)])
}

fn run(input: &[u8], v: serde_json::Value) -> Vec<u8> {
    match edit_xls_bytes(input, &ops(v)) {
        Ok(e) => {
            assert!(e.report.structure_steps > 0, "{:?}", e.report);
            e.bytes
        }
        Err(e) => panic!("{e}"),
    }
}

#[test]
fn insert_and_delete_rows_move_cells_formulas_names_and_merges() {
    let input = book(vec![], vec![]);
    let out = run(
        &input,
        json!([{ "op": "insert_rows", "sheet": "Sổ", "before": 2, "count": 1 }]),
    );
    let wb = reopen(&out);
    assert_eq!(text(&wb, "Sổ", 4, 0).as_deref(), Some("SUM(A1:A4)"));
    assert_eq!(text(&wb, "Data", 1, 0).as_deref(), Some("Sổ!A5"));
    assert_eq!(text(&wb, "Sổ", 2, 1).as_deref(), Some("A3*10"));
    assert_eq!(text(&wb, "Sổ", 4, 1).as_deref(), Some("A5*10"));
    let s = wb.sheet("Sổ", Formulas::Cached).unwrap();
    let m = &s.merges()[0];
    assert_eq!((m.first_row, m.last_row, m.first_col), (0, 2, 2));

    let out = run(
        &input,
        json!([{ "op": "delete_rows", "sheet": "Sổ", "from": 2, "count": 1, "allow_ref_errors": true }]),
    );
    let wb = reopen(&out);
    assert_eq!(text(&wb, "Sổ", 2, 0).as_deref(), Some("SUM(A1:A2)"));
    assert_eq!(text(&wb, "Data", 1, 0).as_deref(), Some("Sổ!A3"));
    assert_eq!(text(&wb, "Sổ", 1, 1).as_deref(), Some("A2*10"));
}

#[test]
fn insert_and_delete_columns() {
    let input = book(vec![], vec![]);
    let out = run(
        &input,
        json!([{ "op": "insert_cols", "sheet": "Sổ", "before": "A", "count": 2 }]),
    );
    let wb = reopen(&out);
    assert_eq!(text(&wb, "Sổ", 3, 2).as_deref(), Some("SUM(C1:C3)"));
    assert_eq!(text(&wb, "Data", 1, 0).as_deref(), Some("Sổ!C4"));
    let out = run(
        &out,
        json!([{ "op": "delete_cols", "sheet": "Sổ", "from": "A", "count": 2 }]),
    );
    let wb = reopen(&out);
    assert_eq!(text(&wb, "Sổ", 3, 0).as_deref(), Some("SUM(A1:A3)"));
}

#[test]
fn sheets_add_rename_move_and_delete_with_formulas_following() {
    let input = book(vec![], vec![]);
    let out = run(&input, json!([{ "op": "add_sheet", "name": "Mới" }]));
    assert_eq!(reopen(&out).sheet_names(), ["Sổ", "Data", "Mới"]);
    let out = run(
        &out,
        json!([{ "op": "rename_sheet", "from": "Data", "to": "Dữ liệu" }]),
    );
    let wb = reopen(&out);
    assert_eq!(text(&wb, "Sổ", 0, 1).as_deref(), Some("'Dữ liệu'!A1*2"));
    let out = run(
        &out,
        json!([{ "op": "move_sheet", "name": "Mới", "to": 0 }]),
    );
    let wb = reopen(&out);
    assert_eq!(wb.sheet_names(), ["Mới", "Sổ", "Dữ liệu"]);
    assert_eq!(text(&wb, "Dữ liệu", 1, 0).as_deref(), Some("Sổ!A4"));
    let out = run(
        &out,
        json!([{ "op": "delete_sheet", "name": "Dữ liệu", "allow_ref_errors": true }]),
    );
    let wb = reopen(&out);
    assert_eq!(wb.sheet_names(), ["Mới", "Sổ"]);
    assert_eq!(text(&wb, "Sổ", 0, 1).as_deref(), Some("#REF!*2"));
}

#[test]
fn merge_and_unmerge_cells() {
    let input = book(vec![], vec![]);
    let out = run_any(
        &input,
        json!([{ "op": "merge_cells", "sheet": "Sổ", "range": "A6:B6" }, { "op": "unmerge_cells", "sheet": "Sổ", "range": "C1:D2" }]),
    );
    let wb = reopen(&out);
    let s = wb.sheet("Sổ", Formulas::Cached).unwrap();
    let m: Vec<_> = s
        .merges()
        .iter()
        .map(|m| (m.first_row, m.first_col, m.last_row, m.last_col))
        .collect();
    assert_eq!(m, [(5, 0, 5, 1)]);
}

fn run_any(input: &[u8], v: serde_json::Value) -> Vec<u8> {
    edit_xls_bytes(input, &ops(v))
        .unwrap_or_else(|e| panic!("{e}"))
        .bytes
}

#[test]
fn edits_that_would_move_unowned_references_are_refused() {
    // A query table on the sheet: its ranges are opaque.
    let cf = rec(0x01AD, &[0; 20]);
    let input = book(vec![cf], vec![]);
    let e = edit_xls_bytes(
        &input,
        &ops(json!([{ "op": "insert_rows", "sheet": "Sổ", "before": 1, "count": 1 }])),
    )
    .err()
    .expect("refused");
    assert_eq!(e.code, "xls_structure_unsupported");
    assert!(e.reason.contains("query table"), "{}", e.reason);
    // An embedded chart on Data: deleting or moving Data is refused, renaming works.
    let chart = [
        rec(
            0x0809,
            &B::new().u16(0x0600).u16(0x0020).u32(0).u32(0).u32(0).0,
        ),
        rec(0x000A, &[]),
    ]
    .concat();
    let input = book(vec![], vec![chart]);
    let e = edit_xls_bytes(
        &input,
        &ops(json!([{ "op": "delete_sheet", "name": "Data", "allow_ref_errors": true }])),
    )
    .err()
    .expect("refused");
    assert!(e.reason.contains("chart"), "{}", e.reason);
    run(
        &input,
        json!([{ "op": "rename_sheet", "from": "Data", "to": "D2" }]),
    );
}

#[test]
fn untouched_sheets_keep_their_bytes() {
    let input = book(vec![], vec![]);
    let out = run(&input, json!([{ "op": "add_sheet", "name": "Mới" }]));
    let (a, b) = (
        crate::xls::workbook(&input).unwrap(),
        crate::xls::workbook(&out).unwrap(),
    );
    let sub = |s: &[u8], i: usize| {
        let g = crate::xls::substream(s, 0).unwrap();
        let at = g.iter().filter(|r| r.id == 0x0085).nth(i).unwrap();
        let at = u32::from_le_bytes(at.body(s)[..4].try_into().unwrap()) as usize;
        let recs = crate::xls::substream(s, at).unwrap();
        s[at..recs.last().unwrap().end].to_vec()
    };
    assert_eq!(sub(&a, 0), sub(&b, 0));
    assert_eq!(sub(&a, 1), sub(&b, 1));
}

#[test]
fn sort_saves_unless_comments_would_have_to_follow() {
    let sort = json!([{ "op": "sort_range", "sheet": "Sổ", "range": "A1:A3", "key": "A", "descending": true }]);
    let out = run_any(&book(vec![], vec![]), sort.clone());
    let wb = reopen(&out);
    let s = wb.sheet("Sổ", Formulas::Cached).unwrap();
    let col: Vec<String> = (0..3)
        .map(|r| format!("{:?}", s.cell(r, 0).unwrap().value))
        .collect();
    assert_eq!(col, ["Number(3.0)", "Number(2.0)", "Number(1.0)"]);
    let noted = book(
        vec![rec(0x001C, &B::new().u16(0).u16(0).u16(0).u16(1).0)],
        vec![],
    );
    let e = edit_xls_bytes(&noted, &ops(sort)).err().expect("refused");
    assert_eq!(e.code, "xls_edit_unsupported");
}

#[test]
fn the_binary_gate_rejects_a_reference_left_behind() {
    // After the insert, Data!A2 must read `Sổ!A5`; put it back to row 4 in the binary.
    let tamper = |bytes: &mut Vec<u8>| {
        let mut s = crate::xls::workbook(bytes).unwrap();
        let moved = ref3d(0, 4, 0);
        let at = s.windows(moved.len()).rposition(|w| w == moved).unwrap();
        s[at + 3] = 3;
        let mut w = crate::cfb::Writer::new();
        w.stream("Workbook", s);
        *bytes = w.finish().unwrap();
    };
    let insert = ops(json!([{ "op": "insert_rows", "sheet": "Sổ", "before": 2, "count": 1 }]));
    let err = crate::edit::edit_xls_with(&book(vec![], vec![]), &insert, |_| Ok(()), tamper)
        .err()
        .expect("rejected");
    assert_eq!(err.code, "gate_bin_rejected");
    assert!(err.reason.contains("Data!A2"), "{}", err.reason);
}
