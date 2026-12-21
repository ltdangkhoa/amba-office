//! Tables that grow as the user types: `add_table_row` (Tab on a table's last cell).

use rust_xlsxwriter::{Format, Table, TableColumn, TableFunction, Workbook as Writer};
use serde_json::json;

use crate::xlsx::test_support::*;

/// Sheet Data: table Sales on A1:C4 (Item, Qty, Amount = Qty*2, Qty formatted `0.00`),
/// optionally a totals row (row 5, SUM of Qty), and a value at `below` (0-based row, col A).
fn book(totals: bool, below: Option<u32>) -> Vec<u8> {
    let mut wb = Writer::new();
    let s = wb.add_worksheet().set_name("Data").unwrap();
    let money = Format::new().set_num_format("0.00");
    for r in 1..4u32 {
        s.write_string(r, 0, format!("Item {r}")).unwrap();
        s.write_number_with_format(r, 1, f64::from(r), &money)
            .unwrap();
    }
    if let Some(r) = below {
        s.write_string(r, 0, "after").unwrap();
    }
    let qty = TableColumn::new().set_header("Qty");
    let cols = [
        TableColumn::new()
            .set_header("Item")
            .set_total_label(if totals { "Total" } else { "" }),
        if totals {
            qty.set_total_function(TableFunction::Sum)
        } else {
            qty
        },
        TableColumn::new()
            .set_header("Amount")
            .set_formula("[@Qty]*2"),
    ];
    let t = Table::new()
        .set_name("Sales")
        .set_columns(&cols)
        .set_total_row(totals);
    s.add_table(0, 0, if totals { 4 } else { 3 }, 2, &t)
        .unwrap();
    wb.save_to_buffer().unwrap()
}

fn table_ref(bytes: &[u8]) -> String {
    let t = part_text(bytes, "xl/tables/table1.xml");
    t.split(" ref=\"")
        .nth(1)
        .unwrap()
        .split('"')
        .next()
        .unwrap()
        .to_string()
}

fn style_of(bytes: &[u8], at: &str) -> Option<String> {
    let s = part_text(bytes, "xl/worksheets/sheet1.xml");
    let i = s.find(&format!("<c r=\"{at}\""))?;
    let tag = &s[i..i + s[i..].find('>').unwrap()];
    tag.split(" s=\"")
        .nth(1)
        .map(|v| v.split('"').next().unwrap().to_string())
}

fn add_row() -> serde_json::Value {
    json!([{ "op": "add_table_row", "table": "sales" }])
}

