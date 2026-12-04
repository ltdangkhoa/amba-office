//! Row and column edits on sheets with data validation, conditional formats, links,
//! protected ranges and filters (BIN31), each through both gates, and the gate's tamper
//! checks.

use serde_json::json;

use crate::edit::{edit_xls_bytes, edit_xls_with};
use crate::xls::test_writer::*;
use crate::xlsx::ops::Op;

fn ops(v: serde_json::Value) -> Vec<Op> {
    serde_json::from_value(v).expect("ops")
}

fn insert_row(before: u32) -> serde_json::Value {
    json!([{ "op": "insert_rows", "sheet": "Data", "before": before, "count": 1 }])
}

fn delete_rows(from: u32, count: u32) -> serde_json::Value {
    json!([{ "op": "delete_rows", "sheet": "Data", "from": from, "count": count }])
}

/// `ptgArea` (reference class) over rows `r0..=r1`, columns `c0..=c1`, absolute.
fn area(r0: u16, r1: u16, c0: u16, c1: u16) -> Vec<u8> {
    B::new().u8(0x25).u16(r0).u16(r1).u16(c0).u16(c1).0
}

/// `ptgRefV` to a relative cell.
fn rel(row: u16, col: u16) -> Vec<u8> {
    B::new().u8(0x44).u16(row).u16(col | 0xC000).0
}

fn sqref(rects: &[[u16; 4]]) -> Vec<u8> {
    let mut b = B::new().u16(rects.len() as u16);
    for r in rects {
        b = b.u16(r[0]).u16(r[1]).u16(r[2]).u16(r[3]);
    }
    b.0
}

fn dval(n: u32) -> Vec<u8> {
    rec(
        0x01B2,
        &B::new().u16(0).u32(0).u32(0).u32(u32::MAX).u32(n).0,
    )
}

/// A list validation on `rects` whose items are the cells `source`.
fn dv(rects: &[[u16; 4]], source: &[u8]) -> Vec<u8> {
    let mut b = B::new().u32(0x0003);
    for _ in 0..4 {
        b = b.u16(1).u8(0).u8(0);
    }
    let b = b
        .u16(source.len() as u16)
        .u16(0)
        .raw(source)
        .u16(0)
        .u16(0)
        .raw(&sqref(rects));
    rec(0x01BE, &b.0)
}

fn condfmt(rects: &[[u16; 4]], rules: u16) -> Vec<u8> {
    let b = [
        rects.iter().map(|r| r[0]).min().unwrap(),
        rects.iter().map(|r| r[1]).max().unwrap(),
        rects.iter().map(|r| r[2]).min().unwrap(),
        rects.iter().map(|r| r[3]).max().unwrap(),
    ];
    rec(
        0x01B0,
        &B::new()
            .u16(rules)
            .u16(2)
            .u16(b[0])
            .u16(b[1])
            .u16(b[2])
            .u16(b[3])
            .raw(&sqref(rects))
            .0,
    )
}

/// A formula rule with an empty DXFN.
fn cf(rgce: &[u8]) -> Vec<u8> {
    rec(
        0x01B1,
        &B::new()
            .u8(2)
            .u8(0)
            .u16(rgce.len() as u16)
            .u16(0)
            .u32(0)
            .u16(0)
            .raw(rgce)
            .0,
    )
}

fn hlink(r: [u16; 4]) -> Vec<u8> {
    rec(
        0x01B8,
        &B::new()
            .u16(r[0])
            .u16(r[1])
            .u16(r[2])
            .u16(r[3])
            .raw(&[7; 24])
            .0,
    )
}

/// A protected range (FEAT, isf 2) over `rects`, with its feature data.
fn feat(rects: &[[u16; 4]]) -> Vec<u8> {
    let mut b = B::new()
        .u16(0x0868)
        .u16(0)
        .raw(&[0; 8])
        .u16(2)
        .u8(0)
        .u32(0)
        .u16(rects.len() as u16)
        .u32(0)
        .u16(0);
    for r in rects {
        b = b.u16(r[0]).u16(r[1]).u16(r[2]).u16(r[3]);
    }
    rec(0x0868, &b.raw(&[0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, b'P']).0)
}

/// `Data`: A1..A5 numbers, then `extra`; `globals` go after the EXTERNSHEET.
fn book_with(globals: Vec<Vec<u8>>, extra: Vec<Vec<u8>>) -> Vec<u8> {
    let mut g = standard_globals();
    g.push(rec(0x01AE, &B::new().u16(1).u16(0x0401).0));
    g.push(rec(0x0017, &B::new().u16(1).u16(0).u16(0).u16(0).0));
    g.extend(globals);
    let mut data: Vec<Vec<u8>> = (0..5).map(|r| number(r, 0, 15, r as f64 + 1.0)).collect();
    data.extend(extra);
    xls(&g, &[sheet("Data", data)])
}

