//! Saving edits back into `.xlsb` (BIN13 step 2): dirty parts only, every other part raw,
//! and the binary gate.

use std::io::Cursor;

use calamine::{Data, Reader, Xlsb};
use serde_json::json;

use super::records::rt;
use super::save::entries;
use super::test_writer::*;
use crate::edit::{edit_xlsb_bytes, edit_xlsb_with};
use crate::xlsx::ops::Op;
use crate::xlsx::read::{Formulas, Value as V, Workbook};
use crate::xlsx::scope::EditScope;

const S1: &str = "Doanh thu";
const S2: &str = "Chi tiết";

fn ops(v: serde_json::Value) -> Vec<Op> {
    serde_json::from_value(v).expect("ops")
}

fn set(sheet: &str, cells: serde_json::Value) -> Vec<Op> {
    ops(json!([{ "op": "set_cells", "sheet": sheet, "cells": cells }]))
}

fn reopen(bytes: &[u8]) -> Workbook {
    Workbook::from_bytes(super::convert(bytes).expect("convert").xlsx).expect("xlsx")
}

fn value(wb: &Workbook, sheet: &str, row: u32, col: u32) -> (String, Option<String>) {
    let s = wb.sheet(sheet, Formulas::Cached).unwrap();
    let Some(c) = s.cell(row, col) else {
        return (String::new(), None);
    };
    let v = match c.value {
        V::Number(n) => n.to_string(),
        V::Text(t) => t.to_string(),
        V::Bool(b) => b.to_string(),
        V::Error(e) => e.to_string(),
        V::DateTime(d) => d.serial.to_string(),
        V::Empty => String::new(),
    };
    (v, c.formula.map(|f| f.into_owned()))
}

fn part(bytes: &[u8], name: &str) -> Vec<u8> {
    entries(bytes)
        .unwrap()
        .into_iter()
        .find(|e| e.0 == name)
        .map(|e| e.1)
        .unwrap_or_else(|| panic!("no {name}"))
}

fn changed_parts(a: &[u8], b: &[u8]) -> Vec<String> {
    let (x, y) = (entries(a).unwrap(), entries(b).unwrap());
    assert_eq!(
        x.iter().map(|e| &e.0).collect::<Vec<_>>(),
        y.iter().map(|e| &e.0).collect::<Vec<_>>()
    );
    x.into_iter()
        .zip(y)
        .filter(|(p, q)| p.1 != q.1)
        .map(|(p, _)| p.0)
        .collect()
}

#[test]
fn an_empty_scope_rewrites_nothing() {
    let book = sample();
    let base = super::convert(&book).unwrap().xlsx;
    let saved = super::save_with_base(&book, &base, &base, &EditScope::default()).unwrap();
    assert!(changed_parts(&book, &saved.bytes).is_empty());
    let r = super::verify_save(&book, &base, &saved.bytes, &EditScope::default());
    assert!(r.ok, "{:?}", r.problems);
}

#[test]
fn values_formulas_and_bold_save_as_xlsb() {
    let book = sample();
    let edits = ops(json!([
        { "op": "set_cells", "sheet": S2, "cells": [
            { "ref": "A1", "value": 42 },
            { "ref": "A3", "value": "mới" },
            { "ref": "B1", "formula": "=A1*2" },
            { "ref": "C1", "value": "Tổng cộng" },
            { "ref": "D7", "value": true }
        ]},
        { "op": "set_cells", "sheet": S1, "cells": [{ "ref": "D2", "value": 5 }], "style": { "bold": true } }
    ]));
    let saved = edit_xlsb_bytes(&book, &edits).unwrap_or_else(|e| panic!("{e}"));
    assert!(saved.bytes.starts_with(b"PK"));
    assert!(entries(&saved.bytes)
        .unwrap()
        .iter()
        .any(|e| e.0 == "xl/workbook.bin"));
    let mut changed = changed_parts(&book, &saved.bytes);
    changed.sort();
    assert_eq!(
        changed,
        [
            "xl/sharedStrings.bin",
            "xl/styles.bin",
            "xl/worksheets/sheet1.bin",
            "xl/worksheets/sheet2.bin"
        ]
    );
    let wb = reopen(&saved.bytes);
    assert_eq!(value(&wb, S2, 0, 0).0, "42");
    assert_eq!(value(&wb, S2, 2, 0).0, "mới");
    assert_eq!(value(&wb, S2, 0, 1), ("84".into(), Some("A1*2".into())));
    assert_eq!(value(&wb, S2, 0, 2).0, "Tổng cộng");
    assert_eq!(value(&wb, S2, 6, 3).0, "true");
    assert_eq!(value(&wb, S2, 1, 0).0, "Ghi chú");
    let style = wb
        .sheet(S1, Formulas::Cached)
        .unwrap()
        .cell(1, 3)
        .unwrap()
        .style;
    let table = crate::xlsx::style_table::StyleTable::from_xlsx(
        &super::convert(&saved.bytes).unwrap().xlsx,
        crate::numfmt::Locale::EnUs,
    )
    .unwrap();
    assert!(table.style(style as u32).font.bold);
    assert_eq!(saved.report.strings_added, 1, "Tổng cộng is already shared");
    assert!(saved.report.styles_added >= 1);
    // Calamine reads the edits.
    let mut cal = Xlsb::new(Cursor::new(saved.bytes.clone())).unwrap();
    let range = cal.worksheet_range(S2).unwrap();
    assert_eq!(range.get_value((0, 0)), Some(&Data::Float(42.0)));
    assert_eq!(range.get_value((0, 1)), Some(&Data::Float(84.0)));
    assert_eq!(range.get_value((2, 0)), Some(&Data::String("mới".into())));
}

