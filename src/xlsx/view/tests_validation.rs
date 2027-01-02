//! List validation: inline lists, ranges on this and another sheet, defined names, error
//! styles and cells without a rule.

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

fn values_sheet() -> String {
    format!(
        r#"<sheetData><row r="1">{}</row><row r="2">{}{}</row><row r="3">{}</row><row r="5">{}</row></sheetData>"#,
        txt("H1", "Đỏ"),
        txt("H2", "Xanh"),
        r#"<c r="I2"><v>7</v></c>"#,
        txt("H3", "Vàng"),
        txt("H5", "Tím")
    )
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

fn items(v: Option<ValidationList>) -> Vec<String> {
    v.expect("a list").items
}

#[test]
fn inline_list_with_quotes_and_defaults() {
    let wb = book(
        &["S"],
        &[format!(
            "<sheetData/>{}",
            dv(
                r#"allowBlank="1" showErrorMessage="1""#,
                "B2:B4 D2",
                r#"&quot;A, B ,&quot;&quot;C&quot;&quot;&quot;"#
            )
        )],
        "",
    );
    let v = wb.validation_list("S", 2, 1).unwrap().unwrap();
    assert_eq!(v.items, ["A", "B", "\"C\""]);
    assert!(v.allow_blank && v.show_error_message && !v.truncated);
    assert_eq!(v.error_style, ErrorStyle::Stop);
    assert_eq!(
        items(wb.validation_list("S", 1, 3).unwrap()),
        ["A", "B", "\"C\""]
    );
}

#[test]
fn range_on_the_same_sheet_skips_empties() {
    let body = format!("{}{}", values_sheet(), dv("", "A1", "$H$1:$I$5"));
    let wb = book(&["S"], &[body], "");
    assert_eq!(
        items(wb.validation_list("S", 0, 0).unwrap()),
        ["Đỏ", "Xanh", "7", "Vàng", "Tím"]
    );
}

#[test]
fn range_on_another_sheet() {
    let first = format!(
        "<sheetData/>{}",
        dv(
            r#"errorStyle="warning" error="Chọn trong danh sách" errorTitle="Lỗi""#,
            "A1",
            "'Danh mục'!$H$1:$H$3"
        )
    );
    let wb = book(&["Nhập", "Danh mục"], &[first, values_sheet()], "");
    let v = wb.validation_list("Nhập", 0, 0).unwrap().unwrap();
    assert_eq!(v.items, ["Đỏ", "Xanh", "Vàng"]);
    assert_eq!(v.error_style, ErrorStyle::Warning);
    assert_eq!(v.error.as_deref(), Some("Chọn trong danh sách"));
    assert_eq!(v.error_title.as_deref(), Some("Lỗi"));
    assert!(!v.show_error_message);
}

#[test]
fn defined_name_global_and_local() {
    let first = format!("<sheetData/>{}", dv("", "A1", "Mau"));
    let defined = r#"<definedName name="Mau">Data!$H$2:$H$3</definedName><definedName name="Mau" localSheetId="0">Data!$H$1:$H$1</definedName>"#;
    let wb = book(&["S", "Data"], &[first.clone(), values_sheet()], defined);
    assert_eq!(
        items(wb.validation_list("S", 0, 0).unwrap()),
        ["Đỏ"],
        "the local name wins"
    );
    let wb = book(
        &["S", "Data"],
        &[first, values_sheet()],
        r#"<definedName name="MAU">Data!$H$2:$H$3</definedName>"#,
    );
    assert_eq!(
        items(wb.validation_list("S", 0, 0).unwrap()),
        ["Xanh", "Vàng"]
    );
}

#[test]
fn cell_without_a_rule_and_unsupported_sources() {
    let body = format!("<sheetData/>{}", dv("", "A1", "UNIQUE($A$1:$A$3)"));
    let wb = book(&["S"], &[body], "");
    assert!(
        wb.validation_list("S", 5, 5).unwrap().is_none(),
        "outside sqref"
    );
    assert!(
        wb.validation_list("S", 0, 0).unwrap().is_none(),
        "values that stand in no cells"
    );
    let wb = book(&["S"], &["<sheetData/>".to_string()], "");
    assert!(wb.validation_list("S", 0, 0).unwrap().is_none());
    assert!(wb.validation_list("Nope", 0, 0).is_err());
}

#[test]
fn list_is_capped_and_arrow_can_be_hidden() {
    let rows: String = (1..=10_200)
        .map(|r| {
            format!(
                r#"<row r="{r}">{}</row>"#,
                txt(&format!("A{r}"), &format!("v{r}"))
            )
        })
        .collect();
    let body = format!(
        "<sheetData>{rows}</sheetData>{}",
        dv("", "C1", "$A$1:$A$10200")
    );
    let wb = book(&["S"], &[body], "");
    let v = wb.validation_list("S", 0, 2).unwrap().unwrap();
    assert_eq!(v.items.len(), MAX_LIST_ITEMS);
    assert!(v.truncated);
    let hidden = format!(
        "<sheetData/>{}",
        dv(r#"showDropDown="1""#, "A1", r#"&quot;x,y&quot;"#)
    );
    let wb = book(&["S"], &[hidden], "");
    // showDropDown=1 hides the arrow, but the rule is still reported (its values are checked).
    let v = wb.validation_list("S", 0, 0).unwrap().unwrap();
    assert!(v.arrow_hidden, "showDropDown=1 hides the arrow");
    assert_eq!(v.items, ["x", "y"]);
    let shown = book(
        &["S"],
        &[format!(
            "<sheetData/>{}",
            dv("", "A1", r#"&quot;x,y&quot;"#)
        )],
        "",
    );
    assert!(
        !shown
            .validation_list("S", 0, 0)
            .unwrap()
            .unwrap()
            .arrow_hidden
    );
}