fn book(extra: Vec<Vec<u8>>) -> Vec<u8> {
    book_with(Vec::new(), extra)
}

/// The bodies of the records `id` of the first sheet.
fn bodies(file: &[u8], id: u16) -> Vec<Vec<u8>> {
    let s = crate::xls::workbook(file).unwrap();
    let g = crate::xls::substream(&s, 0).unwrap();
    let b = g.iter().find(|r| r.id == 0x0085).unwrap();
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

fn refused(input: &[u8], v: serde_json::Value) -> String {
    let e = edit_xls_bytes(input, &ops(v)).err().expect("refused");
    assert_eq!(e.code, "xls_structure_unsupported", "{}", e.reason);
    e.reason
}

#[test]
fn validations_move_their_ranges_and_list_sources() {
    let input = book(vec![
        dval(2),
        dv(&[[1, 2, 1, 1]], &area(0, 4, 3, 3)),
        dv(&[[4, 4, 1, 2], [0, 65_535, 5, 5]], &area(0, 0, 3, 3)),
    ]);
    let out = run(&input, insert_row(2));
    assert_eq!(
        bodies(&out, 0x01BE),
        [
            dv(&[[2, 3, 1, 1]], &area(0, 5, 3, 3))[4..].to_vec(),
            dv(&[[5, 5, 1, 2], [0, 65_535, 5, 5]], &area(0, 0, 3, 3))[4..].to_vec(),
        ]
    );
    assert_eq!(bodies(&out, 0x01B2), [dval(2)[4..].to_vec()]);
}

#[test]
fn a_validation_on_deleted_rows_leaves_with_dvals_count() {
    let input = book(vec![
        dval(2),
        dv(&[[1, 2, 1, 1]], &area(0, 0, 3, 3)),
        dv(&[[4, 4, 1, 1]], &area(0, 0, 3, 3)),
    ]);
    let out = run(&input, delete_rows(2, 2));
    assert_eq!(
        bodies(&out, 0x01BE),
        [dv(&[[2, 2, 1, 1]], &area(0, 0, 3, 3))[4..].to_vec()]
    );
    assert_eq!(bodies(&out, 0x01B2), [dval(1)[4..].to_vec()]);
    let out = run(
        &book(vec![dval(1), dv(&[[1, 1, 1, 1]], &area(0, 0, 3, 3))]),
        delete_rows(2, 1),
    );
    assert!(bodies(&out, 0x01BE).is_empty());
    assert!(bodies(&out, 0x01B2).is_empty());
}

#[test]
fn conditional_formats_move_and_keep_their_rule_anchored() {
    let rule = [rel(0, 1), rel(0, 0), vec![0x0D]].concat();
    let input = book(vec![condfmt(&[[0, 2, 1, 1]], 1), cf(&rule)]);
    // Inserting above moves the range and the rule's references.
    let out = run(&input, insert_row(1));
    assert_eq!(
        bodies(&out, 0x01B0),
        [condfmt(&[[1, 3, 1, 1]], 1)[4..].to_vec()]
    );
    let moved = [rel(1, 1), rel(1, 0), vec![0x0D]].concat();
    assert_eq!(bodies(&out, 0x01B1), [cf(&moved)[4..].to_vec()]);
    // Deleting the first row keeps the rule for the cells that remain (B1 > A1).
    let out = run(&input, delete_rows(1, 1));
    assert_eq!(
        bodies(&out, 0x01B0),
        [condfmt(&[[0, 1, 1, 1]], 1)[4..].to_vec()]
    );
    assert_eq!(bodies(&out, 0x01B1), [cf(&rule)[4..].to_vec()]);
    // A format wholly deleted leaves with its rules.
    let out = run(&input, delete_rows(1, 3));
    assert!(bodies(&out, 0x01B0).is_empty());
    assert!(bodies(&out, 0x01B1).is_empty());
}

#[test]
fn links_and_protected_ranges_move_with_columns() {
    let input = book(vec![
        hlink([3, 3, 2, 2]),
        feat(&[[0, 9, 1, 2], [0, 0, 0, 0]]),
    ]);
    let out = run(
        &input,
        json!([{ "op": "insert_cols", "sheet": "Data", "before": "B", "count": 2 }]),
    );
    assert_eq!(bodies(&out, 0x01B8), [hlink([3, 3, 4, 4])[4..].to_vec()]);
    assert_eq!(
        bodies(&out, 0x0868),
        [feat(&[[0, 9, 3, 4], [0, 0, 0, 0]])[4..].to_vec()]
    );
    let out = run(
        &input,
        json!([{ "op": "delete_cols", "sheet": "Data", "from": "A", "count": 1 }]),
    );
    assert_eq!(bodies(&out, 0x01B8), [hlink([3, 3, 1, 1])[4..].to_vec()]);
    assert_eq!(bodies(&out, 0x0868), [feat(&[[0, 9, 0, 1]])[4..].to_vec()]);
}

/// `ptgArea3d` on `Data` over rows `r0..=r1` of columns A to C.
fn filter_area(r0: u16, r1: u16) -> Vec<u8> {
    B::new().u8(0x3B).u16(0).u16(r0).u16(r1).u16(0).u16(2).0
}

/// The sheet's `_FilterDatabase` name over A1:C5 (hidden, built in, local to `Data`).
fn filter_name() -> Vec<u8> {
    rec(
        0x0018,
        &B::new()
            .u16(0x0021)
            .u8(0)
            .u8(1)
            .u16(11)
            .u16(0)
            .u16(1)
            .u32(0)
            .u8(0)
            .u8(0x0D)
            .raw(&filter_area(0, 4))
            .0,
    )
}

fn filter_book() -> Vec<u8> {
    book_with(
        vec![filter_name()],
        vec![rec(0x009B, &[]), rec(0x009D, &B::new().u16(3).0)],
    )
}

#[test]
fn a_filter_moves_by_its_name_and_keeps_its_header_row() {
    let input = filter_book();
    let out = run(&input, insert_row(3));
    let s = crate::xls::workbook(&out).unwrap();
    assert!(s.windows(11).any(|w| w == filter_area(0, 5)), "name moved");
    assert_eq!(bodies(&out, 0x009D), [vec![3, 0]]);
    run(&input, delete_rows(3, 1));
    assert!(refused(&input, delete_rows(1, 1)).contains("header row"));
    let cols = json!([{ "op": "delete_cols", "sheet": "Data", "from": "B", "count": 1 }]);
    assert!(refused(&input, cols).contains("columns"));
}

#[test]
fn colour_scales_and_data_bars_move_their_thresholds() {
    let out = run(
        &scales_book(),
        json!([{ "op": "insert_rows", "sheet": "Thang", "before": 3, "count": 1 }]),
    );
    let s = crate::xls::workbook(&out).unwrap();
    let has = |want: &[u8]| s.windows(want.len()).any(|w| w == want);
    // Both rules cover rows 1-6 and their maximum is the moved last cell.
    assert!(has(&sqref(&[[0, 5, 0, 0]])) && has(&sqref(&[[0, 5, 1, 1]])));
    assert!(has(&cfvo(7, &abs_ref(5, 0))) && has(&cfvo(7, &abs_ref(5, 1))));
    assert!(!has(&cfvo(7, &abs_ref(4, 0))));
    // An icon set's thresholds move too; a rule that cannot be read is refused by name.
    let mut states = B::new().u16(0).u8(0).u8(2).u8(0).u8(0);
    for t in [cfvo(4, &[]), cfvo(7, &abs_ref(4, 0))] {
        states = states.raw(&t).u8(1).u32(0);
    }
    let icons = book(vec![condfmt12([0, 4, 0, 0], 1), cf12(6, &states.0)]);
    let out = run(&icons, insert_row(1));
    let s = crate::xls::workbook(&out).unwrap();
    assert!(s
        .windows(8)
        .any(|w| w == cfvo(7, &abs_ref(5, 0)).as_slice()));
    let short = book(vec![condfmt12([0, 4, 0, 0], 1), cf12(6, &states.0[..20])]);
    assert!(refused(&short, insert_row(1)).contains("conditional formats"));
}

#[test]
fn an_edit_inside_a_pivot_table_is_refused_by_name() {
    let pivot = book(vec![rec(0x00B0, &sxview([0, 3, 0, 1], 0, "P"))]);
    assert!(refused(&pivot, insert_row(2)).contains("bảng tổng hợp (pivot) `P`"));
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
fn the_gate_rejects_ranges_and_rules_left_behind() {
    let input = book(vec![dval(1), dv(&[[1, 2, 1, 1]], &area(0, 4, 3, 3))]);
    rejects(
        &input,
        insert_row(2),
        &sqref(&[[2, 3, 1, 1]]),
        &sqref(&[[1, 2, 1, 1]]),
        "data validation",
    );
    rejects(
        &input,
        insert_row(2),
        &area(0, 5, 3, 3),
        &area(0, 4, 3, 3),
        "data validation",
    );
    let rule = [rel(0, 1), rel(0, 0), vec![0x0D]].concat();
    let input = book(vec![condfmt(&[[0, 2, 1, 1]], 1), cf(&rule)]);
    rejects(
        &input,
        insert_row(1),
        &[rel(1, 1), rel(1, 0)].concat(),
        &[rel(0, 1), rel(0, 0)].concat(),
        "conditional formats",
    );
    let input = book(vec![condfmt12([0, 4, 0, 0], 1), data_bar(&abs_ref(4, 0))]);
    rejects(
        &input,
        insert_row(1),
        &cfvo(7, &abs_ref(5, 0)),
        &cfvo(7, &abs_ref(4, 0)),
        "conditional formats",
    );
    let input = book(vec![hlink([3, 3, 2, 2])]);
    rejects(
        &input,
        insert_row(1),
        &B::new().u16(4).u16(4).u16(2).u16(2).0,
        &B::new().u16(3).u16(3).u16(2).u16(2).0,
        "links",
    );
    let input = book(vec![feat(&[[2, 9, 1, 2]])]);
    rejects(
        &input,
        insert_row(1),
        &B::new().u16(3).u16(10).u16(1).u16(2).0,
        &B::new().u16(2).u16(9).u16(1).u16(2).0,
        "protected ranges",
    );
}

#[test]
fn relative_tokens_in_a_rule_stay_offsets_from_its_first_cell() {
    // $C$5 and the cell above, as ptgRefN from B2 (the first cell of B2:B3).
    let refn = |abs_row: u16, up: i16| {
        [
            B::new().u8(0x4C).u16(abs_row).u16(2).0,
            B::new().u8(0x4C).u16(up as u16).u16(0xC000).0,
            vec![0x03],
        ]
        .concat()
    };
    let input = book(vec![dval(1), dv(&[[1, 2, 1, 1]], &refn(4, -1))]);
    let out = run(&input, insert_row(1));
    assert_eq!(
        bodies(&out, 0x01BE),
        [dv(&[[2, 3, 1, 1]], &refn(5, -1))[4..].to_vec()]
    );
    let cfex = |r: [u16; 4]| {
        let mut b = B::new().u16(0x087B).u16(1);
        for v in r {
            b = b.u16(v);
        }
        rec(0x087B, &b.u32(1).u16(2).0)
    };
    let input = book(vec![condfmt(&[[0, 2, 1, 1]], 0), cfex([0, 2, 1, 1])]);
    let out = run(&input, insert_row(1));
    assert_eq!(bodies(&out, 0x087B), [cfex([1, 3, 1, 1])[4..].to_vec()]);
}

#[test]
fn the_qa_book_saves_a_row_inside_its_filter_validation_and_format() {
    let out = run(
        &ranges_book(),
        json!([{ "op": "insert_rows", "sheet": "Lọc", "before": 3, "count": 1 }]),
    );
    let s = crate::xls::workbook(&out).unwrap();
    let has = |want: &[u8]| s.windows(want.len()).any(|w| w == want);
    // The validation now covers B2:B5, the format A2:A5, the filter A1:B5.
    assert!(has(&sqref(&[[1, 4, 1, 1]])));
    assert!(has(&sqref(&[[1, 4, 0, 0]])));
    assert!(has(&B::new().u8(0x3B).u16(0).u16(0).u16(4).u16(0).u16(1).0));
}

#[test]
fn a_custom_view_is_kept_and_its_page_breaks_move() {
    let begin = rec(
        0x01AA,
        &[[7u8; 16].as_slice(), &[0; 44], &[0xFF; 4]].concat(),
    );
    let pick = B::new().u8(3).u16(2).u16(0).u16(0).u16(1);
    let selection = rec(0x001D, &pick.raw(&[2, 0, 2, 0, 0, 0]).0);
    let view = vec![
        begin.clone(),
        selection.clone(),
        row_breaks(&[3]),
        rec(0x01AB, &[]),
    ];
    let out = run(&book(view), insert_row(1));
    assert_eq!(bodies(&out, 0x01AA), [begin[4..].to_vec()]);
    assert_eq!(bodies(&out, 0x001D), [selection[4..].to_vec()]);
    assert_eq!(bodies(&out, 0x001B), [row_breaks(&[4])[4..].to_vec()]);
    assert_eq!(bodies(&out, 0x01AB).len(), 1);
}

#[test]
fn an_insert_that_pushes_cells_off_the_grid_is_refused_and_nan_cells_save() {
    let full = book(vec![number(65535, 0, 15, 1.0)]);
    assert!(refused(&full, insert_row(1)).contains("last row"));
    let nan = book(vec![number(7, 0, 15, f64::NAN)]);
    let out = run(&nan, insert_row(1));
    assert!(bodies(&out, 0x0203).iter().any(|b| b[0] == 8));
}
