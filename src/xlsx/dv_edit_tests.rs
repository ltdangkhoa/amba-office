use serde_json::{json, Value};

use crate::edit::edit_xlsx_bytes;
use crate::gate::verify_xlsx_edit;
use crate::numfmt::Locale;
use crate::verifier::package::Package;
use crate::xlsx::ops::parse_ops;
use crate::xlsx::view::ViewWorkbook;

/// Numbers in A1:B6 of `S`; A1:A6 takes whole numbers up to B1, B1:B6 a list of `T`.
fn book() -> Vec<u8> {
    use rust_xlsxwriter::*;
    let mut wb = Workbook::new();
    let s = wb.add_worksheet().set_name("S").unwrap();
    for r in 0..6u32 {
        s.write(r, 0, r).unwrap();
        s.write(r, 1, r + 10).unwrap();
    }
    let most = DataValidationRule::LessThanOrEqualTo(Formula::new("=B1"));
    let whole = DataValidation::new().allow_whole_number_formula(most);
    s.add_data_validation(0, 0, 5, 0, &whole).unwrap();
    let list = DataValidation::new().allow_list_formula("=T!$A$1:$A$2".into());
    s.add_data_validation(0, 1, 5, 1, &list).unwrap();
    let t = wb.add_worksheet().set_name("T").unwrap();
    t.write(0, 0, "Đỏ").unwrap();
    t.write(1, 0, "Xanh").unwrap();
    wb.define_name("Colours", "=T!$A$1:$A$2").unwrap();
    wb.define_name("Firsts", "=S!$A$1:$A$6").unwrap();
    wb.save_to_buffer().unwrap()
}

fn try_set(book: &[u8], range: &str, rule: Value) -> Result<Vec<u8>, String> {
    let op = json!({ "op": "set_data_validation", "sheet": "S", "range": range, "rule": rule });
    let ops = parse_ops(&json!([op])).map_err(|e| e.to_string())?;
    let e = edit_xlsx_bytes(book, &ops).map_err(|e| e.to_string())?;
    let report = verify_xlsx_edit(book, &e.bytes, &e.scope);
    assert!(report.problems.is_empty(), "{:?}", report.problems);
    Ok(e.bytes)
}

fn set(book: &[u8], range: &str, rule: Value) -> Vec<u8> {
    try_set(book, range, rule).unwrap()
}

/// `range kind formula1 formula2` of the rule of a cell.
fn says(book: &[u8], row: u32, col: u32) -> Option<String> {
    let wb = ViewWorkbook::from_bytes(book.to_vec()).unwrap();
    let r = wb.data_rule("S", row, col).unwrap()?;
    let (k, a, b) = (r.rule.kind.name(), &r.rule.formula1, &r.rule.formula2);
    Some(format!("{} {k} {a} {b}", r.sqref()).trim().to_string())
}

fn allows(book: &[u8], row: u32, col: u32, typed: &str) -> Option<bool> {
    let wb = ViewWorkbook::from_bytes(book.to_vec()).unwrap();
    wb.data_rule_allows("S", row, col, typed, Locale::ViVn)
        .unwrap()
}

#[test]
fn a_rule_takes_the_place_of_those_of_its_cells() {
    let book = book();
    assert_eq!(says(&book, 2, 0).unwrap(), "A1:A6 whole B1");
    let new = set(
        &book,
        "A1:A2",
        json!({ "kind": "date", "operator": "greaterThan", "formula1": "46000" }),
    );
    assert_eq!(says(&new, 0, 0).unwrap(), "A1:A2 date 46000");
    // The rest starts at another cell, and its reference with it.
    assert_eq!(says(&new, 2, 0).unwrap(), "A3:A6 whole B3");
    assert_eq!(says(&new, 2, 1), says(&book, 2, 1));
    let none = set(&new, "A1:XFD1048576", Value::Null);
    assert_eq!(says(&none, 0, 0), None);
    let xml = Package::open(none.clone())
        .unwrap()
        .read_str("xl/worksheets/sheet1.xml")
        .unwrap();
    assert!(!xml.contains("dataValidation"), "{xml}");
    assert!(try_set(&none, "A1", Value::Null).is_err());
}

#[test]
fn every_field_is_read_back() {
    let rule = json!({ "kind": "list", "operator": "between", "formula1": "\"a,b & <c>\"", "formula2": "",
        "allowBlank": false, "dropdown": false, "showInput": true, "promptTitle": "T \"1\"", "prompt": "one\ntwo",
        "showError": true, "errorStyle": "warning", "errorTitle": "E", "error": "no & no" });
    let new = set(&book(), "D1:D3 F2", rule.clone());
    let wb = ViewWorkbook::from_bytes(new).unwrap();
    let got = wb.data_rule("S", 1, 5).unwrap().unwrap();
    assert_eq!(serde_json::to_value(&got.rule).unwrap(), rule);
    assert_eq!(got.sqref(), "D1:D3 F2");
    // A rule with a message alone has no formula.
    let new = set(&book(), "D1", json!({ "prompt": "hi" }));
    assert_eq!(says(&new, 0, 3).unwrap(), "D1 none");
}

