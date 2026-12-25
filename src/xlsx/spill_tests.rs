//! Dynamic arrays through the engine (F-spill): typed formulas spill, a typed-over cell
//! blocks them (`#SPILL!`), `A1#` follows them, and the file is what Excel writes: an anchor
//! `<f t="array" ref cm>` plus plain cached cells and `xl/metadata.xml` (XLDAPR).

use serde_json::json;

use crate::xlsx::test_support::{part_text, run, try_run};
use crate::xlsx::view::{CellValue, ViewWorkbook};

fn blank() -> Vec<u8> {
    let mut wb = rust_xlsxwriter::Workbook::new();
    let ws = wb.add_worksheet().set_name("S").unwrap();
    for (r, v) in [5.0, 1.0, 5.0, 3.0].iter().enumerate() {
        ws.write_number(r as u32, 3, *v).unwrap();
    }
    wb.save_to_buffer().unwrap()
}

fn edit(bytes: &[u8], ops: serde_json::Value) -> Vec<u8> {
    run(bytes, ops).0.bytes
}

fn set(bytes: &[u8], cells: serde_json::Value) -> Vec<u8> {
    edit(
        bytes,
        json!([{ "op": "set_cells", "sheet": "S", "cells": cells }]),
    )
}

fn value(bytes: &[u8], row: u32, col: u32) -> String {
    let v = ViewWorkbook::from_bytes(bytes.to_vec()).unwrap();
    let s = v.sheet("S").unwrap();
    match s.cell(row, col).map(|c| c.value) {
        Some(CellValue::Number(n)) => n.to_string(),
        Some(CellValue::Text(t)) => t.to_string(),
        Some(CellValue::Error(e)) => e.to_string(),
        Some(CellValue::Bool(b)) => b.to_string(),
        _ => String::new(),
    }
}

fn column(bytes: &[u8], col: u32, rows: u32) -> Vec<String> {
    (0..rows).map(|r| value(bytes, r, col)).collect()
}

