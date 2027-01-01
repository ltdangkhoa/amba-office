//! Conditional formats as they are typed and shown.

use rust_xlsxwriter::Workbook;
use serde_json::{json, Value};

use super::*;
use crate::test_store::{refusal, Desk};

fn book() -> Vec<u8> {
    let mut wb = Workbook::new();
    let s = wb.add_worksheet().set_name("Data").unwrap();
    for r in 0..5u32 {
        s.write(r, 0, r).unwrap();
    }
    wb.save_to_buffer().unwrap()
}

fn change(v: Value) -> CfChange {
    serde_json::from_value(v).unwrap()
}

fn add(range: &str, formulas: &[&str]) -> Value {
    let operator = ["greaterThan", "between"][formulas.len() - 1];
    json!({ "change": "add", "range": range, "style": { "fill": "FFC7CE", "bold": true },
        "rule": { "type": "cellIs", "operator": operator, "formulas": formulas } })
}

fn edited(d: &Desk, op: Op) -> Vec<u8> {
    amba_office::edit::edit_xlsx_bytes(&d.bytes(), &[op])
        .unwrap()
        .bytes
}

fn formulas(r: &CondRule) -> Vec<String> {
    match &r.kind {
        CfKind::CellIs { formulas, .. } => formulas.clone(),
        k => panic!("{k:?}"),
    }
}

#[test]
fn values_are_shown_as_they_were_typed() {
    let cases = [
        ("1,5", "1.5", "1,5"),
        ("1.234,5", "1234.5", "1234,5"),
        ("15%", "0.15", "0,15"),
        ("02/01/2027", "46389", "46389"),
        ("xong", "\"xong\"", "xong"),
        ("a \"b\"", "\"a \"\"b\"\"\"", "a \"b\""),
        ("=\"5\"", "\"5\"", "=\"5\""),
        ("true", "TRUE", "=TRUE"),
        ("=$B$1*1,5", "$B$1*1.5", "=$B$1*1.5"),
        ("=IF(A1;1,5;2)", "IF(A1,1.5,2)", "=IF(A1,1.5,2)"),
    ];
    for (given, file, shown) in cases {
        let d = Desk::new("a.xlsx", book());
        let op = cond_format_op(&d.view(), "Data", change(add("A1", &[given])), Locale::ViVn);
        let op = op.unwrap();
        let Op::EditConditionalFormats {
            change: CfChange::Add { rule, .. },
            ..
        } = &op
        else {
            panic!("{op:?}")
        };
        let CfKind::CellIs { formulas: f, .. } = rule else {
            panic!("{rule:?}")
        };
        assert_eq!(f[0], file, "{given}");
        let saved = d.apply_and_undo(&[op]);
        let rules = cond_rules(&saved, "Data", Locale::ViVn).unwrap();
        assert_eq!(formulas(&rules[0]), [shown], "{given}");
        // Typed again as it is shown, it is the same rule.
        let again = add("A1", &[shown]);
        let op = cond_format_op(&d.view(), "Data", change(again), Locale::ViVn).unwrap();
        assert!(
            format!("{op:?}").contains(&format!("{file:?}")),
            "{given}: {op:?}"
        );
    }
}

#[test]
fn rules_come_in_their_order_with_their_look() {
    let mut d = Desk::new("a.xlsx", book());
    for (range, values) in [("a1:$A$5", &["1", "3"][..]), ("=$B:$C; 7:8", &["2"])] {
        let op = cond_format_op(&d.view(), "Data", change(add(range, values)), Locale::EnUs);
        d = Desk::new("a.xlsx", edited(&d, op.unwrap()));
    }
    let rules = cond_rules(&d.view(), "Data", Locale::EnUs).unwrap();
    let ranges: Vec<_> = rules.iter().map(|r| r.range.as_str()).collect();
    assert_eq!(ranges, ["B1:C1048576 A7:XFD8", "A1:A5"]);
    assert_eq!(rules[0].at, CfPlace { block: 1, rule: 0 });
    let look = rules[0].style.clone().unwrap();
    assert_eq!(
        (look.fill.as_deref(), look.bold, look.italic),
        (Some("FFC7CE"), true, false)
    );
    assert!(rules.iter().all(|r| r.shown && !r.stop_if_true));

    let order = json!({ "change": "order", "order": [rules[1].at, rules[0].at] });
    let op = cond_format_op(&d.view(), "Data", change(order), Locale::EnUs).unwrap();
    let saved = d.apply_and_undo(&[op]);
    let rules = cond_rules(&saved, "Data", Locale::EnUs).unwrap();
    assert_eq!(rules[0].range, "A1:A5");
}

#[test]
fn what_was_not_typed_well_is_refused() {
    let d = Desk::new("a.xlsx", book());
    let refused = |v: Value| refusal(cond_format_op(&d.view(), "Data", change(v), Locale::EnUs)).0;
    for range in ["", "x", "A0", "A1:B", "XFE1", "A1048577", "Data!A1"] {
        assert_eq!(refused(add(range, &["1"])), "bad_range", "{range}");
    }
    assert_eq!(refused(add("A1", &["1", " "])), "no_value");
    let threshold = |kind: &str, val: &str| {
        let end = json!({ "kind": "max", "val": "", "gte": true });
        let color = json!({ "rgb": 0xFF0000FFu32, "theme": null, "indexed": null, "tint": 0.0 });
        let scale = json!({ "cfvos": [{ "kind": kind, "val": val, "gte": true }, end], "iconSet": "",
            "colors": [color, color], "reverse": false, "showValue": true, "length": [10, 90] });
        json!({ "change": "add", "range": "A1:A5", "rule": { "type": "colorScale", "scale": scale } })
    };
    assert_eq!(refused(threshold("num", "x")), "no_number");
    let op = cond_format_op(
        &d.view(),
        "Data",
        change(threshold("percent", "50%")),
        Locale::EnUs,
    );
    assert!(format!("{:?}", op.unwrap()).contains("val: \"50\""));
    let op = cond_format_op(&d.view(), "None", change(add("A1", &["1"])), Locale::EnUs);
    assert_eq!(refusal(op).0, "no_sheet");
}
