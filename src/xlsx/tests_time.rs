//! Edits at a given moment: what `TODAY()`, `NOW()` and all that depends on them have in the written
//! file. The books are those of the view tests: their saved values are of another day.

use serde_json::{json, Value};

use crate::clock::LocalTime;
use crate::edit::{edit_at, edit_styles_at, edit_xlsx_bytes};
use crate::gate::verify_xlsx_edit;
use crate::xlsx::cell_patch::{edit_cells_fast, edit_cells_fast_at};
use crate::xlsx::ops::parse_ops;
use crate::xlsx::test_support::{changed_parts, part_text, parts, saved_value};
use crate::xlsx::view::live::tests::{book, book_1904, book_with, noon, page};

fn part(n: usize) -> String {
    format!("xl/worksheets/sheet{n}.xml")
}

/// `ops` by the engine at `clock`, through the full check.
fn edited(input: &[u8], ops: Value, clock: Option<LocalTime>) -> Vec<u8> {
    let out = edit_at(input, &parse_ops(&ops).unwrap(), false, clock, |_| Ok(())).unwrap();
    let gate = verify_xlsx_edit(input, &out.bytes, &out.scope);
    assert!(gate.ok, "{:#?}", gate.problems);
    out.bytes
}

fn set(sheet: &str, at: &str, value: Value) -> Value {
    json!([{ "op": "set_cells", "sheet": sheet, "cells": [{ "ref": at, "value": value }] }])
}

fn saved(bytes: &[u8], sheet: usize, cells: &[&str]) -> Vec<String> {
    let value = |at: &&str| saved_value(bytes, &part(sheet), at);
    cells.iter().map(value).collect()
}

