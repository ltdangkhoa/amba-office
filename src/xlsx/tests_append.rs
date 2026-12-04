//! TASK-443: `append_rows` (rows above a totals row, ranges grow) and loose sheet-name
//! matching (trailing spaces, case, Unicode composition).

use rust_xlsxwriter::{Format, Workbook as Writer};
use serde_json::json;

use super::test_support::*;

#[test]
fn append_rows_goes_above_the_totals_row_and_grows_every_range() {
    let input = small_book();
    let (out, _) = run(
        &input,
        json!([{ "op": "append_rows", "sheet": "Data", "rows": [
            ["Item 5", 50, 2.5],
            ["Item 6", 60, null, { "formula": "B7*3" }]
        ] }]),
    );
    let (o, m) = (model(&input), model(&out.bytes));
    // "used" + auto: row 8 (merged note) is not a totals row, row 6 is (SUM(D2:D5)).
    assert_eq!(value(&m, "Data", "A6"), "Item 5");
    assert_eq!(
        formula(&m, "Data", "D6"),
        "B6*C6",
        "template formula filled down"
    );
    assert_eq!(formula(&m, "Data", "D7"), "B7*3", "given formula wins");
    assert_eq!(value(&m, "Data", "C7"), "", "null stays blank");
    assert_eq!(
        cell(&m, "Data", "C7").unwrap().style,
        cell(&o, "Data", "C5").unwrap().style,
        "blank cell takes the template format"
    );
    assert_eq!(
        cell(&m, "Data", "D6").unwrap().style,
        cell(&o, "Data", "D5").unwrap().style
    );
    assert_eq!(value(&m, "Data", "A8"), "Total");
    assert_eq!(formula(&m, "Data", "D8"), "SUM(D2:D7)");
    assert_eq!(formula(&m, "Summary", "B1"), "SUM(Data!B2:B7)");
    assert_eq!(formula(&m, "Summary", "B2"), "Data!D8");
    assert_eq!(
        formula(&m, "Summary", "B3"),
        "Data!B4*2",
        "single cells never grow"
    );
    let data = m.sheet("Data").unwrap();
    assert!(
        data.merges.contains("A10:C10"),
        "merge moved, not grown: {:?}",
        data.merges
    );
    assert!(
        data.cond_formats.iter().any(|c| c.starts_with("B2:B7 ")),
        "{:?}",
        data.cond_formats
    );
    assert!(
        data.validations.iter().any(|v| v.starts_with("C2:C7 ")),
        "{:?}",
        data.validations
    );
    assert_eq!(data.charts[0].series[0].2, "Data!$D$2:$D$7");
    assert_eq!(data.charts[0].series[0].1, "Data!$A$2:$A$7");
    assert!(
        out.applied[0].contains("totals row 6 is now row 8"),
        "{:?}",
        out.applied
    );
    // Cached values follow: 50*2.5 + 60*0*… → the total includes the new rows.
    let sheet = part_text(&out.bytes, "xl/worksheets/sheet1.xml");
    assert!(sheet.contains("<f>B6*C6</f><v>125</v>"), "{sheet}");
}

