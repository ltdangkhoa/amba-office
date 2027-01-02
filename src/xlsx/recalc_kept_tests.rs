//! The mark `ca="1"` of a formula whose saved value an edit keeps, in the file and in the view. The
//! values are worked out by the rule, not measured in a spreadsheet.

use calamine::Reader;
use serde_json::json;

use super::plain_tests::{book, edited, saved, SHEET};
use crate::verifier::package::Package;
use crate::xlsx::cell_patch::edit_cells_fast;
use crate::xlsx::ops::parse_ops;
use crate::xlsx::recalc::recalc_package;
use crate::xlsx::test_support::{part_text, run};
use crate::xlsx::view::ViewWorkbook;

/// Not found, it is an `#N/A` that is not sure.
const FOUND: &str = "INDEX($B$2:$B$10,MATCH(1,($A$2:$A$10=5)*1,0))";

fn set(bytes: &[u8], cell: &str, n: i32) -> Vec<u8> {
    let ops = json!([{ "op": "set_cells", "sheet": "S", "cells": [{ "ref": cell, "value": n }] }]);
    run(bytes, ops).0.bytes
}

/// The array formula that finds 5, its reader, and an array formula that is always calculated.
fn found() -> Vec<u8> {
    let array =
        |at: &str, f: &str, v: &str| format!(r#" cm="1"><f t="array" ref="{at}">{f}</f>{v}"#);
    book(&[
        ("D4", &array("D4", FOUND, "<v>580</v>")),
        ("D6", &array("D6", "SUM($A$2:$A$10*2)", "<v>108</v>")),
        ("E4", "><f>D4+1</f><v>581</v>"),
    ])
}

/// The cells of columns D and E the view marks.
fn marked(bytes: &[u8]) -> Vec<String> {
    let wb = ViewWorkbook::from_bytes(bytes.to_vec()).unwrap();
    let sheet = wb.sheet("S").unwrap();
    let mut out = Vec::new();
    for row in 0..12 {
        for (col, name) in [(3, 'D'), (4, 'E')] {
            if sheet.is_outdated(row, col) {
                out.push(format!("{name}{}", row + 1));
            }
        }
    }
    out
}

#[test]
fn a_kept_value_is_marked_until_there_is_a_sure_one() {
    let input = found();
    assert!(marked(&input).is_empty(), "its text says nothing");
    // 5 is found nowhere now.
    let out = set(&input, "A5", 7);
    let kept = format!(
        r#"<c r="D4" cm="1"><f t="array" ref="D4" ca="1">{FOUND}</f><v>580</v></c><c r="E4"><f ca="1">D4+1</f><v>581</v></c>"#
    );
    let xml = part_text(&out, SHEET);
    assert!(xml.contains(&kept), "{xml}");
    assert_eq!(xml.matches("ca=").count(), 2, "{xml}");
    assert_eq!(saved(&out, &["D6"]), ["112"]);
    assert_eq!(marked(&out), ["D4", "E4"]);

    // An edit elsewhere keeps the marks.
    let out = set(&out, "B12", 1);
    assert!(part_text(&out, SHEET).contains(&kept));
    assert_eq!(marked(&out), ["D4", "E4"]);

    // A spreadsheet that calculated and saved the file has its own reasons for the attribute.
    let mut p = Package::open(out.clone()).unwrap();
    let wb = p.read_str("xl/workbook.xml").unwrap();
    let flag = r#" fullCalcOnLoad="1""#;
    assert!(wb.contains(flag), "{wb}");
    p.write("xl/workbook.xml", wb.replace(flag, "").into_bytes());
    assert!(marked(&p.save().unwrap()).is_empty());

    // Found again.
    let out = set(&out, "A6", 5);
    assert_eq!(saved(&out, &["D4", "E4"]), ["60", "61"]);
    let xml = part_text(&out, SHEET);
    assert!(!xml.contains("ca="), "{xml}");
    assert!(marked(&out).is_empty());
}

/// A total over products that is stored plain: the file does not say whether its value is that of the
/// whole ranges or of the own row, so it stays with the mark. Beside it, the own row is certain.
#[test]
fn a_plain_total_of_products_is_kept_and_marked() {
    let input = book(&[
        ("D5", "><f>SUM($A$2:$A$10*$B$2:$B$10)</f><v>3840</v>"),
        ("E5", "><f>$A$2:$A$10*2</f><v>10</v>"),
        ("E6", "><f>ROUND(D5,0)</f><v>3840</v>"),
    ]);
    for out in edited(&input, "A5", 7) {
        let xml = part_text(&out, SHEET);
        let kept = r#"<f ca="1">SUM($A$2:$A$10*$B$2:$B$10)</f><v>3840</v>"#;
        assert!(xml.contains(kept), "{xml}");
        assert!(xml.contains("<f>$A$2:$A$10*2</f><v>14</v>"), "{xml}");
        assert_eq!(marked(&out), ["D5", "E6"]);
    }
}

/// A plain formula put back with the value it had: that stays where none is certain, marked, and goes
/// where there is one.
#[test]
fn a_formula_put_back_has_its_saved_value_unless_there_is_a_sure_one() {
    let input = book(&[("D5", "><v>1</v>"), ("D6", "><v>1</v>")]);
    let back = |total: serde_json::Value| {
        json!([{ "op": "set_cells", "sheet": "S", "cells": [
            total,
            { "ref": "D6", "formula": "$A$2:$A$10*2", "plain": true, "value": 99 },
        ] }])
    };
    let total = "SUM($A$2:$A$10*$B$2:$B$10)";
    for (mut cell, saved_as) in [
        (json!({ "value": 3840 }), "3840"),
        (json!({ "value": "about 3840" }), "about 3840"),
        (json!({ "value": "#N/A", "error": true }), "#N/A"),
    ] {
        cell["ref"] = json!("D5");
        cell["formula"] = json!(total);
        cell["plain"] = json!(true);
        let ops = back(cell);
        let fast = edit_cells_fast(&input, &parse_ops(&ops).unwrap()).unwrap();
        for out in [Some(run(&input, ops).0.bytes), fast.map(|f| f.bytes)] {
            let out = out.expect("such an edit is spliced");
            assert_eq!(saved(&out, &["D5", "D6"]), [saved_as, "12"]);
            assert_eq!(marked(&out), ["D5"]);
        }
    }
}

/// An array formula put back has it too; beside a typed one a value is no saved one.
#[test]
fn an_array_formula_put_back_has_its_saved_value_unless_there_is_a_sure_one() {
    let median = "FTEST(IF($A$2:$A$10>5,$B$2:$B$10))";
    let input = book(&[("D5", "><v>1</v>"), ("D6", "><v>1</v>")]);
    for (copy, value) in [(true, "<v>380</v>"), (false, "")] {
        let ops = json!([{ "op": "set_cells", "sheet": "S", "cells": [
            { "ref": "D5", "formula": median, "array": copy, "value": 380 },
            { "ref": "D6", "formula": "SUM($A$2:$A$10*2)", "array": copy, "value": 99 },
        ] }]);
        let out = run(&input, ops).0.bytes;
        let mark = if copy { r#" ca="1""# } else { "" };
        let kept = format!(r#"<f t="array" ref="D5"{mark}>{median}</f>{value}</c>"#);
        let xml = part_text(&out, SHEET).replace("&gt;", ">");
        assert!(xml.contains(&kept), "{xml}");
        assert_eq!(saved(&out, &["D6"]), ["108"]);
    }
}

#[test]
fn another_reader_opens_a_marked_formula() {
    let out = set(&found(), "A5", 7);
    let source = std::io::Cursor::new(out);
    let mut wb: calamine::Xlsx<_> = calamine::open_workbook_from_rs(source).unwrap();
    let values = wb.worksheet_range("S").unwrap();
    assert_eq!(
        values.get_value((3, 3)),
        Some(&calamine::Data::Float(580.0))
    );
    let formulas = wb.worksheet_formula("S").unwrap();
    assert_eq!(formulas.get_value((3, 3)).map(String::as_str), Some(FOUND));
}

/// The whole engine and the splice write the mark on the `<f>` of each member of a shared formula, and
/// the group stays. PROB stands for a function the evaluator does not have.
#[test]
fn members_of_a_shared_formula_are_marked_and_stay_members() {
    let input = book(&[
        (
            "D2",
            r#"><f t="shared" ref="D2:D3" si="0">PROB(A2,$A$2:$A$10)</f><v>2</v>"#,
        ),
        ("D3", r#"><f t="shared" si="0"/><v>3</v>"#),
        ("D5", "><f>A5*2</f><v>10</v>"),
    ]);
    for out in edited(&input, "A5", 7) {
        let xml = part_text(&out, SHEET);
        let master = r#"<f t="shared" ref="D2:D3" si="0" ca="1">PROB(A2,$A$2:$A$10)</f><v>2</v>"#;
        assert!(xml.contains(master), "{xml}");
        let member = r#"<f t="shared" si="0" ca="1"/><v>3</v>"#;
        assert!(xml.contains(member), "{xml}");
        assert!(xml.contains("<f>A5*2</f><v>14</v>"), "{xml}");
        assert_eq!(marked(&out), ["D2", "D3"]);
    }
}

/// A lookup that surely finds nothing has its error in place of the value that was saved, and no mark;
/// nor have the sums over it. One that is not sure is kept, also where it is the error that was saved,
/// and the view marks the formulas that read it, although they are calculated.
#[test]
fn a_lookup_that_surely_finds_nothing_is_not_kept() {
    let input = book(&[
        ("D2", "><f>VLOOKUP(5,$A$2:$B$10,2,0)</f><v>50</v>"),
        ("D3", "><f>VLOOKUP(6,$A$2:$B$10,2,0)</f><v>60</v>"),
        (
            "D4",
            r#" t="e"><f>VLOOKUP(99,$A$2:$B$10,2,0)</f><v>#N/A</v>"#,
        ),
        ("D5", "><f>SUMIF($D$2:$D$4,60,$B$2:$B$4)</f><v>30</v>"),
        ("D6", "><f>IF(D5>0,D5*2,0)</f><v>60</v>"),
        ("D8", r#" t="e"><f>MATCH(1,$A$2:$A$10)</f><v>#N/A</v>"#),
        ("E8", "><f>IFERROR(D8,3)</f><v>4</v>"),
    ]);
    for out in edited(&input, "A5", 7) {
        assert_eq!(
            saved(&out, &["D2", "D3", "D4", "D5", "D6", "D8", "E8"]),
            ["#N/A", "60", "#N/A", "30", "60", "#N/A", "3"]
        );
        let xml = part_text(&out, SHEET);
        assert!(xml.contains(r#"<c r="D2" t="e">"#), "{xml}");
        assert_eq!(xml.matches("ca=").count(), 1, "{xml}");
        assert_eq!(marked(&out), ["D8", "E8"]);
    }
}

/// The row that an `XLOOKUP` filled is gone when it surely finds nothing, as in a spreadsheet; where that
/// is not sure, the row stays.
#[test]
fn a_row_that_is_surely_not_found_any_more_is_gone() {
    for (mode, first, stays) in [("0", "#N/A", false), ("2", "5", true)] {
        let f = format!("_xlfn.XLOOKUP(5,$A$2:$A$10,$A$2:$B$10,,{mode})");
        let row = format!(r#" cm="1"><f t="array" ref="D4:E4">{f}</f><v>5</v>"#);
        let out = set(&book(&[("D4", &row), ("E4", "><v>50</v>")]), "A5", 7);
        assert_eq!(saved(&out, &["D4"]), [first], "{mode}");
        let xml = part_text(&out, SHEET);
        assert_eq!(xml.contains(r#"<c r="E4"><v>50</v>"#), stays, "{xml}");
    }
}

/// A deleted reference with the name of its sheet is an error like one without.
#[test]
fn a_deleted_cell_of_a_sheet_is_not_kept() {
    let input = book(&[
        ("D3", "><f>CONCATENATE(A3,Data!#REF!)</f><v>3</v>"),
        ("D4", "><f>'My Sheet'!#REF!+A4</f><v>4</v>"),
        ("D5", "><f>IFERROR('My Sheet'!#REF!,A5)</f><v>5</v>"),
    ]);
    let input = crate::xlsx::test_support::as_written(input);
    let out = set(&input, "A5", 7);
    assert_eq!(saved(&out, &["D3", "D4", "D5"]), ["#REF!", "#REF!", "7"]);
    let xml = part_text(&out, SHEET);
    assert!(!xml.contains("ca="), "{xml}");
}

/// The file does not say who wrote an attribute. A volatile function keeps what it has; any other
/// formula loses it with a sure value, and only then.
#[test]
fn an_attribute_that_was_there_goes_only_with_a_sure_value() {
    let input = book(&[
        ("D3", r#"><f ca="1">TODAY()</f><v>46000</v>"#),
        ("D4", "><f>NOW()</f><v>46000</v>"),
        ("D5", r#"><f ca="1">A5*2</f><v>10</v>"#),
        ("D6", r#"><f ca="1">PROB(A5,A2:A10)</f><v>5</v>"#),
        ("D7", r#"><f ca="1">SUM(OFFSET(A2,1,0))</f><v>9</v>"#),
        ("D8", r#"><f ca="1">SUM(OFFSET(A2,Rows,0))</f><v>9</v>"#),
        ("D9", "><f>SUM(OFFSET(A2,Rows,0))</f><v>9</v>"),
    ]);
    let xml = part_text(&set(&input, "A5", 7), SHEET);
    for cell in [
        r#"<f ca="1">TODAY()</f><v>46000</v>"#,
        "<f>NOW()</f><v>46000</v>",
        "<f>A5*2</f><v>14</v>",
        r#"<f ca="1">PROB(A5,A2:A10)</f><v>5</v>"#,
        "<f>SUM(OFFSET(A2,1,0))</f><v>3</v>",
        r#"<c r="D8"><f ca="1">SUM(OFFSET(A2,Rows,0))</f><v>9</v>"#,
        r#"<c r="D9"><f ca="1">SUM(OFFSET(A2,Rows,0))</f><v>9</v>"#,
    ] {
        assert!(xml.contains(cell), "{cell}: {xml}");
    }
}

/// A new file that is only calculated was not edited: nothing in it is out of date.
#[test]
fn a_package_that_is_calculated_whole_gets_no_mark() {
    let input = book(&[
        ("D5", "><f>A5*2</f>"),
        ("D6", "><f>PROB(A5,A2:A10)</f><v>5</v>"),
    ]);
    let (out, stats) = recalc_package(input).unwrap();
    assert_eq!(stats.updated, 1);
    let xml = part_text(&out, SHEET);
    assert!(xml.contains("<f>PROB(A5,A2:A10)</f><v>5</v>"), "{xml}");
}

/// An edit of a sheet with 100,000 formulas: none kept, all kept, and all kept a second time.
#[test]
#[ignore = "timing report; run on demand"]
fn many_kept_values_are_marked_in_time() {
    use std::fmt::Write as _;
    for (kind, formula) in [("calculated", "$A$1*2"), ("kept", "PROB($A$1,$A$1:$A$1)")] {
        let mut rows = String::from(r#"<row r="1"><c r="A1"><v>1</v></c></row>"#);
        for r in 2..=100_001 {
            write!(
                rows,
                r#"<row r="{r}"><c r="D{r}"><f>{formula}</f><v>1</v></c></row>"#
            )
            .unwrap();
        }
        let mut p = Package::open(book(&[])).unwrap();
        let xml = p.read_str(SHEET).unwrap();
        let (head, _) = xml.split_once("<sheetData>").unwrap();
        let xml = format!("{head}<sheetData>{rows}</sheetData></worksheet>");
        p.write(SHEET, xml.into_bytes());
        let mut bytes = p.save().unwrap();
        for n in [2, 3] {
            let t = std::time::Instant::now();
            bytes = set(&bytes, "A1", n);
            eprintln!("{kind}, edit to {n}, with the gate: {:.1?}", t.elapsed());
        }
        let marks = part_text(&bytes, SHEET).matches(r#"ca="1""#).count();
        assert_eq!(marks, if kind == "kept" { 100_000 } else { 0 });
    }
}
