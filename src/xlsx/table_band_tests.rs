//! The table Insert / Delete menu: rows and columns in the table only.

use rust_xlsxwriter::{Format, Table, TableColumn, TableFunction, Workbook as Writer};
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

/// Sheet Data: table Sales on A1:C4 (Item, Qty 1..3 formatted `0.00`, Amount = [@Qty]*2),
/// optionally a totals row (row 5); "side" in E2..E4 (outside the table's columns), "under"
/// in A7, and in G1 a formula over the Qty column.
fn book(totals: bool) -> Vec<u8> {
    let mut wb = Writer::new();
    let s = wb.add_worksheet().set_name("Data").unwrap();
    let money = Format::new().set_num_format("0.00");
    for r in 1..4u32 {
        s.write_string(r, 0, format!("Item {r}")).unwrap();
        s.write_number_with_format(r, 1, f64::from(r), &money)
            .unwrap();
        s.write_string(r, 4, format!("side {r}")).unwrap();
    }
    s.write_string(6, 0, "under").unwrap();
    s.write_formula(0, 6, "=SUM(Sales[Qty])").unwrap();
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

fn table_xml(bytes: &[u8]) -> String {
    part_text(bytes, "xl/tables/table1.xml")
}

fn attr(xml: &str, tag: &str, name: &str) -> String {
    let i = xml.find(&format!("<{tag} ")).unwrap();
    xml[i..]
        .split(&format!(" {name}=\""))
        .nth(1)
        .unwrap()
        .split('"')
        .next()
        .unwrap()
        .to_string()
}

#[test]
fn rows_inserted_above_a_data_row_move_only_the_table_columns() {
    let (out, report) = run(
        &book(false),
        json!([{ "op": "insert_table_rows", "table": "Sales", "at": "B3", "count": 2 }]),
    );
    assert!(report.problems.is_empty(), "{:?}", report.problems);
    let t = table_xml(&out.bytes);
    assert_eq!(attr(&t, "table", "ref"), "A1:C6");
    assert_eq!(attr(&t, "autoFilter", "ref"), "A1:C6");
    let m = model(&out.bytes);
    assert_eq!(value(&m, "Data", "A2"), "Item 1");
    assert_eq!(value(&m, "Data", "A3"), "");
    assert_eq!(value(&m, "Data", "A5"), "Item 2");
    assert_eq!(value(&m, "Data", "A9"), "under");
    // Outside the table's columns nothing moved.
    assert_eq!(value(&m, "Data", "E3"), "side 2");
    // The new rows take the calculated formula; the SUM still sums 1+2+3.
    assert!(formula(&m, "Data", "C3").contains("Qty"));
    assert!(formula(&m, "Data", "C4").contains("Qty"));
    assert_eq!(cached(&out.bytes, "G1"), "6");
}

#[test]
fn rows_above_the_first_data_row_take_its_format_not_the_header() {
    let input = book(false);
    let (out, _) = run(
        &input,
        json!([{ "op": "insert_table_rows", "table": "Sales", "at": "A2" }]),
    );
    let m = model(&out.bytes);
    assert_eq!(value(&m, "Data", "A2"), "");
    assert_eq!(value(&m, "Data", "A3"), "Item 1");
    let sheet = part_text(&out.bytes, "xl/worksheets/sheet1.xml");
    let s_of = |x: &str, at: &str| {
        let i = x.find(&format!("<c r=\"{at}\""))?;
        let tag = &x[i..i + x[i..].find('>').unwrap()];
        tag.split(" s=\"")
            .nth(1)
            .map(|v| v.split('"').next().unwrap().to_string())
    };
    assert!(s_of(&sheet, "B2").is_some());
    assert_eq!(s_of(&sheet, "B2"), s_of(&sheet, "B3"));
}

#[test]
fn a_row_below_the_last_row_grows_the_table_and_pushes_cells_under_it() {
    let (out, _) = run(
        &book(true),
        json!([{ "op": "insert_table_rows", "table": "Sales", "at": "A4", "below": true }]),
    );
    let t = table_xml(&out.bytes);
    assert_eq!(attr(&t, "table", "ref"), "A1:C6");
    assert_eq!(attr(&t, "autoFilter", "ref"), "A1:C5");
    let m = model(&out.bytes);
    assert_eq!(value(&m, "Data", "A6"), "Total");
    assert_eq!(value(&m, "Data", "A8"), "under");
    assert!(formula(&m, "Data", "C5").contains("Qty"));
    // Without totals the same insert takes the row under the table.
    let (out, _) = run(
        &book(false),
        json!([{ "op": "insert_table_rows", "table": "Sales", "at": "C4", "below": true }]),
    );
    assert_eq!(attr(&table_xml(&out.bytes), "table", "ref"), "A1:C5");
    assert_eq!(value(&model(&out.bytes), "Data", "A8"), "under");
}

#[test]
fn table_rows_are_deleted_in_the_table_only() {
    let (out, _) = run(
        &book(false),
        json!([{ "op": "delete_table_rows", "table": "Sales", "range": "A3:E3" }]),
    );
    let t = table_xml(&out.bytes);
    assert_eq!(attr(&t, "table", "ref"), "A1:C3");
    let m = model(&out.bytes);
    assert_eq!(value(&m, "Data", "A3"), "Item 3");
    assert_eq!(value(&m, "Data", "E3"), "side 2");
    assert_eq!(value(&m, "Data", "A6"), "under");
    assert_eq!(cached(&out.bytes, "G1"), "4");
}

#[test]
fn deleting_every_data_row_keeps_one_empty_row() {
    let (out, _) = run(
        &book(false),
        json!([{ "op": "delete_table_rows", "table": "Sales", "range": "A1:A9" }]),
    );
    let t = table_xml(&out.bytes);
    assert_eq!(attr(&t, "table", "ref"), "A1:C2");
    let m = model(&out.bytes);
    assert_eq!(value(&m, "Data", "A2"), "");
    assert_eq!(value(&m, "Data", "B2"), "");
    assert!(formula(&m, "Data", "C2").contains("Qty"));
    assert_eq!(value(&m, "Data", "A5"), "under");
}

#[test]
fn table_columns_are_inserted_left_and_right_in_the_table_rows() {
    let (out, report) = run(
        &book(false),
        json!([{ "op": "insert_table_columns", "table": "Sales", "at": "B2" }]),
    );
    assert!(report.problems.is_empty(), "{:?}", report.problems);
    let t = table_xml(&out.bytes);
    assert_eq!(attr(&t, "table", "ref"), "A1:D4");
    assert!(t.contains(r#"name="Column1""#), "{t}");
    let m = model(&out.bytes);
    assert_eq!(value(&m, "Data", "B1"), "Column1");
    assert_eq!(value(&m, "Data", "C2"), "1");
    // Rows outside the table do not move: E2 was in the table's rows, so it moves; A7 stays.
    assert_eq!(value(&m, "Data", "F2"), "side 1");
    assert_eq!(value(&m, "Data", "A7"), "under");
    assert_eq!(cached(&out.bytes, "H1"), "6");
    // Right of the last column.
    let (out, _) = run(
        &book(false),
        json!([{ "op": "insert_table_columns", "table": "Sales", "at": "C3", "right": true, "count": 2 }]),
    );
    let t = table_xml(&out.bytes);
    assert_eq!(attr(&t, "table", "ref"), "A1:E4");
    assert!(t.contains(r#"<tableColumns count="5">"#), "{t}");
    let m = model(&out.bytes);
    assert_eq!(value(&m, "Data", "D1"), "Column1");
    assert_eq!(value(&m, "Data", "E1"), "Column2");
    assert_eq!(value(&m, "Data", "G2"), "side 1");
}

#[test]
fn table_columns_are_deleted_and_references_to_them_need_consent() {
    let e = try_run(
        &book(false),
        json!([{ "op": "delete_table_columns", "table": "Sales", "range": "B2" }]),
    )
    .err()
    .unwrap();
    assert!(e.contains("#REF!"), "{e}");
    let (out, _) = run(
        &book(false),
        json!([{ "op": "delete_table_columns", "table": "Sales", "range": "A1", "allow_ref_errors": true }]),
    );
    let t = table_xml(&out.bytes);
    assert_eq!(attr(&t, "table", "ref"), "A1:B4");
    assert!(!t.contains(r#"name="Item""#), "{t}");
    let m = model(&out.bytes);
    assert_eq!(value(&m, "Data", "A1"), "Qty");
    assert_eq!(cached(&out.bytes, "F1"), "6");
    let e = try_run(
        &book(false),
        json!([{ "op": "delete_table_columns", "table": "Sales", "range": "A1:C1" }]),
    )
    .err()
    .unwrap();
    assert!(e.contains("at least one column"), "{e}");
}

#[test]
fn table_inserts_refuse_cells_outside_the_table() {
    for (op, at) in [
        ("insert_table_rows", "A1"),
        ("insert_table_rows", "A6"),
        ("insert_table_columns", "E2"),
    ] {
        let e = try_run(
            &book(false),
            json!([{ "op": op, "table": "Sales", "at": at }]),
        )
        .err()
        .unwrap();
        assert!(e.contains("table 'Sales'"), "{op} {at}: {e}");
    }
    let e = try_run(
        &book(false),
        json!([{ "op": "delete_table_rows", "table": "Sales", "range": "A1" }]),
    )
    .err()
    .unwrap();
    assert!(e.contains("no data row"), "{e}");
}
