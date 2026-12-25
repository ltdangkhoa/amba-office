use std::collections::HashMap;

use super::*;

const SHEET: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:x14="http://schemas.microsoft.com/office/spreadsheetml/2009/9/main" xmlns:xm="http://schemas.microsoft.com/office/excel/2006/main">
<sheetData><row r="1"><c r="A1"><v>1</v></c></row></sheetData>
<conditionalFormatting sqref="A1:A10">
  <cfRule type="cellIs" dxfId="0" priority="2" operator="greaterThan"><formula>100</formula></cfRule>
  <cfRule type="cellIs" dxfId="1" priority="1" operator="between" stopIfTrue="1"><formula>$C$1</formula><formula>50</formula></cfRule>
</conditionalFormatting>
<conditionalFormatting sqref="B2:B5 D2:D5">
  <cfRule type="expression" dxfId="2" priority="3"><formula>AND($B2&gt;0,$C2="Done")</formula></cfRule>
</conditionalFormatting>
<conditionalFormatting sqref="E1:E5"><cfRule type="colorScale" priority="4"><colorScale><cfvo type="min"/><cfvo type="max"/><color rgb="FFF8696B"/><color rgb="FF63BE7B"/></colorScale></cfRule></conditionalFormatting>
<conditionalFormatting sqref="F1:F5">
  <cfRule type="expression" dxfId="3" priority="5"><formula>MOD(ROW(),2)=0</formula></cfRule>
  <cfRule type="cellIs" dxfId="4" priority="6" operator="equal"><formula>"Yes"</formula></cfRule>
</conditionalFormatting>
<conditionalFormatting sqref="H1:H3">
  <cfRule type="cellIs" dxfId="5" priority="7" operator="lessThan"><formula>I1</formula></cfRule>
  <cfRule type="cellIs" dxfId="6" priority="8" operator="notBetween"><formula>-1</formula><formula>I1*2</formula></cfRule>
  <cfRule type="containsText" dxfId="7" priority="9" operator="containsText" text="x"><formula>NOT(ISERROR(SEARCH("x",H1)))</formula></cfRule>
</conditionalFormatting>
<conditionalFormatting sqref="J1"><cfRule type="expression" dxfId="8" priority="10"><formula>J1&lt;&gt;Sheet2!A1</formula></cfRule><cfRule type="expression" dxfId="9" priority="11"><formula>J1</formula></cfRule></conditionalFormatting>
<extLst><ext uri="{78C0D931-6437-407d-A8EE-F0AAD7539E65}"><x14:conditionalFormattings>
  <x14:conditionalFormatting><x14:cfRule type="dataBar" id="{1}"><x14:dataBar/></x14:cfRule><xm:sqref>G1:G5</xm:sqref></x14:conditionalFormatting>
</x14:conditionalFormattings></ext></extLst>
</worksheet>"#;

fn cells(entries: &[(u32, u32, Val)]) -> HashMap<(u32, u32), Val> {
    entries
        .iter()
        .map(|(r, c, v)| ((*r, *c), v.clone()))
        .collect()
}

fn lookup(m: &HashMap<(u32, u32), Val>) -> impl Fn(u32, u32) -> Val + '_ {
    move |r, c| m.get(&(r, c)).cloned().unwrap_or(Val::Empty)
}