#[test]
fn what_a_file_cannot_hold_is_refused() {
    let book = book();
    for rule in [
        json!({ "kind": "whole", "formula1": "1" }),
        json!({ "kind": "custom" }),
        json!({ "kind": "list", "formula1": format!("\"{}\"", "x".repeat(256)) }),
        json!({ "promptTitle": "x".repeat(33) }),
        json!({ "error": "x".repeat(256) }),
        json!({ "kind": "whole", "operator": "containsText", "formula1": "1" }),
    ] {
        assert!(try_set(&book, "D1", rule.clone()).is_err(), "{rule}");
    }
}

#[test]
fn typed_values_are_checked() {
    let b = book();
    // A2 is up to B2, which is 11.
    for (typed, want) in [
        ("11", true),
        ("12", false),
        ("3,5", false),
        ("x", false),
        ("", true),
    ] {
        assert_eq!(allows(&b, 1, 0, typed), Some(want), "{typed}");
    }
    assert_eq!(allows(&b, 1, 0, "=1+1"), None);
    assert_eq!(allows(&b, 1, 1, "xanh"), Some(true));
    assert_eq!(allows(&b, 1, 1, "x"), Some(false));
    assert_eq!(allows(&b, 1, 4, "x"), None);
    let check = |rule: Value, typed: &str| allows(&set(&b, "D1:D9", rule), 1, 3, typed);
    let day = json!({ "kind": "date", "formula1": "46023", "formula2": "46053" });
    assert_eq!(check(day.clone(), "31/01/2026"), Some(true));
    assert_eq!(check(day, "1/2/2026"), Some(false));
    let share = json!({ "kind": "decimal", "operator": "notBetween", "formula1": "0.1", "formula2": "0.3" });
    assert_eq!(check(share.clone(), "0,3"), Some(false));
    assert_eq!(check(share, "0,31"), Some(true));
    let short = json!({ "kind": "textLength", "operator": "lessThanOrEqual", "formula1": "3" });
    assert_eq!(check(short.clone(), "Việ"), Some(true));
    assert_eq!(check(short, "1234"), Some(false));
    // The cell itself has what is typed: D2 above A2, which is 1.
    let own = json!({ "kind": "custom", "formula1": "D1>A1" });
    assert_eq!(check(own.clone(), "2"), Some(true));
    assert_eq!(check(own, "1"), Some(false));
    // What is not calculated here is not decided.
    let far = json!({ "kind": "custom", "formula1": "RAND()>0" });
    assert_eq!(check(far, "2"), None);
    // The bound is in an empty cell.
    let open = json!({ "kind": "whole", "operator": "greaterThan", "formula1": "$H$1" });
    assert_eq!(check(open, "-5"), Some(true));
}

/// The value is tried in its cell for formulas over ranges, other sheets and names as well.
#[test]
fn typed_values_are_checked_with_ranges() {
    let b = book();
    // D2; a rule of D1:D9 is written for D1.
    let check = |formula: &str, typed: &str| {
        let rule = json!({ "kind": "custom", "formula1": formula });
        allows(&set(&b, "D1:D9", rule), 1, 3, typed)
    };
    // A1:A6 is 0 to 5, B1:B6 10 to 15.
    for (formula, typed, want) in [
        ("COUNTIF($A$1:$A$6,D1)=0", "3", Some(false)),
        ("COUNTIF($A$1:$A$6,D1)=0", "6", Some(true)),
        // With itself once.
        ("COUNTIF($A$1:$D$9,D1)=1", "12", Some(false)),
        ("COUNTIF($A$1:$D$9,D1)=1", "99", Some(true)),
        ("SUM($D$1:$D$9)<=100", "100", Some(true)),
        ("SUM($D$1:$D$9)<=100", "101", Some(false)),
        ("ISNUMBER(D1)", "x", Some(false)),
        ("AND(LEN(D1)=3,LEFT(D1)=\"a\")", "abc", Some(true)),
        ("AND(LEN(D1)=3,LEFT(D1)=\"a\")", "abcd", Some(false)),
        ("WEEKDAY(D1,2)<6", "3/1/2026", Some(false)),
        ("WEEKDAY(D1,2)<6", "5/1/2026", Some(true)),
        ("COUNTIF(T!$A$1:$A$9,D1)>0", "xanh", Some(true)),
        ("COUNTIF(T!$A$1:$A$9,D1)>0", "tím", Some(false)),
        ("COUNTIF(Colours,D1)>0", "Đỏ", Some(true)),
        ("COUNTIF(Colours,D1)>0", "tím", Some(false)),
        ("COUNTIF(Firsts,D1)=0", "3", Some(false)),
        ("COUNTIF(Nowhere!$A$1:$A$9,D1)>0", "x", None),
        ("COUNTIF(Nothing,D1)>0", "x", None),
    ] {
        assert_eq!(check(formula, typed), want, "{formula} with {typed}");
    }
    let most =
        json!({ "kind": "whole", "operator": "lessThanOrEqual", "formula1": "MAX($B$1:$B$6)" });
    let b = set(&b, "D1:D9", most);
    assert_eq!(allows(&b, 1, 3, "15"), Some(true));
    assert_eq!(allows(&b, 1, 3, "16"), Some(false));
}
