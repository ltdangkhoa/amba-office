//! Data validation as it is typed and shown.

use rust_xlsxwriter::Workbook;
use serde_json::{json, Value};

use super::*;
use crate::test_store::{refusal, Desk};

fn desk() -> Desk {
    let mut wb = Workbook::new();
    wb.add_worksheet()
        .set_name("Data")
        .unwrap()
        .write(0, 0, 1)
        .unwrap();
    Desk::new("a.xlsx", wb.save_to_buffer().unwrap())
}

fn op(d: &Desk, range: &str, rule: Value, locale: Locale) -> Result<Op, SessionError> {
    validation_op(
        &d.view(),
        "Data",
        range,
        serde_json::from_value(rule).unwrap(),
        locale,
    )
}

/// What the file holds for what is typed, and what is shown of it again.
fn round(rule: Value) -> (String, String) {
    let d = desk();
    let op = op(&d, "$A$1:A3; C:C", rule, Locale::ViVn).unwrap();
    let Op::SetDataValidation {
        rule: Some(r),
        range,
        ..
    } = &op
    else {
        panic!("{op:?}");
    };
    assert_eq!(range, "A1:A3 C1:C1048576");
    let file = format!("{}|{}", r.formula1, r.formula2);
    let edited = amba_office::edit::edit_xlsx_bytes(&d.bytes(), &[op])
        .unwrap()
        .bytes;
    let d = Desk::new("b.xlsx", edited);
    let got = cell_rule(&d.view(), "Data", 7, 2, Locale::ViVn)
        .unwrap()
        .unwrap();
    assert_eq!(got.range, "A1:A3 C1:C1048576");
    (file, format!("{}|{}", got.rule.formula1, got.rule.formula2))
}

#[test]
fn values_are_shown_as_they_were_typed() {
    let cases = [
        ("decimal", "1,5", "2", "1.5|2", "1,5|2"),
        ("whole", "=$B$1", "9", "$B$1|9", "=$B$1|9"),
        (
            "date",
            "05/01/2026",
            "31/1/2026",
            "46027|46053",
            "05/01/2026|31/01/2026",
        ),
        ("list", "Có; Không", "", "\"Có,Không\"|", "Có, Không|"),
        (
            "list",
            "a \"b\",\nc",
            "",
            "\"a \"\"b\"\",c\"|",
            "a \"b\", c|",
        ),
        ("list", "=$D$1:$D$9", "", "$D$1:$D$9|", "=$D$1:$D$9|"),
        ("custom", "A1>1", "", "A1>1|", "=A1>1|"),
    ];
    for (kind, a, b, file, shown) in cases {
        let got = round(json!({ "kind": kind, "formula1": a, "formula2": b }));
        assert_eq!(got, (file.into(), shown.into()), "{kind} {a}");
    }
    let (file, time) =
        round(json!({ "kind": "time", "operator": "greaterThan", "formula1": "8:30" }));
    assert!(file.starts_with("0.354166"), "{file}");
    assert!(time.contains("8:30"), "{time}");
}

#[test]
fn what_is_missing_or_wrong_is_told() {
    let d = desk();
    let say = |range: &str, rule: Value| refusal(op(&d, range, rule, Locale::ViVn)).0;
    assert_eq!(
        say("A1", json!({ "kind": "whole", "formula1": "1" })),
        "no_value"
    );
    assert_eq!(
        say(
            "A1",
            json!({ "kind": "whole", "formula1": "x", "formula2": "2" })
        ),
        "no_number"
    );
    assert_eq!(
        say("A1", json!({ "kind": "list", "formula1": " ; " })),
        "no_value"
    );
    assert_eq!(
        say("A1", json!({ "kind": "list", "formula1": "1,5; 2" })),
        "list_comma"
    );
    assert_eq!(
        say("A1", json!({ "kind": "list", "formula1": "x".repeat(256) })),
        "list_long"
    );
    assert_eq!(say("zz", json!({ "prompt": "x" })), "bad_range");
}
