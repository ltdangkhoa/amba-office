//! Structural edits saved back into `.xlsb` (BIN15): rows, columns, merges and sheets, each
//! through the xlsx twin, the replay on the records and both gates.

use std::io::Cursor;

use calamine::{Reader, Xlsb};
use serde_json::json;

use super::records::rt;
use super::save::entries;
use super::test_writer::*;
use crate::edit::edit_xlsb_bytes;
use crate::xlsx::ops::Op;
use crate::xlsx::read::{Formulas, Workbook};

const S1: &str = "Doanh thu";
const S2: &str = "Chi tiết";

fn ops(v: serde_json::Value) -> Vec<Op> {
    serde_json::from_value(v).expect("ops")
}

fn save(book: &[u8], v: serde_json::Value) -> Vec<u8> {
    edit_xlsb_bytes(book, &ops(v))
        .unwrap_or_else(|e| panic!("{}: {}", e.code, e.reason))
        .bytes
}

fn reopen(bytes: &[u8]) -> Workbook {
    Workbook::from_bytes(super::convert(bytes).expect("convert").xlsx).expect("xlsx")
}

/// A1 → zero-based (row, col).
fn cell(at: &str) -> (u32, u32) {
    let k = at.find(|c: char| c.is_ascii_digit()).expect("a1");
    let col = at[..k]
        .bytes()
        .fold(0u32, |n, b| n * 26 + u32::from(b - b'A' + 1));
    (at[k..].parse::<u32>().expect("row") - 1, col - 1)
}

fn formula(wb: &Workbook, sheet: &str, at: &str) -> Option<String> {
    let (row, col) = cell(at);
    let s = wb.sheet(sheet, Formulas::Cached).unwrap();
    s.cell(row, col)
        .and_then(|c| c.formula.map(|f| f.into_owned()))
}

fn number(wb: &Workbook, sheet: &str, at: &str) -> Option<f64> {
    let (row, col) = cell(at);
    let s = wb.sheet(sheet, Formulas::Cached).unwrap();
    match s.cell(row, col)?.value {
        crate::xlsx::read::Value::Number(n) => Some(n),
        _ => None,
    }
}

fn merges(wb: &Workbook, sheet: &str) -> Vec<[u16; 4]> {
    crate::xls::layout_out::merges_of(wb, sheet)
}

fn names(bytes: &[u8]) -> Vec<String> {
    entries(bytes).unwrap().into_iter().map(|e| e.0).collect()
}

#[test]
fn inserting_a_row_above_formulas_moves_them() {
    let book = sample();
    let out = save(
        &book,
        json!([{ "op": "insert_rows", "sheet": S1, "before": 3, "count": 1 }]),
    );
    assert!(names(&out).contains(&"xl/workbook.bin".to_string()));
    let wb = reopen(&out);
    assert_eq!(formula(&wb, S1, "B6").as_deref(), Some("SUM($B$2:$B$5)"));
    assert_eq!(number(&wb, S1, "B6"), Some(1697.25));
    // The shared formula is unshared into its cells, each pointing at its own row.
    assert_eq!(formula(&wb, S1, "C2").as_deref(), Some("B2*2"));
    assert_eq!(formula(&wb, S1, "C5").as_deref(), Some("B5*2"));
    assert_eq!(formula(&wb, S1, "C3"), None, "the new row is empty");
    assert_eq!(formula(&wb, S1, "F6").as_deref(), Some("A6&\"!\""));
    assert_eq!(merges(&wb, S1), vec![[0, 0, 0, 2]]);
    // The defined name follows.
    let conv = super::convert(&out).unwrap();
    let text = entries(&conv.xlsx)
        .unwrap()
        .into_iter()
        .find(|e| e.0 == "xl/workbook.xml")
        .map(|e| String::from_utf8_lossy(&e.1).into_owned())
        .unwrap();
    assert!(text.contains("$B$2:$B$5"), "{text}");
    // Calamine reads the moved cells.
    let mut cal = Xlsb::new(Cursor::new(out.clone())).unwrap();
    let range = cal.worksheet_range(S1).unwrap();
    assert_eq!(
        range.get_value((5, 1)),
        Some(&calamine::Data::Float(1697.25))
    );
}

#[test]
fn a_row_on_another_sheet_moves_3d_references() {
    let book = sample();
    let out = save(
        &book,
        json!([{ "op": "insert_rows", "sheet": S2, "before": 1, "count": 2 }]),
    );
    let wb = reopen(&out);
    assert_eq!(formula(&wb, S1, "D5").as_deref(), Some("'Chi tiết'!$A$3+1"));
    assert_eq!(number(&wb, S2, "A3"), Some(7.0));
}

