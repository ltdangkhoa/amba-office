//! X2P-P2B: changing an existing pivot. Every edit passes the edit gate, keeps the pivot's
//! parts, name and style, is re-read as refreshable, and a refresh reproduces it exactly.

use serde_json::{json, Value};

use super::fixture::{sales_book, source_book};
use super::tests_create::{assert_round_trip, cells};
use crate::xlsx::test_support::{part_text, run, try_run};
use crate::xlsx::Workbook;

const TABLE: &str = "xl/pivotTables/pivotTable1.xml";
const CACHE: &str = "xl/pivotCache/pivotCacheDefinition1.xml";

/// Region › Sum of Amount on a new sheet `Pivot` at A3:B7.
fn base() -> Vec<u8> {
    run(
        &source_book(),
        json!([{"op": "create_pivot", "source": "Data!A1:D9",
                "pivot": {"rows": ["Region"], "values": ["Amount"]}}]),
    )
    .0
    .bytes
}

pub(super) fn edit(book: &[u8], pivot: Value) -> Vec<u8> {
    run(
        book,
        json!([{"op": "create_pivot", "name": "PivotTable1", "pivot": pivot}]),
    )
    .0
    .bytes
}

pub(super) fn refused(book: &[u8], pivot: Value) -> String {
    try_run(
        book,
        json!([{"op": "create_pivot", "name": "PivotTable1", "pivot": pivot}]),
    )
    .err()
    .expect("refused")
}

fn part_names(book: &[u8]) -> Vec<String> {
    crate::xlsx::test_support::parts(book)
        .into_keys()
        .filter(|p| p.contains("pivot"))
        .collect()
}

