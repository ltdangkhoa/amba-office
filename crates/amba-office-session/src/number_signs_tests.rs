//! The signs a person writes numbers with, which the host gives beside the language: how typed cells
//! are read and written back with them, also after the person has changed them. What an agent reads
//! and writes has nothing to do with them.

use amba_office::numfmt::{InputSource, NumberLocale};
use amba_office::xlsx::cell_diff::cell_diff;
use rust_xlsxwriter::{Format, Workbook};
use serde_json::json;

use super::*;

/// A place by its signs: decimal, grouping, order and separator of a date.
fn place(decimal: &str, group: &str, order: &str, sep: &str) -> Locale {
    let numbers: NumberLocale = serde_json::from_value(json!({
        "decimal": decimal, "group": group, "dateOrder": order, "dateSep": sep,
    }))
    .unwrap();
    Locale::EnUs.with_numbers(numbers)
}

/// The places the tests of typed numbers go through; the fourth is English in Viet Nam.
pub(super) fn places() -> [(&'static str, Locale); 6] {
    [
        ("en", Locale::EnUs),
        ("vi", Locale::ViVn),
        ("de-CH", place(".", "\u{2019}", "dmy", ".")),
        ("en-VN", place(",", ".", "dmy", "/")),
        ("fr", place(",", "\u{202f}", "dmy", "/")),
        ("sv", place(",", "\u{a0}", "ymd", "-")),
    ]
}

fn at(name: &str) -> Locale {
    places().iter().find(|p| p.0 == name).unwrap().1
}

/// 12.345 in A1, a date in A2, 0.125 as a percentage in A3, a formula in A4.
fn book() -> Vec<u8> {
    let mut book = Workbook::new();
    let s = book.add_worksheet().set_name("Data").unwrap();
    s.write_number(0, 0, 12.345).unwrap();
    let date = Format::new().set_num_format("dd/mm/yyyy");
    s.write_number_with_format(1, 0, 46_000.0, &date).unwrap();
    let percent = Format::new().set_num_format("0.0%");
    s.write_number_with_format(2, 0, 0.125, &percent).unwrap();
    s.write_formula(3, 0, "ROUND(A1*1.5,2)").unwrap();
    book.save_to_buffer().unwrap()
}

/// What is written for `edits`, with what was there before.
fn write(edits: &[CellEdit], locale: Locale) -> Vec<(Value, String)> {
    let wb = ViewWorkbook::from_bytes(book()).unwrap();
    let t = typed(&wb, &wb.sheet("Data").unwrap(), "Data", edits, locale).unwrap();
    let written = |at: &str| {
        let cells = t.ops.iter().flat_map(|op| op["cells"].as_array().unwrap());
        let cell = cells.into_iter().find(|c| c["ref"] == at).unwrap();
        cell.get("value").unwrap_or(&cell["formula"]).clone()
    };
    let name = |c: &EditedCell| amba_office::xlsx::cell_name(c.row, c.col);
    t.cells
        .iter()
        .map(|c| (written(&name(c)), c.previous.clone()))
        .collect()
}

#[test]
fn a_cell_is_typed_and_shown_with_the_signs_of_the_person() {
    let one = |text: &str, name| write(&[CellEdit::new(0, 0, text)], at(name)).remove(0);
    assert_eq!(one("1,234", "en"), (json!(1234.0), "12.345".into()));
    assert_eq!(one("1,234", "vi"), (json!(1.234), "12,345".into()));
    assert_eq!(one("1,234", "en-VN"), (json!(1.234), "12,345".into()));
    assert_eq!(one("1.234", "vi"), (json!(1234.0), "12,345".into()));
    // Neither sign: two numbers are possible, so it is a text.
    assert_eq!(one("1,234", "de-CH"), (json!("1,234"), "12.345".into()));
    assert_eq!(one("1'234.5", "de-CH").0, json!(1234.5));
    assert_eq!(one("1 234,5", "fr").0, json!(1234.5));
    // A text that was typed to be one is typed so again.
    let wb = ViewWorkbook::from_bytes(book()).unwrap();
    for (name, text, back) in [("vi", "1,5", "'1,5"), ("en", "1,5", "1,5")] {
        let table = wb.style_table(at(name)).unwrap();
        assert_eq!(input_of(&CellValue::Text(text), None, &table, 0), back);
    }
}

#[test]
fn a_plain_number_leaves_the_format_and_a_grouped_one_brings_its_own() {
    let opts = |name| FormatOptions {
        locale: at(name),
        ..FormatOptions::default()
    };
    let format = |t: &str, name| cell_spec("A1", t, &opts(name), InputClass::General).1;
    for (text, name) in [
        ("12,5", "vi"),
        ("1234,5", "fr"),
        ("12.5", "vi"),
        ("7", "sv"),
    ] {
        assert_eq!(format(text, name), None, "{text} in {name}");
    }
    assert_eq!(format("1.234,5", "vi").as_deref(), Some("#,##0.0"));
    assert_eq!(format("12,5%", "sv").as_deref(), Some("0.00%"));
    assert_eq!(format("2025-12-09", "sv").as_deref(), Some("yyyy-mm-dd"));
    assert_eq!(format("9.12.2025", "de-CH").as_deref(), Some("dd.mm.yyyy"));
}

/// A text is written with the signs it was typed with, though the person has others by now.
#[test]
fn a_cell_can_say_which_signs_it_was_typed_with() {
    let old = |row, text: &str| CellEdit {
        numbers: Some(Locale::ViVn.numbers()),
        ..CellEdit::new(row, 0, text)
    };
    let done = write(
        &[
            old(0, "1.234"),
            old(1, "10/12/2025"),
            CellEdit::new(2, 0, "1.234"),
        ],
        Locale::EnUs,
    );
    assert_eq!(
        done,
        [
            (json!(1234.0), "12,345".to_string()),
            (json!(46_001.0), "09/12/2025".to_string()),
            (json!(1.234), "12.5%".to_string()),
        ]
    );
    // As a page sends it: a cell without signs has those of the batch.
    let cell = json!({ "row": 0, "col": 0, "value": "1.234", "numbers": Locale::ViVn.numbers() });
    let cell: CellEdit = serde_json::from_value(cell).unwrap();
    assert_eq!(cell, old(0, "1.234"));
}

/// A host may write a paste of plain texts as edits: a foreign group stands between thousands.
#[test]
fn a_pasted_text_that_is_written_as_an_edit_is_read_as_pasted() {
    let read = |text: &str, pasted| {
        let edit = CellEdit {
            pasted,
            ..CellEdit::new(0, 0, text)
        };
        write(&[edit], Locale::ViVn).remove(0).0
    };
    assert_eq!(read("454,800", true), json!(454_800.0));
    assert_eq!(read("454,800", false), json!(454.8));
    assert_eq!(read("12,5", true), json!(12.5));
}

/// What was there, typed back with the signs it came with, is the old value in every place.
#[test]
fn what_an_edit_replaced_is_put_back_after_the_signs_changed() {
    for (from, before) in places() {
        for (to, now) in places() {
            for (row, old) in [(0, 12.345), (1, 46_000.0), (2, 0.125)] {
                let (_, previous) = write(&[CellEdit::new(row, 0, "x")], before).remove(0);
                let back = CellEdit {
                    numbers: Some(before.numbers()),
                    ..CellEdit::new(row, 0, previous.clone())
                };
                let (value, _) = write(&[back], now).remove(0);
                assert_eq!(value.as_f64(), Some(old), "{previous}: {from}, then {to}");
            }
        }
    }
}

/// Numbers come from an agent as JSON and go to it with a `.`: byte for byte the same, wherever the
/// person is who looks at the workbook.
#[test]
fn what_an_agent_reads_and_writes_does_not_know_the_signs_of_the_person() {
    use amba_office::xlsx::{apply::apply_ops, ops::Op, read, Workbook as Package};
    let ops = json!([{ "op": "set_cells", "sheet": "Data", "cells": [
        { "ref": "A1", "value": 1234.5 }, { "ref": "B1", "value": "1.234" },
        { "ref": "B2", "value": "1,234" }, { "ref": "B3", "formula": "A1*1.5" },
    ] }]);
    let ops: Vec<Op> = serde_json::from_value(ops).unwrap();
    // One file for all: a new one has the second it was made in.
    let file = book();
    let mut answers = Vec::new();
    for name in ["en", "vi", "de-CH"] {
        // The person looks at the file first, and edits a cell of it.
        let view = ViewWorkbook::from_bytes(file.clone()).unwrap();
        let sheet = view.sheet("Data").unwrap();
        let table = view.style_table(at(name)).unwrap();
        assert_eq!(table.format_options().locale, at(name));
        typed(&view, &sheet, "Data", &[CellEdit::new(0, 0, "1")], at(name)).unwrap();

        let mut wb = Package::open(file.clone()).unwrap();
        let said = apply_ops(&mut wb, &ops).unwrap().1;
        let after = wb.save().unwrap();
        let after_view = ViewWorkbook::from_bytes(after.clone()).unwrap();
        after_view.style_table(at(name)).unwrap();
        let changed = amba_office::xlsx::cell_diff::cell_diff_workbooks(&view, &after_view);
        let changed = changed.unwrap();
        assert_eq!(changed, cell_diff(&file, &after).unwrap());
        let mut again = Package::open(after.clone()).unwrap();
        let summary = again.inspect(Some(("Data", "A1:B4"))).unwrap();
        let cells = read::Workbook::from_bytes(after.clone()).unwrap();
        let cells = cells.sheet("Data", read::Formulas::Cached).unwrap();
        let texts: Vec<String> = cells.cells().map(|c| cells.display_text(&c)).collect();
        answers.push((after, format!("{said:?} {summary} {changed:?} {texts:?}")));
    }
    assert!(answers[0].1.contains("1234.5"));
    assert!(answers.iter().all(|a| *a == answers[0]));
}

/// The person's signs do not touch what is read by its look from the clipboard of another program.
#[test]
fn a_pasted_text_is_read_as_one() {
    let read = |text: &str, name| {
        let opts = FormatOptions {
            locale: at(name),
            ..FormatOptions::default()
        };
        cell_spec_from("A1", text, &opts, InputClass::General, InputSource::Pasted).0["value"]
            .clone()
    };
    assert_eq!(read("454,800", "vi"), json!(454_800.0));
    assert_eq!(read("454,8", "vi"), json!(454.8));
    assert_eq!(read("454,800", "de-CH"), json!(454_800.0));
    assert_eq!(read("1.234", "vi"), json!(1234.0));
    assert_eq!(read("1.234", "en"), json!(1.234));
}
