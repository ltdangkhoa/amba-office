//! A sort inside an Excel table: data rows only, calculated columns kept, sort state written.

use rust_xlsxwriter::{Table, TableColumn, TableFunction, Workbook as Writer};
use serde_json::json;

use crate::xlsx::test_support::*;

/// Sheet Data: table Sales on A1:C6 (Item, Qty 3,1,4,2, Calc), a totals row (row 6) when
/// `totals`, and row 4 (Qty 4) hidden when `hide`.
fn book(totals: bool, hide: bool) -> Vec<u8> {
    let mut wb = Writer::new();
    let s = wb.add_worksheet().set_name("Data").unwrap();
    for (i, q) in [3.0, 1.0, 4.0, 2.0].into_iter().enumerate() {
        let r = i as u32 + 1;
        s.write_string(r, 0, format!("Item {q}")).unwrap();
        s.write_number(r, 1, q).unwrap();
    }
    if hide {
        s.set_row_hidden(3).unwrap();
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
        TableColumn::new().set_header("Calc"),
    ];
    let t = Table::new()
        .set_name("Sales")
        .set_columns(&cols)
        .set_total_row(totals);
    s.add_table(0, 0, if totals { 5 } else { 4 }, 2, &t)
        .unwrap();
    wb.save_to_buffer().unwrap()
}

fn sorted(input: &[u8], range: &str, descending: bool, header: bool) -> Vec<u8> {
    let (out, report) = run(
        input,
        json!([
            { "op": "set_cells", "sheet": "Data", "cells": [{ "ref": "C2", "formula": "=B2*10" }] },
            { "op": "fill_table_column", "table": "Sales", "cell": "C2" },
            { "op": "sort_range", "sheet": "Data", "range": range, "key": "B",
              "descending": descending, "header": header },
        ]),
    );
    assert!(report.problems.is_empty(), "{:?}", report.problems);
    out.bytes
}

fn column(bytes: &[u8], col: &str, rows: std::ops::RangeInclusive<u32>) -> Vec<String> {
    let m = model(bytes);
    rows.map(|r| value(&m, "Data", &format!("{col}{r}")))
        .collect()
}

#[test]
fn a_sort_of_the_whole_table_moves_only_its_data_rows() {
    // The range takes the header and the totals row, and says no header: Excel still keeps
    // both in place.
    let out = sorted(&book(true, false), "A1:C6", true, false);
    let m = model(&out);
    assert_eq!(value(&m, "Data", "A1"), "Item");
    assert_eq!(column(&out, "B", 2..=5), ["4", "3", "2", "1"]);
    assert_eq!(value(&m, "Data", "A6"), "Total");
    assert_eq!(formula(&m, "Data", "B6"), "SUBTOTAL(109,[Qty])");
    // The calculated column stays consistent: each row's formula reads its own row.
    for r in 2..=5 {
        assert_eq!(formula(&m, "Data", &format!("C{r}")), format!("B{r}*10"));
    }
    let t = part_text(&out, "xl/tables/table1.xml");
    assert!(
        t.contains(
            r#"<sortState ref="A2:C5"><sortCondition descending="1" ref="B2:B5"/></sortState>"#
        ),
        "{t}"
    );
    // Schema order: autoFilter, sortState, tableColumns.
    let (af, ss, tc) = (
        t.find("<autoFilter").unwrap(),
        t.find("<sortState").unwrap(),
        t.find("<tableColumns").unwrap(),
    );
    assert!(af < ss && ss < tc, "{t}");
}

#[test]
fn the_header_buttons_sort_replaces_the_sort_state() {
    let out = sorted(&book(false, false), "A1:C5", true, true);
    let (again, report) = run(
        &out,
        json!([{ "op": "sort_range", "sheet": "Data", "range": "A1:C5", "key": "A", "header": true }]),
    );
    assert!(report.problems.is_empty(), "{:?}", report.problems);
    assert_eq!(
        column(&again.bytes, "A", 2..=5),
        ["Item 1", "Item 2", "Item 3", "Item 4"]
    );
    let t = part_text(&again.bytes, "xl/tables/table1.xml");
    assert_eq!(t.matches("<sortState").count(), 1, "{t}");
    assert!(
        t.contains(r#"<sortState ref="A2:C5"><sortCondition ref="A2:A5"/></sortState>"#),
        "{t}"
    );
}

#[test]
fn rows_the_tables_filter_hides_stay_in_place() {
    let out = sorted(&book(false, true), "A1:C5", false, true);
    // Row 4 (Qty 4) is hidden: the shown rows 2, 3, 5 sort among themselves.
    assert_eq!(column(&out, "B", 2..=5), ["1", "2", "4", "3"]);
}

#[test]
fn a_part_of_the_data_rows_sorts_without_a_sort_state() {
    let out = sorted(&book(false, false), "A2:C3", false, false);
    assert_eq!(column(&out, "B", 2..=5), ["1", "3", "4", "2"]);
    let t = part_text(&out, "xl/tables/table1.xml");
    assert!(!t.contains("sortState"), "{t}");
}

#[test]
fn a_sort_by_several_columns_is_written_in_their_order() {
    // Two rows with the same quantity, which the item tells apart.
    let (out, report) = run(
        &book(false, false),
        json!([
            { "op": "set_cells", "sheet": "Data", "cells": [{ "ref": "B3", "value": 3 }] },
            { "op": "sort_range", "sheet": "Data", "range": "A1:C5", "key": "B",
              "then": [{ "key": "A" }], "header": true },
        ]),
    );
    assert!(report.problems.is_empty(), "{:?}", report.problems);
    assert_eq!(
        column(&out.bytes, "A", 2..=5),
        ["Item 2", "Item 1", "Item 3", "Item 4"]
    );
    let t = part_text(&out.bytes, "xl/tables/table1.xml");
    let both = r#"<sortState ref="A2:C5"><sortCondition ref="B2:B5"/><sortCondition ref="A2:A5"/></sortState>"#;
    assert!(t.contains(both), "{t}");
}