#[test]
fn parses_blocks_and_marks_support() {
    let f = parse_conditional_formats(SHEET.as_bytes());
    assert_eq!(f.len(), 7);
    assert_eq!(
        f[0].ranges,
        vec![CellRange {
            first_row: 1,
            first_col: 1,
            last_row: 10,
            last_col: 1
        }]
    );
    assert_eq!(f[1].ranges.len(), 2);
    assert_eq!(f[1].anchor(), (2, 2));
    let support: Vec<Vec<bool>> = f
        .iter()
        .map(|b| b.rules.iter().map(|r| r.supported).collect())
        .collect();
    assert_eq!(
        support,
        vec![
            vec![true, true],
            vec![true],
            vec![true],
            vec![false, true],
            vec![true, true, true],
            vec![false, false],
            vec![false]
        ]
    );
    match &f[2].rules[0].kind {
        CfKind::ColorScale { scale } => {
            assert_eq!(scale.cfvos.len(), 2);
            assert_eq!(scale.colors[1].rgb, Some(crate::color::Rgba(0x63BE_7BFF)));
        }
        k => panic!("{k:?}"),
    }
    assert_eq!(f[6].sqref, "G1:G5");
    assert!(matches!(f[6].rules[0].kind, CfKind::DataBar { .. }));
    assert_eq!(
        f[4].rules[2].kind,
        CfKind::Text {
            operator: CfOperator::ContainsText,
            text: "x".into()
        }
    );
    match &f[0].rules[1].kind {
        CfKind::CellIs { operator, formulas } => {
            assert_eq!(*operator, CfOperator::Between);
            assert_eq!(formulas, &vec!["$C$1".to_string(), "50".to_string()]);
        }
        k => panic!("{k:?}"),
    }
    assert!(f[0].rules[1].stop_if_true);
    assert_eq!(f[0].rules[1].dxf_id, Some(1));
}

#[test]
fn cell_is_rules() {
    let f = parse_conditional_formats(SHEET.as_bytes());
    let m = cells(&[
        (1, 3, Val::Num(60.0)),
        (5, 1, Val::Num(150.0)),
        (3, 1, Val::Num(55.0)),
        (6, 1, Val::Text("200".into())),
        (2, 6, Val::Text("yes".into())),
        (2, 8, Val::Num(5.0)),
        (2, 9, Val::Num(10.0)),
        (3, 8, Val::Num(25.0)),
        (3, 9, Val::Num(10.0)),
    ]);
    let l = lookup(&m);
    assert_eq!(matching_dxfs(&f, 5, 1, &l), vec![0]);
    // between 50 and C1 (60), stopIfTrue: the > 100 rule is not reached.
    assert_eq!(matching_dxfs(&f, 3, 1, &l), vec![1]);
    // An empty cell counts as 0.
    assert_eq!(matching_dxfs(&f, 4, 1, &l), Vec::<u32>::new());
    // Text is greater than any number.
    assert_eq!(matching_dxfs(&f, 6, 1, &l), vec![0]);
    // Case-insensitive text equality; the unsupported MOD(ROW()) rule is skipped.
    assert_eq!(matching_dxfs(&f, 2, 6, &l), vec![4]);
    // Relative operand I1 moves with the cell: H2 < I2.
    assert_eq!(matching_dxfs(&f, 2, 8, &l), vec![5]);
    // H3 = 25 is outside -1..I3*2 (20).
    assert_eq!(matching_dxfs(&f, 3, 8, &l), vec![6]);
    // Outside every range.
    assert_eq!(matching_dxfs(&f, 20, 20, &l), Vec::<u32>::new());
}

