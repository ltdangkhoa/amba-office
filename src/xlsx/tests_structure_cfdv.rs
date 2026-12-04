//! Insert / delete rows and columns on sheets with conditional formats and data
//! validations (F-x-fix-struct): ranges shift, shrink, split or drop; formulas follow
//! the cells they are anchored to, on every sheet; x14 extension copies follow too.

use rust_xlsxwriter::{
    ConditionalFormatDataBar, ConditionalFormatFormula, DataValidation, Format, Formula,
    Workbook as Writer,
};
use serde_json::{json, Value};

use super::test_support::*;

/// An invoice whose item column validates against a list on a second sheet.
fn invoice_book() -> Vec<u8> {
    let mut wb = Writer::new();
    let s = wb.add_worksheet().set_name("Hoá đơn").unwrap();
    for r in 8..14u32 {
        s.write_string(r, 1, "Gạo").unwrap();
    }
    s.add_data_validation(
        8,
        1,
        13,
        1,
        &DataValidation::new().allow_list_formula(Formula::new("='Danh mục'!$A$2:$A$9")),
    )
    .unwrap();
    let d = wb.add_worksheet().set_name("Danh mục").unwrap();
    d.write_string(0, 0, "Mặt hàng").unwrap();
    for r in 1..9u32 {
        d.write_string(r, 0, format!("SP {r}")).unwrap();
    }
    wb.save_to_buffer().unwrap()
}

/// A timesheet: two formula rules (one relative to the range's first cell), a list
/// validation, and a data bar (x14 extension) alone in one column.
fn timesheet_book() -> Vec<u8> {
    let mut wb = Writer::new();
    let s = wb.add_worksheet().set_name("Chấm công").unwrap();
    for r in 2..40u32 {
        for c in 0..8u16 {
            s.write_string(r, c, "x").unwrap();
        }
        s.write_number(r, 9, f64::from(r)).unwrap();
    }
    s.add_conditional_format(
        3,
        1,
        30,
        6,
        &ConditionalFormatFormula::new()
            .set_rule("=MOD(COLUMN()-1,7)=0")
            .set_format(Format::new().set_bold()),
    )
    .unwrap();
    s.add_conditional_format(
        3,
        1,
        30,
        6,
        &ConditionalFormatFormula::new()
            .set_rule("=B4=\"V\"")
            .set_format(Format::new().set_italic()),
    )
    .unwrap();
    s.add_data_validation(
        3,
        1,
        30,
        6,
        &DataValidation::new()
            .allow_list_strings(&["x", "P", "V"])
            .unwrap(),
    )
    .unwrap();
    s.add_conditional_format(3, 9, 30, 9, &ConditionalFormatDataBar::new())
        .unwrap();
    wb.save_to_buffer().unwrap()
}

fn ok(input: &[u8], ops: Value) -> Vec<u8> {
    run(input, ops).0.bytes
}

#[test]
fn list_on_another_sheet_follows_row_and_column_edits() {
    let input = invoice_book();
    for ops in [
        json!([{ "op": "insert_rows", "sheet": "Danh mục", "before": 5 }]),
        json!([{ "op": "delete_rows", "sheet": "Danh mục", "from": 5 }]),
        json!([{ "op": "insert_rows", "sheet": "Danh mục", "before": 1 }]),
        json!([{ "op": "insert_cols", "sheet": "Danh mục", "before": "A" }]),
        json!([{ "op": "delete_rows", "sheet": "Danh mục", "from": 2, "count": 2 }]),
    ] {
        ok(&input, ops);
    }
    let out = ok(
        &input,
        json!([{ "op": "insert_rows", "sheet": "Danh mục", "before": 5 }]),
    );
    let m = model(&out);
    let v = &m.sheet("Hoá đơn").unwrap().validations[0];
    assert!(v.contains("'Danh mục'!$A$2:$A$10"), "{v}");
}