#[test]
fn append_rows_on_the_stock_template_with_a_merged_totals_row() {
    // TASK-442 shape: Mã | Tên | Giá vốn | Tồn kho | Thành tiền, merged TỔNG row, autofilter.
    let input = host_corpus!("fixtures/inventory/ton-kho-cn1-6-10.xlsx");
    let (out, _) = run(
        &input,
        json!([{ "op": "append_rows", "sheet": "nl ăn", "after_last_row_of": "A1:E21", "rows": [
            ["-1021", "GIO LUA 500g NL", 95000, 3]
        ] }]),
    );
    let m = model(&out.bytes);
    assert_eq!(value(&m, "NL ĂN", "A22"), "-1021", "item codes stay text");
    assert_eq!(formula(&m, "NL ĂN", "E22"), "D22*C22");
    assert_eq!(value(&m, "NL ĂN", "A23"), "TỔNG");
    assert_eq!(formula(&m, "NL ĂN", "D23"), "SUM(D2:D22)");
    assert_eq!(formula(&m, "NL ĂN", "E23"), "SUM(E2:E22)");
    let s = m.sheet("NL ĂN").unwrap();
    assert!(s.merges.contains("A23:C23"), "{:?}", s.merges);
    assert_eq!(
        m.defined_names
            .get("NL ĂN!_xlnm._FilterDatabase")
            .map(String::as_str),
        Some("'NL ĂN'!$A$1:$E$22")
    );
    assert!(
        part_text(&out.bytes, "xl/worksheets/sheet1.xml").contains(r#"<autoFilter ref="A1:E22""#)
    );
    assert!(
        out.applied[0].contains("totals row 22 is now row 23"),
        "{:?}",
        out.applied
    );
    // The drinks sheet is untouched.
    assert_eq!(
        formula(&m, "NL NƯỚC", "D10"),
        formula(&model(&input), "NL NƯỚC", "D10")
    );
}

#[test]
fn append_rows_explicit_totals_and_no_extension() {
    let input = small_book();
    let (out, _) = run(
        &input,
        json!([{ "op": "append_rows", "sheet": "Data", "after_last_row_of": "used", "totals_row": 6,
                 "extend_refs": false, "fill_formulas": false, "rows": [["Item 5", 50, 2.5]] }]),
    );
    let m = model(&out.bytes);
    assert_eq!(
        formula(&m, "Data", "D7"),
        "SUM(D2:D5)",
        "not extended on request"
    );
    assert!(cell(&m, "Data", "D6")
        .and_then(|c| c.formula.clone())
        .is_none());
    let (out, _) = run(
        &input,
        json!([{ "op": "append_rows", "sheet": "Data", "totals_row": "none", "rows": [["after the note"]] }]),
    );
    let m = model(&out.bytes);
    assert_eq!(
        value(&m, "Data", "A9"),
        "after the note",
        "no totals: after the last used row"
    );
    assert_eq!(formula(&m, "Data", "D6"), "SUM(D2:D5)");
}

#[test]
fn append_rows_refusals() {
    let input = small_book();
    let e = try_run(&input, json!([{ "op": "append_rows", "sheet": "Data", "after_last_row_of": "A1:B5", "rows": [[1, 2, 3]] }])).err().unwrap();
    assert!(e.contains("2 column(s) wide"), "{e}");
    let e = try_run(
        &input,
        json!([{ "op": "append_rows", "sheet": "Data", "rows": [] }]),
    )
    .err()
    .unwrap();
    assert!(e.contains("1–10000 rows"), "{e}");
    let e = try_run(
        &input,
        json!([{ "op": "append_rows", "sheet": "Data", "rows": [["=A1"]] }]),
    )
    .err()
    .unwrap();
    assert!(e.contains("{\"formula\""), "{e}");
    let e = try_run(&input, json!([{ "op": "append_rows", "sheet": "Data", "after_last_row_of": "A1:D5", "totals_row": 3, "rows": [[1]] }])).err().unwrap();
    assert!(e.contains("not below"), "{e}");
    let e = try_run(&input, json!([{ "op": "append_rows", "sheet": "Data", "after_last_row_of": "no such thing", "rows": [[1]] }])).err().unwrap();
    assert!(e.contains("table name or \"used\""), "{e}");
}

#[test]
fn append_rows_after_an_excel_table() {
    let input = corpus("sales_ledger.xlsx");
    let (out, _) = run(
        &input,
        json!([{ "op": "append_rows", "sheet": "Ledger", "after_last_row_of": "SalesTbl", "rows": [
            [46218, "North", "Payroll", 4, 800]
        ] }]),
    );
    let m = model(&out.bytes);
    let t = &m.sheet("Ledger").unwrap().tables;
    assert!(
        t.iter().any(|x| x.contains("ref=A1:F203")),
        "table grew through its totals row: {t:?}"
    );
    assert_eq!(value(&m, "Ledger", "B202"), "North");
    assert_eq!(
        formula(&m, "Ledger", "F202"),
        "SalesTbl[[#ThisRow],[Qty]]*SalesTbl[[#ThisRow],[Unitprice]]",
        "calculated column filled down"
    );
    assert_eq!(formula(&m, "Ledger", "D203"), "SUBTOTAL(109,[Qty])");
    assert!(
        part_text(&out.bytes, "xl/tables/table1.xml").contains(r#"<autoFilter ref="A1:F202"/>"#)
    );
}

fn spaced_book() -> Vec<u8> {
    let mut wb = Writer::new();
    let s = wb.add_worksheet().set_name("NL ĂN ").unwrap();
    s.write_string(0, 0, "Tồn kho").unwrap();
    s.write_number_with_format(1, 0, 4.5, &Format::new().set_bold())
        .unwrap();
    let t = wb.add_worksheet().set_name("Tổng hợp").unwrap();
    t.write_string(0, 0, "x").unwrap();
    wb.save_to_buffer().unwrap()
}

#[test]
fn sheet_names_match_without_surrounding_spaces_or_composition() {
    let input = spaced_book();
    // NFD "Tổng hợp" + no trailing space on "NL ĂN".
    let nfd = "To\u{302}\u{309}ng ho\u{31b}\u{323}p";
    let (out, _) = run(
        &input,
        json!([
            { "op": "set_cells", "sheet": "NL ĂN", "cells": [{ "ref": "B2", "value": 7 }] },
            { "op": "set_cells", "sheet": nfd, "cells": [{ "ref": "B1", "formula": "='NL ĂN'!A2*2" }] }
        ]),
    );
    let m = model(&out.bytes);
    assert_eq!(value(&m, "NL ĂN ", "B2"), "7");
    assert_eq!(
        formula(&m, "Tổng hợp", "B1"),
        "'NL ĂN '!A2*2",
        "reference uses the exact name"
    );
    assert!(part_text(&out.bytes, "xl/worksheets/sheet2.xml").contains("<v>9</v>"));
}

#[test]
fn ambiguous_or_unknown_sheet_names_list_the_sheets() {
    let mut wb = Writer::new();
    wb.add_worksheet().set_name("Kho ").unwrap();
    wb.add_worksheet().set_name(" Kho").unwrap();
    let input = wb.save_to_buffer().unwrap();
    let e = try_run(
        &input,
        json!([{ "op": "set_cells", "sheet": "kho", "cells": [{ "ref": "A1", "value": 1 }] }]),
    )
    .err()
    .unwrap();
    assert!(
        e.contains("ambiguous") && e.contains("'Kho '") && e.contains("' Kho'"),
        "{e}"
    );
    let e = try_run(
        &input,
        json!([{ "op": "set_cells", "sheet": "Kho 2", "cells": [{ "ref": "A1", "value": 1 }] }]),
    )
    .err()
    .unwrap();
    assert!(
        e.contains("no sheet named 'Kho 2' (sheets: 'Kho ', ' Kho')"),
        "{e}"
    );
    // The exact name always wins.
    run(
        &input,
        json!([{ "op": "set_cells", "sheet": "Kho ", "cells": [{ "ref": "A1", "value": 1 }] }]),
    );
}

#[test]
fn inspect_resolves_loose_sheet_names() {
    let input = spaced_book();
    let mut wb = super::Workbook::open(input).unwrap();
    let v = wb.inspect(Some(("nl ăn", "A1:B2"))).unwrap();
    let s = v.to_string();
    assert!(s.contains("Tồn kho") && s.contains("4.5"), "{s}");
}

#[test]
fn tool_arguments_parse_floats_exactly() {
    // serde_json `float_roundtrip` (TASK-443): 17-significant-digit numbers in tool arguments
    // must parse to the same f64 as Rust's correctly rounded parser (REAL-INV4 was 1 ULP off).
    let mut x: u64 = 0x9E37_79B9_7F4A_7C15;
    for _ in 0..20_000 {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        let f = f64::from_bits((x >> 12) | 0x3FF0_0000_0000_0000) * 100.0 - 50.0;
        let text = format!("{f:.17e}");
        let v: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(
            v.as_f64().unwrap().to_bits(),
            text.parse::<f64>().unwrap().to_bits(),
            "{text}"
        );
    }
    let v: serde_json::Value =
        serde_json::from_str("[111.50000000000003, 1.6599999999999975]").unwrap();
    assert_eq!(v[0].as_f64(), Some(111.50000000000003));
    assert_eq!(v[1].as_f64(), Some(1.6599999999999975));
}

#[test]
fn column_spans_to_xfd_shift_without_expanding() {
    // Real files give every column up to XFD a default style: one <col> span, not 16,384.
    let mut wb = Writer::new();
    let s = wb.add_worksheet().set_name("Kho").unwrap();
    let f = Format::new().set_font_size(14);
    s.set_column_range_format(0, 16_383, &f).unwrap();
    s.set_column_width(1, 30).unwrap();
    s.write_string(0, 0, "Mã").unwrap();
    s.write_string(0, 2, "Tồn kho").unwrap();
    let input = wb.save_to_buffer().unwrap();
    let cols = |b: &[u8]| {
        let x = part_text(b, "xl/worksheets/sheet1.xml");
        let i = x.find("<cols>").unwrap();
        let j = x.find("</cols>").unwrap();
        x[i..j]
            .split("<col ")
            .skip(1)
            .map(|c| {
                let num = |k: &str| {
                    c.split(&format!("{k}=\""))
                        .nth(1)
                        .unwrap()
                        .split('"')
                        .next()
                        .unwrap()
                        .to_string()
                };
                format!("{}-{}", num("min"), num("max"))
            })
            .collect::<Vec<_>>()
    };
    let before = cols(&input);
    let (out, _) = run(
        &input,
        json!([
            { "op": "insert_cols", "sheet": "Kho", "before": "C", "count": 2 },
            { "op": "set_col_width", "sheet": "Kho", "cols": { "D": 16 } }
        ]),
    );
    let after = cols(&out.bytes);
    assert!(after.len() <= before.len() + 3, "{before:?} → {after:?}");
    assert_eq!(after.first().map(String::as_str), Some("1-1"), "{after:?}");
    // The new columns C:D take the format of B (TASK-572); D then gets its own width.
    assert!(
        after.contains(&"2-3".to_string()) && after.contains(&"4-4".to_string()),
        "{after:?}"
    );
    assert!(
        after
            .iter()
            .all(|s| s.split('-').all(|n| n.parse::<u32>().unwrap() <= 16_384)),
        "never past XFD: {after:?}"
    );
    let (out, _) = run(
        &input,
        json!([{ "op": "delete_cols", "sheet": "Kho", "from": "B", "count": 1 }]),
    );
    assert_eq!(
        cols(&out.bytes),
        vec!["1-16383".to_string()],
        "the remaining columns merge back into one span"
    );
}