#[test]
fn recalculated_results_are_cached_in_untouched_formulas() {
    let book = sample();
    let saved = edit_xlsb_bytes(&book, &set(S1, json!([{ "ref": "B3", "value": 1000 }])))
        .unwrap_or_else(|e| panic!("{e}"));
    let wb = reopen(&saved.bytes);
    assert_eq!(value(&wb, S1, 2, 2).0, "2000", "shared formula member");
    assert_eq!(value(&wb, S1, 4, 1).0, "2497.25", "SUM");
    assert!(saved.report.formulas_recached >= 2);
    let mut cal = Xlsb::new(Cursor::new(saved.bytes.clone())).unwrap();
    let range = cal.worksheet_range(S1).unwrap();
    assert_eq!(range.get_value((4, 1)), Some(&Data::Float(2497.25)));
}

#[test]
fn widths_heights_and_freeze_save() {
    let book = sample();
    let mut edits = ops(json!([
        { "op": "set_col_width", "sheet": S2, "cols": { "B": 30.0 } },
        { "op": "set_freeze", "sheet": S2, "rows": 1, "cols": 1 },
        { "op": "set_freeze", "sheet": S1, "rows": 0, "cols": 0 }
    ]));
    edits.push(Op::SetRowHeight {
        sheet: S2.into(),
        rows: [(2, Some(40.0))].into(),
    });
    let saved = edit_xlsb_bytes(&book, &edits).unwrap_or_else(|e| panic!("{e}"));
    let conv = super::convert(&saved.bytes).unwrap();
    let wb = Workbook::from_bytes(conv.xlsx.clone()).unwrap();
    let parts: Vec<_> = wb.sheets().iter().map(|e| e.part.clone()).collect();
    let l2 = crate::xls::layout_out::of_sheet(&conv.xlsx, parts[1].as_deref());
    assert_eq!(l2.cols.get(&1).map(|c| c.width), Some(30.0));
    assert_eq!(l2.rows.get(&1).and_then(|r| r.height), Some(40.0));
    assert_eq!(l2.frozen, Some((1, 1)));
    let l1 = crate::xls::layout_out::of_sheet(&conv.xlsx, parts[0].as_deref());
    assert_eq!(l1.frozen, None);
}

#[test]
fn formula_anchors_are_refused() {
    let book = sample();
    for cell in ["C2", "C5"] {
        let r = edit_xlsb_bytes(&book, &set(S1, json!([{ "ref": cell, "value": 1 }])));
        assert_eq!(
            r.err().unwrap().code,
            "xlsb_shared_formula_unsupported",
            "{cell}"
        );
    }
}

#[test]
fn hyperlinks_and_unknown_records_survive_a_cell_edit() {
    let hlink = rec(
        rt::HLINK,
        &B::new()
            .rfx(1, 1, 0, 0)
            .wide("rId9")
            .wide("")
            .wide("")
            .wide("")
            .0,
    );
    let frt = rec(0x0400, &[7, 7, 7]);
    let mut s1 = sample_sheet1();
    s1.tail = vec![hlink.clone(), frt.clone()];
    let book = package(
        &workbook_part(&sample_book()),
        &styles_part(&sample_styles()),
        Some(&sst_part(&SAMPLE_STRINGS)),
        &[sheet_part(&s1), sheet_part(&sample_sheet2())],
    );
    let saved = edit_xlsb_bytes(&book, &set(S1, json!([{ "ref": "A3", "value": "x" }])))
        .unwrap_or_else(|e| panic!("{e}"));
    let out = part(&saved.bytes, "xl/worksheets/sheet1.bin");
    for r in [hlink, frt] {
        assert!(out.windows(r.len()).any(|w| w == r));
    }
    let before = super::ledger("s", &part(&book, "xl/worksheets/sheet1.bin")).unwrap();
    assert!(
        before.keys().any(|k| k.1 == rt::HLINK),
        "hyperlinks are in the ledger"
    );
}