#[test]
fn tab_takes_the_empty_row_below_the_table() {
    let input = book(false, Some(9));
    let (out, report) = run(&input, add_row());
    assert!(report.problems.is_empty(), "{:?}", report.problems);
    assert_eq!(table_ref(&out.bytes), "A1:C5");
    let t = part_text(&out.bytes, "xl/tables/table1.xml");
    assert!(t.contains(r#"<autoFilter ref="A1:C5"/>"#), "{t}");
    let m = model(&out.bytes);
    // The calculated column's formula fills the new row; the other cells stay empty.
    assert!(
        formula(&m, "Data", "C5").contains("Qty"),
        "{}",
        formula(&m, "Data", "C5")
    );
    assert_eq!(value(&m, "Data", "A5"), "");
    // The format of the row above.
    assert_eq!(style_of(&out.bytes, "B5"), style_of(&input, "B4"));
    assert!(style_of(&out.bytes, "B5").is_some());
    // Nothing below moved: the row below was free.
    assert_eq!(value(&m, "Data", "A10"), "after");
}

#[test]
fn tab_pushes_cells_below_the_table_down_when_the_row_is_taken() {
    let input = book(false, Some(4));
    let (out, report) = run(&input, add_row());
    assert!(report.problems.is_empty(), "{:?}", report.problems);
    assert_eq!(table_ref(&out.bytes), "A1:C5");
    let m = model(&out.bytes);
    assert_eq!(value(&m, "Data", "A5"), "");
    assert_eq!(value(&m, "Data", "A6"), "after");
    assert!(formula(&m, "Data", "C5").contains("Qty"));
}

#[test]
fn tab_pushes_the_totals_row_down() {
    let input = book(true, Some(5));
    assert_eq!(table_ref(&input), "A1:C5");
    let (out, report) = run(&input, add_row());
    assert!(report.problems.is_empty(), "{:?}", report.problems);
    assert_eq!(table_ref(&out.bytes), "A1:C6");
    let t = part_text(&out.bytes, "xl/tables/table1.xml");
    assert!(t.contains(r#"<autoFilter ref="A1:C5"/>"#), "{t}");
    let m = model(&out.bytes);
    // New data row 5, the totals row now on row 6, the value under the table pushed too.
    assert_eq!(value(&m, "Data", "A5"), "");
    assert!(formula(&m, "Data", "C5").contains("Qty"));
    assert_eq!(value(&m, "Data", "A6"), "Total");
    assert!(
        formula(&m, "Data", "B6").contains("SUBTOTAL"),
        "{}",
        formula(&m, "Data", "B6")
    );
    assert_eq!(value(&m, "Data", "A7"), "after");
    assert_eq!(style_of(&out.bytes, "B5"), style_of(&input, "B4"));
}

#[test]
fn an_unknown_table_is_refused() {
    let e = try_run(
        &book(false, None),
        json!([{ "op": "add_table_row", "table": "Nope" }]),
    )
    .err()
    .unwrap();
    assert!(e.contains("Nope"), "{e}");
}

/// Types `value` at `cell` of sheet Data and grows table Sales by it.
fn type_and_expand(input: &[u8], cell: &str, value: serde_json::Value) -> (Vec<u8>, String) {
    let ops = json!([
        { "op": "set_cells", "sheet": "Data", "cells": [{ "ref": cell, "value": value }] },
        { "op": "expand_table", "table": "Sales", "cell": cell },
    ]);
    let (out, report) = run(input, ops);
    assert!(report.problems.is_empty(), "{:?}", report.problems);
    let t = part_text(&out.bytes, "xl/tables/table1.xml");
    (out.bytes, t)
}

#[test]
fn a_value_typed_below_the_table_adds_the_row() {
    let (out, t) = type_and_expand(&book(false, None), "A5", json!("Item 5"));
    assert_eq!(table_ref(&out), "A1:C5");
    assert!(t.contains(r#"<autoFilter ref="A1:C5"/>"#), "{t}");
    let m = model(&out);
    assert_eq!(value(&m, "Data", "A5"), "Item 5");
    assert!(formula(&m, "Data", "C5").contains("Qty"));
    // The empty Qty cell takes the format above.
    assert_eq!(style_of(&out, "B5"), style_of(&book(false, None), "B4"));
}

#[test]
fn a_value_typed_right_of_the_table_adds_a_column() {
    // A header typed in D1: the column is named by it.
    let (out, t) = type_and_expand(&book(false, None), "D1", json!("Note"));
    assert_eq!(table_ref(&out), "A1:D4");
    assert!(t.contains(r#"<autoFilter ref="A1:D4"/>"#), "{t}");
    assert!(t.contains(r#"<tableColumns count="4">"#), "{t}");
    assert!(t.contains(r#"<tableColumn id="4" name="Note"/>"#), "{t}");
    assert_eq!(value(&model(&out), "Data", "D1"), "Note");
    // A value lower down: the next ColumnN, written into the header cell.
    let (out, t) = type_and_expand(&book(false, None), "D3", json!(5));
    assert!(t.contains(r#"name="Column1""#), "{t}");
    let m = model(&out);
    assert_eq!(value(&m, "Data", "D1"), "Column1");
    assert_eq!(value(&m, "Data", "D3"), "5");
    // A taken name gets a number, in the header cell too; a number header becomes text.
    let (out, t) = type_and_expand(&book(false, None), "D1", json!("qty"));
    assert!(t.contains(r#"name="qty2""#), "{t}");
    assert_eq!(value(&model(&out), "Data", "D1"), "qty2");
    let (out, t) = type_and_expand(&book(false, None), "D1", json!(2024));
    assert!(t.contains(r#"name="2024""#), "{t}");
    assert_eq!(value(&model(&out), "Data", "D1"), "2024");
}

#[test]
fn a_table_with_totals_grows_right_but_not_down() {
    let input = book(true, None);
    let (out, t) = type_and_expand(&input, "D3", json!("x"));
    assert_eq!(table_ref(&out), "A1:D5");
    // The filter stops above the totals row.
    assert!(t.contains(r#"<autoFilter ref="A1:D4"/>"#), "{t}");
    let e = try_run(
        &input,
        json!([
            { "op": "set_cells", "sheet": "Data", "cells": [{ "ref": "A6", "value": "x" }] },
            { "op": "expand_table", "table": "Sales", "cell": "A6" },
        ]),
    )
    .err()
    .unwrap();
    assert!(e.contains("totals row"), "{e}");
}

#[test]
fn expand_table_refuses_empty_and_far_cells() {
    let input = book(false, None);
    let e = try_run(
        &input,
        json!([{ "op": "expand_table", "table": "Sales", "cell": "A5" }]),
    )
    .err()
    .unwrap();
    assert!(e.contains("empty"), "{e}");
    for cell in ["A6", "E1", "D5"] {
        let e = try_run(
            &input,
            json!([
                { "op": "set_cells", "sheet": "Data", "cells": [{ "ref": cell, "value": 1 }] },
                { "op": "expand_table", "table": "Sales", "cell": cell },
            ]),
        )
        .err()
        .unwrap();
        assert!(e.contains("not just below"), "{cell}: {e}");
    }
}

#[test]
fn a_block_pasted_below_or_right_of_the_table_adds_all_its_rows_or_columns() {
    let ops = json!([
        { "op": "set_cells", "sheet": "Data", "cells": [
            { "ref": "A5", "value": "Item 5" }, { "ref": "B6", "value": 6 }, { "ref": "A7", "value": "Item 7" }
        ] },
        { "op": "expand_table", "table": "Sales", "cell": "A5:B7" },
    ]);
    let (out, report) = run(&book(false, None), ops);
    assert!(report.problems.is_empty(), "{:?}", report.problems);
    assert_eq!(table_ref(&out.bytes), "A1:C7");
    let m = model(&out.bytes);
    for at in ["C5", "C6", "C7"] {
        assert!(formula(&m, "Data", at).contains("Qty"), "{at}");
    }
    assert_eq!(value(&m, "Data", "A7"), "Item 7");
    // Two header cells pasted right of the table: two columns named by them.
    let ops = json!([
        { "op": "set_cells", "sheet": "Data", "cells": [
            { "ref": "D1", "value": "Note" }, { "ref": "E1", "value": "Qty" }, { "ref": "D2", "value": 1 }
        ] },
        { "op": "expand_table", "table": "Sales", "cell": "D1:E2" },
    ]);
    let (out, _) = run(&book(false, None), ops);
    assert_eq!(table_ref(&out.bytes), "A1:E4");
    let t = part_text(&out.bytes, "xl/tables/table1.xml");
    assert!(
        t.contains(r#"name="Note""#) && t.contains(r#"name="Qty2""#),
        "{t}"
    );
    // An empty block, or one not touching the table, grows nothing.
    let e = try_run(
        &book(false, None),
        json!([{ "op": "expand_table", "table": "Sales", "cell": "A5:B6" }]),
    )
    .err()
    .unwrap();
    assert!(e.contains("empty"), "{e}");
    let e = try_run(
        &book(false, None),
        json!([
            { "op": "set_cells", "sheet": "Data", "cells": [{ "ref": "A6", "value": 1 }] },
            { "op": "expand_table", "table": "Sales", "cell": "A6:B7" },
        ]),
    )
    .err()
    .unwrap();
    assert!(e.contains("does not start"), "{e}");
}
