//! The shifter against the xlsx path: compile a formula, shift its tokens, decode them, and
//! compare with `refs::edit_formula` applied to the decoded text of the original.

use crate::verifier::refs::{self, RefEdit};

use super::*;
use crate::xls::globals::{self, Book};
use crate::xls::test_writer::*;
use crate::xls::{compile, formula};

fn book() -> Book {
    let mut g = standard_globals();
    g.push(rec(0x01AE, &B::new().u16(2).u16(0x0401).0));
    g.push(rec(
        0x0017,
        &B::new()
            .u16(3)
            .raw(&B::new().u16(0).u16(1).u16(1).0)
            .raw(&B::new().u16(0).u16(0).u16(0).0)
            .raw(&B::new().u16(0).u16(0).u16(1).0)
            .0,
    ));
    let sheets = [sheet("Sheet1", vec![]), sheet("Sheet2", vec![])];
    globals::read(&stream(&g, &sheets)).unwrap()
}

const NAMES: [&str; 2] = ["Sheet1", "Sheet2"];

fn decoded(rgce: &[u8], b: &Book) -> String {
    let names: Vec<String> = NAMES.iter().map(|s| s.to_string()).collect();
    let ctx = formula::Ctx {
        book: b,
        sheet_names: &names,
        base: (0, 0),
    };
    formula::decode(rgce, &[], &ctx).unwrap()
}

const FORMULAS: [&str; 13] = [
    "A1",
    "$B$3+C7",
    "SUM(C2:D9)",
    "SUM($A$4:$A$8)*2",
    "Sheet2!B4",
    "SUM(Sheet2!A1:C3)",
    "Sheet1!E5-Sheet2!E5",
    "SUM(A:A)",
    "SUM(2:4)",
    "SUM(B:D)+SUM(5:9)",
    "IF(A3>0,B3,C3)",
    "A65536",
    "SUM(A2:A65536)",
];

#[test]
fn shifting_tokens_matches_the_xlsx_path() {
    let b = book();
    let names: Vec<String> = NAMES.iter().map(|s| s.to_string()).collect();
    let mut checked = 0;
    for text in FORMULAS {
        for (home, home_name) in NAMES.iter().enumerate() {
            let rgce = compile::compile(
                text,
                &compile::Ctx {
                    book: &b,
                    sheet_names: &names,
                    sheet: home,
                    biff: compile::Biff::V8,
                },
            )
            .unwrap_or_else(|e| panic!("{text}: {e}"));
            let before = decoded(&rgce, &b);
            for (sheet, sheet_name) in NAMES.iter().enumerate() {
                for axis in [Axis::Row, Axis::Col] {
                    for at in [0u32, 1, 2, 3, 4, 6, 9] {
                        for n in [1u32, 2, 4] {
                            for insert in [true, false] {
                                let edit = Edit {
                                    sheet,
                                    axis,
                                    at,
                                    n,
                                    insert,
                                    biff: compile::Biff::V8,
                                };
                                let scope = Scope {
                                    edit,
                                    home: Some(home),
                                    externsheets: &b.externsheets,
                                    supbooks: &b.supbooks,
                                };
                                let out = shift(&rgce, &scope).unwrap();
                                let got = out.as_deref().map_or(before.clone(), |r| decoded(r, &b));
                                let ax = if axis == Axis::Row {
                                    refs::Axis::Row
                                } else {
                                    refs::Axis::Col
                                };
                                let s = sheet_name.to_string();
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
                                // The xlsx grid is larger: an insert reaching past row
                                // 65536 differs by design (clipped or `#REF!` here).
                                if insert && text.contains("65536") && axis == Axis::Row {
                                    continue;
                                }
                                let want = refs::edit_formula(&before, &e, Some(*home_name));
                                assert_eq!(got, want, "{text} on {home}, {e:?}");
                                checked += 1;
                            }
                        }
                    }
                }
            }
        }
    }
    assert!(checked > 4000);
}

#[test]
fn unshare_makes_offsets_absolute() {
    // ptgRefN one row up, same column (relative both), from C5.
    let rgce = B::new().u8(0x2C).u16(0xFFFF).u16(0xC000).0;
    let abs = unshare(&rgce, (4, 2), compile::Biff::V8).unwrap();
    assert_eq!(abs, B::new().u8(0x24).u16(3).u16(0xC002).0);
    // ptgAreaN with an absolute row and a relative column.
    let rgce = B::new().u8(0x4D).u16(0).u16(9).u16(0x4001).u16(0x4002).0;
    let abs = unshare(&rgce, (4, 2), compile::Biff::V8).unwrap();
    assert_eq!(
        abs,
        B::new().u8(0x45).u16(0).u16(9).u16(0x4003).u16(0x4004).0
    );
}

#[test]
fn edge_cases_refuse_or_clip() {
    let b = book();
    let scope = |edit| Scope {
        edit,
        home: Some(0),
        externsheets: &b.externsheets,
        supbooks: &b.supbooks,
    };
    let row = |at, n, insert| Edit {
        sheet: 0,
        axis: Axis::Row,
        at,
        n,
        insert,
        biff: compile::Biff::V8,
    };
    // A table is refused; a name (home None) keeps 2D references.
    assert!(shift(&[0x02, 0, 0, 0, 0], &scope(row(0, 1, true))).is_err());
    let rgce = B::new().u8(0x24).u16(5).u16(0xC000).0;
    let names = Scope {
        home: None,
        ..scope(row(0, 1, true))
    };
    assert_eq!(shift(&rgce, &names).unwrap(), None);
    // Pushed off the grid → ptgRefErr.
    let last = B::new().u8(0x24).u16(65535).u16(0xC000).0;
    assert_eq!(
        shift(&last, &scope(row(3, 1, true))).unwrap().unwrap()[0],
        0x2A
    );
    // A `Sheet1:Sheet2!` range (EXTERNSHEET entry 2) stays.
    let multi = B::new()
        .u8(0x3B)
        .u16(2)
        .u16(4)
        .u16(6)
        .u16(0xC000)
        .u16(0xC001)
        .0;
    assert_eq!(shift(&multi, &scope(row(0, 1, true))).unwrap(), None);
    // Truncated tokens are an error, not a panic.
    assert!(shift(&[0x25, 1, 2], &scope(row(0, 1, true))).is_err());
}