#[test]
fn gate_rejects_a_change_outside_the_edit() {
    let book = sample();
    let one = set(S2, json!([{ "ref": "A1", "value": 1 }]));
    let tamper = |bytes: &mut Vec<u8>| {
        let parts: Vec<(String, Vec<u8>)> = entries(bytes)
            .unwrap()
            .into_iter()
            .map(|(n, mut d)| {
                if n == "xl/workbook.bin" {
                    let last = d.len() - 3;
                    d[last] ^= 1;
                }
                (n, d)
            })
            .collect();
        *bytes = zip_parts(&parts);
    };
    let err = edit_xlsb_with(&book, &one, |_| Ok(()), tamper)
        .err()
        .unwrap();
    assert_eq!(err.code, "gate_bin_rejected");
    let swap = |bytes: &mut Vec<u8>| {
        let parts: Vec<(String, Vec<u8>)> = entries(bytes)
            .unwrap()
            .into_iter()
            .map(|(n, d)| {
                if n == "xl/worksheets/sheet2.bin" {
                    let old = 1.0f64.to_le_bytes();
                    let new = 2.0f64.to_le_bytes();
                    let at = d.windows(8).position(|w| w == old).unwrap();
                    let mut d = d;
                    d[at..at + 8].copy_from_slice(&new);
                    return (n, d);
                }
                (n, d)
            })
            .collect();
        *bytes = zip_parts(&parts);
    };
    let err = edit_xlsb_with(&book, &one, |_| Ok(()), swap).err().unwrap();
    assert_eq!(err.code, "gate_bin_rejected");
    assert!(err.reason.contains("round trip"), "{}", err.reason);
}

#[test]
fn damaged_input_returns_errors_without_panicking() {
    let one = set(S2, json!([{ "ref": "A1", "value": 1 }]));
    for bad in [Vec::new(), b"PK\x03\x04junk".to_vec(), vec![0u8; 600]] {
        assert!(edit_xlsb_bytes(&bad, &one).is_err());
    }
}

/// A sheet part cut short (a crafted `.xlsb`, RUSTSEC-2026-0628 in calamine < 0.39): calamine
/// fails without panicking, and the gate refuses the output with findings, not a crash.
#[test]
fn a_truncated_sheet_part_is_refused_without_a_panic() {
    let book = sample();
    let base = super::convert(&book).unwrap().xlsx;
    let parts: Vec<(String, Vec<u8>)> = entries(&book)
        .unwrap()
        .into_iter()
        .map(|(n, d)| {
            if n == "xl/worksheets/sheet2.bin" {
                let half = d.len() / 2;
                return (n, d[..half].to_vec());
            }
            (n, d)
        })
        .collect();
    let cut = zip_parts(&parts);
    let read = std::panic::catch_unwind(|| {
        let mut b = Xlsb::new(Cursor::new(cut.clone())).map_err(|e| e.to_string())?;
        b.worksheet_range(S2).map(|_| ()).map_err(|e| e.to_string())
    });
    assert!(matches!(read, Ok(Err(_))), "calamine: {read:?}");
    let mut scope = EditScope::default();
    scope
        .cells
        .entry(S2.to_string())
        .or_default()
        .insert((0, 0));
    let r = super::verify_save(&book, &base, &cut, &scope);
    assert!(!r.ok && !r.problems.is_empty());
}