#[test]
fn formula_rules_shift_and_shrink_with_their_range() {
    let input = timesheet_book();
    for ops in [
        json!([{ "op": "insert_rows", "sheet": "Chấm công", "before": 3 }]),
        json!([{ "op": "delete_rows", "sheet": "Chấm công", "from": 3 }]),
        json!([{ "op": "insert_rows", "sheet": "Chấm công", "before": 10 }]),
        json!([{ "op": "delete_rows", "sheet": "Chấm công", "from": 4 }]),
        json!([{ "op": "delete_rows", "sheet": "Chấm công", "from": 2, "count": 4 }]),
        json!([{ "op": "insert_cols", "sheet": "Chấm công", "before": "B" }]),
        json!([{ "op": "delete_cols", "sheet": "Chấm công", "from": "B" }]),
        json!([{ "op": "delete_cols", "sheet": "Chấm công", "from": "J" }]),
        json!([{ "op": "insert_cols", "sheet": "Chấm công", "before": "J" }]),
    ] {
        ok(&input, ops);
    }
}

fn rules(bytes: &[u8]) -> Vec<String> {
    model(bytes)
        .sheet("Chấm công")
        .unwrap()
        .cond_formats
        .clone()
}

#[test]
fn deleting_the_first_row_of_a_rule_keeps_its_meaning() {
    let input = timesheet_book();
    let below = ok(
        &input,
        json!([{ "op": "insert_rows", "sheet": "Chấm công", "before": 3 }]),
    );
    assert!(
        rules(&below)
            .iter()
            .any(|c| c.starts_with("B5:G32 ") && c.contains(r#"B5=\"V\""#)),
        "{:?}",
        rules(&below)
    );
    // Row 4 is the rule's first row: the rule now starts at the old row 5, still B4.
    let shrunk = ok(
        &input,
        json!([{ "op": "delete_rows", "sheet": "Chấm công", "from": 4 }]),
    );
    let r = rules(&shrunk);
    assert!(
        r.iter()
            .any(|c| c.starts_with("B4:G30 ") && c.contains(r#"B4=\"V\""#)),
        "{r:?}"
    );
    assert!(!r.iter().any(|c| c.contains("#REF!")), "{r:?}");
    // Column B is the first column: the rule starts at the old column C, written B4.
    let narrow = ok(
        &input,
        json!([{ "op": "delete_cols", "sheet": "Chấm công", "from": "B" }]),
    );
    let r = rules(&narrow);
    assert!(
        r.iter()
            .any(|c| c.starts_with("B4:F31 ") && c.contains(r#"B4=\"V\""#)),
        "{r:?}"
    );
}

#[test]
fn deleting_a_data_bar_column_drops_its_x14_copy() {
    let input = timesheet_book();
    let before = part_text(&input, "xl/worksheets/sheet1.xml");
    assert!(before.contains("x14:conditionalFormattings"), "{before}");
    let out = ok(
        &input,
        json!([{ "op": "delete_cols", "sheet": "Chấm công", "from": "J" }]),
    );
    let xml = part_text(&out, "xl/worksheets/sheet1.xml");
    assert!(!xml.contains("x14:conditionalFormatting"), "{xml}");
    assert!(!xml.contains("<extLst"), "{xml}");
    assert!(!xml.contains("sqref=\"\""), "{xml}");
    assert!(!xml.contains("<xm:sqref></xm:sqref>"), "{xml}");
    let m = model(&out);
    assert!(m.sheet("Chấm công").unwrap().ext_refs.is_empty());
    // Inserting a column inside the bar keeps both copies in step.
    let wide = ok(
        &input,
        json!([{ "op": "insert_cols", "sheet": "Chấm công", "before": "J" }]),
    );
    let wide = model(&wide);
    let x = &wide.sheet("Chấm công").unwrap().ext_refs;
    assert_eq!(x.len(), 1, "{x:?}");
    assert_eq!(x[0].2, "K4:K31");
}