/// `S` asks for the time and `T` reads it; `U` has nothing to do with it.
fn invoices() -> Vec<u8> {
    let names = "<definedNames>\
        <definedName name=\"Now_\">TODAY()</definedName></definedNames>";
    book_with(
        &[
            page(&[
                ("A1", "><v>46090</v>"),
                ("B1", r#"><f ca="1">TODAY()-A1</f><v>1</v>"#),
                (
                    "C1",
                    r#" t="str"><f ca="1">IF(A1&lt;TODAY(),"late","ok")</f><v>ok</v>"#,
                ),
                ("D1", "><f>YEAR(TODAY())</f><v>2025</v>"),
                ("E1", "><f>NOW()</f><v>46000.25</v>"),
                (
                    "A2",
                    r#"><f t="shared" ref="A2:A3" si="0">TODAY()-A1</f><v>1</v>"#,
                ),
                ("B2", "><f>Now_-46000</f><v>1</v>"),
                ("C2", "><f>PROB(B1,D1:D2,E1:E2)</f><v>3</v>"),
                ("A3", r#"><f t="shared" si="0"/><v>1</v>"#),
            ]),
            page(&[("A1", "><f>SUM(S!B1:B2)</f><v>2</v>")]),
            page(&[("A1", "><v>1</v>"), ("B1", "><f>A1+1</f><v>2</v>")]),
        ],
        names,
    )
}

#[test]
fn an_edit_writes_the_values_of_its_moment() {
    let input = invoices();
    // On another sheet, which depends on nothing.
    let out = edited(&input, set("U", "A1", json!(5)), noon());
    assert_eq!(
        saved(&out, 1, &["B1", "C1", "D1", "E1", "B2"]),
        ["6", "late", "2026", "46096.5", "96"]
    );
    // A shared formula: 46096-46090, and 46096-6.
    assert_eq!(saved(&out, 1, &["A2", "A3"]), ["6", "46090"]);
    assert_eq!(saved(&out, 2, &["A1"]), ["102"]);
    assert_eq!(saved(&out, 3, &["A1", "B1"]), ["5", "6"]);
    // One the evaluator does not know keeps its value, and `ca` stays.
    assert_eq!(saved(&out, 1, &["C2"]), ["3"]);
    let xml = part_text(&out, &part(1));
    assert!(xml.contains(r#"<f ca="1">TODAY()-A1</f><v>6</v>"#), "{xml}");
}

#[test]
fn without_a_clock_nothing_is_different() {
    let input = crate::xlsx::test_support::as_saved(invoices());
    let ops = set("U", "A1", json!(5));
    let plain = edit_xlsx_bytes(&input, &parse_ops(&ops).unwrap()).unwrap();
    let out = edited(&input, ops, None);
    assert_eq!(parts(&out), parts(&plain.bytes));
    for n in [1, 2] {
        assert_eq!(part_text(&out, &part(n)), part_text(&input, &part(n)));
    }
    // An edit of the sheet itself does not know the day either.
    let out = edited(&input, set("S", "A1", json!(46_000)), None);
    assert_eq!(saved(&out, 1, &["B1", "E1"]), ["1", "46000.25"]);
}

/// A workbook without the time is written alike with and without a clock.
#[test]
fn a_clock_changes_nothing_for_other_workbooks() {
    let input = book(&[
        page(&[("A1", "><v>1</v>"), ("B1", "><f>A1+1</f><v>9</v>")]),
        page(&[("A1", "><f>1+1</f><v>9</v>")]),
    ]);
    let ops = set("S", "C1", json!(5));
    let (with, without) = (
        edited(&input, ops.clone(), noon()),
        edited(&input, ops, None),
    );
    assert_eq!(parts(&with), parts(&without));
    let bold =
        json!([{ "op": "set_format", "sheet": "S", "range": "A1", "style": { "bold": true } }]);
    let bold = parse_ops(&bold).unwrap();
    assert!(edit_styles_at(&input, &bold, noon()).is_ok());
    // The splice of formats does not calculate, so it leaves this one to the engine.
    assert!(edit_styles_at(&invoices(), &bold, noon()).is_err());
    assert!(edit_styles_at(&invoices(), &bold, None).is_ok());
}

#[test]
fn midnight_and_1904() {
    let input = invoices();
    let late = LocalTime::new(2026, 12, 31, 23, 59, 59);
    let next = LocalTime::new(2027, 1, 1, 0, 0, 0);
    let years = [late, next].map(|clock| {
        let out = edited(&input, set("U", "A1", json!(5)), clock);
        saved(&out, 1, &["D1", "B1"])
    });
    assert_eq!(years, [["2026", "297"], ["2027", "298"]]);

    let input = book_1904(page(&[
        ("A1", "><f>TODAY()</f><v>1</v>"),
        ("B1", "><f>NOW()-A1</f><v>1</v>"),
        ("C1", "><v>1</v>"),
    ]));
    let out = edited(&input, set("S", "C1", json!(2)), noon());
    assert_eq!(saved(&out, 1, &["A1", "B1"]), ["44634", "0.5"]);
}

#[test]
fn an_array_grows_with_the_day() {
    let array = r#" cm="1"><f t="array" ref="A1:A2">SEQUENCE(DAY(TODAY())-11)</f><v>1</v>"#;
    let input = book(&[page(&[
        ("A1", array),
        ("B1", "><f>SUM(A1:A9)</f><v>3</v>"),
        ("C1", "><v>1</v>"),
        ("A2", "><v>2</v>"),
    ])]);
    let out = edited(&input, set("S", "C1", json!(2)), noon());
    assert_eq!(
        saved(&out, 1, &["A1", "A2", "A3", "A4", "B1"]),
        ["1", "2", "3", "4", "10"]
    );
}

/// The splice writes one sheet. It takes the first formula that asks for the time, and leaves a
/// workbook where others would have to change to the engine.
#[test]
fn the_splice_writes_no_day_of_another_moment() {
    let quiet = book(&[
        page(&[("A1", "><v>46090</v>")]),
        page(&[("A1", "><v>1</v>")]),
    ]);
    let ops = json!([{ "op": "set_cells", "sheet": "S",
        "cells": [{ "ref": "B1", "formula": "TODAY()-A1" }] }]);
    let ops = parse_ops(&ops).unwrap();
    let out = edit_cells_fast_at(&quiet, &ops, noon()).unwrap().unwrap();
    assert_eq!(saved(&out.bytes, 1, &["B1"]), ["6"]);

    let input = book(&[
        page(&[
            ("A1", "><v>46090</v>"),
            ("B1", "><f>TODAY()-A1</f><v>1</v>"),
        ]),
        page(&[("A1", "><v>1</v>")]),
    ]);
    let other = parse_ops(&set("T", "A1", json!(5))).unwrap();
    assert!(edit_cells_fast_at(&input, &other, noon())
        .unwrap()
        .is_none());
    assert!(edit_cells_fast(&input, &other).unwrap().is_some());
    // On the sheet itself: the engine, or the values of the moment.
    let own = parse_ops(&set("S", "A1", json!(46_000))).unwrap();
    if let Some(out) = edit_cells_fast_at(&input, &own, noon()).unwrap() {
        assert_eq!(saved(&out.bytes, 1, &["B1"]), ["96"]);
    }
}

/// A sort goes by the values of the moment, not by those of the file.
#[test]
fn a_sort_goes_by_the_values_it_writes() {
    let input = book(&[page(&[
        ("A1", "><f>IF(DAY(TODAY())=15,9,1)</f><v>1</v>"),
        ("B1", r#" t="inlineStr"><is><t>first</t></is>"#),
        ("A2", "><v>5</v>"),
        ("B2", r#" t="inlineStr"><is><t>second</t></is>"#),
    ])]);
    let ops = json!([{ "op": "sort_range", "sheet": "S", "range": "A1:B2",
        "key": "A" }]);
    let sorted = |clock| {
        let out = edited(&input, ops.clone(), clock);
        saved(&out, 1, &["A1", "A2"])
    };
    assert_eq!(sorted(noon()), ["5", "9"]);
    assert_eq!(sorted(None), ["1", "5"]);
}

/// No operation at all writes the values and nothing else.
#[test]
fn only_the_sheets_that_depend_on_the_time_change() {
    let input = invoices();
    let out = edit_at(&input, &[], false, noon(), |_| Ok(()))
        .unwrap()
        .bytes;
    let changed = changed_parts(&input, &out);
    assert!(!changed.contains(&part(3)), "{changed:?}");
    assert!(changed.contains(&part(1)) && changed.contains(&part(2)));
}

/// `=TODAY()-46000` typed on the 15th, then a cell of another sheet on the 20th: what the file has
/// after each, by `edit` and read by `convert`.
fn two_days(
    input: Vec<u8>,
    (sheet, other): (&str, &str),
    edit: impl Fn(&[u8], &[crate::xlsx::ops::Op], Option<LocalTime>) -> Vec<u8>,
    convert: impl Fn(&[u8]) -> Vec<u8>,
) -> [String; 3] {
    let typed = json!([{ "op": "set_cells", "sheet": sheet,
        "cells": [{ "ref": "F9", "formula": "TODAY()-46000" }] }]);
    let next = parse_ops(&set(other, "G9", json!(1))).unwrap();
    let shown = |bytes: &[u8]| {
        let wb = crate::xlsx::view::ViewWorkbook::from_bytes(convert(bytes)).unwrap();
        let sheet = wb.sheet(sheet).unwrap();
        let value = sheet.cell(8, 5).unwrap().value;
        format!("{value:?}")
    };
    let first = edit(&input, &parse_ops(&typed).unwrap(), noon());
    let later = edit(&first, &next, LocalTime::new(2026, 3, 20, 8, 0, 0));
    let without = edit(&first, &next, None);
    [shown(&first), shown(&later), shown(&without)]
}

const TWO_DAYS: [&str; 3] = ["Number(96.0)", "Number(101.0)", "Number(96.0)"];

#[cfg(feature = "legacy")]
#[test]
fn an_xls_has_the_values_of_the_edit() {
    let edit = |b: &[u8], ops: &[_], clock| {
        let out = crate::edit::edit_xls_at(b, ops, clock, |_| Ok(()), |_| {});
        out.unwrap_or_else(|e| panic!("{e}")).bytes
    };
    let input = crate::xls::test_writer::sample_book();
    let convert = |b: &[u8]| crate::xls::convert(b).unwrap().xlsx;
    assert_eq!(two_days(input, ("Sổ", "Data"), edit, convert), TWO_DAYS);
}

#[cfg(feature = "legacy")]
#[test]
fn an_xlsb_has_the_values_of_the_edit() {
    let edit = |b: &[u8], ops: &[_], clock| {
        let out = crate::edit::edit_xlsb_at(b, ops, clock, |_| Ok(()), |_| {});
        out.unwrap_or_else(|e| panic!("{e}")).bytes
    };
    let input = crate::xlsb::test_writer::rich();
    let convert = |b: &[u8]| crate::xlsb::convert(b).unwrap().xlsx;
    let sheets = ("Doanh thu", "Chi tiết");
    assert_eq!(two_days(input, sheets, edit, convert), TWO_DAYS);
}

/// On one sheet: an `.ods` is edited there without the engine where that can be.
#[test]
fn an_ods_has_the_values_of_the_edit() {
    let edit = |b: &[u8], ops: &[_], clock| {
        let out = crate::edit::edit_ods_at(b, ops, clock);
        out.unwrap_or_else(|e| panic!("{e}")).bytes
    };
    let input = crate::ods::test_writer::sample_book();
    let convert = |b: &[u8]| crate::ods::convert(b).unwrap().xlsx;
    let days = two_days(input, ("Sổ", "Sổ"), edit, convert);
    assert_eq!(days[..2], TWO_DAYS[..2]);
}