/// A percentage is one, and a rule with a sign that is not read colours nothing.
#[test]
fn rules_with_signs() {
    let block = |id: u32, kind: &str, formula: &str| {
        format!(
            r#"<conditionalFormatting sqref="A1:A9"><cfRule {kind} dxfId="{id}" priority="{}"><formula>{formula}</formula></cfRule></conditionalFormatting>"#,
            id + 1
        )
    };
    let blocks = [
        block(0, r#"type="expression""#, "$A1&gt;$B1%"),
        block(1, r#"type="cellIs" operator="greaterThan""#, "$B1%"),
        block(2, r#"type="expression""#, "AND($A1&gt;0,$A1={1,5})"),
        block(3, r#"type="expression""#, "$A1!=5"),
        block(4, r#"type="cellIs" operator="lessThan""#, "$B1~2"),
        block(5, r#"type="cellIs" operator="greaterThan""#, "1E-3"),
    ];
    let xml = format!(
        r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData/>{}</worksheet>"#,
        blocks.concat()
    );
    let f = parse_conditional_formats(xml.as_bytes());
    let supported: Vec<bool> = f.iter().map(|b| b.rules[0].supported).collect();
    assert_eq!(supported, [true, true, false, false, false, true]);
    // 1 is over 50 %, 0.25 is not.
    let m = cells(&[
        (1, 1, Val::Num(1.0)),
        (1, 2, Val::Num(50.0)),
        (2, 1, Val::Num(0.25)),
        (2, 2, Val::Num(50.0)),
    ]);
    let l = lookup(&m);
    assert_eq!(matching_dxfs(&f, 1, 1, &l), vec![0, 1, 5]);
    assert_eq!(matching_dxfs(&f, 2, 1, &l), vec![5]);
}

#[test]
fn expression_rules() {
    let f = parse_conditional_formats(SHEET.as_bytes());
    let m = cells(&[
        (3, 2, Val::Num(5.0)),
        (3, 3, Val::Text("done".into())),
        (4, 2, Val::Num(5.0)),
        (4, 3, Val::Text("Open".into())),
        (1, 10, Val::Num(1.0)),
    ]);
    let l = lookup(&m);
    assert_eq!(matching_dxfs(&f, 3, 2, &l), vec![2]);
    // Second range of the block: $B/$C are absolute columns, rows move from anchor B2.
    assert_eq!(matching_dxfs(&f, 3, 4, &l), vec![2]);
    assert_eq!(matching_dxfs(&f, 4, 2, &l), Vec::<u32>::new());
    // A bare reference that is not a comparison is unsupported; so is a cross-sheet one.
    assert_eq!(matching_dxfs(&f, 1, 10, &l), Vec::<u32>::new());
    let rule = &f[1].rules[0];
    assert_eq!(rule.evaluate(f[1].anchor(), 3, 2, &l), Some(true));
    // A colour scale is no yes-or-no rule.
    assert_eq!(f[2].rules[0].evaluate((1, 5), 1, 5, &l), None);
}

#[test]
fn self_closing_and_prefixed_blocks() {
    let xml = br#"<x:worksheet xmlns:x="m"><x:conditionalFormatting sqref="A1"/><x:conditionalFormatting sqref="B1:C2"><x:cfRule type="cellIs" operator="equal" priority="1" dxfId="0"><x:formula>1</x:formula></x:cfRule></x:conditionalFormatting></x:worksheet>"#;
    let f = parse_conditional_formats(xml);
    assert_eq!(f.len(), 2);
    assert!(f[0].rules.is_empty());
    let l = |_: u32, _: u32| Val::Num(1.0);
    // A prefixed main-namespace block is still a main rule.
    assert!(f[1].rules[0].supported);
    assert_eq!(matching_dxfs(&f, 2, 3, &l), vec![0]);
}

#[test]
fn a_small_number_is_not_equal_to_nothing() {
    use std::cmp::Ordering::{Equal, Greater};
    let order = |a, b| super::compare(&Val::Num(a), &Val::Num(b));
    assert_eq!(order(1e-13, 0.0), Greater);
    assert_eq!(order(0.1 + 0.2, 0.3), Equal);
}

#[test]
fn dates_of_a_workbook_that_counts_from_1904() {
    struct Cells(bool, f64);
    impl CellLookup for Cells {
        fn value(&self, _: u32, col: u32) -> Val {
            match col {
                1 => Val::Num(self.1),
                _ => Val::Text("1952-10-11".into()),
            }
        }
        fn date1904(&self) -> bool {
            self.0
        }
    }
    let xml = br#"<worksheet><conditionalFormatting sqref="A1"><cfRule type="expression" dxfId="0" priority="1"><formula>A1=VALUE(B1)</formula></cfRule></conditionalFormatting><conditionalFormatting sqref="A1"><cfRule type="timePeriod" dxfId="1" priority="2" timePeriod="today"><formula>FLOOR(A1,1)=TODAY()</formula></cfRule></conditionalFormatting></worksheet>"#;
    let formats = parse_conditional_formats(xml);
    let shown = |date1904, n| matching_dxfs(&formats, 1, 1, &Cells(date1904, n));
    assert_eq!(shown(true, 17816.0), [0]);
    assert!(shown(false, 17816.0).is_empty());
    assert_eq!(shown(false, 17816.0 + 1462.0), [0]);
    let first = NaiveDate::from_ymd_opt(1904, 1, 1).unwrap();
    let today = (chrono::Local::now().date_naive() - first).num_days() as f64;
    assert_eq!(shown(true, today), [1]);
    assert!(shown(false, today).is_empty());
}
