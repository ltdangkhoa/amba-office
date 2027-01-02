//! The gate leaves out the cells of a sheet whose part, shared strings and styles are all
//! byte-identical ([`cells_unchanged`]). These tests check that the rule applies to a plain
//! edit, that it does not apply when it must not, and that every forbidden change around it
//! is still refused.

use rust_xlsxwriter::{DocProperties, ExcelDateTime, Format, Workbook};
use serde_json::json;

use super::{cells_alike, cells_unchanged, verify_xlsx_edit};
use crate::edit::{edit_xlsx_bytes, Edited};
use crate::verifier::package::{read_all, Package};
use crate::xlsx::ops::parse_ops;

const B: &str = "xl/worksheets/sheet2.xml";
const C: &str = "xl/worksheets/sheet3.xml";

/// Sheet A: numbers. Sheet B: shared strings in bold, numbers and formulas over B. Sheet C:
/// formulas over A. A defined name.
fn book() -> Vec<u8> {
    let mut wb = Workbook::new();
    let created = ExcelDateTime::from_ymd(2026, 1, 1).unwrap();
    wb.set_properties(&DocProperties::new().set_creation_datetime(&created));
    let bold = Format::new().set_bold();
    let a = wb.add_worksheet().set_name("A").unwrap();
    for r in 0..40u32 {
        a.write_number(r, 0, f64::from(r)).unwrap();
        a.write_number(r, 1, f64::from(r) * 2.0).unwrap();
    }
    let b = wb.add_worksheet().set_name("B").unwrap();
    for r in 0..40u32 {
        b.write_string_with_format(r, 0, format!("Bee {r}").as_str(), &bold)
            .unwrap();
        b.write_number(r, 1, f64::from(r) + 0.5).unwrap();
        b.write_formula(r, 2, format!("=B{0}*2", r + 1).as_str())
            .unwrap();
    }
    let c = wb.add_worksheet().set_name("C").unwrap();
    for r in 0..40u32 {
        c.write_formula(r, 0, format!("=A!B{0}*3", r + 1).as_str())
            .unwrap();
    }
    wb.define_name("Total", "=B!$B$1:$B$10").unwrap();
    crate::xlsx::test_support::as_saved(wb.save_to_buffer().unwrap())
}

/// One number set on sheet A: no new shared string, no new style.
fn edit(input: &[u8]) -> Edited {
    let ops = parse_ops(&json!([{"op": "set_cells", "sheet": "A",
        "cells": [{"ref": "B5", "value": 99}]}]))
    .unwrap();
    edit_xlsx_bytes(input, &ops).unwrap()
}

fn tamper(bytes: &[u8], part: &str, from: &str, to: &str) -> Vec<u8> {
    let mut p = Package::open(bytes.to_vec()).unwrap();
    let s = p.read_str(part).unwrap();
    assert!(s.contains(from), "{part} has no {from:?}");
    p.write(part, s.replacen(from, to, 1).into_bytes());
    p.save().unwrap()
}

/// The gate's problems for `out` against the plain edit's scope; asserts the rule still
/// skipped nothing it should not by checking the result is a refusal.
fn refused(input: &[u8], e: &Edited, out: &[u8], what: &str) {
    let g = verify_xlsx_edit(input, out, &e.scope);
    assert!(!g.ok, "accepted a forbidden change ({what})");
    assert!(
        g.problems.iter().any(|p| p.contains(what)),
        "no problem about {what:?}: {:?}",
        g.problems
    );
}

#[test]
fn a_plain_edit_skips_the_untouched_sheets_only() {
    let input = book();
    let e = edit(&input);
    let g = verify_xlsx_edit(&input, &e.bytes, &e.scope);
    assert!(g.ok, "{:?}", g.problems);
    let skip = cells_unchanged(
        &read_all(&input).unwrap(),
        &read_all(&e.bytes).unwrap(),
        &e.scope,
    );
    // C's formulas read A, so recalculation rewrote their cached values: its part changed.
    assert_eq!(skip.into_iter().collect::<Vec<_>>(), vec![B]);
    // Nothing else changed there, and results are not compared.
    let alike = cells_alike(
        &read_all(&input).unwrap(),
        &read_all(&e.bytes).unwrap(),
        &e.scope,
    );
    assert_eq!(alike.into_iter().collect::<Vec<_>>(), vec![B, C]);
}