/// x2t, an independent reader, reads the saved file like the edited twin, cached results included. Run with `X2T=/path/to/x2t cargo test -- --ignored x2t`.
#[test]
#[ignore = "needs x2t (X2T env var)"]
fn x2t_reads_the_saved_xlsb_like_the_edited_twin() {
    let x2t = std::env::var("X2T").expect("X2T");
    let dir = std::env::temp_dir().join(format!("bin13-x2t-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let book = sample();
    let edits = set(
        S2,
        json!([{ "ref": "A1", "value": 42 }, { "ref": "B1", "formula": "=A1*2" }, { "ref": "A3", "value": "mới" }]),
    );
    let edited = edit_xlsb_bytes(&book, &edits).unwrap_or_else(|e| panic!("{e}"));
    let read = |name: &str, bytes: &[u8]| {
        let input = dir.join(format!("{name}.xlsb"));
        let output = dir.join(format!("{name}.xlsx"));
        std::fs::write(&input, bytes).unwrap();
        let status = std::process::Command::new(&x2t)
            .arg(&input)
            .arg(&output)
            .status()
            .unwrap();
        assert!(status.success(), "x2t failed on {name}");
        Workbook::from_bytes(std::fs::read(&output).unwrap()).unwrap()
    };
    let after = read("edited", &edited.bytes);
    // x2t recalculates on load, so dependent formulas (S1!D5 = 'Chi tiết'!A1+1) show the
    // edited twin's results.
    let twin = reopen(&edited.bytes);
    assert_eq!(value(&after, S2, 0, 0).0, "42");
    assert_eq!(value(&after, S2, 0, 1).0, "84");
    assert_eq!(value(&after, S2, 2, 0).0, "mới");
    let a = after.sheet(S1, Formulas::Cached).unwrap();
    for cell in a.cells() {
        let (row, col) = (cell.row, cell.col);
        assert_eq!(
            value(&after, S1, row, col).0,
            value(&twin, S1, row, col).0,
            "{row},{col}"
        );
    }
    std::fs::remove_dir_all(&dir).ok();
}

/// A date format on a number cell saves: calamine reads the cell back as a date, which the
/// gate counts as the same serial.
#[test]
fn a_date_format_on_a_number_saves() {
    let batch = ops(json!([{
        "op": "set_format", "sheet": S1, "range": "B2", "style": { "num_format": "dd/mm/yyyy" }
    }]));
    let before = value(&reopen(&sample()), S1, 1, 1).0;
    let out = edit_xlsb_bytes(&sample(), &batch).expect("saved");
    assert_eq!(value(&reopen(&out.bytes), S1, 1, 1).0, before);
    let mut cal = Xlsb::new(Cursor::new(out.bytes)).unwrap();
    let got = cal.worksheet_range(S1).unwrap().get_value((1, 1)).cloned();
    assert!(matches!(got, Some(Data::DateTime(_))), "{got:?}");
}

/// The records of a worksheet part: (record type, body).
fn sheet_records(bytes: &[u8], name: &str) -> Vec<(u16, Vec<u8>)> {
    let data = part(bytes, name);
    super::records::all(&data)
        .unwrap()
        .into_iter()
        .map(|r| (r.rt, data[r.body].to_vec()))
        .collect()
}

/// Whole-column and whole-row formats and default sizes are written as Excel writes them:
/// BrtColInfo `ixfe`, BrtRowHdr `ixfe` with `fGhostDirty`, and BrtWsFmtInfo with `dxGCol`,
/// `miyDefRwHeight` and `fUnsynced`; the reopened twin shows them all.
#[test]
fn axis_formats_and_default_sizes_save_as_xlsb_records() {
    let book = sample();
    let saved = edit_xlsb_bytes(
        &book,
        &ops(json!([
            { "op": "set_format", "sheet": S2, "range": "E:E", "style": { "bold": true } },
            { "op": "set_format", "sheet": S2, "range": "9:9", "style": { "italic": true } },
            { "op": "set_default_size", "sheet": S2, "row_height": 18.75, "col_width": 11 }
        ])),
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let recs = sheet_records(&saved.bytes, "xl/worksheets/sheet2.bin");
    let u32_at = |b: &[u8], i: usize| u32::from_le_bytes(b[i..i + 4].try_into().unwrap());
    let col = recs
        .iter()
        .find(|(t, b)| *t == rt::COL_INFO && u32_at(b, 0) <= 4 && u32_at(b, 4) >= 4)
        .expect("a BrtColInfo for E");
    let row = recs
        .iter()
        .find(|(t, b)| *t == rt::ROW_HDR && u32_at(b, 0) == 8)
        .expect("a BrtRowHdr for row 9");
    assert_ne!(row.1[11] & 0x40, 0, "fGhostDirty");
    let fmt = recs
        .iter()
        .find(|(t, _)| *t == rt::WS_FMT_INFO)
        .expect("BrtWsFmtInfo");
    assert_eq!(u32_at(&fmt.1, 0), 11 * 256, "dxGCol");
    assert_eq!(
        u16::from_le_bytes([fmt.1[6], fmt.1[7]]),
        375,
        "miyDefRwHeight"
    );
    assert_eq!(fmt.1[8] & 0x03, 0x01, "fUnsynced");
    let conv = super::convert(&saved.bytes).unwrap();
    let wb = Workbook::from_bytes(conv.xlsx.clone()).unwrap();
    let parts: Vec<_> = wb.sheets().iter().map(|e| e.part.clone()).collect();
    let l = crate::xls::layout_out::of_sheet(&conv.xlsx, parts[1].as_deref());
    assert_eq!(l.cols[&4].style as u32, u32_at(&col.1, 12));
    assert_eq!(l.rows[&8].style.map(u32::from), Some(u32_at(&row.1, 4)));
    assert_eq!(l.default_height, Some(18.75));
    assert_eq!(l.default_width, Some(11.0));
}
