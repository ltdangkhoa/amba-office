//! Display values of formulas without a cached value: a synthetic reconciliation
//! workbook written the way openpyxl writes formulas (`<f>…</f><v/>`, `fullCalcOnLoad`).

use super::tests::raw_book;
use super::*;
use crate::xlsx::tile_codec::{decode_tile, encode_tile};

/// Invoices: code in D (`HD-<MM/yyyy>-nn`), amount in H, tax in J. The last one is outside
/// the months reconciled.
const INVOICES: &[(&str, f64, f64)] = &[
    ("HD-01/2023-01", 1000.0, 100.0),
    ("HD-01/2023-02", 2500.0, 250.0),
    ("HD-02/2023-01", 4000.0, 400.0),
    ("HD-03/2023-01", 700.0, 70.0),
    ("HD-03/2023-02", 300.0, 30.0),
    ("HD-12/2022-09", 9999.0, 999.0),
];
/// VAT returns: month in A, revenue in E, tax in F.
const RETURNS: &[(&str, f64, f64)] = &[
    ("01/2023", 3400.0, 340.0),
    ("02/2023", 4000.0, 400.0),
    ("03/2023", 1000.0, 100.0),
];

fn s(r: &str, t: &str) -> String {
    format!(r#"<c r="{r}" t="inlineStr"><is><t>{t}</t></is></c>"#)
}
fn n(r: &str, v: f64) -> String {
    format!(r#"<c r="{r}"><v>{v}</v></c>"#)
}
/// A formula as openpyxl writes it: no cached value, an empty `<v/>`.
fn f(r: &str, f: &str) -> String {
    format!(r#"<c r="{r}"><f>{f}</f><v/></c>"#)
}

fn book() -> Vec<u8> {
    let mut inv = String::from("<sheetData>");
    for (i, (code, amount, tax)) in INVOICES.iter().enumerate() {
        let r = i + 2;
        inv += &format!(
            r#"<row r="{r}">{}{}{}</row>"#,
            s(&format!("D{r}"), code),
            n(&format!("H{r}"), *amount),
            n(&format!("J{r}"), *tax)
        );
    }
    inv += "</sheetData>";
    let mut ret = String::from("<sheetData>");
    for (i, (m, e, t)) in RETURNS.iter().enumerate() {
        let r = i + 2;
        ret += &format!(
            r#"<row r="{r}">{}{}{}</row>"#,
            s(&format!("A{r}"), m),
            n(&format!("E{r}"), *e),
            n(&format!("F{r}"), *t)
        );
    }
    ret += &format!(r#"<row r="5">{}</row></sheetData>"#, f("E5", "SUM(E2:E4)"));
    let mut rec = String::from("<sheetData>");
    for r in 2..=4 {
        let sp = |col: &str| {
            format!("SUMPRODUCT((MID('05_HoaDonRa'!$D$2:$D$61,4,7)=$A{r})*'05_HoaDonRa'!${col}$2:${col}$61)")
        };
        let im = |col: &str| {
            format!("INDEX('04_GTGT'!${col}$2:${col}$13,MATCH($A{r},'04_GTGT'!$A$2:$A$13,0))")
        };
        rec += &format!(
            r#"<row r="{r}">{}{}{}{}{}{}{}</row>"#,
            s(&format!("A{r}"), RETURNS[r - 2].0),
            f(&format!("B{r}"), &sp("H")),
            f(&format!("C{r}"), &im("E")),
            f(&format!("D{r}"), &format!("B{r}-C{r}")),
            f(&format!("E{r}"), &sp("J")),
            f(&format!("F{r}"), &im("F")),
            f(&format!("G{r}"), &format!("E{r}-F{r}")),
        );
    }
    rec += &format!(
        r#"<row r="5">{}{}</row><row r="6">{}</row><row r="7">{}{}</row></sheetData>"#,
        f("B5", "SUM(B2:B4)"),
        f("C5", "'04_GTGT'!E5"),
        f(
            "B6",
            "GEOMEAN($A2,'04_GTGT'!$A$2:$A$13,'04_GTGT'!$E$2:$E$13)"
        ),
        s("A7", "04/2023"),
        f(
            "C7",
            "INDEX('04_GTGT'!$E$2:$E$13,MATCH($A7,'04_GTGT'!$A$2:$A$13,0))"
        ),
    );
    raw_book(
        &["05_HoaDonRa", "04_GTGT", "X_DoiChieu"],
        &[&inv, &ret, &rec],
        |x| {
            x.replace(
                "</workbook>",
                r#"<calcPr calcId="124519" fullCalcOnLoad="1"/></workbook>"#,
            )
        },
    )
}

fn num(s: &ViewSheet, a1: &str) -> Option<f64> {
    let r = CellRange::parse(a1).unwrap();
    match s.cell(r.first_row, r.first_col)?.value {
        CellValue::Number(n) => Some(n),
        _ => None,
    }
}

/// Hand-computed: invoices of the month (MID of the code is `MM/yyyy`) against the return.
fn expected(month: &str) -> [f64; 6] {
    let mine: Vec<_> = INVOICES.iter().filter(|i| &i.0[3..10] == month).collect();
    let b: f64 = mine.iter().map(|i| i.1).sum();
    let e: f64 = mine.iter().map(|i| i.2).sum();
    let ret = RETURNS.iter().find(|r| r.0 == month).unwrap();
    [b, ret.1, b - ret.1, e, ret.2, e - ret.2]
}

#[test]
fn uncached_formulas_show_values_computed_by_amba() {
    let bytes = book();
    let wb = ViewWorkbook::from_bytes(bytes.clone()).unwrap();
    let rec = wb.sheet("X_DoiChieu").unwrap();
    assert_eq!(rec.uncached_formula_count(), 3 * 6 + 4);
    for (r, (month, ..)) in RETURNS.iter().enumerate() {
        let want = expected(month);
        for (i, col) in ["B", "C", "D", "E", "F", "G"].iter().enumerate() {
            let at = format!("{col}{}", r + 2);
            assert_eq!(num(&rec, &at), Some(want[i]), "{at}");
            let k = rec.computed_cell(r as u32 + 1, i as u32 + 1).unwrap();
            assert_eq!(k.note, None, "{at} is marked as computed");
        }
    }
    assert_eq!(
        expected("01/2023"),
        [3500.0, 3400.0, 100.0, 350.0, 340.0, 10.0]
    );
    assert_eq!(num(&rec, "B5"), Some(8500.0), "a total over computed cells");
    assert_eq!(
        num(&rec, "C5"),
        Some(8400.0),
        "a computed cell of another sheet"
    );

    // An unknown function: the marker and the reason, never a blank.
    let b6 = rec.cell(5, 1).unwrap();
    assert_eq!(b6.value, CellValue::Error(NOT_COMPUTED));
    let why = rec.computed_cell(5, 1).unwrap().note.clone().unwrap();
    assert!(why.contains("GEOMEAN"), "{why}");
    // A lookup that finds nothing is Excel's #N/A, as Excel shows it.
    assert_eq!(rec.cell(6, 2).unwrap().value, CellValue::Error("#N/A"));

    // The other sheets of the evaluation got their values too; stored values are untouched.
    let ret = wb.sheet("04_GTGT").unwrap();
    assert!(
        ret.computed.get().is_some(),
        "computed in the same evaluation"
    );
    assert_eq!(num(&ret, "E5"), Some(8400.0));
    assert_eq!(num(&ret, "E2"), Some(3400.0));
    assert!(
        ret.computed_cell(1, 4).is_none(),
        "a stored value is not marked"
    );
    assert_eq!(wb.sheet("05_HoaDonRa").unwrap().uncached_formula_count(), 0);
    assert_eq!(
        rec.value_range().unwrap().to_a1(),
        "A2:G7",
        "formula cells count as values"
    );
}

#[test]
fn tiles_carry_the_computed_cells() {
    let wb = ViewWorkbook::from_bytes(book()).unwrap();
    let rec = wb.sheet("X_DoiChieu").unwrap();
    let table = wb.style_table(crate::numfmt::Locale::default()).unwrap();
    let tile = decode_tile(&encode_tile(&rec, &table, 2, 0..10, 0..8)).unwrap();
    assert_eq!(tile.computed.len(), 22);
    let b2 = tile.computed.iter().find(|c| (c.0, c.1) == (1, 1)).unwrap();
    assert_eq!(b2.2, "");
    let b6 = tile.computed.iter().find(|c| (c.0, c.1) == (5, 1)).unwrap();
    assert!(b6.2.contains("GEOMEAN"), "{}", b6.2);
    let cell = tile
        .cells
        .iter()
        .find(|c| (c.row, c.col) == (1, 1))
        .unwrap();
    assert_eq!(cell.text.as_deref(), Some("3500"));
    // A sheet without computed cells writes no section 7.
    let inv = wb.sheet("05_HoaDonRa").unwrap();
    assert!(decode_tile(&encode_tile(&inv, &table, 0, 0..10, 0..10))
        .unwrap()
        .computed
        .is_empty());
}

#[test]
fn cached_values_are_shown_as_stored() {
    // A cached value is never recomputed, even under fullCalcOnLoad.
    let body = r#"<sheetData><row r="1"><c r="A1"><v>2</v></c><c r="B1"><f>A1*10</f><v>7</v></c></row></sheetData>"#;
    let bytes = raw_book(&["S"], &[body], |x| {
        x.replace("</workbook>", r#"<calcPr fullCalcOnLoad="1"/></workbook>"#)
    });
    let wb = ViewWorkbook::from_bytes(bytes).unwrap();
    let sh = wb.sheet("S").unwrap();
    assert_eq!(sh.uncached_formula_count(), 0);
    assert_eq!(num(&sh, "B1"), Some(7.0));
    assert!(sh.computed.get().is_none(), "nothing evaluated");
}

#[test]
fn tiles_carry_the_cells_that_may_be_out_of_date() {
    let body = r#"<sheetData><row r="1"><c r="A1"><v>2</v></c><c r="B1"><f>A1*10</f><v>7</v></c><c r="C1"><f>A1</f><v>2</v></c></row></sheetData>"#;
    let wb = ViewWorkbook::from_bytes(raw_book(&["S"], &[body], |x| x)).unwrap();
    let sh = wb.sheet("S").unwrap();
    let table = wb.style_table(crate::numfmt::Locale::default()).unwrap();
    let plain = decode_tile(&encode_tile(&sh, &table, 0, 0..4, 0..4)).unwrap();
    assert!(plain.outdated.is_empty() && !sh.is_outdated(0, 1));
    // A1 as a cell that a marked array formula fills: it has no formula of its own.
    let outdated = [(0, 0), (0, 1)].into_iter().collect();
    // As a later look would: one of an older view is refused.
    assert!(sh.marks.set(u64::MAX, outdated, false));
    assert!(sh.is_outdated(0, 1) && !sh.is_outdated(0, 2));
    let mut tile = decode_tile(&encode_tile(&sh, &table, 0, 0..4, 0..4)).unwrap();
    assert_eq!(tile.outdated, [(0, 0), (0, 1)]);
    // The mark is the only difference: the saved value stays.
    tile.outdated.clear();
    assert_eq!(tile, plain);
}

/// Stored for one value, `=$A$1:$A$3*2` in row 2 is `A2*2`, and a total over such a range is not
/// certain. The array formula beside them takes the whole range.
#[test]
fn a_plain_formula_without_a_value_is_computed_for_its_own_row() {
    let body = concat!(
        r#"<sheetData><row r="1"><c r="A1"><v>1</v></c><c r="E1"><f t="array" ref="E1">SUM($A$1:$A$3*2)</f><v/></c></row>"#,
        r#"<row r="2"><c r="A2"><v>2</v></c><c r="B2"><f>$A$1:$A$3*2</f><v/></c><c r="C2"><f>SUM($A$1:$A$3*2)</f><v/></c><c r="D2"><f>SUM($A$1:$A$3)</f><v/></c></row>"#,
        r#"<row r="3"><c r="A3"><v>3</v></c><c r="B3"><f>$A$1:$A$3*2</f></c></row></sheetData>"#,
    );
    let wb = ViewWorkbook::from_bytes(raw_book(&["S"], &[body], |x| x)).unwrap();
    let sh = wb.sheet("S").unwrap();
    let got = ["E1", "B2", "B3", "D2"].map(|at| num(&sh, at));
    assert_eq!(got, [12.0, 4.0, 6.0, 6.0].map(Some));
    assert_eq!(sh.cell(1, 2).unwrap().value, CellValue::Error(NOT_COMPUTED));
}
