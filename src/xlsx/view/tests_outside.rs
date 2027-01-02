//! Conditional formats that use names or read other sheets.

use rust_xlsxwriter::{ConditionalFormatFormula, Format, Formula, Workbook};
use serde_json::json;

use super::super::tests_cells_patch::Dir;
use super::super::ViewWorkbook;
use crate::numfmt::Locale;
use crate::xlsx::paint::paint_cell;
use crate::xlsx::test_support::{part_replaced, run};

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

/// The fills of B2:B5 with the `x14` rules `rules` on them, after the rule `=$B2=1` that makes bold.
fn fills(rules: &str) -> Vec<String> {
    let ext = format!(
        r#"<extLst><ext xmlns:x14="http://schemas.microsoft.com/office/spreadsheetml/2009/9/main" uri="{{78C0D931-6437-407d-A8EE-F0AAD7539E65}}"><x14:conditionalFormattings><x14:conditionalFormatting xmlns:xm="http://schemas.microsoft.com/office/excel/2006/main">{rules}<xm:sqref>B2:B5</xm:sqref></x14:conditionalFormatting></x14:conditionalFormattings></ext></extLst></worksheet>"#
    );
    let bytes = part_replaced(
        book("$B2=1"),
        "xl/worksheets/sheet1.xml",
        "</worksheet>",
        &ext,
    );
    let wb = ViewWorkbook::from_bytes(bytes).unwrap();
    let sheet = wb.sheet("S").unwrap();
    let table = wb.style_table(Locale::default()).unwrap();
    let fill = |row| {
        let cell = sheet.cell(row, 1).unwrap();
        let p = paint_cell(&table, &sheet, &cell);
        assert_eq!(p.style.font.bold, row == 1);
        let fill = p.style.fill.color;
        fill.map_or("-".into(), |c| {
            format!("{:02X}{:02X}{:02X}", c.r(), c.g(), c.b())
        })
    };
    (1..5).map(fill).collect()
}

fn x14(attrs: &str, formulas: &str, color: &str) -> String {
    format!(
        r#"<x14:cfRule {attrs} id="{{1}}">{formulas}<x14:dxf><fill><patternFill><bgColor {color}/></patternFill></fill></x14:dxf></x14:cfRule>"#
    )
}

#[test]
fn rules_in_the_extensions() {
    let red = r#"rgb="FFFF0000""#;
    let over = "<xm:f>$B2&gt;'My lists'!$B$1</xm:f>";
    let rule = x14(r#"type="expression" priority="3""#, over, red);
    assert_eq!(fills(&rule), ["-", "-", "-", "FF0000"]);
    // The one before it wins, and has its own format.
    let is = "<xm:f>'My lists'!$A$1</xm:f>";
    let cell_is = x14(
        r#"type="cellIs" priority="2" operator="greaterThan""#,
        is,
        r#"indexed="5""#,
    );
    let both = format!("{rule}{cell_is}");
    assert_eq!(fills(&both), ["-", "-", "FFFF00", "FFFF00"]);
    let text = "<xm:f>NOT(ISERROR(SEARCH('My lists'!$A$1,B2)))</xm:f><xm:f>'My lists'!$A$1</xm:f>";
    let text = x14(
        r#"type="containsText" priority="2" operator="containsText""#,
        text,
        red,
    );
    assert_eq!(fills(&text), ["-", "FF0000", "-", "-"]);
    // A bar or an icon of the extensions, and a rule that reads what is not there, change nothing.
    let bar = r#"<x14:cfRule type="dataBar" id="{2}"><x14:dataBar/></x14:cfRule>"#;
    assert_eq!(fills(bar), ["-"; 4]);
    let gone = x14(
        r#"type="expression" priority="3""#,
        "<xm:f>$B2&gt;Gone!$B$1</xm:f>",
        red,
    );
    assert_eq!(fills(&format!("{gone}{bar}")), ["-"; 4]);
}
