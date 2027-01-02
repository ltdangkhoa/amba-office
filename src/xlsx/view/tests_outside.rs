//! Conditional formats that use names or read other sheets.

use rust_xlsxwriter::{ConditionalFormatFormula, Format, Formula, Workbook};
use serde_json::json;

use super::super::tests_cells_patch::Dir;
use super::super::ViewWorkbook;
use crate::xlsx::test_support::run;

/// `S`: 1, 2, 3, 4 in B2:B5, the format `rule` on B2:C5, written for B2. `My lists`: 2 and 4 in A1:A2, 3 in B1.
/// `Limit` is B1 of it, `Even` its A1:A2, `Half` 0.5, `Own` B3 of `S`.
fn book(rule: &str) -> Vec<u8> {
    let mut wb = Workbook::new();
    let s = wb.add_worksheet().set_name("S").unwrap();
    for r in 1..5 {
        s.write(r, 1, r).unwrap();
    }
    let rule = ConditionalFormatFormula::new()
        .set_rule(format!("={rule}").as_str())
        .set_format(Format::new().set_bold());
    s.add_conditional_format(1, 1, 4, 2, &rule).unwrap();
    let l = wb.add_worksheet().set_name("My lists").unwrap();
    l.write(0, 0, 2).unwrap();
    l.write(1, 0, 4).unwrap();
    l.write_formula(0, 1, Formula::new("=1+2").set_result("3"))
        .unwrap();
    for (name, value) in [
        ("Limit", "='My lists'!$B$1"),
        ("Even", "='My lists'!$A$1:$A$2"),
        ("Half", "=0.5"),
        ("Own", "=S!$B$3"),
        ("Moving", "=OFFSET('My lists'!$A$1,0,0,2,1)"),
    ] {
        wb.define_name(name, value).unwrap();
    }
    wb.save_to_buffer().unwrap()
}

/// The values in B2:B5 whose cells have the format; `-` when the rule is not decided.
fn bold(wb: &ViewWorkbook) -> String {
    let sheet = wb.sheet("S").unwrap();
    let format = &sheet.conditional_formats()[0];
    let rule = &format.rules[0];
    if !rule.supported {
        return "-".into();
    }
    (2..=5)
        .filter(|row| rule.evaluate(format.anchor(), *row, 2, &*sheet) == Some(true))
        .map(|row| (row - 1).to_string())
        .collect()
}

#[test]
fn names_and_other_sheets() {
    for (rule, expected) in [
        ("$B2>Limit", "4"),
        ("$B2>=limit", "34"),
        ("$B2>'My lists'!$B$1", "4"),
        ("COUNTIF(Even,$B2)>0", "24"),
        ("COUNTIF('My lists'!$A:$A,$B2)>0", "24"),
        ("ISNUMBER(MATCH($B2,Even,0))", "24"),
        ("$B2=MAX(Even)", "4"),
        ("$B2*Half>=1.5", "34"),
        ("$B2>Own", "34"),
        ("$B2>S!$B$3", "34"),
        // Of each row its own: A1 for the first, nothing for the third.
        ("$B2<'My lists'!$A1", "12"),
        ("$B2>Nothing", "-"),
        ("$B2>Nowhere!$A$1", "-"),
        ("COUNTIF(Moving,$B2)>0", "-"),
    ] {
        let wb = ViewWorkbook::from_bytes(book(rule)).unwrap();
        assert_eq!(bold(&wb), expected, "{rule}");
    }
}

/// An edit on the other sheet, or of the name, while this one is open.
#[test]
fn the_rules_follow_an_edit_elsewhere() {
    let dir = Dir::new("outside");
    let path = dir.file();
    let bytes = book("$B2>Limit");
    std::fs::write(&path, &bytes).unwrap();
    let before = ViewWorkbook::open(&path).unwrap();
    let held = before.sheet("S").unwrap();
    assert_eq!(bold(&before), "4");
    let set =
        json!([{"op": "set_cells", "sheet": "My lists", "cells": [{"ref": "B1", "value": 1}]}]);
    let (out, _) = run(&bytes, set);
    std::fs::write(&path, &out.bytes).unwrap();
    let after = before.with_sheet_cells_at(&path, 1).unwrap();
    assert_eq!(bold(&after), "234");
    // The view before still says what it said.
    let format = &held.conditional_formats()[0];
    let applies = format.rules[0].evaluate(format.anchor(), 3, 2, &*held);
    assert_eq!(applies, Some(false));
    // An edit of the sheet itself reads nothing again.
    let again = after.with_sheet_cells_at(&path, 0).unwrap();
    assert_eq!(bold(&again), "234");
    let name = json!([{"op": "set_defined_name", "name": "Limit", "refers_to": "=2"}]);
    let (out, _) = run(&out.bytes, name);
    std::fs::write(&path, &out.bytes).unwrap();
    let renamed = again.with_sheet_cells_at(&path, 1).unwrap();
    assert_eq!(bold(&renamed), "34");
}
