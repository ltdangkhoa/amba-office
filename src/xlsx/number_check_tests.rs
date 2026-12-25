//! "Kiểm số" (KS1) on a ledger whose formulas carry hand-made caches: three stale values (a
//! product, a total and a text), two within tolerance, one unsupported function.

use crate::verifier::package::Package;

use super::{accept, check, error_of, NumberDiff};
use crate::gate::verify_xlsx_edit;
use crate::xlsx::test_support::part_text;

const SHEET: &str = "xl/worksheets/sheet1.xml";

/// `Sổ`: amounts 100..500 in C2:C6 and formulas with the given `<c>` cells appended.
fn book(extra: &str) -> Vec<u8> {
    let mut wb = rust_xlsxwriter::Workbook::new();
    wb.add_worksheet().set_name("Sổ").unwrap();
    let mut p = Package::open(wb.save_to_buffer().unwrap()).unwrap();
    let mut rows = String::new();
    for r in 2..=6 {
        rows += &format!(
            r#"<row r="{r}"><c r="B{r}" t="inlineStr"><is><t>TK{r}</t></is></c><c r="C{r}"><v>{}</v></c></row>"#,
            (r - 1) * 100
        );
    }
    rows += extra;
    p.write(
        SHEET,
        format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData>{rows}</sheetData></worksheet>"#).into_bytes(),
    );
    p.save().unwrap()
}

const LEDGER: &str = concat!(
    r#"<row r="8"><c r="C8"><f>SUM(C2:C6)</f><v>1400</v></c>"#,
    r#"<c r="D8"><f>C3*2</f><v>999</v></c>"#,
    r#"<c r="E8" t="str"><f>B2&amp;"-x"</f><v>cũ</v></c>"#,
    r#"<c r="F8"><f>C4/3</f><v>100.004</v></c>"#,
    r#"<c r="G8"><f>C2*0.1+C3*0.2</f><v>50.00000000000001</v></c>"#,
    r#"<c r="H8"><f>GEOMEAN(C2,C2:C6,B2:B6)</f><v>7</v></c>"#,
    r#"<c r="I8"><f>C2*3</f></c></row>"#,
);

