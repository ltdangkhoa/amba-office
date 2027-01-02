//! Formulas an older file stores plain (`<f>` without `t="array"`) over ranges where one value is
//! needed: after an edit they have the value of their own row, their readers too, and they fill no
//! other cell. The values are worked out by the rule, not measured in a spreadsheet.

use serde_json::json;

use crate::verifier::package::Package;
use crate::xlsx::cell_patch::edit_cells_fast;
use crate::xlsx::ops::parse_ops;
use crate::xlsx::test_support::{part_text, run, saved_value};
use crate::xlsx::view::ViewWorkbook;

pub(super) const SHEET: &str = "xl/worksheets/sheet1.xml";

/// Sheet `S`: A2 to A10 are 2 to 10, B2 to B10 ten times that, and `cells` in columns D and E.
pub(super) fn book(cells: &[(&str, &str)]) -> Vec<u8> {
    let mut wb = rust_xlsxwriter::Workbook::new();
    wb.add_worksheet().set_name("S").unwrap();
    let mut p = Package::open(crate::xlsx::test_support::as_saved(
        wb.save_to_buffer().unwrap(),
    ))
    .unwrap();
    let mut rows = String::new();
    for r in 1..=12 {
        let mut own: Vec<_> = cells
            .iter()
            .filter(|(at, _)| at[1..] == r.to_string())
            .collect();
        own.sort();
        let own: String = own
            .iter()
            .map(|(at, inner)| format!(r#"<c r="{at}"{inner}</c>"#))
            .collect();
        let data = match r {
            2..=10 => format!(
                r#"<c r="A{r}"><v>{r}</v></c><c r="B{r}"><v>{}</v></c>"#,
                r * 10
            ),
            _ => String::new(),
        };
        rows += &format!(r#"<row r="{r}">{data}{own}</row>"#);
    }
    p.write(
        SHEET,
        format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData>{rows}</sheetData></worksheet>"#)
            .into_bytes(),
    );
    p.save().unwrap()
}

/// The sheet after `n` is written into `cell`: by the whole engine, and by the splice.
pub(super) fn edited(input: &[u8], cell: &str, n: i32) -> [Vec<u8>; 2] {
    let ops = json!([{ "op": "set_cells", "sheet": "S", "cells": [{ "ref": cell, "value": n }] }]);
    let fast = edit_cells_fast(input, &parse_ops(&ops).unwrap()).unwrap();
    let fast = fast.expect("such an edit is spliced").bytes;
    [run(input, ops).0.bytes, fast]
}

pub(super) fn saved(bytes: &[u8], cells: &[&str]) -> Vec<String> {
    let value = |at: &&str| saved_value(bytes, SHEET, at);
    cells.iter().map(value).collect()
}

#[test]
fn a_plain_formula_and_its_readers_have_the_value_of_the_own_row() {
    let input = book(&[
        ("D1", "><f>E5+1</f><v>11</v>"),
        ("E5", "><f>$A$2:$A$10*2</f><v>10</v>"),
        ("D6", "><f>SUMPRODUCT($A$2:$A$10*2)</f><v>108</v>"),
        ("D7", "><f>SUM($A$2:$A$10)</f><v>54</v>"),
        ("D8", "><f>VLOOKUP($A$2:$A$10,$A$2:$B$10,2,0)</f><v>80</v>"),
    ]);
    for out in edited(&input, "A5", 7) {
        assert_eq!(
            saved(&out, &["E5", "D1", "D6", "D7"]),
            ["14", "15", "112", "56"]
        );
        let xml = part_text(&out, SHEET);
        assert!(!xml.contains(r#"t="array""#), "{xml}");
        assert!(!xml.contains("E6"), "{xml}");
    }
    for out in edited(&input, "B8", 1) {
        assert_eq!(saved(&out, &["D8"]), ["1"]);
    }
}

/// The cell below is no obstacle: such a formula fills none.
#[test]
fn a_column_of_plain_formulas_over_the_same_range() {
    let input = book(&[
        ("E4", "><f>$A$2:$A$10*2</f><v>8</v>"),
        ("E5", "><f>$A$2:$A$10*2</f><v>10</v>"),
        ("D5", "><f>E4+E5</f><v>18</v>"),
    ]);
    for out in edited(&input, "A5", 7) {
        assert_eq!(saved(&out, &["E4", "E5", "D5"]), ["8", "14", "22"]);
    }
}

/// Beside no cell of the range a spreadsheet has an error, and it stays; so does the value of a
/// formula where it is not certain what is taken, and that of its reader.
#[test]
fn a_plain_formula_without_a_certain_value_keeps_the_saved_one() {
    let input = book(&[
        ("E12", r##" t="e"><f>$A$2:$A$10*2</f><v>#VALUE!</v>"##),
        ("D4", "><f>SUM(IF($A$2:$A$10>1,$A$2:$A$10))</f><v>54</v>"),
        ("E4", "><f>D4+1</f><v>55</v>"),
        // The right total of the whole range, as files are stored that other programs wrote.
        ("D5", "><f>SUM($A$2:$A$10*$B$2:$B$10)</f><v>3840</v>"),
        ("D6", "><f>IF(D5>1,D5,0)</f><v>3840</v>"),
    ]);
    for out in edited(&input, "A5", 7) {
        assert_eq!(saved(&out, &["E12", "D4", "E4"]), ["#VALUE!", "54", "55"]);
        assert_eq!(saved(&out, &["D5", "D6"]), ["3840", "3840"]);
        let xml = part_text(&out, SHEET);
        assert!(!xml.contains(r#"t="array""#), "{xml}");
    }
}

/// With a test of one cell it is certain that the whole range is taken.
#[test]
fn a_range_picked_by_one_cell_is_calculated() {
    let pick = r#"><f>SUM(IF($A$4&gt;3,$A$2:$A$10,$B$2:$B$10))</f><v>54</v>"#;
    let input = book(&[("D4", pick)]);
    for out in edited(&input, "A5", 7) {
        assert_eq!(saved(&out, &["D4"]), ["56"]);
    }
    for out in edited(&input, "A4", 1) {
        assert_eq!(saved(&out, &["D4"]), ["540"]);
    }
}

/// Without a saved value a formula of the file is as plain as with one: it has the value of the own
/// row, or none.
#[test]
fn a_plain_formula_without_a_saved_value_is_no_array() {
    let input = book(&[
        ("E4", "><f>$A$2:$A$10*2</f>"),
        ("E5", "><f>$A$2:$A$10*2</f><v></v>"),
        ("D5", "><f>SUM($A$2:$A$10*2)</f>"),
    ]);
    let (package, stats) = crate::xlsx::recalc::recalc_package(input.clone()).unwrap();
    assert_eq!(saved(&package, &["E4", "E5"]), ["8", "10"]);
    assert_eq!(stats.unresolved_total, 1, "{stats:?}");
    assert!(stats.unresolved[0].starts_with("S!D5"), "{stats:?}");
    // The reason says what to write instead.
    let left = &stats.unresolved_cells[0];
    assert_eq!(
        (&*left.cell, &*left.reason),
        ("S!D5", crate::evaluator::UNSURE_RANGE)
    );
    assert!(left.reason.contains("SUMPRODUCT"), "{stats:?}");
    let [whole, fast] = edited(&input, "A5", 7);
    for out in [package, whole, fast] {
        let xml = part_text(&out, SHEET);
        assert!(!xml.contains(r#"t="array""#), "{xml}");
        assert!(!xml.contains("E6"), "{xml}");
        assert!(!xml.contains("SUM($A$2:$A$10*2)</f><v>"), "{xml}");
    }
}

/// Sorted, a plain formula is one still, and has the value of the row it comes to.
#[test]
fn sorted_formulas_stay_plain() {
    let cells: Vec<(String, String)> = (2..=10)
        .map(|r| {
            let f = format!("><f>$A$2:$A$10*2</f><v>{}</v>", r * 2);
            (format!("D{r}"), f)
        })
        .collect();
    let cells: Vec<(&str, &str)> = cells.iter().map(|(a, f)| (&**a, &**f)).collect();
    let ops = json!([{ "op": "sort_range", "sheet": "S", "range": "A2:D10", "key": "A",
        "descending": true, "header": false }]);
    let out = run(&book(&cells), ops).0.bytes;
    assert_eq!(
        saved(&out, &["A2", "D2", "D9", "D10"]),
        ["10", "20", "6", "4"]
    );
    let xml = part_text(&out, SHEET);
    assert!(
        !xml.contains(r#"t="array""#) && !xml.contains("SPILL"),
        "{xml}"
    );
}

/// A row added to a list takes the formula of the row above in the form it has there.
#[test]
fn filled_formulas_have_the_form_of_their_source() {
    let rows = json!([{ "op": "append_rows", "sheet": "S", "after_last_row_of": "A2:D10",
        "totals_row": "none", "rows": [[11, 110]] }]);
    let plain = book(&[("D10", "><f>$A$2:$A$10*2</f><v>20</v>")]);
    let out = run(&plain, rows.clone()).0.bytes;
    let xml = part_text(&out, SHEET);
    assert!(xml.contains(r#"<c r="D11"><f>"#), "{xml}");
    assert!(
        !xml.contains(r#"t="array""#) && !xml.contains("SPILL"),
        "{xml}"
    );
    let array = r#" cm="1"><f t="array" ref="D10">SUM($A$2:$A$10*2)</f><v>108</v>"#;
    let out = run(&book(&[("D10", array)]), rows).0.bytes;
    assert!(part_text(&out, SHEET).contains(r#"<f t="array" ref="D11">"#));
}

/// The mark of a formula typed in a batch goes with its cell, and is in no file.
#[test]
fn a_formula_typed_and_moved_in_one_batch_is_an_array() {
    let ops = json!([
        { "op": "set_cells", "sheet": "S", "cells": [
            { "ref": "E5", "formula": "=SUM($A$2:$A$10*2)" }, { "ref": "E6", "formula": "=A6+1" }
        ] },
        { "op": "insert_rows", "sheet": "S", "before": 3, "count": 1 },
        { "op": "copy_sheet", "from": "S", "name": "T" }
    ]);
    let out = run(&book(&[]), ops).0.bytes;
    for part in [SHEET, "xl/worksheets/sheet2.xml"] {
        let xml = part_text(&out, part);
        let array = r#"<f t="array" ref="E6">SUM($A$2:$A$11*2)</f><v>108</v>"#;
        assert!(xml.contains(array), "{part}: {xml}");
        assert!(xml.contains("<f>A7+1</f><v>7</v>"), "{part}: {xml}");
        assert!(!xml.contains("typed"), "{part}: {xml}");
    }
}

#[test]
fn a_sheet_with_a_typed_formula_can_be_deleted_in_the_same_batch() {
    let ops = json!([
        { "op": "copy_sheet", "from": "S", "name": "T" },
        { "op": "set_cells", "sheet": "T", "cells": [{ "ref": "E5", "formula": "=SUM(A2:A10*2)" }] },
        { "op": "delete_sheet", "name": "T" }
    ]);
    let out = run(&book(&[]), ops).0.bytes;
    assert!(!part_text(&out, SHEET).contains("typed"));
}

/// A formula that is typed keeps its value over the whole range: it is stored as an array, as a
/// spreadsheet stores it. Stored plain it would have the own row's the next time.
#[test]
fn a_typed_formula_over_an_array_keeps_its_value() {
    let typed = json!([{ "op": "set_cells", "sheet": "S", "cells": [
        { "ref": "E5", "formula": "=SUM($A$2:$A$10*2)" },
        { "ref": "E6", "formula": "=SUM($A$2:$A$10)*2" }
    ] }]);
    let ops = parse_ops(&typed).unwrap();
    assert!(edit_cells_fast(&book(&[]), &ops).unwrap().is_none());
    let out = run(&book(&[]), typed).0.bytes;
    let xml = part_text(&out, SHEET);
    let array = r#"cm="1"><f t="array" ref="E5">SUM($A$2:$A$10*2)</f><v>108</v></c>"#;
    assert!(xml.contains(array), "{xml}");
    assert!(xml.contains("<f>SUM($A$2:$A$10)*2</f><v>108</v>"), "{xml}");
    let ops = json!([{ "op": "set_cells", "sheet": "S", "cells": [{ "ref": "A5", "value": 7 }] }]);
    let again = run(&out, ops).0.bytes;
    assert_eq!(saved(&again, &["E5", "E6"]), ["112", "112"]);
    let array = r#"<f t="array" ref="E5">SUM($A$2:$A$10*2)</f><v>112</v>"#;
    assert!(part_text(&again, SHEET).contains(array));
}

/// A cell saved as a logical whose formula has a number now.
#[test]
fn a_number_replaces_a_saved_logical() {
    let input = book(&[
        ("D5", r#" t="b"><f>IF(A5=5,TRUE,A5)</f><v>1</v>"#),
        ("E5", "><f>D5*2</f><v>2</v>"),
    ]);
    for out in edited(&input, "A5", 7) {
        assert_eq!(saved(&out, &["D5", "E5"]), ["7", "14"]);
        let xml = part_text(&out, SHEET);
        assert!(xml.contains(r#"<c r="D5"><f>"#), "{xml}");
    }
}

/// An error that is not sure takes the place of no saved value, in an array formula as in any other.
#[test]
fn an_array_formula_keeps_its_value_over_an_error_that_is_not_sure() {
    let array =
        |at: &str, f: &str, v: &str| format!(r#" cm="1"><f t="array" ref="{at}">{f}</f>{v}"#);
    let found = "INDEX($B$2:$B$10,MATCH(1,($A$2:$A$10=5)*1,0))";
    let cells = [
        ("D4", array("D4", found, "<v>580</v>")),
        ("D6", array("D6", "SUM($A$2:$A$10*2)", "<v>108</v>")),
        ("E4", "><f>D4+1</f><v>581</v>".to_string()),
    ];
    let cells: Vec<(&str, &str)> = cells.iter().map(|(at, c)| (*at, c.as_str())).collect();
    let set = |bytes: &[u8], cell: &str, n: i32| {
        let ops =
            json!([{ "op": "set_cells", "sheet": "S", "cells": [{ "ref": cell, "value": n }] }]);
        run(bytes, ops).0.bytes
    };
    // 5 is found nowhere now.
    let out = set(&book(&cells), "A5", 7);
    assert_eq!(saved(&out, &["D4", "E4", "D6"]), ["580", "581", "112"]);
    let xml = part_text(&out, SHEET);
    assert!(
        xml.contains(r#"<f t="array" ref="D4" ca="1">INDEX("#),
        "{xml}"
    );
    assert!(!xml.contains("#N/A"), "{xml}");
    // With a value again it is the new one.
    let out = set(&out, "A6", 5);
    assert_eq!(saved(&out, &["D4", "E4"]), ["60", "61"]);
}

/// A copy of a plain formula, by the whole engine and by the splice: it stays plain and has the value of
/// its own row. A typed one is stored as an array, the last one of two for the same cell counts.
#[test]
fn a_copied_formula_stays_plain_and_a_typed_one_does_not() {
    let input = book(&[("D5", "><f>$A$2:$A$10*2</f><v>10</v>")]);
    let formula = "$A$2:$A$10*2";
    let copy = json!({ "ref": "D7", "formula": formula, "plain": true });
    let typed = json!({ "ref": "D7", "formula": "SUM($A$2:$A$10*2)" });
    let ops =
        |cells: serde_json::Value| json!([{ "op": "set_cells", "sheet": "S", "cells": cells }]);

    let one = ops(json!([copy.clone()]));
    let fast = edit_cells_fast(&input, &parse_ops(&one).unwrap()).unwrap();
    let fast = fast.expect("such an edit is spliced").bytes;
    let twice = run(&input, ops(json!([typed.clone(), copy.clone()])))
        .0
        .bytes;
    let range = json!([{ "op": "set_range", "sheet": "S", "start": "D7",
        "rows": [[{ "formula": formula, "plain": true }]] }]);
    for out in [
        run(&input, one).0.bytes,
        fast,
        twice,
        run(&input, range).0.bytes,
    ] {
        assert_eq!(saved(&out, &["D5", "D7"]), ["10", "14"]);
        let xml = part_text(&out, SHEET);
        assert!(!xml.contains(r#"t="array""#), "{xml}");
        assert!(!xml.contains("amba-"), "{xml}");
        assert!(!xml.contains("D8"), "{xml}");
    }

    let out = run(&input, ops(json!([copy, typed]))).0.bytes;
    assert_eq!(saved(&out, &["D7"]), ["108"]);
    let wb = ViewWorkbook::from_bytes(out).unwrap();
    let s = wb.sheet("S").unwrap();
    assert!(s.holds_array(6, 3) && !s.holds_array(4, 3) && !s.holds_array(6, 0));
    let own: Vec<_> = s.array_formulas().map(|(at, r)| (at, r.last_row)).collect();
    assert_eq!(own, [((6, 3), 6)]);
}

/// An array formula of an older kind over several cells is not written. What reads it is no array and has
/// no `#SPILL!`, whether the first cell has an error or no value.
#[test]
fn a_reader_of_an_older_array_stays_a_plain_formula() {
    let array = |v: &str| format!(r#"{v}<f t="array" ref="D2:D4">1/($A$2:$A$4-2)</f>"#);
    let first = array(r#" t="e">"#) + "<v>#DIV/0!</v>";
    let with = |first: &str, saved: &str| {
        book(&[
            ("D2", first),
            ("D3", "><v>1</v>"),
            ("D4", "><v>0.5</v>"),
            ("E2", &format!("><f>D2+$A$9</f>{saved}")),
            ("E3", "><f>D3+$A$9</f><v>10</v>"),
            ("E4", "><f>IFERROR(D2,$A$9)</f><v>9</v>"),
        ])
    };
    let ops = json!([{ "op": "set_cells", "sheet": "S", "cells": [{ "ref": "A9", "value": 7 }] }]);
    let out = run(&with(&first, ""), ops).0.bytes;
    let xml = part_text(&out, SHEET);
    assert_eq!(xml.matches("t=\"array\"").count(), 1, "{xml}");
    assert!(!xml.contains("#SPILL!"), "{xml}");
    assert_eq!(saved(&out, &["E3", "E4"]), ["8", "7"]);
    let empty = with(&array(">"), "<v>3</v>");
    let (out, stats) = crate::xlsx::recalc::recalc_package(empty).unwrap();
    let xml = part_text(&out, SHEET);
    assert_eq!(xml.matches("t=\"array\"").count(), 1, "{xml}");
    assert!(!xml.contains("#SPILL!"), "{xml}");
    // The values that are saved hold, and the first one is an error: E2 has one that is not sure.
    assert_eq!(saved(&out, &["E2", "E3", "E4"]), ["3", "10", "9"]);
    assert_eq!(stats.unresolved_total, 1, "{stats:?}");
}
