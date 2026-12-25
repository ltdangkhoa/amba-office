//! Calculated columns: a formula typed into an empty table column fills it (`fill_table_column`).

use rust_xlsxwriter::{Table, TableColumn, Workbook as Writer};
use serde_json::json;

use crate::xlsx::test_support::*;

/// The cached value of `at` on the first sheet, as the recalculation wrote it.
fn cached(bytes: &[u8], at: &str) -> String {
    let s = part_text(bytes, "xl/worksheets/sheet1.xml");
    let Some(i) = s.find(&format!("<c r=\"{at}\"")) else {
        return String::new();
    };
    let c = &s[i..i + s[i..].find("</c>").unwrap_or(0)];
    c.split("<v>")
        .nth(1)
        .and_then(|v| v.split("</v>").next())
        .unwrap_or_default()
        .to_string()
}

/// Sheet Data: table Sales on A1:D4 (Item, Qty 1..3, Note, Extra). `values` puts text in D3.
fn book(values: bool) -> Vec<u8> {
    let mut wb = Writer::new();
    let s = wb.add_worksheet().set_name("Data").unwrap();
    for r in 1..4u32 {
        s.write_string(r, 0, format!("Item {r}")).unwrap();
        s.write_number(r, 1, f64::from(r)).unwrap();
    }
    if values {
        s.write_string(2, 2, "kept?").unwrap();
    }
    let cols = ["Item", "Qty", "Calc", "Extra"].map(|h| TableColumn::new().set_header(h));
    let t = Table::new().set_name("Sales").set_columns(&cols);
    s.add_table(0, 0, 3, 3, &t).unwrap();
    wb.save_to_buffer().unwrap()
}

fn typed(cell: &str, f: &str, overwrite: bool) -> serde_json::Value {
    json!([
        { "op": "set_cells", "sheet": "Data", "cells": [{ "ref": cell, "formula": f }] },
        { "op": "fill_table_column", "table": "Sales", "cell": cell, "overwrite": overwrite },
    ])
}

#[test]
fn a_formula_typed_into_an_empty_column_fills_it_and_makes_it_calculated() {
    let (out, report) = run(&book(false), typed("C3", "=B3*10", false));
    assert!(report.problems.is_empty(), "{:?}", report.problems);
    let m = model(&out.bytes);
    assert_eq!(formula(&m, "Data", "C2"), "B2*10");
    assert_eq!(formula(&m, "Data", "C3"), "B3*10");
    assert_eq!(formula(&m, "Data", "C4"), "B4*10");
    assert_eq!(cached(&out.bytes, "C2"), "10");
    assert_eq!(cached(&out.bytes, "C4"), "30");
    let t = part_text(&out.bytes, "xl/tables/table1.xml");
    assert!(
        t.contains("<calculatedColumnFormula>B2*10</calculatedColumnFormula>"),
        "{t}"
    );
    // The other columns are untouched.
    assert!(cell(&m, "Data", "D2").is_none_or(|c| c.formula.is_none()));
}

#[test]
fn a_new_row_of_the_table_takes_the_column_formula_moved_to_it() {
    let mut ops = typed("C2", "=B2*10", false);
    ops.as_array_mut()
        .unwrap()
        .push(json!({ "op": "add_table_row", "table": "Sales" }));
    let (out, _) = run(&book(false), ops);
    let m = model(&out.bytes);
    assert_eq!(formula(&m, "Data", "C5"), "B5*10");
}

#[test]
fn a_this_row_formula_fills_in_its_file_form() {
    let (out, _) = run(&book(false), typed("C2", "=[@Qty]+1", false));
    assert_eq!(cached(&out.bytes, "C4"), "4");
    let t = part_text(&out.bytes, "xl/tables/table1.xml");
    assert!(
        t.contains("<calculatedColumnFormula>Sales[[#This Row],[Qty]]+1</calculatedColumnFormula>"),
        "{t}"
    );
}

#[test]
fn another_formula_in_one_cell_is_an_exception_and_the_column_keeps_its_formula() {
    let mut ops = typed("C2", "=B2*10", false);
    ops.as_array_mut().unwrap().push(
        json!({ "op": "set_cells", "sheet": "Data", "cells": [{ "ref": "C3", "formula": "=B3*99" }] }),
    );
    let (out, _) = run(&book(false), ops);
    let m = model(&out.bytes);
    assert_eq!(formula(&m, "Data", "C3"), "B3*99");
    assert_eq!(formula(&m, "Data", "C4"), "B4*10");
    let t = part_text(&out.bytes, "xl/tables/table1.xml");
    assert!(
        t.contains("<calculatedColumnFormula>B2*10</calculatedColumnFormula>"),
        "{t}"
    );
}

#[test]
fn values_in_the_column_are_overwritten_only_when_asked() {
    let e = try_run(&book(true), typed("C2", "=B2*10", false))
        .err()
        .unwrap();
    assert!(e.contains("overwrite"), "{e}");
    let (out, _) = run(&book(true), typed("C2", "=B2*10", true));
    let m = model(&out.bytes);
    assert_eq!(formula(&m, "Data", "C3"), "B3*10");
    assert_eq!(cached(&out.bytes, "C3"), "20");
}

#[test]
fn fill_table_column_refuses_cells_without_a_formula_or_outside_the_data() {
    let input = book(false);
    let e = try_run(
        &input,
        json!([{ "op": "fill_table_column", "table": "Sales", "cell": "C2" }]),
    )
    .err()
    .unwrap();
    assert!(e.contains("no formula"), "{e}");
    for cell in ["C1", "C5", "E2"] {
        let e = try_run(&input, typed(cell, "=1", false)).err().unwrap();
        assert!(e.contains("not a data cell"), "{cell}: {e}");
    }
}

/// A column of array formulas says so in the table, where a new row takes its formula from.
#[test]
fn a_column_of_array_formulas_is_marked_as_one() {
    let mut ops = typed("C3", "=SUM($B$2:$B$4*B3)", false);
    let row = json!({ "op": "add_table_row", "table": "Sales" });
    ops.as_array_mut().unwrap().push(row.clone());
    let (out, _) = run(&book(false), ops);
    let t = part_text(&out.bytes, "xl/tables/table1.xml");
    assert!(
        t.contains(r#"<calculatedColumnFormula array="1">SUM("#),
        "{t}"
    );
    let sheet = |bytes: &[u8]| part_text(bytes, "xl/worksheets/sheet1.xml");
    for at in ["C2", "C3", "C4", "C5"] {
        let array = format!(r#"<f t="array" ref="{at}">SUM("#);
        assert!(sheet(&out.bytes).contains(&array), "{}", sheet(&out.bytes));
    }
    // Stored plain, as other programs write it, the column stays plain in a new row.
    let mut p = crate::verifier::package::Package::open(book(false)).unwrap();
    let t = part_text(&book(false), "xl/tables/table1.xml");
    let at = t.find(r#"name="Calc""#).unwrap();
    let end = at + t[at..].find("/>").unwrap();
    let formula = "<calculatedColumnFormula>Sales[Qty]*2</calculatedColumnFormula>";
    let t = format!("{}>{formula}</tableColumn>{}", &t[..end], &t[end + 2..]);
    p.write("xl/tables/table1.xml", t.into_bytes());
    let out = run(&p.save().unwrap(), json!([row])).0.bytes;
    let xml = sheet(&out);
    assert!(xml.contains("Sales[Qty]*2</f>"), "{xml}");
    assert!(
        !xml.contains(r#"t="array""#) && !xml.contains("SPILL"),
        "{xml}"
    );
}