#[test]
fn a_change_beside_new_results_is_refused() {
    let input = book();
    let e = edit(&input);
    let formula = tamper(&e.bytes, C, "<f>A!B7*3</f>", "<f>A!B7*4</f>");
    refused(&input, &e, &formula, "C!A7");
    let number = tamper(&e.bytes, C, "<f>A!B7*3</f>", "");
    refused(&input, &e, &number, "C!A7");
}

#[test]
fn a_structural_edit_skips_nothing() {
    let input = book();
    let ops =
        parse_ops(&json!([{"op": "insert_rows", "sheet": "A", "before": 3, "count": 1}])).unwrap();
    let e = edit_xlsx_bytes(&input, &ops).unwrap();
    let skip = cells_unchanged(
        &read_all(&input).unwrap(),
        &read_all(&e.bytes).unwrap(),
        &e.scope,
    );
    assert!(skip.is_empty(), "{skip:?}");
}

#[test]
fn a_cell_changed_on_an_undeclared_sheet_is_refused() {
    let input = book();
    let e = edit(&input);
    let out = tamper(&e.bytes, B, "<v>3.5</v>", "<v>4.5</v>");
    refused(&input, &e, &out, "B!B4");
}

#[test]
fn a_shared_string_change_on_an_untouched_sheet_is_refused() {
    let input = book();
    let e = edit(&input);
    let out = tamper(&e.bytes, "xl/sharedStrings.xml", ">Bee 7<", ">Bee 8<");
    refused(&input, &e, &out, "B!A8");
}

#[test]
fn a_new_text_leaves_the_untouched_sheets_out() {
    let input = book();
    let e = edit(&input);
    let skipped = |out: &[u8]| {
        let (orig, out) = (read_all(&input).unwrap(), read_all(out).unwrap());
        cells_unchanged(&orig, &out, &e.scope).len()
    };
    let more = tamper(
        &e.bytes,
        "xl/sharedStrings.xml",
        "</sst>",
        "<si><t>One more</t></si></sst>",
    );
    assert_eq!(skipped(&more), 1);
    let another = tamper(&more, "xl/sharedStrings.xml", ">Bee 7<", ">Bee 8<");
    assert_eq!(skipped(&another), 0);
    // One in front moves all others.
    let moved = tamper(
        &e.bytes,
        "xl/sharedStrings.xml",
        "<si>",
        "<si><t>First</t></si><si>",
    );
    assert_eq!(skipped(&moved), 0);
}

#[test]
fn a_style_change_on_an_untouched_sheet_is_refused() {
    let input = book();
    let e = edit(&input);
    let out = tamper(&e.bytes, "xl/styles.xml", "<b/>", "<i/>");
    refused(&input, &e, &out, "style changed");
}

#[test]
fn a_changed_defined_name_is_refused() {
    let input = book();
    let e = edit(&input);
    let out = tamper(&e.bytes, "xl/workbook.xml", "$B$10<", "$B$11<");
    refused(&input, &e, &out, "defined name Total");
}

#[test]
fn a_formula_changed_outside_the_scope_is_refused() {
    let input = book();
    let e = edit(&input);
    let out = tamper(&e.bytes, B, "<f>B2*2</f>", "<f>B2*3</f>");
    refused(&input, &e, &out, "B!C2");
    let out = tamper(&e.bytes, C, "<f>A!B2*3</f>", "<f>A!B2*4</f>");
    refused(&input, &e, &out, "C!A2");
}

#[test]
fn a_removed_sheet_is_refused() {
    let input = book();
    let e = edit(&input);
    let out = tamper(
        &e.bytes,
        "xl/workbook.xml",
        r#"<sheet name="C" sheetId="3" r:id="rId3"/>"#,
        "",
    );
    refused(&input, &e, &out, "sheet list");
}

#[test]
fn sheets_pointed_at_each_other_parts_are_refused() {
    // B and C keep their bytes, but each name now opens the other's part.
    let input = book();
    let e = edit(&input);
    let rels = "xl/_rels/workbook.xml.rels";
    let out = tamper(
        &e.bytes,
        rels,
        "worksheets/sheet2.xml",
        "worksheets/sheetX.xml",
    );
    let out = tamper(&out, rels, "worksheets/sheet3.xml", "worksheets/sheet2.xml");
    let out = tamper(&out, rels, "worksheets/sheetX.xml", "worksheets/sheet3.xml");
    let g = verify_xlsx_edit(&input, &out, &e.scope);
    assert!(!g.ok, "accepted swapped sheet parts");
    assert!(
        g.problems
            .iter()
            .any(|p| p.contains("B!") || p.contains("C!")),
        "{:?}",
        g.problems
    );
}
