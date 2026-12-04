use serde_json::json;

use super::fixture::sales_book;
use crate::xlsx::test_support::{model, part_text, run, try_run, value};
use crate::xlsx::Workbook;

const TABLE: &str = "xl/pivotTables/pivotTable1.xml";

fn refresh(book: &[u8], before: serde_json::Value) -> Vec<u8> {
    let mut ops = before.as_array().cloned().unwrap_or_default();
    ops.push(json!({"op": "refresh_pivot", "sheet": "Pivot"}));
    run(book, json!(ops)).0.bytes
}

fn with_part(book: &[u8], part: &str, from: &str, to: &str) -> Vec<u8> {
    let mut wb = Workbook::open(book.to_vec()).unwrap();
    let text = String::from_utf8(wb.read_raw(part).unwrap()).unwrap();
    assert!(text.contains(from), "{from}");
    wb.put_raw(part, text.replace(from, to).into_bytes());
    wb.save().unwrap()
}

#[test]
fn inspect_describes_fields_aggregations_and_layout() {
    let mut wb = Workbook::open(sales_book(false)).unwrap();
    let p = &wb.inspect(None).unwrap()["pivot_tables"][0];
    assert_eq!(p["name"], "PivotTable1");
    assert_eq!(p["location"], "A3:G11");
    assert_eq!(p["source"], json!({"sheet": "Data", "range": "A1:D6"}));
    assert_eq!(p["rows"], json!(["Region", "Product"]));
    assert_eq!(p["columns"], json!(["Quarter", "Values"]));
    assert_eq!(
        p["values"][1],
        json!({"name": "Count of Amount", "field": "Amount", "function": "count"})
    );
    assert_eq!(p["layout"], "compact");
    assert_eq!(p["refreshable"], true);
}

#[test]
fn refreshing_unchanged_data_keeps_every_cell() {
    let book = sales_book(false);
    let out = refresh(&book, json!([]));
    let (a, b) = (model(&book), model(&out));
    assert_eq!(
        a.sheet("Pivot").unwrap().cells,
        b.sheet("Pivot").unwrap().cells
    );
    let items = |x: &[u8]| {
        let t = part_text(x, TABLE);
        t[t.find("<rowItems").unwrap()..t.find("<dataFields").unwrap()].to_string()
    };
    assert_eq!(items(&book), items(&out));
}

