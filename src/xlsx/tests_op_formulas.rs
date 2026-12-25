//! Formulas an operation gives with `;` between their arguments: the file has `,`, which is the only sign
//! the format knows there, and a comma that could be a decimal sign is refused.

use serde_json::{json, Value};

use super::test_support::*;

const SHEET: &str = "xl/worksheets/sheet1.xml";

/// Each operation that takes a formula, with `f` in it, and the part that has it afterwards.
fn ops_with(f: &str) -> Vec<(&'static str, Value)> {
    let on = |mut op: Value| {
        op["sheet"] = json!("Data");
        op
    };
    let cond = |rule: Value| {
        let mut op = json!({ "op": "add_conditional_format", "range": "F2:F5" });
        for (k, v) in rule.as_object().unwrap() {
            op[k] = v.clone();
        }
        op
    };
    let valid = |rule: Value| {
        let mut op = json!({ "op": "add_data_validation", "range": "F2:F5" });
        for (k, v) in rule.as_object().unwrap() {
            op[k] = v.clone();
        }
        op
    };
    vec![
        (
            SHEET,
            on(json!({ "op": "set_cells", "cells": [{ "ref": "F2", "formula": f }] })),
        ),
        (
            SHEET,
            on(json!({ "op": "set_range", "start": "F2", "rows": [[f]] })),
        ),
        (
            SHEET,
            on(json!({ "op": "set_range", "start": "F2", "rows": [[{ "formula": f }]] })),
        ),
        (
            SHEET,
            on(json!({ "op": "append_rows", "rows": [["Item 5", 50, { "formula": f }]] })),
        ),
        (
            SHEET,
            on(cond(
                json!({ "type": "expression", "formula": f, "fill": "FFFF00" }),
            )),
        ),
        (
            SHEET,
            on(cond(
                json!({ "type": "cell", "operator": "equal", "value": f, "fill": "FFFF00" }),
            )),
        ),
        (
            SHEET,
            on(cond(
                json!({ "type": "cell", "operator": "between", "value": 1, "value2": f, "fill": "FFFF00" }),
            )),
        ),
        (SHEET, on(valid(json!({ "type": "custom", "formula": f })))),
        (SHEET, on(valid(json!({ "type": "list", "source": f })))),
        (
            SHEET,
            on(valid(json!({ "type": "whole", "min": f, "max": 9 }))),
        ),
        (
            SHEET,
            on(valid(json!({ "type": "whole", "min": 1, "max": f }))),
        ),
        (
            "xl/workbook.xml",
            json!({ "op": "set_defined_name", "name": "Pick", "refers_to": f }),
        ),
    ]
}

#[test]
fn arguments_given_apart_by_semicolons_are_stored_apart_by_commas() {
    let input = small_book();
    let mut wrong = Vec::new();
    for (part, op) in ops_with("=IF($B$2>1;$B$3;1.5)") {
        let (out, _) = run(&input, json!([op.clone()]));
        let text = part_text(&out.bytes, part).replace("&gt;", ">");
        if !text.contains(">IF($B$2>1,$B$3,1.5)</") || text.contains("$B$2>1;") {
            let at = text.find("$B$2>1").map(|i| &text[i - 4..i + 18]);
            wrong.push(format!("{op}: {at:?}"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn a_comma_that_could_be_a_decimal_sign_beside_a_semicolon_is_refused() {
    let input = small_book();
    for (_, op) in ops_with("=IF($B$2;1,5;2)") {
        let e = try_run(&input, json!([op.clone()])).err();
        let e = e.unwrap_or_else(|| panic!("{op} is written"));
        assert!(e.contains("IF($B$2;1,5;2)"), "{op}: {e}");
        assert!(
            e.contains("',' between arguments and '.' for decimals"),
            "{op}: {e}"
        );
    }
}

#[test]
fn a_semicolon_that_belongs_there_stays() {
    let input = small_book();
    for (given, stored) in [
        ("SUM({1,2;3,4})", "SUM({1,2;3,4})"),
        ("SUM({1,2;3,4};5)", "SUM({1,2;3,4},5)"),
        (r#"B2&"1,5;2""#, r#"B2&"1,5;2""#),
        ("ROUND(1,5)", "ROUND(1,5)"),
    ] {
        let ops = json!([{ "op": "set_cells", "sheet": "Data", "cells": [{ "ref": "F2", "formula": given }] }]);
        let (out, _) = run(&input, ops);
        assert_eq!(formula(&model(&out.bytes), "Data", "F2"), stored);
    }
}