#[test]
fn a_column_field_adds_column_headers_in_the_same_parts() {
    let book = base();
    let out = edit(&book, json!({"cols": ["Product"]}));
    assert_eq!(
        cells(
            &out,
            "Pivot",
            &["A3", "B3", "A4", "B4", "C4", "D4", "E4", "A5", "B5", "E8"]
        ),
        [
            "Sum of Amount",
            "Column Labels",
            "Row Labels",
            "Coffee",
            "Juice",
            "Tea",
            "Grand Total",
            "East",
            "40",
            "360"
        ]
    );
    assert_eq!(part_names(&book), part_names(&out));
    let t = part_text(&out, TABLE);
    assert!(t.contains(r#"name="PivotTable1""#), "{t}");
    assert!(
        t.contains(r#"<colFields count="1"><field x="1"/></colFields>"#),
        "{t}"
    );
    assert_round_trip(&out, "Pivot");
}

#[test]
fn average_then_a_second_value_field() {
    let out = edit(
        &base(),
        json!({"values": [{"field": "Amount", "agg": "average"}]}),
    );
    assert_eq!(
        cells(&out, "Pivot", &["B3", "A4", "B4"]),
        ["Average of Amount", "East", "55"]
    );
    assert_round_trip(&out, "Pivot");
    let two = edit(
        &out,
        json!({"values": [{"field": "Amount", "agg": "average"}, {"field": "Amount", "agg": "max"}]}),
    );
    assert_eq!(
        cells(&two, "Pivot", &["B3", "C3", "A4", "B4", "C4"]),
        ["Average of Amount", "Max of Amount", "East", "55", "70"]
    );
    assert!(part_text(&two, TABLE).contains(r#"<field x="-2"/>"#));
    assert_round_trip(&two, "Pivot");
}

#[test]
fn group_dates_by_quarter_then_ungroup() {
    let out = edit(&base(), json!({"rows": ["Date:quarters"]}));
    assert_eq!(
        cells(&out, "Pivot", &["A4", "B4", "A5", "B5", "A6", "B6"]),
        ["Qtr1", "210", "Qtr4", "150", "Grand Total", "360"]
    );
    assert!(part_text(&out, CACHE).contains(r#"groupBy="quarters""#));
    assert_round_trip(&out, "Pivot");
    let back = edit(&out, json!({"rows": [{"field": "Date", "group": null}]}));
    assert!(!part_text(&back, CACHE).contains("fieldGroup"));
    assert_eq!(cells(&back, "Pivot", &["B4", "B12"]), ["10", "360"]);
    assert_round_trip(&back, "Pivot");
}

#[test]
fn tabular_layout_without_grand_totals() {
    let out = edit(
        &base(),
        json!({"rows": ["Region", "Product"], "layout": "tabular", "totals": false}),
    );
    assert_eq!(
        cells(&out, "Pivot", &["A3", "B3", "C3"]),
        ["Region", "Product", "Sum of Amount"]
    );
    let t = part_text(&out, TABLE);
    assert!(
        t.contains(r#"rowGrandTotals="0""#) && t.contains(r#"compact="0""#),
        "{t}"
    );
    assert!(!crate::xlsx::test_support::model(&out)
        .sheet("Pivot")
        .unwrap()
        .cells
        .iter()
        .any(|c| format!("{c:?}").contains("Grand Total")));
    assert_round_trip(&out, "Pivot");
}

#[test]
fn a_filter_goes_above_the_pivot() {
    let out = edit(&base(), json!({"filters": ["Product"]}));
    assert_eq!(
        cells(&out, "Pivot", &["A1", "B1", "A3", "B3"]),
        ["Product", "(All)", "Row Labels", "Sum of Amount"]
    );
    assert!(part_text(&out, TABLE).contains(r#"<location ref="A3:B7""#));
    assert_round_trip(&out, "Pivot");
    // Out again: the filter cells go.
    let off = edit(&out, json!({"filters": []}));
    assert_eq!(cells(&off, "Pivot", &["A1", "A3"]), ["", "Row Labels"]);
    assert_round_trip(&off, "Pivot");
}

#[test]
fn a_real_format_pivot_keeps_its_name_style_and_attributes() {
    let mut wb = Workbook::open(sales_book(false)).unwrap();
    wb.doc(TABLE).unwrap().root.set("grandTotalCaption", "Tổng");
    wb.doc(TABLE).unwrap().root.set("customListSort", "0");
    wb.touch(TABLE);
    let book = wb.save().unwrap();
    let style = |b: &[u8]| {
        let t = part_text(b, TABLE);
        t[t.find("<pivotTableStyleInfo").unwrap()..].to_string()
    };
    let out = edit(
        &book,
        json!({"rows": ["Region"], "filters": ["Product"], "values": [{"field": "Amount", "agg": "count"}]}),
    );
    let t = part_text(&out, TABLE);
    for kept in [
        r#"name="PivotTable1""#,
        r#"customListSort="0""#,
        r#"dataCaption="Values""#,
        r#"grandTotalCaption="Tổng""#,
    ] {
        assert!(t.contains(kept), "{kept}: {t}");
    }
    assert_eq!(style(&book), style(&out));
    assert!(t.contains(r#"<dataField name="Count of Amount""#), "{t}");
    assert!(part_text(&out, CACHE).contains(r#"refreshedBy="AMBA""#));
    assert_eq!(part_names(&book), part_names(&out));
    assert_eq!(
        cells(&out, "Pivot", &["A1", "B1", "A3"]),
        ["Product", "(All)", "Count of Amount"]
    );
    assert!(format!(
        "{:?}",
        crate::xlsx::test_support::model(&out)
            .sheet("Pivot")
            .unwrap()
            .cells
    )
    .contains("Tổng"));
    assert_round_trip(&out, "Pivot");
    // A changed source value still refreshes into the edited pivot.
    let changed = run(
        &out,
        json!([{"op": "set_cells", "sheet": "Data", "cells": [{"ref": "D2", "value": 11}]},
               {"op": "refresh_pivot"}]),
    )
    .0
    .bytes;
    assert_round_trip(&changed, "Pivot");
}

#[test]
fn an_edit_names_its_pivot() {
    // Without `source` or `name` the agent most likely forgot the source: refused, so a
    // create never silently turns into an edit of an existing pivot.
    let err = try_run(
        &base(),
        json!([{"op": "create_pivot", "pivot": {"cols": ["Product"]}}]),
    )
    .err()
    .unwrap_or_default();
    assert!(err.contains("'source'") && err.contains("'name'"), "{err}");
    let out = run(
        &base(),
        json!([{"op": "create_pivot", "name": "PivotTable1", "pivot": {"cols": ["Product"]}}]),
    )
    .0
    .bytes;
    assert_eq!(cells(&out, "Pivot", &["B3"]), ["Column Labels"]);
}

#[test]
fn refusals_name_the_reason_and_change_nothing() {
    let book = base();
    let blocked = run(
        &book,
        json!([{"op": "set_cells", "sheet": "Pivot", "cells": [{"ref": "E5", "value": "x"}]}]),
    )
    .0
    .bytes;
    let cases: [(&[u8], Value, &str, &str); 6] = [
        (
            &blocked,
            json!({"cols": ["Product"]}),
            "target_overlap",
            "E5",
        ),
        (&book, json!({"rows": ["Nope"]}), "unknown_field", "Nope"),
        (&book, json!({"values": []}), "no_values", "Giá trị"),
        (&book, json!({"rows": []}), "no_rows", "Hàng"),
        (&book, json!({"cols": ["Region"]}), "field_twice", "Region"),
        (
            &book,
            json!({"rows": ["Region:months"]}),
            "group_needs_dates",
            "Region",
        ),
    ];
    for (b, spec, code, word) in cases {
        let e = refused(b, spec.clone());
        assert!(
            e.contains(&format!("pivot_edit_refused[{code}]")),
            "{spec}: {e}"
        );
        assert!(e.contains(word), "{spec}: {e}");
    }
    let e = refused(&sales_book(true), json!({"rows": ["Region"]}));
    assert!(
        e.contains("pivot_edit_refused[calc_field]") && e.contains("chưa sửa được"),
        "{e}"
    );
}

#[test]
fn the_panel_lists_fields_zones_and_settings() {
    let out = edit(
        &base(),
        json!({"rows": ["Date:quarters"], "cols": ["Product"],
               "values": ["Amount", {"field": "Amount", "agg": "average", "format": "0.0"}]}),
    );
    assert_round_trip(&out, "Pivot");
    let mut wb = Workbook::open(out).unwrap();
    let p = wb.pivot_panel("Pivot", "pivottable1").unwrap();
    let kinds: Vec<(&str, &str)> = p
        .fields
        .iter()
        .map(|f| (f.name.as_str(), f.kind.as_str()))
        .collect();
    assert_eq!(
        kinds,
        [
            ("Region", "text"),
            ("Product", "text"),
            ("Date", "date"),
            ("Amount", "number")
        ]
    );
    assert_eq!(p.rows[0].field, "Date");
    assert_eq!(p.rows[0].group.as_deref(), Some("quarters"));
    assert_eq!(p.cols[0].field, "Product");
    assert_eq!(p.values[1].agg, "average");
    assert_eq!(p.values[1].format.as_deref(), Some("0.0"));
    assert_eq!(
        (p.layout.as_str(), p.totals, p.notice.as_deref()),
        ("compact", true, None)
    );
}
