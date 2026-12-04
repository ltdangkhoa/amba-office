//! Row and column edits on sheets with page breaks, charts, form controls and records that
//! hold no cell position (BIN28), each through both gates, and the gate's tamper checks.

use serde_json::json;

use crate::edit::{edit_xls_bytes, edit_xls_with};
use crate::xls::test_writer::*;
use crate::xlsx::ops::Op;

fn ops(v: serde_json::Value) -> Vec<Op> {
    serde_json::from_value(v).expect("ops")
}

/// Rows `r0..=r1` of column `c` on `Data`, through EXTERNSHEET entry 0.
fn area(r0: u16, r1: u16, c: u16) -> Vec<u8> {
    area3d(0, r0, r1, c)
}

/// A check box (OBJ: ftCmo, ftCbls, ftCblsFmla linked to `$B$2`, ftEnd). ftCblsFmla is
/// its id, then the ObjFmla, whose cbFmla is the sub-record's size.
fn check_box() -> Vec<u8> {
    let rgce = B::new().u8(0x24).u16(1).u16(1).0;
    let fmla = B::new()
        .u16(12)
        .u16(rgce.len() as u16)
        .u32(0)
        .raw(&rgce)
        .u8(0)
        .0;
    rec(
        0x005D,
        &B::new()
            .u16(0x15)
            .u16(18)
            .u16(0x0B)
            .u16(1)
            .u16(0x0011)
            .raw(&[0; 12])
            .u16(0x0A)
            .u16(12)
            .raw(&[0; 12])
            .u16(0x14)
            .raw(&fmla)
            .u16(0)
            .u16(0)
            .0,
    )
}

fn breaks(id: u16, at: &[u16]) -> Vec<u8> {
    let mut b = B::new().u16(at.len() as u16);
    for &v in at {
        b = b.u16(v).u16(0).u16(if id == 0x001B { 255 } else { 65_535 });
    }
    rec(id, &b.0)
}

/// `Data`: A1..A3 numbers, then `extra`; `Other` holds `other`.
fn book(extra: Vec<Vec<u8>>, other: Vec<Vec<u8>>) -> Vec<u8> {
    let mut g = standard_globals();
    g.push(rec(0x01AE, &B::new().u16(2).u16(0x0401).0));
    g.push(rec(0x0017, &B::new().u16(1).u16(0).u16(0).u16(0).0));
    let mut data = vec![
        number(0, 0, 15, 1.0),
        number(1, 0, 15, 2.0),
        number(2, 0, 15, 3.0),
    ];
    data.extend(extra);
    xls(&g, &[sheet("Data", data), sheet("Other", other)])
}

/// The bodies of the records `id` (at any depth) of sheet `k`.
fn bodies(file: &[u8], k: usize, id: u16) -> Vec<Vec<u8>> {
    let s = crate::xls::workbook(file).unwrap();
    let g = crate::xls::substream(&s, 0).unwrap();
    let b = g.iter().filter(|r| r.id == 0x0085).nth(k).unwrap();
    let at = u32::from_le_bytes(b.body(&s)[..4].try_into().unwrap()) as usize;
    crate::xls::substream(&s, at)
        .unwrap()
        .iter()
        .filter(|r| r.id == id)
        .map(|r| r.body(&s).to_vec())
        .collect()
}

fn run(input: &[u8], v: serde_json::Value) -> Vec<u8> {
    edit_xls_bytes(input, &ops(v))
        .unwrap_or_else(|e| panic!("{e}"))
        .bytes
}

#[test]
fn page_breaks_move_with_rows_and_leave_with_deleted_ones() {
    let input = book(vec![breaks(0x001B, &[2, 5]), breaks(0x001A, &[3])], vec![]);
    let out = run(
        &input,
        json!([{ "op": "insert_rows", "sheet": "Data", "before": 4, "count": 2 }]),
    );
    assert_eq!(
        bodies(&out, 0, 0x001B),
        [breaks(0x001B, &[2, 7])[4..].to_vec()]
    );
    assert_eq!(
        bodies(&out, 0, 0x001A),
        [breaks(0x001A, &[3])[4..].to_vec()]
    );
    let out = run(
        &input,
        json!([{ "op": "delete_rows", "sheet": "Data", "from": 6, "count": 1 }]),
    );
    assert_eq!(
        bodies(&out, 0, 0x001B),
        [breaks(0x001B, &[2])[4..].to_vec()]
    );
    let out = run(
        &input,
        json!([{ "op": "insert_cols", "sheet": "Data", "before": "B", "count": 1 }]),
    );
    assert_eq!(
        bodies(&out, 0, 0x001A),
        [breaks(0x001A, &[4])[4..].to_vec()]
    );
}

