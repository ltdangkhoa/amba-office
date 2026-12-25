//! The whole-source check of a list rule: values past the dropdown's cap, Excel's case-blind
//! match, inline lists, names, cells without a rule, and a long source answered from its set.

use std::time::Instant;

use super::super::tests::raw_book;
use super::*;

fn dv(attrs: &str, sqref: &str, formula: &str) -> String {
    format!(
        r#"<dataValidations count="1"><dataValidation type="list" {attrs} sqref="{sqref}"><formula1>{formula}</formula1></dataValidation></dataValidations>"#
    )
}

fn txt(r: &str, t: &str) -> String {
    format!(r#"<c r="{r}" t="inlineStr"><is><t>{t}</t></is></c>"#)
}

fn column(rows: u32, value: impl Fn(u32) -> String) -> String {
    (1..=rows)
        .map(|r| format!(r#"<row r="{r}">{}</row>"#, txt(&format!("A{r}"), &value(r))))
        .collect()
}

fn book(names: &[&str], bodies: &[String], defined: &str) -> ViewWorkbook {
    let b: Vec<&str> = bodies.iter().map(String::as_str).collect();
    let defined = defined.to_string();
    let bytes = raw_book(names, &b, move |wb| {
        if defined.is_empty() {
            wb
        } else {
            wb.replace(
                "</workbook>",
                &format!("<definedNames>{defined}</definedNames></workbook>"),
            )
        }
    });
    ViewWorkbook::from_bytes(bytes).unwrap()
}

#[test]
fn values_past_the_dropdown_cap_are_in_the_list() {
    let body = format!(
        "<sheetData>{}</sheetData>{}",
        column(10_200, |r| format!("Mã {r}")),
        dv("", "C1:C9", "$A$1:$A$10200")
    );
    let wb = book(&["S"], &[body], "");
    let v = wb.validation_list("S", 0, 2).unwrap().unwrap();
    assert!(v.truncated && v.items.len() == MAX_LIST_ITEMS);
    assert!(!v.items.contains(&"Mã 10100".to_string()));
    let has = |v: &str| wb.validation_list_contains("S", 4, 2, v).unwrap();
    assert_eq!(has("Mã 10100"), Some(true), "past the cap");
    assert_eq!(has("  mã 10200 "), Some(true), "trimmed, any case");
    assert_eq!(has("MÃ 5"), Some(true));
    assert_eq!(has("Mã 10201"), Some(false));
    assert_eq!(has(""), Some(false), "blank is the caller's rule");
    assert_eq!(
        wb.validation_list_contains("S", 0, 0, "Mã 1").unwrap(),
        None
    );
    assert_eq!(
        wb.validation_list_contains("S", 9, 2, "Mã 1").unwrap(),
        None
    );
    assert!(wb.validation_list_contains("Nope", 0, 2, "Mã 1").is_err());
}

#[test]
fn inline_lists_names_and_other_sheets() {
    let first = format!(
        "<sheetData/>{}",
        r#"<dataValidations count="3"><dataValidation type="list" sqref="A1"><formula1>&quot;Đỏ,Xanh, Vàng&quot;</formula1></dataValidation><dataValidation type="list" sqref="B1"><formula1>Mau</formula1></dataValidation><dataValidation type="list" sqref="C1"><formula1>OFFSET($A$1,0,0,3)</formula1></dataValidation></dataValidations>"#
    );
    let second = format!("<sheetData>{}</sheetData>", column(3, |r| format!("T{r}")));
    let wb = book(
        &["Nhập", "Danh mục"],
        &[first, second],
        r#"<definedName name="Mau">'Danh mục'!$A$1:$A$3</definedName>"#,
    );
    let has = |c: u32, v: &str| wb.validation_list_contains("Nhập", 0, c, v).unwrap();
    assert_eq!(has(0, "vàng"), Some(true));
    assert_eq!(has(0, "XANH"), Some(true));
    assert_eq!(has(0, "Tím"), Some(false));
    assert_eq!(has(1, "t3"), Some(true), "a defined name on another sheet");
    assert_eq!(has(1, "T4"), Some(false));
    assert_eq!(has(2, "T1"), None, "a function source offers no list");
}

#[test]
fn hidden_arrow_rules_are_still_checked() {
    // Excel validates a typed value even when the rule hides the in-cell arrow.
    let body = format!(
        "<sheetData/>{}",
        dv(r#"showDropDown="1""#, "A1", "&quot;x,y&quot;")
    );
    let wb = book(&["S"], &[body], "");
    assert_eq!(
        wb.validation_list_contains("S", 0, 0, "X").unwrap(),
        Some(true)
    );
    assert_eq!(
        wb.validation_list_contains("S", 0, 0, "z").unwrap(),
        Some(false)
    );
}

/// A 100 000-number source: reading the dropdown builds the set, so the first check is a lookup.
#[test]
fn a_long_number_source_is_read_with_the_dropdown() {
    const ROWS: u32 = 100_000;
    let rows: String = (1..=ROWS)
        .map(|r| {
            format!(
                r#"<row r="{r}"><c r="A{r}"><v>{}</v></c></row>"#,
                f64::from(r) / 4.0
            )
        })
        .collect();
    let body = format!(
        "<sheetData>{rows}</sheetData>{}",
        dv("", "C1", &format!("$A$1:$A${ROWS}"))
    );
    let wb = book(&["S"], &[body], "");
    wb.sheet_at(0).unwrap();
    let t = Instant::now();
    let v = wb.validation_list("S", 0, 2).unwrap().unwrap();
    let read = t.elapsed();
    assert!(v.truncated);
    let t = Instant::now();
    assert_eq!(
        wb.validation_list_contains("S", 0, 2, "24999.75").unwrap(),
        Some(true)
    );
    assert_eq!(
        wb.validation_list_contains("S", 0, 2, "24999.8").unwrap(),
        Some(false)
    );
    let check = t.elapsed() / 2;
    eprintln!(
        "number list over {ROWS} values: dropdown read + set {read:?}, then {check:?} per check"
    );
    assert!(
        check.as_millis() < 50,
        "a check after the dropdown read took {check:?}"
    );
}

/// A 100 000-value source: the first check reads it into a set; later checks are lookups.
#[test]
fn a_long_source_answers_from_its_set() {
    const ROWS: u32 = 100_000;
    let body = format!(
        "<sheetData>{}</sheetData>{}",
        column(ROWS, |r| format!("SKU-{r:06}")),
        dv("", "C1:C100", &format!("$A$1:$A${ROWS}"))
    );
    let wb = book(&["S"], &[body], "");
    // Parse the sheet first: the timing below is the check's own.
    wb.sheet_at(0).unwrap();
    let t = Instant::now();
    assert_eq!(
        wb.validation_list_contains("S", 0, 2, "sku-099999")
            .unwrap(),
        Some(true)
    );
    let first = t.elapsed();
    let t = Instant::now();
    let mut hits = 0;
    for r in (1..=ROWS).step_by(997) {
        hits += usize::from(
            wb.validation_list_contains("S", 5, 2, &format!("SKU-{r:06}"))
                .unwrap()
                == Some(true),
        );
    }
    assert_eq!(
        wb.validation_list_contains("S", 5, 2, "SKU-100001")
            .unwrap(),
        Some(false)
    );
    let each = t.elapsed() / (ROWS / 997 + 2);
    eprintln!("list check over {ROWS} values: first {first:?} (set built), then {each:?} each");
    assert_eq!(hits, (1..=ROWS).step_by(997).count());
    assert!(each.as_millis() < 50, "a cached check took {each:?}");
}