fn cell(bytes: &[u8], at: &str) -> String {
    let xml = part_text(bytes, SHEET);
    let i = xml
        .find(&format!(r#"<c r="{at}""#))
        .unwrap_or_else(|| panic!("{at}"));
    xml[i..i + xml[i..].find("</c>").unwrap() + 4].to_string()
}

fn diff(sheet: &str, row: u32, col: u32, stored: &str, fresh: &str) -> NumberDiff {
    NumberDiff {
        sheet: sheet.into(),
        row,
        col,
        stored: stored.into(),
        fresh: fresh.into(),
    }
}

#[test]
fn stale_caches_are_listed_and_tolerance_and_unsupported_are_not() {
    let r = check(&book(LEDGER)).unwrap();
    assert_eq!(
        r.diffs,
        vec![
            diff("Sổ", 7, 2, "1400", "1500"),
            diff("Sổ", 7, 3, "999", "400"),
            diff("Sổ", 7, 4, "cũ", "TK2-x"),
        ]
    );
    assert_eq!(r.diff_total, 3);
    assert_eq!(r.unchecked, 1, "{r:?}");
    assert_eq!(r.unchecked_cells[0].cell, "Sổ!H8");
    assert!(r.unchecked_cells[0].reason.contains("GEOMEAN"));
    // C8, D8, E8, F8, G8 compared; H8 unchecked; I8 has no cache to compare.
    assert_eq!(r.checked, 5);
    assert!(!r.skipped);
}

#[test]
fn checking_does_not_change_the_input() {
    let input = book(LEDGER);
    let copy = input.clone();
    check(&input).unwrap();
    assert_eq!(input, copy);
}

#[test]
fn accepting_one_cell_writes_only_that_cell() {
    let input = book(LEDGER);
    let out = accept(&input, &["Sổ!D8".into()]).unwrap();
    assert_eq!(out.applied, vec!["accepted 1 recalculated values"]);
    assert!(
        cell(&out.bytes, "D8").ends_with("<v>400</v></c>"),
        "{}",
        cell(&out.bytes, "D8")
    );
    assert_eq!(cell(&out.bytes, "C8"), cell(&input, "C8"));
    assert_eq!(cell(&out.bytes, "E8"), cell(&input, "E8"));
    assert_eq!(cell(&out.bytes, "I8"), cell(&input, "I8"));
    let gate = verify_xlsx_edit(&input, &out.bytes, &out.scope);
    assert!(gate.ok, "{:?}", gate.problems);
    let again = check(&out.bytes).unwrap();
    assert_eq!(again.diff_total, 2);
}

#[test]
fn accepting_all_clears_every_difference_and_keeps_unchecked_cells() {
    let input = book(LEDGER);
    let out = accept(&input, &[]).unwrap();
    assert_eq!(out.applied, vec!["accepted 3 recalculated values"]);
    assert_eq!(
        cell(&out.bytes, "E8"),
        r#"<c r="E8" t="str"><f>B2&amp;"-x"</f><v>TK2-x</v></c>"#
    );
    assert_eq!(cell(&out.bytes, "H8"), cell(&input, "H8"));
    assert_eq!(cell(&out.bytes, "F8"), cell(&input, "F8"));
    assert!(verify_xlsx_edit(&input, &out.bytes, &out.scope).ok);
    let again = check(&out.bytes).unwrap();
    assert_eq!(again.diff_total, 0);
    assert_eq!(again.unchecked, 1);
}

#[test]
fn errors_compare_exactly_and_are_accepted_as_errors() {
    let input = book(concat!(
        r#"<row r="8"><c r="C8" t="e"><f>1/0</f><v>#DIV/0!</v></c>"#,
        r#"<c r="D8"><f>C2/0</f><v>5</v></c>"#,
        r#"<c r="E8" t="b"><f>C2&gt;C3</f><v>1</v></c></row>"#,
    ));
    let r = check(&input).unwrap();
    assert_eq!(
        r.diffs,
        vec![
            diff("Sổ", 7, 3, "5", "#DIV/0!"),
            diff("Sổ", 7, 4, "TRUE", "FALSE"),
        ]
    );
    assert_eq!(r.unchecked, 0);
    let out = accept(&input, &["'Sổ'!$D$8".into()]).unwrap();
    assert_eq!(
        cell(&out.bytes, "D8"),
        r#"<c r="D8" t="e"><f>C2/0</f><v>#DIV/0!</v></c>"#
    );
}

#[test]
fn the_error_code_is_read_from_the_reason() {
    assert_eq!(error_of("#N/A: MATCH: no match").as_deref(), Some("#N/A"));
    assert_eq!(error_of("#DIV/0!").as_deref(), Some("#DIV/0!"));
    assert_eq!(error_of("unsupported function GEOMEAN"), None);
    assert_eq!(error_of("circular reference"), None);
}

#[test]
fn a_cache_that_skipped_numeric_text_codes_is_listed() {
    // Account 111 once as text and once as a number: Excel's SUMIF counts both (5 + 7).
    let r = check(&book(concat!(
        r#"<row r="8"><c r="A8" t="inlineStr"><is><t>111</t></is></c><c r="B8"><v>5</v></c></row>"#,
        r#"<row r="9"><c r="A9"><v>111</v></c><c r="B9"><v>7</v></c></row>"#,
        r#"<row r="10"><c r="C10"><f>SUMIF(A8:A9,111,B8:B9)</f><v>7</v></c>"#,
        r#"<c r="D10"><f>SUMIF(A8:A9,"111",B8:B9)</f><v>12</v></c></row>"#,
    )))
    .unwrap();
    assert_eq!(r.diffs, vec![diff("Sổ", 9, 2, "7", "12")]);
    assert_eq!(r.checked, 2);
}

#[test]
fn text_with_a_date_code_is_checked() {
    // C10 holds the date serial 46081 (28 Feb 2026); D10's cache still shows an older date.
    let r = check(&book(concat!(
        r#"<row r="10"><c r="C10"><v>46081</v></c>"#,
        r#"<c r="D10" t="str"><f>TEXT(C10,"dd/mm/yyyy")</f><v>31/12/2025</v></c>"#,
        r#"<c r="E10" t="str"><f>TEXT(C10,"mmmm yyyy")</f><v>February 2026</v></c></row>"#,
    )))
    .unwrap();
    assert_eq!(r.diffs, vec![diff("Sổ", 9, 3, "31/12/2025", "28/02/2026")]);
    assert_eq!(r.unchecked, 0, "{r:?}");
    assert_eq!(r.checked, 2);
}

#[test]
fn right_results_of_rounding_and_comparing_are_no_difference() {
    let n = |at: &str, f: &str, v: &str| format!(r#"<c r="{at}"><f>{f}</f><v>{v}</v></c>"#);
    let b = |at: &str, f: &str, v: &str| format!(r#"<c r="{at}" t="b"><f>{f}</f><v>{v}</v></c>"#);
    let row = [
        n("C8", "ROUNDDOWN(1234567.9999,0)", "1234567"),
        n("D8", "ROUNDUP(1234567.0001,0)", "1234568"),
        n("E8", "ROUND(2.4999999999,0)", "2"),
        n("F8", "ROUND(1.005,2)", "1.01"),
        n("G8", "ROUND(2.675,2)", "2.68"),
        n("H8", "ROUNDUP(1.1*1.1,2)", "1.21"),
        n("I8", "ROUND(1/3,20)", "0.33333333333333331"),
        b("J8", "C2/1E13&gt;0", "1"),
        b("K8", "C2/1E13=C3/1E13", "0"),
        b("L8", "C2*1.1=110", "1"),
        n("M8", "IF(C2/1E13,1,2)", "1"),
        n("N8", "C2/1E-13", "1E15"),
        n("O8", "0.1+0.2-0.3", "5.5511151231257827E-17"),
    ];
    let r = check(&book(&format!(r#"<row r="8">{}</row>"#, row.concat()))).unwrap();
    assert_eq!((r.diffs, r.checked, r.unchecked), (vec![], 13, 0));
}