#[test]
fn a_typed_sequence_spills_and_is_stored_as_excel_stores_it() {
    let out = set(
        &blank(),
        json!([{ "ref": "A1", "formula": "=SEQUENCE(3)" }]),
    );
    assert_eq!(column(&out, 0, 4), ["1", "2", "3", ""]);
    let xml = part_text(&out, "xl/worksheets/sheet1.xml");
    assert!(
        xml.contains(r#"cm="1"><f t="array" ref="A1:A3">_xlfn.SEQUENCE(3)</f><v>1</v></c>"#),
        "{xml}"
    );
    assert!(xml.contains(r#"<c r="A2"><v>2</v></c>"#), "{xml}");
    assert!(xml.contains(r#"<c r="A3"><v>3</v></c>"#), "{xml}");
    let meta = part_text(&out, "xl/metadata.xml");
    assert!(
        meta.contains(r#"name="XLDAPR""#) && meta.contains("fDynamic=\"1\""),
        "{meta}"
    );
    assert!(
        meta.contains(r#"<cellMetadata count="1"><bk><rc t="1" v="0"/>"#),
        "{meta}"
    );
    assert!(part_text(&out, "xl/_rels/workbook.xml.rels").contains("sheetMetadata"));
    assert!(part_text(&out, "[Content_Types].xml").contains("sheetMetadata+xml"));
    // The formula bar shows the formula without the prefix; the spilled cells have none.
    let v = ViewWorkbook::from_bytes(out).unwrap();
    let s = v.sheet("S").unwrap();
    assert_eq!(
        s.cell(0, 0)
            .unwrap()
            .formula
            .map(|f| f.to_string())
            .as_deref(),
        Some("SEQUENCE(3)")
    );
    assert!(s.cell(1, 0).unwrap().formula.is_none());
}

#[test]
fn a_value_typed_into_the_range_blocks_it_and_deleting_it_brings_the_spill_back() {
    let spilled = set(
        &blank(),
        json!([{ "ref": "A1", "formula": "=SEQUENCE(3)" }]),
    );
    let blocked = set(&spilled, json!([{ "ref": "A2", "value": 7 }]));
    assert_eq!(
        column(&blocked, 0, 3),
        ["#SPILL!", "7", ""],
        "A3 was part of the spill"
    );
    let xml = part_text(&blocked, "xl/worksheets/sheet1.xml");
    assert!(
        xml.contains(r#"t="e" cm="1"><f t="array" ref="A1">"#),
        "{xml}"
    );
    assert!(xml.contains("<v>#SPILL!</v>"), "{xml}");

    let back = edit(
        &blocked,
        json!([{ "op": "clear_cells", "sheet": "S", "range": "A2" }]),
    );
    assert_eq!(column(&back, 0, 4), ["1", "2", "3", ""]);
    assert!(part_text(&back, "xl/worksheets/sheet1.xml").contains(r#"ref="A1:A3""#));
}

#[test]
fn the_spill_follows_its_inputs_and_shrinks() {
    let book = set(
        &blank(),
        json!([{ "ref": "F1", "formula": "=FILTER(D1:D4,D1:D4>2)" }]),
    );
    assert_eq!(column(&book, 5, 5), ["5", "5", "3", "", ""]);
    let more = set(&book, json!([{ "ref": "D1", "value": 0 }]));
    assert_eq!(column(&more, 5, 5), ["5", "3", "", "", ""]);
    let xml = part_text(&more, "xl/worksheets/sheet1.xml");
    assert!(xml.contains(r#"ref="F1:F2""#), "{xml}");
}

#[test]
fn rewriting_the_anchor_removes_what_it_spilled() {
    let spilled = set(
        &blank(),
        json!([{ "ref": "A1", "formula": "=SEQUENCE(3)" }]),
    );
    let out = set(&spilled, json!([{ "ref": "A1", "value": 9 }]));
    assert_eq!(column(&out, 0, 4), ["9", "", "", ""]);
    let xml = part_text(&out, "xl/worksheets/sheet1.xml");
    assert!(!xml.contains("cm="), "{xml}");
}

#[test]
fn a_spill_reference_is_stored_as_anchorarray_and_follows_the_spill() {
    let book = set(
        &blank(),
        json!([
            { "ref": "A1", "formula": "=SORT(D1:D4)" },
            { "ref": "C1", "formula": "=SUM(A1#)" },
            { "ref": "B1", "formula": "=A1#*2" }
        ]),
    );
    assert_eq!(column(&book, 0, 4), ["1", "3", "5", "5"]);
    assert_eq!(value(&book, 0, 2), "14");
    assert_eq!(column(&book, 1, 4), ["2", "6", "10", "10"]);
    let xml = part_text(&book, "xl/worksheets/sheet1.xml");
    assert!(xml.contains("<f>SUM(_xlfn.ANCHORARRAY(A1))</f>"), "{xml}");
    let v = ViewWorkbook::from_bytes(book).unwrap();
    assert_eq!(
        v.sheet("S")
            .unwrap()
            .cell(0, 2)
            .unwrap()
            .formula
            .map(|f| f.to_string())
            .as_deref(),
        Some("SUM(A1#)")
    );
}

/// A workbook as Excel saves a spill: an anchor with `cm`, cached values below it and its
/// own metadata part. Its values are kept; a changed input changes the spill.
#[test]
fn a_spill_read_from_a_file_is_kept_and_recalculated() {
    let input = set(
        &blank(),
        json!([{ "ref": "A1", "formula": "=SORT(D1:D4,1,-1)" }]),
    );
    let before = column(&input, 0, 4);
    assert_eq!(before, ["5", "5", "3", "1"]);
    let meta = part_text(&input, "xl/metadata.xml");
    // An untouched sheet keeps its bytes; metadata.xml stays as it is when another cell changes.
    let out = set(&input, json!([{ "ref": "H1", "value": 1 }]));
    assert_eq!(column(&out, 0, 4), before);
    assert_eq!(part_text(&out, "xl/metadata.xml"), meta);
    assert_eq!(
        part_text(&out, "xl/worksheets/sheet1.xml")
            .matches("cm=\"1\"")
            .count(),
        1
    );
    let grown = set(&out, json!([{ "ref": "D2", "value": 9 }]));
    assert_eq!(column(&grown, 0, 4), ["9", "5", "5", "3"]);
}

#[test]
fn a_multi_column_xlookup_spills_its_row() {
    let mut wb = rust_xlsxwriter::Workbook::new();
    let ws = wb.add_worksheet().set_name("S").unwrap();
    for (r, (k, a, b)) in [("x", 1.0, 2.0), ("y", 3.0, 4.0)].iter().enumerate() {
        ws.write_string(r as u32, 0, *k).unwrap();
        ws.write_number(r as u32, 1, *a).unwrap();
        ws.write_number(r as u32, 2, *b).unwrap();
    }
    let out = set(
        &wb.save_to_buffer().unwrap(),
        json!([{ "ref": "E1", "formula": "=XLOOKUP(\"y\",A1:A2,B1:C2)" }]),
    );
    assert_eq!(
        (value(&out, 0, 4), value(&out, 0, 5)),
        ("3".into(), "4".into())
    );
    let xml = part_text(&out, "xl/worksheets/sheet1.xml");
    assert!(xml.contains(r#"ref="E1:F1""#), "{xml}");
}

/// A workbook that already has a `metadata.xml` (rich values of another feature) keeps it;
/// the dynamic-array type is added next to it and `cm` points at the new entry.
#[test]
fn existing_metadata_is_kept_and_extended() {
    use crate::verifier::package::Package;
    let mut p = Package::open(blank()).unwrap();
    p.write(
        "xl/metadata.xml",
        br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<metadata xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><metadataTypes count="1"><metadataType name="XLRICHVALUE" minSupportedVersion="120000"/></metadataTypes><futureMetadata name="XLRICHVALUE" count="1"><bk/></futureMetadata><valueMetadata count="1"><bk><rc t="1" v="0"/></bk></valueMetadata></metadata>"#
            .to_vec(),
    );
    let input = p.save().unwrap();
    let out = set(&input, json!([{ "ref": "A1", "formula": "=SEQUENCE(2)" }]));
    let meta = part_text(&out, "xl/metadata.xml");
    assert!(
        meta.contains("XLRICHVALUE") && meta.contains(r#"<valueMetadata count="1">"#),
        "{meta}"
    );
    assert!(meta.contains(r#"<metadataTypes count="2">"#), "{meta}");
    assert!(
        meta.contains(r#"<cellMetadata count="1"><bk><rc t="2" v="0"/>"#),
        "{meta}"
    );
    // The sections stay in the schema's order.
    let at = |k: &str| meta.find(k).unwrap_or_else(|| panic!("{k} in {meta}"));
    assert!(
        at("<metadataTypes") < at("<futureMetadata name=\"XLDAPR\"")
            || at("<metadataTypes") < at("<cellMetadata")
    );
    assert!(at("<cellMetadata") < at("<valueMetadata"), "{meta}");
    assert!(part_text(&out, "xl/worksheets/sheet1.xml").contains(r#"cm="1""#));
}

/// `A1#` over a spill the file already holds (an anchor that is not evaluated again) reads the
/// whole range, not just the anchor.
#[test]
fn a_hash_reads_a_spill_that_is_already_in_the_file() {
    let spilled = set(
        &blank(),
        json!([{ "ref": "A1", "formula": "=SEQUENCE(4)" }]),
    );
    let out = set(
        &spilled,
        json!([
            { "ref": "F1", "formula": "=SUM(A1#)" },
            { "ref": "F2", "formula": "=ROWS(A1#)" }
        ]),
    );
    assert_eq!(
        (value(&out, 0, 5), value(&out, 1, 5)),
        ("10".into(), "4".into())
    );
}

/// `IFERROR(FILTER(…))` spills like FILTER and is stored as Excel 365 stores it;
/// with nothing to show it keeps the fallback in one cell, still marked as a dynamic array.
#[test]
fn iferror_around_filter_spills_and_keeps_its_markup() {
    let out = set(
        &blank(),
        json!([{ "ref": "F1", "formula": "=IFERROR(FILTER(D1:D4,D1:D4>2),\"none\")" }]),
    );
    assert_eq!(column(&out, 5, 4), ["5", "5", "3", ""]);
    let xml = part_text(&out, "xl/worksheets/sheet1.xml");
    let f = r#"cm="1"><f t="array" ref="F1:F3">IFERROR(_xlfn._xlws.FILTER(D1:D4,D1:D4&gt;2),"#;
    assert!(xml.contains(f), "{xml}");

    let none = set(
        &out,
        json!([{ "ref": "F1", "formula": "=IFERROR(FILTER(D1:D4,D1:D4>100),\"none\")" }]),
    );
    assert_eq!(column(&none, 5, 3), ["none", "", ""]);
    let xml = part_text(&none, "xl/worksheets/sheet1.xml");
    assert!(xml.contains(r#"cm="1"><f t="array" ref="F1">"#), "{xml}");
}

/// Array arithmetic keeps its error elements in place (`t="e"`), and aggregates read it.
#[test]
fn array_arithmetic_writes_error_elements_and_aggregates_read_it() {
    let out = set(
        &blank(),
        json!([
            { "ref": "G1", "formula": "=10/(D1:D4-1)" },
            { "ref": "H1", "formula": "=SUM(D1:D4*2)" },
            { "ref": "H2", "formula": "=COUNT(10/(D1:D4-1))" },
            { "ref": "H3", "formula": "=SUM(IFERROR(10/(D1:D4-1),0))" }
        ]),
    );
    assert_eq!(column(&out, 6, 4), ["2.5", "#DIV/0!", "2.5", "5"]);
    assert_eq!(column(&out, 7, 3), ["28", "3", "10"]);
    let xml = part_text(&out, "xl/worksheets/sheet1.xml");
    assert!(
        xml.contains(r#"<c r="G2" t="e"><v>#DIV/0!</v></c>"#),
        "{xml}"
    );
    assert!(xml.contains(r#"ref="G1:G4""#), "{xml}");
    // Aggregates over what is calculated from a range are arrays of one cell. Stored plain, a
    // spreadsheet reads the cell of their own row.
    assert!(
        xml.contains(r#"cm="1"><f t="array" ref="H1">SUM(D1:D4*2)</f><v>28</v>"#),
        "{xml}"
    );
}

/// A typed `IFERROR(XLOOKUP(…))` with a one-cell result is stored as a dynamic
/// array, like `IFERROR(FILTER(…))`; a bare one-cell `XLOOKUP` stays a plain formula.
#[test]
fn a_wrapped_one_cell_xlookup_is_stored_as_a_dynamic_array() {
    let out = set(
        &blank(),
        json!([
            { "ref": "F1", "formula": "=IFERROR(XLOOKUP(3,D1:D4,D1:D4*2),\"-\")" },
            { "ref": "F2", "formula": "=IFERROR(XLOOKUP(9,D1:D4,D1:D4),\"-\")" },
            { "ref": "F3", "formula": "=XLOOKUP(1,D1:D4,D1:D4)" }
        ]),
    );
    assert_eq!(column(&out, 5, 3), ["6", "-", "1"]);
    let xml = part_text(&out, "xl/worksheets/sheet1.xml");
    assert!(xml.contains(r#"cm="1"><f t="array" ref="F1">"#), "{xml}");
    assert!(xml.contains(r#"cm="1"><f t="array" ref="F2">"#), "{xml}");
    assert!(xml.contains("<f>_xlfn.XLOOKUP(1,D1:D4,D1:D4)</f>"), "{xml}");
}

/// x-edit-sweep (kpi): a spill whose function the evaluator lacks (TAKE) keeps its range and
/// cached values when an input changes. It used to shrink to the anchor and lose the spilled
/// cells on any edit of the workbook, so ⌘Z could not bring them back.
#[test]
fn a_spill_the_evaluator_cannot_compute_keeps_its_range_and_values() {
    let mut wb = rust_xlsxwriter::Workbook::new();
    let ws = wb.add_worksheet().set_name("S").unwrap();
    for (r, v) in [5.0, 1.0, 5.0, 3.0].iter().enumerate() {
        ws.write_number(r as u32, 3, *v).unwrap();
    }
    ws.write_dynamic_array_formula(
        0,
        0,
        2,
        0,
        rust_xlsxwriter::Formula::new("=TAKE(SORT(D1:D4,,-1),3)").set_result("5"),
    )
    .unwrap();
    ws.write_number(1, 0, 5.0).unwrap();
    ws.write_number(2, 0, 3.0).unwrap();
    let input = wb.save_to_buffer().unwrap();
    let out = set(&input, json!([{ "ref": "D2", "value": 2 }]));
    let xml = part_text(&out, "xl/worksheets/sheet1.xml");
    assert!(xml.contains(r#"ref="A1:A3""#), "{xml}");
    assert_eq!(column(&out, 0, 3), ["5", "5", "3"]);
}

/// The cells such a spill filled have no value here either: a formula that reads them keeps the one
/// the file has. It was calculated as if they were empty.
#[test]
fn a_formula_over_a_spill_that_is_not_computed_keeps_its_value() {
    let mut wb = rust_xlsxwriter::Workbook::new();
    let ws = wb.add_worksheet().set_name("S").unwrap();
    for (r, v) in [5.0, 1.0, 5.0, 3.0].iter().enumerate() {
        ws.write_number(r as u32, 3, *v).unwrap();
    }
    let formula = |f: &str, v: &str| rust_xlsxwriter::Formula::new(f).set_result(v);
    let take = formula("=TAKE(D1:D4,3)", "5");
    ws.write_dynamic_array_formula(0, 0, 2, 0, take).unwrap();
    ws.write_number(1, 0, 1.0).unwrap();
    ws.write_number(2, 0, 5.0).unwrap();
    for (r, (f, v)) in [
        ("=SUM(A2:A3)", "6"),
        ("=A3*2", "10"),
        ("=COUNTA(A2:A3)", "2"),
        ("=F1+1", "7"),
        ("=SUM(D1:D4)", "14"),
        ("=SUM(A4:A9)", "0"),
    ]
    .iter()
    .enumerate()
    {
        ws.write_formula(r as u32, 5, formula(f, v)).unwrap();
    }
    let other = wb.add_worksheet().set_name("T").unwrap();
    other
        .write_formula(0, 0, formula("=SUM(S!A2:A3)", "6"))
        .unwrap();
    let input = wb.save_to_buffer().unwrap();
    let out = set(&input, json!([{ "ref": "D2", "value": 2 }]));
    assert_eq!(column(&out, 5, 6), ["6", "10", "2", "7", "15", "0"]);
    assert_eq!(column(&out, 0, 3), ["5", "1", "5"]);
    let xml = part_text(&out, "xl/worksheets/sheet2.xml");
    assert!(xml.contains("<v>6</v>"), "{xml}");
}

/// Merged cells take no array formula: the edit is refused, with all such cells.
#[test]
fn a_typed_array_formula_in_merged_cells_is_refused() {
    let merge = |range: &str| json!({ "op": "merge_cells", "sheet": "S", "range": range });
    let input = edit(&blank(), json!([merge("A1:B1"), merge("A3:B4")]));
    let typed = |cells: serde_json::Value| {
        try_run(
            &input,
            json!([{ "op": "set_cells", "sheet": "S", "cells": cells }]),
        )
    };
    let refused = typed(json!([
        { "ref": "A1", "formula": "=SUM(D1:D4*2)" },
        { "ref": "A2", "formula": "=SUM(D1:D4*3)" },
        { "ref": "A3", "formula": "=SUM(D1:D4*4)" },
    ]));
    let e = refused.err().expect("refused");
    assert!(e.starts_with("S!A1, S!A3: "), "{e}");
    assert!(e.contains("not merged") && e.contains("SUMPRODUCT"), "{e}");
    let many: Vec<_> = (1..=23)
        .map(|r| json!({ "op": "merge_cells", "sheet": "S", "range": format!("F{r}:G{r}") }))
        .chain([json!({ "op": "set_cells", "sheet": "S", "cells": (1..=23)
            .map(|r| json!({ "ref": format!("F{r}"), "formula": "=SUM(D1:D4*2)" }))
            .collect::<Vec<_>>() })])
        .collect();
    let e = try_run(&input, json!(many)).err().expect("refused");
    assert!(e.contains("S!F20 and 3 more: "), "{e}");

    // What needs no array is written there as before.
    let out = typed(json!([
        { "ref": "A1", "formula": "=SUMPRODUCT(D1:D4*2)" },
        { "ref": "A3", "formula": "=IFERROR(XLOOKUP(1,D1:D4,D1:D4),0)" },
    ]))
    .unwrap()
    .bytes;
    assert_eq!([value(&out, 0, 0), value(&out, 2, 0)], ["28", "1"]);
}

/// Stored plain, a spreadsheet would take one row of the ranges: a typed formula that needs an array
/// is one although it has no value here, and the next edit keeps it.
#[test]
fn a_typed_array_formula_that_is_not_calculated_is_stored_as_one() {
    let formulas = [
        "GEOMEAN(IF(D1:D4>2,D1:D4))",
        "TRIMMEAN(D1:D4*2,1)",
        "UNIQUE(TAKE(D1:D4,2))",
        // `#N/A`, but not for certain: no error is saved.
        "INDEX(D1:D4,MATCH(1,(D1:D4=9)*1,0))",
    ];
    let cells: Vec<_> = (1..)
        .zip(formulas)
        .map(|(r, f)| json!({ "ref": format!("F{r}"), "formula": format!("={f}") }))
        .chain([
            json!({ "ref": "F5", "formula": "=GEOMEAN(D1:D4)" }),
            json!({ "ref": "F6", "formula": "=FORECAST(SUM(D1:D4*2),D1:D4)" }),
        ])
        .collect();
    let ops = json!([{ "op": "set_cells", "sheet": "S", "cells": cells }]);
    let edited = run(&blank(), ops).0;
    assert_eq!(edited.recalc.unresolved_total, 6, "{:?}", edited.recalc);
    let again = set(&edited.bytes, json!([{ "ref": "D2", "value": 4 }]));
    for bytes in [&edited.bytes, &again] {
        let xml = part_text(bytes, "xl/worksheets/sheet1.xml");
        let cell = |at: &str| {
            let from = xml.find(&format!(r#"<c r="{at}""#)).unwrap();
            xml[from..from + xml[from..].find("</c>").unwrap()].to_string()
        };
        for (r, f) in (1..).zip(formulas) {
            let f = f
                .replace('>', "&gt;")
                .replace("UNIQUE(TAKE", "_xlfn.UNIQUE(_xlfn.TAKE");
            let at = format!("F{r}");
            let seen = cell(&at);
            let array = format!(r#" cm="1"><f t="array" ref="{at}">{f}</f>"#);
            assert!(seen.contains(&array), "{seen}");
            // An array the file has already gets its error, as before.
            if r < 4 || std::ptr::eq(bytes, &edited.bytes) {
                assert!(
                    seen.ends_with(&array) && !seen.contains("t=\"e\""),
                    "{seen}"
                );
            }
        }
        for at in ["F5", "F6"] {
            let seen = cell(at);
            assert!(seen.contains("<f>") && !seen.contains("cm="), "{seen}");
        }
    }
    // In merged cells it is refused like any other.
    let ops = json!([
        { "op": "merge_cells", "sheet": "S", "range": "F1:G1" },
        { "op": "set_cells", "sheet": "S", "cells": [{ "ref": "F1", "formula": "=GEOMEAN(IF(D1:D4>2,D1:D4))" }] },
    ]);
    let e = try_run(&blank(), ops).err().expect("refused");
    assert!(e.starts_with("S!F1: "), "{e}");
}