#[test]
fn an_edited_source_value_changes_the_totals() {
    let out = refresh(
        &sales_book(false),
        json!([{"op": "set_cells", "sheet": "Data", "cells": [{"ref": "D2", "value": 100}]}]),
    );
    let m = model(&out);
    assert_eq!(value(&m, "Pivot", "B6"), "100"); // N, Q1
    assert_eq!(value(&m, "Pivot", "F6"), "125"); // N total
    assert_eq!(value(&m, "Pivot", "F11"), "195"); // grand total
    assert_eq!(value(&m, "Pivot", "G11"), "5"); // count unchanged
    assert!(part_text(&out, "xl/pivotCache/pivotCacheRecords1.xml").contains(r#"<n v="100"/>"#));
}

#[test]
fn a_new_item_grows_the_pivot_into_empty_cells() {
    let out = refresh(
        &sales_book(false),
        json!([{"op": "set_cells", "sheet": "Data", "cells": [{"ref": "C3", "value": "Q3"}]}]),
    );
    let m = model(&out);
    assert_eq!(value(&m, "Pivot", "F4"), "Q3");
    assert_eq!(value(&m, "Pivot", "F7"), ""); // N › A has no Q3
    assert_eq!(value(&m, "Pivot", "F8"), "20"); // N › B, Q3
    assert_eq!(value(&m, "Pivot", "H4"), "Total Sum of Amount");
    assert_eq!(value(&m, "Pivot", "H11"), "105");
    let t = part_text(&out, TABLE);
    assert!(t.contains(r#"<location ref="A3:I11""#), "{t}");
    assert!(t.contains(r#"<item x="2"/><item t="default"/>"#));
    let cache = part_text(&out, "xl/pivotCache/pivotCacheDefinition1.xml");
    assert!(cache.contains(r#"<s v="Q3"/>"#));
}

#[test]
fn a_vanished_item_shrinks_the_pivot_and_clears_its_old_row() {
    let out = refresh(
        &sales_book(false),
        json!([{"op": "set_cells", "sheet": "Data", "cells": [{"ref": "B3", "value": "A"}]}]),
    );
    let m = model(&out);
    assert_eq!(value(&m, "Pivot", "A10"), "Grand Total");
    assert_eq!(value(&m, "Pivot", "A11"), "");
    assert_eq!(value(&m, "Pivot", "F11"), "");
    assert_eq!(value(&m, "Pivot", "F7"), "35"); // N › A now holds all of N
    assert!(part_text(&out, TABLE).contains(r#"<location ref="A3:G10""#));
}

#[test]
fn growth_over_a_filled_cell_is_refused() {
    let err = try_run(
        &sales_book(false),
        json!([
            {"op": "set_cells", "sheet": "Pivot", "cells": [{"ref": "H5", "value": "note"}]},
            {"op": "set_cells", "sheet": "Data", "cells": [{"ref": "C3", "value": "Q3"}]},
            {"op": "refresh_pivot", "sheet": "Pivot", "name": "PivotTable1"}
        ]),
    )
    .err()
    .unwrap();
    assert!(
        err.contains("pivot_refresh_refused[growth_blocked]") && err.contains("H5"),
        "{err}"
    );
}

#[test]
fn a_calculated_field_is_refused_with_its_notice() {
    let err = try_run(&sales_book(true), json!([{"op": "refresh_pivot"}]))
        .err()
        .unwrap();
    assert!(err.contains("pivot_refresh_refused[calc_field]"), "{err}");
    assert!(
        err.contains("trường tính toán — chưa làm mới được"),
        "{err}"
    );
}

#[test]
fn a_tampered_layout_is_refused_not_rewritten() {
    // Row items that do not match the cached records: refresh would guess, so it refuses.
    let book = with_part(&sales_book(false), TABLE, r#"<i r="1"><x v="1"/></i>"#, "");
    let err = try_run(&book, json!([{"op": "refresh_pivot"}]))
        .err()
        .unwrap();
    assert!(err.contains("pivot_refresh_refused[layout]"), "{err}");
    // A changed total in the saved cells is caught the same way.
    let book = with_part(
        &sales_book(false),
        "xl/pivotCache/pivotCacheRecords1.xml",
        r#"<n v="40"/>"#,
        r#"<n v="41"/>"#,
    );
    let err = try_run(&book, json!([{"op": "refresh_pivot"}]))
        .err()
        .unwrap();
    assert!(err.contains("[layout]"), "{err}");
}

#[test]
fn source_columns_that_changed_are_refused() {
    let err = try_run(
        &sales_book(false),
        json!([
            {"op": "set_cells", "sheet": "Data", "cells": [{"ref": "D1", "value": "Revenue"}]},
            {"op": "refresh_pivot"}
        ]),
    )
    .err()
    .unwrap();
    assert!(err.contains("[source_changed]"), "{err}");
}

#[test]
fn pivot_list_gives_location_and_refusal_notice() {
    let mut wb = Workbook::open(sales_book(false)).unwrap();
    let list = wb.pivot_list().unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(
        (list[0].sheet.as_str(), list[0].name.as_str()),
        ("Pivot", "PivotTable1")
    );
    assert_eq!(list[0].location, "A3:G11");
    assert!(list[0].refreshable && list[0].notice.is_none());

    let mut wb = Workbook::open(sales_book(true)).unwrap();
    let p = &wb.pivot_list().unwrap()[0];
    assert!(!p.refreshable);
    assert!(p.notice.as_deref().unwrap().contains("chưa làm mới được"));
}
