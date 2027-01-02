//! Whole-package recalculation (for the cache fill of scripted edits): an
//! openpyxl-shaped reconciliation workbook (`<f>…</f><v/>`) gets every value the evaluator
//! can compute; only the sheets that gained a value change; every formula left without one
//! is reported with its reason.
//!
//! Before the evaluator fixes (per-cell `MID` over a range inside `SUMPRODUCT`,
//! `INDEX`/`MATCH`), all 18 month cells of `Rec` came back unresolved.

use crate::verifier::package::Package;

use super::{recalc_package, UnresolvedCell};
use crate::xlsx::test_support::part_text;

/// `Inv` (codes `HD-MM/yyyy-nn` in A, amounts in B, tax in C), `Ret` (month, revenue, tax in
/// A–C) and `Rec`, whose formulas have an empty `<v/>` as openpyxl writes them.
fn book(extra: &str) -> Vec<u8> {
    let mut wb = rust_xlsxwriter::Workbook::new();
    let inv = wb.add_worksheet().set_name("Inv").unwrap();
    for (i, (code, a, t)) in [
        ("HD-01/2023-01", 100.0, 10.0),
        ("HD-01/2023-02", 250.0, 25.0),
        ("HD-02/2023-01", 400.0, 40.0),
    ]
    .iter()
    .enumerate()
    {
        inv.write_string(i as u32, 0, *code).unwrap();
        inv.write_number(i as u32, 1, *a).unwrap();
        inv.write_number(i as u32, 2, *t).unwrap();
    }
    let ret = wb.add_worksheet().set_name("Ret").unwrap();
    for (i, (m, e, f)) in [
        ("01/2023", 340.0, 34.0),
        ("02/2023", 400.0, 40.0),
        ("03/2023", 0.0, 0.0),
    ]
    .iter()
    .enumerate()
    {
        ret.write_string(i as u32, 0, *m).unwrap();
        ret.write_number(i as u32, 1, *e).unwrap();
        ret.write_number(i as u32, 2, *f).unwrap();
    }
    wb.add_worksheet().set_name("Rec").unwrap();
    let mut p = Package::open(wb.save_to_buffer().unwrap()).unwrap();
    let mut rows = String::new();
    for (i, m) in ["01/2023", "02/2023", "03/2023"].iter().enumerate() {
        let r = i + 1;
        let sp =
            |c: &str| format!("SUMPRODUCT((MID('Inv'!$A$1:$A$60,4,7)=$A{r})*'Inv'!${c}$1:${c}$60)");
        let im = |c: &str| format!("INDEX('Ret'!${c}$1:${c}$12,MATCH($A{r},'Ret'!$A$1:$A$12,0))");
        let cells = [
            sp("B"),
            im("B"),
            format!("B{r}-C{r}"),
            sp("C"),
            im("C"),
            format!("E{r}-F{r}"),
        ];
        rows += &format!(r#"<row r="{r}"><c r="A{r}" t="inlineStr"><is><t>{m}</t></is></c>"#);
        for (j, f) in cells.iter().enumerate() {
            rows += &format!(
                r#"<c r="{}{r}"><f>{f}</f><v/></c>"#,
                (b'B' + j as u8) as char
            );
        }
        rows += "</row>";
    }
    rows += extra;
    p.write(
        "xl/worksheets/sheet3.xml",
        format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData>{rows}</sheetData></worksheet>"#).into_bytes(),
    );
    p.save().unwrap()
}

fn untouched(before: &[u8], after: &[u8], part: &str) -> bool {
    part_text(before, part) == part_text(after, part)
}

#[test]
fn an_openpyxl_reconciliation_is_filled_and_only_its_sheet_changes() {
    let input = book("");
    let (out, stats) = recalc_package(input.clone()).unwrap();
    assert_eq!(stats.updated, 18, "{stats:?}");
    assert_eq!(stats.unresolved_total, 0, "{stats:?}");
    assert!(stats.unresolved_cells.is_empty());
    assert_eq!(stats.changed_sheets, vec!["Rec".to_string()]);
    let rec = part_text(&out, "xl/worksheets/sheet3.xml");
    assert!(!rec.contains("<v/>"), "{rec}");
    // 01/2023: invoices 100 + 250 against 340 declared; 02/2023 equal; 03/2023 none.
    for (cell, v) in [
        ("B1", "350"),
        ("C1", "340"),
        ("D1", "10"),
        ("E1", "35"),
        ("F1", "34"),
        ("G1", "1"),
        ("D2", "0"),
        ("B3", "0"),
    ] {
        assert!(rec.contains(&format!(r#"<c r="{cell}"><f>"#)), "{cell}");
        let at = rec.find(&format!(r#"<c r="{cell}">"#)).unwrap();
        let cached = &rec[at..at + rec[at..].find("</c>").unwrap()];
        assert!(cached.ends_with(&format!("<v>{v}</v>")), "{cell}: {cached}");
    }
    assert!(untouched(&input, &out, "xl/worksheets/sheet1.xml"));
    assert!(untouched(&input, &out, "xl/worksheets/sheet2.xml"));
}

#[test]
fn every_formula_left_without_a_value_is_reported_with_why() {
    let extra = concat!(
        r#"<row r="5"><c r="A5" t="inlineStr"><is><t>04/2023</t></is></c>"#,
        r#"<c r="B5"><f>FTEST(A1,'Ret'!A1:A3,'Ret'!B1:B3)</f><v/></c>"#,
        r#"<c r="C5"><f>INDEX('Ret'!$B$1:$B$12,MATCH($A5,'Ret'!$A$1:$A$12,0))</f><v/></c>"#,
        r#"<c r="D5"><f>E5+1</f><v/></c><c r="E5"><f>D5+1</f><v/></c></row>"#,
    );
    let (_, stats) = recalc_package(book(extra)).unwrap();
    assert_eq!(stats.updated, 18);
    assert_eq!(stats.unresolved_total, 4, "{stats:?}");
    let why = |cell: &str| {
        stats
            .unresolved_cells
            .iter()
            .find(|u| u.cell == cell)
            .map(|u: &UnresolvedCell| u.reason.clone())
            .unwrap_or_else(|| panic!("{cell} not reported: {:?}", stats.unresolved_cells))
    };
    assert_eq!(why("Rec!B5"), "unsupported function FTEST");
    assert_eq!(why("Rec!C5"), "#N/A: MATCH: no match");
    assert!(
        why("Rec!D5").contains("circular reference"),
        "{}",
        why("Rec!D5")
    );
    assert_eq!(stats.unsupported, vec!["FTEST".to_string()]);
    assert_eq!(stats.unresolved.len(), 4);
}

#[test]
fn a_package_with_nothing_to_fill_is_left_as_is() {
    let mut wb = rust_xlsxwriter::Workbook::new();
    let ws = wb.add_worksheet();
    ws.write_number(0, 0, 2.0).unwrap();
    ws.write_formula(0, 1, rust_xlsxwriter::Formula::new("=A1*3").set_result("6"))
        .unwrap();
    let input = wb.save_to_buffer().unwrap();
    let (out, stats) = recalc_package(input.clone()).unwrap();
    assert_eq!(stats.updated, 0, "{stats:?}");
    assert!(stats.changed_sheets.is_empty());
    assert!(untouched(&input, &out, "xl/worksheets/sheet1.xml"));
    assert!(untouched(&input, &out, "xl/workbook.xml"));
}

#[test]
fn the_unresolved_list_is_capped() {
    let mut extra = String::new();
    for r in 10..(10 + super::MAX_UNRESOLVED_CELLS + 50) {
        extra += &format!(r#"<row r="{r}"><c r="B{r}"><f>FTEST(1,A1:A2,A1:A2)</f><v/></c></row>"#);
    }
    let (_, stats) = recalc_package(book(&extra)).unwrap();
    assert_eq!(stats.unresolved_total, super::MAX_UNRESOLVED_CELLS + 50);
    assert_eq!(stats.unresolved_cells.len(), super::MAX_UNRESOLVED_CELLS);
}

/// A subtotal of another sheet leaves out the subtotals there too, and the rows that are hidden.
#[test]
fn a_subtotal_of_another_sheet() {
    let mut wb = rust_xlsxwriter::Workbook::new();
    let data = wb.add_worksheet().set_name("Data").unwrap();
    for (r, n) in [(0, 1.0), (1, 2.0), (3, 4.0)] {
        data.write_number(r, 0, n).unwrap();
    }
    data.write_formula(2, 0, "=SUBTOTAL(9,A1:A2)").unwrap();
    data.set_row_hidden(3).unwrap();
    let sums = wb.add_worksheet().set_name("Sums").unwrap();
    for (r, f) in [
        "=SUBTOTAL(9,Data!A1:A4)",
        "=SUBTOTAL(109,Data!A1:A4)",
        "=AGGREGATE(9,0,Data!A1:A4)",
        "=AGGREGATE(9,4,Data!A1:A4)",
        "=AGGREGATE(9,5,Data!A1:A4)",
        "=AGGREGATE(14,4,Data!A1:A4,2)",
        "=AGGREGATE(15,6,Data!A1:A4/(Data!A1:A4>1),1)",
    ]
    .iter()
    .enumerate()
    {
        sums.write_formula(r as u32, 0, *f).unwrap();
    }
    let mut p = Package::open(wb.save_to_buffer().unwrap()).unwrap();
    for n in [1, 2] {
        let at = format!("xl/worksheets/sheet{n}.xml");
        let xml = String::from_utf8(p.read(&at).unwrap()).unwrap();
        p.write(&at, xml.replace("<v>0</v>", "<v/>").into_bytes());
    }
    let (out, _) = recalc_package(p.save().unwrap()).unwrap();
    let xml = part_text(&out, "xl/worksheets/sheet2.xml");
    let shown: Vec<&str> = xml
        .split("<c ")
        .skip(1)
        .map(|c| match c.split_once("<v>") {
            Some((_, v)) => v.split("</v>").next().unwrap(),
            None => "-",
        })
        .collect();
    assert_eq!(shown, ["7", "3", "7", "10", "6", "3", "2"], "{xml}");
}