#[test]
fn deleting_the_column_behind_a_3d_reference_saves() {
    let book = sample();
    let out = save(
        &book,
        json!([{ "op": "delete_cols", "sheet": S2, "from": "A", "count": 1, "allow_ref_errors": true }]),
    );
    let wb = reopen(&out);
    let f = formula(&wb, S1, "D5").expect("D5 keeps a formula");
    assert!(f.ends_with("#REF!+1"), "{f}");
}

#[test]
fn deleting_a_column_gives_ref_errors_and_moves_the_rest() {
    let book = sample();
    let out = save(
        &book,
        json!([{ "op": "delete_cols", "sheet": S1, "from": "B", "count": 1, "allow_ref_errors": true }]),
    );
    let wb = reopen(&out);
    // SUM in B5 went with its column; C2 (=B2*2, shared) moved to B2 and lost its input.
    assert_eq!(formula(&wb, S1, "B2").as_deref(), Some("#REF!*2"));
    assert_eq!(formula(&wb, S1, "E5").as_deref(), Some("A5&\"!\""));
    assert_eq!(merges(&wb, S1), vec![[0, 0, 0, 1]]);
    let layout = {
        let conv = super::convert(&out).unwrap();
        let parts: Vec<_> = Workbook::from_bytes(conv.xlsx.clone())
            .unwrap()
            .sheets()
            .iter()
            .map(|e| e.part.clone())
            .collect();
        crate::xls::layout_out::of_sheet(&conv.xlsx, parts[0].as_deref())
    };
    assert!(
        layout.cols.get(&4).is_some_and(|c| c.hidden),
        "F moved to E"
    );
}

#[test]
fn merges_and_sheet_operations_save() {
    let book = sample();
    let out = save(
        &book,
        json!([
            { "op": "merge_cells", "sheet": S2, "range": "A5:B5" },
            { "op": "add_sheet", "name": "Mới" },
            { "op": "set_cells", "sheet": "Mới", "cells": [{ "ref": "A1", "value": 3 }, { "ref": "B1", "formula": "='Doanh thu'!B2+A1" }] },
            { "op": "rename_sheet", "from": S2, "to": "Ghi chú" }
        ]),
    );
    let wb = reopen(&out);
    assert_eq!(wb.sheet_names(), [S1, "Ghi chú", "Mới"]);
    assert_eq!(merges(&wb, "Ghi chú"), vec![[4, 4, 0, 1]]);
    assert_eq!(number(&wb, "Mới", "A1"), Some(3.0));
    assert_eq!(number(&wb, "Mới", "B1"), Some(1503.5));
    assert_eq!(formula(&wb, S1, "D5").as_deref(), Some("'Ghi chú'!$A$1+1"));
    assert!(names(&out).contains(&"xl/worksheets/sheet3.bin".to_string()));
    let cal = Xlsb::new(Cursor::new(out.clone())).unwrap();
    assert_eq!(cal.sheet_names(), [S1, "Ghi chú", "Mới"]);
}

#[test]
fn moving_and_deleting_sheets_fix_references() {
    let book = sample();
    let moved = save(&book, json!([{ "op": "move_sheet", "name": S2, "to": 0 }]));
    let wb = reopen(&moved);
    assert_eq!(wb.sheet_names(), [S2, S1]);
    assert_eq!(formula(&wb, S1, "D5").as_deref(), Some("'Chi tiết'!$A$1+1"));
    let gone = save(
        &book,
        json!([{ "op": "delete_sheet", "name": S2, "allow_ref_errors": true }]),
    );
    assert!(!names(&gone).contains(&"xl/worksheets/sheet2.bin".to_string()));
    let wb = reopen(&gone);
    assert_eq!(wb.sheet_names(), [S1]);
    assert!(formula(&wb, S1, "D5").unwrap_or_default().contains("#REF!"));
}

#[test]
fn a_sheet_with_hyperlinks_moves_them_on_row_edits_and_keeps_them_otherwise() {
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
    let mut s1 = sample_sheet1();
    s1.tail.push(hlink);
    let book = package(
        &workbook_part(&sample_book()),
        &styles_part(&sample_styles()),
        Some(&sst_part(&SAMPLE_STRINGS)),
        &[sheet_part(&s1), sheet_part(&sample_sheet2())],
    );
    // A row above the link moves it (BIN17).
    let moved = save(
        &book,
        json!([{ "op": "insert_rows", "sheet": S1, "before": 1, "count": 1 }]),
    );
    let data = entries(&moved)
        .unwrap()
        .into_iter()
        .find(|e| e.0 == "xl/worksheets/sheet1.bin")
        .unwrap()
        .1;
    let link = super::records::all(&data)
        .unwrap()
        .into_iter()
        .find(|r| r.rt == rt::HLINK)
        .unwrap();
    assert_eq!(
        &data[link.body.start..link.body.start + 4],
        &2u32.to_le_bytes()
    );
    // A row edit on the other sheet keeps the hyperlink record byte for byte.
    let out = save(
        &book,
        json!([{ "op": "insert_rows", "sheet": S2, "before": 1, "count": 1 }]),
    );
    let ledger = |b: &[u8]| {
        let data = entries(b)
            .unwrap()
            .into_iter()
            .find(|e| e.0 == "xl/worksheets/sheet1.bin")
            .unwrap()
            .1;
        super::ledger("s", &data)
            .unwrap()
            .into_keys()
            .collect::<Vec<_>>()
    };
    assert_eq!(ledger(&book), ledger(&out));
}