#[test]
fn chart_ranges_follow_rows_on_the_same_and_other_sheets() {
    let input = book(chart_records(&area(0, 2, 0)), chart_records(&area(1, 2, 0)));
    let out = run(
        &input,
        json!([{ "op": "insert_rows", "sheet": "Data", "before": 1, "count": 1 }]),
    );
    let tokens = |k| bodies(&out, k, 0x1051)[0][8..].to_vec();
    assert_eq!(tokens(0), area(1, 3, 0));
    assert_eq!(tokens(1), area(2, 3, 0));
}

#[test]
fn form_control_links_move_with_their_cells() {
    let input = book(vec![check_box()], vec![]);
    let out = run(
        &input,
        json!([{ "op": "insert_rows", "sheet": "Data", "before": 1, "count": 1 }]),
    );
    let obj = &bodies(&out, 0, 0x005D)[0];
    let link = &obj[4 + 18 + 4 + 12 + 2 + 8..][..5];
    assert_eq!(link, B::new().u8(0x24).u16(2).u16(1).0);
}

#[test]
fn records_without_positions_are_copied_and_unsafe_ones_named() {
    let sort = rec(
        0x0090,
        &B::new().u16(0).u8(5).u8(0).u8(0).u8(0).raw(b"Email").0,
    );
    let input = book(vec![rec(0x01C2, &[]), sort.clone()], vec![]);
    let out = run(
        &input,
        json!([{ "op": "insert_rows", "sheet": "Data", "before": 1, "count": 1 }]),
    );
    assert_eq!(bodies(&out, 0, 0x0090), [sort[4..].to_vec()]);
    let e = edit_xls_bytes(
        &input,
        &ops(json!([{ "op": "insert_cols", "sheet": "Data", "before": "A", "count": 1 }])),
    )
    .err()
    .expect("refused");
    assert!(e.reason.contains("saved sort"), "{}", e.reason);
    let e = edit_xls_bytes(
        &book(vec![rec(0x0868, &[0; 20])], vec![]),
        &ops(json!([{ "op": "insert_rows", "sheet": "Data", "before": 1, "count": 1 }])),
    )
    .err()
    .expect("refused");
    assert_eq!(e.code, "xls_structure_unsupported");
    assert!(e.reason.contains("smart tags"), "{}", e.reason);
}

/// Saves `input` with `edit`, puts `from` back over `to` in the output and expects the
/// binary gate to reject it with `why`.
fn rejects(input: &[u8], edit: serde_json::Value, to: &[u8], from: &[u8], why: &str) {
    let tamper = |bytes: &mut Vec<u8>| {
        let mut s = crate::xls::workbook(bytes).unwrap();
        let at = s.windows(to.len()).position(|w| w == to).expect("moved");
        s[at..at + from.len()].copy_from_slice(from);
        let mut w = crate::cfb::Writer::new();
        w.stream("Workbook", s);
        *bytes = w.finish().unwrap();
    };
    let err = edit_xls_with(input, &ops(edit), |_| Ok(()), tamper)
        .err()
        .expect("rejected");
    assert_eq!(err.code, "gate_bin_rejected");
    assert!(err.reason.contains(why), "{}", err.reason);
}

#[test]
fn the_gate_rejects_breaks_chart_ranges_and_links_left_behind() {
    let insert = json!([{ "op": "insert_rows", "sheet": "Data", "before": 1, "count": 1 }]);
    let input = book(vec![breaks(0x001B, &[2])], vec![]);
    rejects(
        &input,
        insert.clone(),
        &breaks(0x001B, &[3]),
        &breaks(0x001B, &[2]),
        "page breaks",
    );
    let input = book(vec![], chart_records(&area(1, 2, 0)));
    rejects(
        &input,
        insert.clone(),
        &area(2, 3, 0),
        &area(1, 2, 0),
        "chart ranges",
    );
    let input = book(vec![check_box()], vec![]);
    rejects(
        &input,
        insert,
        &B::new().u8(0x24).u16(2).u16(1).0,
        &B::new().u8(0x24).u16(1).u16(1).0,
        "control links",
    );
}
