use serde_json::json;

use super::super::plain_tests::{book, saved, SHEET};
use crate::xlsx::test_support::{part_text, run};

/// After `cells` are written.
fn after(input: &[u8], cells: serde_json::Value) -> Vec<u8> {
    let ops = json!([{ "op": "set_cells", "sheet": "S", "cells": cells }]);
    run(input, ops).0.bytes
}

/// A block of the older kind in D2:D4 with the saved values, and its readers in E.
fn with_block(formula: &str, values: [&str; 3]) -> Vec<u8> {
    let first = format!(
        r#"><f t="array" ref="D2:D4">{formula}</f><v>{}</v>"#,
        values[0]
    );
    let (second, third) = (
        format!("><v>{}</v>", values[1]),
        format!("><v>{}</v>", values[2]),
    );
    book(&[
        ("D2", &first),
        ("D3", &second),
        ("D4", &third),
        ("E2", "><f>D3+$A$9</f><v>15</v>"),
        ("E3", "><f>SUM(D2:D4)+$A$9</f><v>27</v>"),
        ("E4", "><f>IFERROR(D2,0)+$A$9</f><v>13</v>"),
        ("E5", "><f>$A$9*2</f><v>18</v>"),
    ])
}

const READERS: [&str; 4] = ["E2", "E3", "E4", "E5"];

#[test]
fn the_saved_values_of_an_older_array_are_read_while_they_hold() {
    let input = with_block("$A$2:$A$4*2", ["4", "6", "8"]);
    let out = after(&input, json!([{ "ref": "A9", "value": 7 }]));
    assert_eq!(saved(&out, &READERS), ["13", "25", "11", "14"]);
    assert_eq!(saved(&out, &["D2", "D3", "D4"]), ["4", "6", "8"]);
    // 6 is of the old A3: no reader takes it, and the block stays as the file has it.
    let out = after(
        &input,
        json!([{ "ref": "A3", "value": 5 }, { "ref": "A9", "value": 7 }]),
    );
    assert_eq!(saved(&out, &READERS), ["15", "27", "13", "14"]);
    assert_eq!(saved(&out, &["D2", "D3", "D4"]), ["4", "6", "8"]);
}

#[test]
fn an_older_array_that_is_not_calculated_here_has_no_readers() {
    let input = with_block("NOSUCH($A$2:$A$4)", ["4", "6", "8"]);
    let input = crate::xlsx::test_support::as_written(input);
    let out = after(&input, json!([{ "ref": "A9", "value": 7 }]));
    assert_eq!(saved(&out, &READERS), ["15", "27", "13", "14"]);
    let xml = part_text(&out, SHEET);
    assert_eq!(xml.matches("t=\"array\"").count(), 1, "{xml}");
}

#[test]
fn an_older_array_in_one_cell_is_read_while_its_value_holds() {
    let input = book(&[
        (
            "D2",
            r#"><f t="array" ref="D2">SUM($A$2:$A$4*2)</f><v>18</v>"#,
        ),
        ("E2", "><f>D2+$A$9</f><v>27</v>"),
    ]);
    let out = after(&input, json!([{ "ref": "A9", "value": 7 }]));
    assert_eq!(saved(&out, &["D2", "E2"]), ["18", "25"]);
    let out = after(&input, json!([{ "ref": "A3", "value": 5 }]));
    assert_eq!(saved(&out, &["D2", "E2"]), ["18", "27"]);
}

/// How many cells the array fills now is not known: the first of them is behind its old range.
#[test]
fn a_dynamic_array_without_a_value_may_have_grown() {
    let take = |at: &str| {
        format!(r#" cm="1"><f t="array" ref="{at}">_xlfn.MAP($A$2:$A$10,$A$9)</f><v>2</v>"#)
    };
    let input = book(&[
        ("D2", &take("D2:D3")),
        ("D3", "><v>3</v>"),
        ("E2", "><f>SUM(D4:D9)+$A$9</f><v>9</v>"),
        ("E3", "><f>D1+$A$9</f><v>9</v>"),
    ]);
    let out = after(&input, json!([{ "ref": "A9", "value": 7 }]));
    assert_eq!(saved(&out, &["D2", "D3", "E2", "E3"]), ["2", "3", "9", "7"]);
}

#[test]
fn a_typed_array_without_a_value_leaves_its_readers_as_they_are() {
    let input = book(&[
        ("E2", "><f>D3+$A$9</f><v>9</v>"),
        ("E3", "><f>B2+$A$9</f><v>29</v>"),
    ]);
    let typed = json!([
        { "ref": "D2", "formula": "UNIQUE(MAP(A2:A4,2))" },
        { "ref": "A9", "value": 7 },
    ]);
    let out = after(&input, typed);
    assert_eq!(saved(&out, &["E2", "E3"]), ["9", "27"]);
}