#[test]
fn the_gate_rejects_a_tampered_structural_save() {
    let book = sample();
    let insert = ops(json!([{ "op": "insert_rows", "sheet": S1, "before": 3, "count": 1 }]));
    let r = crate::edit::edit_xlsb_with(
        &book,
        &insert,
        |_| Ok(()),
        |bytes| {
            // Drop the shifted sheet and put the original one back.
            let mut parts = entries(bytes).unwrap();
            let orig = entries(&book).unwrap();
            for p in parts.iter_mut() {
                if p.0 == "xl/worksheets/sheet1.bin" {
                    p.1 = orig.iter().find(|o| o.0 == p.0).unwrap().1.clone();
                }
            }
            *bytes = zip_parts(&parts);
        },
    );
    assert_eq!(r.err().unwrap().code, "gate_bin_rejected");
}

#[test]
fn shifting_biff12_tokens_matches_the_xlsx_path() {
    use crate::verifier::refs::{self, RefEdit};
    use crate::xls::compile;
    use crate::xls::shift::{self, Axis, Edit, Scope};

    let (book, names) = super::convert::formula_book(&workbook_part(&sample_book())).unwrap();
    let xti = sample_book().xti;
    let sups = [super::ptg12::Sup::Own];
    let decode = |rgce: &[u8]| {
        let ctx = super::ptg12::Ctx {
            sheets: &names,
            names: &[],
            xti: &xti,
            sups: &sups,
            base: (0, 0),
        };
        super::ptg12::decode(rgce, &[], &ctx).unwrap()
    };
    let formulas = [
        "A1",
        "$B$3+C7",
        "SUM(C2:D9)",
        "'Chi tiết'!B4",
        "SUM('Doanh thu'!A1:C3)",
        "SUM(A:A)+SUM(2:4)",
        "IF(A3>0,B3,\"có\")",
        "A1048576",
        "SUM(XFC2:XFD9)",
    ];
    let mut checked = 0;
    for text in formulas {
        for home in 0..2 {
            let ctx = compile::Ctx {
                book: &book,
                sheet_names: &names,
                sheet: home,
                biff: compile::Biff::V12,
            };
            let rgce = compile::compile(text, &ctx).unwrap_or_else(|e| panic!("{text}: {e}"));
            let before = decode(&rgce);
            for sheet in 0..2 {
                for axis in [Axis::Row, Axis::Col] {
                    for (at, n, insert) in
                        [(0, 1, true), (2, 3, true), (1, 1, false), (2, 4, false)]
                    {
                        let edit = Edit {
                            sheet,
                            axis,
                            at,
                            n,
                            insert,
                            biff: compile::Biff::V12,
                        };
                        let scope = Scope {
                            edit,
                            home: Some(home),
                            externsheets: &book.externsheets,
                            supbooks: &book.supbooks,
                        };
                        let got = shift::shift(&rgce, &scope)
                            .unwrap()
                            .map_or(before.clone(), |r| decode(&r));
                        let ax = if axis == Axis::Row {
                            refs::Axis::Row
                        } else {
                            refs::Axis::Col
                        };
                        let s = names[sheet].clone();
                        let e = if insert {
                            RefEdit::Insert {
                                sheet: s,
                                axis: ax,
                                at,
                                n,
                            }
                        } else {
                            RefEdit::Delete {
                                sheet: s,
                                axis: ax,
                                at,
                                n,
                            }
                        };
                        // The xlsx path does not bound the grid: an insert pushing a
                        // reference past the edge is `#REF!` here, as in Excel.
                        let edge = if axis == Axis::Row { "1048576" } else { "XF" };
                        if insert && text.contains(edge) {
                            continue;
                        }
                        let want = refs::edit_formula(&before, &e, Some(&names[home]));
                        assert_eq!(got, want, "{text} on {home}, {e:?}");
                        checked += 1;
                    }
                }
            }
        }
    }
    assert!(checked > 200);
}
