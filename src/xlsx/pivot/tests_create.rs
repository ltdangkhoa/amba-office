//! X2P-P2A: creating pivots. Every case checks the structure (parts, fields, location and
//! cells), passes the edit gate, is re-read by the refresh reader as refreshable, and a
//! refresh reproduces it exactly.

use serde_json::{json, Value};

use super::fixture::source_book;
use crate::xlsx::test_support::{model, part_text, run, try_run, value};
use crate::xlsx::Workbook;

const TABLE: &str = "xl/pivotTables/pivotTable1.xml";
const CACHE: &str = "xl/pivotCache/pivotCacheDefinition1.xml";

/// The op in its tool form: `to` and `source` at the top, the rest under `pivot`.
fn op(spec: Value) -> Value {
    let mut pivot = spec;
    let mut op = json!({"op": "create_pivot", "source": "Data!A1:D9"});
    for k in ["at", "source"] {
        if let Some(v) = pivot.as_object_mut().and_then(|m| m.remove(k)) {
            op[if k == "at" { "to" } else { k }] = v;
        }
    }
    op["pivot"] = pivot;
    op
}

fn create(spec: Value) -> Vec<u8> {
    run(&source_book(), json!([op(spec)])).0.bytes
}

fn refused(spec: Value) -> String {
    try_run(&source_book(), json!([op(spec)]))
        .err()
        .expect("refused")
}

/// The created pivot is refreshable, and a refresh of unchanged data changes no cell and
/// no item.
pub(super) fn assert_round_trip(book: &[u8], sheet: &str) {
    let mut wb = Workbook::open(book.to_vec()).unwrap();
    let list = wb.pivot_list().unwrap();
    assert_eq!(list.len(), 1);
    assert!(list[0].refreshable, "{:?}", list[0].notice);
    let out = run(book, json!([{"op": "refresh_pivot"}])).0.bytes;
    assert_eq!(
        model(book).sheet(sheet).unwrap().cells,
        model(&out).sheet(sheet).unwrap().cells
    );
    let items = |x: &[u8]| {
        let t = part_text(x, TABLE);
        t[t.find("<location").unwrap()..t.find("<dataFields").unwrap()].to_string()
    };
    assert_eq!(items(book), items(&out));
    assert_eq!(part_text(book, CACHE), part_text(&out, CACHE));
}

pub(super) fn cells(book: &[u8], sheet: &str, refs: &[&str]) -> Vec<String> {
    let m = model(book);
    refs.iter().map(|r| value(&m, sheet, r)).collect()
}

#[test]
fn one_row_field_summed_on_a_new_sheet() {
    let out = create(json!({"rows": ["Region"], "values": ["Amount"]}));
    assert_eq!(
        cells(
            &out,
            "Pivot",
            &["A3", "B3", "A4", "B4", "A5", "B5", "A6", "B6", "A7", "B7"]
        ),
        [
            "Row Labels",
            "Sum of Amount",
            "East",
            "110",
            "North",
            "100",
            "South",
            "150",
            "Grand Total",
            "360"
        ]
    );
    let t = part_text(&out, TABLE);
    assert!(
        t.contains(
            r#"<location ref="A3:B7" firstHeaderRow="1" firstDataRow="1" firstDataCol="1"/>"#
        ),
        "{t}"
    );
    assert!(t.contains(r#"<pivotField axis="axisRow" showAll="0"><items count="4"><item x="2"/><item x="0"/><item x="1"/><item t="default"/></items></pivotField>"#), "{t}");
    assert!(t.contains(r#"<dataField name="Sum of Amount" fld="3" baseField="0" baseItem="0"/>"#));
    assert!(t.contains(r#"<pivotTableStyleInfo name="PivotStyleLight16""#));
    let cache = part_text(&out, CACHE);
    assert!(
        cache.contains(r#"<worksheetSource ref="A1:D9" sheet="Data"/>"#),
        "{cache}"
    );
    assert!(cache.contains(r#"refreshOnLoad="0""#));
    assert!(cache.contains(r#"recordCount="8""#));
    assert!(cache.contains(r#"<sharedItems containsSemiMixedTypes="0" containsString="0" containsNumber="1" containsInteger="1" minValue="10" maxValue="80"/>"#), "{cache}");
    assert!(
        cache.contains(r#"containsNonDate="0" containsDate="1""#),
        "{cache}"
    );
    let wb = part_text(&out, "xl/workbook.xml");
    assert!(
        wb.contains(r#"<pivotCaches><pivotCache cacheId="1""#),
        "{wb}"
    );
    let ct = part_text(&out, "[Content_Types].xml");
    for p in [
        "pivotTable+xml",
        "pivotCacheDefinition+xml",
        "pivotCacheRecords+xml",
    ] {
        assert!(ct.contains(p), "{p}");
    }
    assert_round_trip(&out, "Pivot");
}

#[test]
fn row_and_column_fields() {
    let out = create(json!({"rows": ["Region"], "cols": ["Product"], "values": ["Amount"]}));
    assert_eq!(
        cells(
            &out,
            "Pivot",
            &["A3", "B3", "A4", "B4", "C4", "D4", "E4", "A5", "B5", "C5", "D5", "E5", "E8"]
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
            "",
            "70",
            "110",
            "360"
        ]
    );
    assert!(part_text(&out, TABLE).contains(
        r#"<location ref="A3:E8" firstHeaderRow="1" firstDataRow="2" firstDataCol="1"/>"#
    ));
    assert_round_trip(&out, "Pivot");
}

#[test]
fn two_value_fields_go_to_columns() {
    let out = create(
        json!({"rows": ["Region"], "values": ["Amount", {"field": "Amount", "agg": "count", "format": "0.0"}]}),
    );
    assert_eq!(
        cells(&out, "Pivot", &["A3", "B3", "C3", "A4", "B4", "C4", "C7"]),
        [
            "Row Labels",
            "Sum of Amount",
            "Count of Amount",
            "East",
            "110",
            "2",
            "8"
        ]
    );
    let t = part_text(&out, TABLE);
    assert!(
        t.contains(r#"firstHeaderRow="0" firstDataRow="1" firstDataCol="1""#),
        "{t}"
    );
    assert!(t.contains(r#"<colFields count="1"><field x="-2"/></colFields>"#));
    assert!(
        t.contains(r#"subtotal="count" baseField="0" baseItem="0" numFmtId="#),
        "{t}"
    );
    assert_round_trip(&out, "Pivot");
}

#[test]
fn dates_grouped_by_months() {
    let out = create(json!({"rows": [{"field": "Date", "group": "months"}], "values": ["Amount"]}));
    assert_eq!(
        cells(
            &out,
            "Pivot",
            &["A4", "B4", "A5", "B5", "A6", "B6", "A7", "B7", "A8", "B8", "A9", "B9"]
        ),
        [
            "Jan",
            "30",
            "Feb",
            "70",
            "Mar",
            "110",
            "Nov",
            "70",
            "Dec",
            "80",
            "Grand Total",
            "360"
        ]
    );
    let cache = part_text(&out, CACHE);
    assert!(cache.contains(r#"<fieldGroup base="2"><rangePr groupBy="months" startDate="2024-01-15T00:00:00" endDate="2024-12-01T00:00:00"/><groupItems count="14"><s v="&lt;1/15/2024"/><s v="Jan"/>"#), "{cache}");
    assert!(
        cache.contains(r#"<s v="Dec"/><s v=">12/1/2024"/></groupItems>"#),
        "{cache}"
    );
    assert_round_trip(&out, "Pivot");
}

#[test]
fn the_agent_string_forms_match_the_objects() {
    let a = create(json!({"row_fields": ["Date:months"], "values": ["count:Amount"]}));
    let b = create(
        json!({"rows": [{"field": "Date", "group": "months"}], "values": [{"field": "Amount", "agg": "count"}]}),
    );
    assert_eq!(part_text(&a, TABLE), part_text(&b, TABLE));
    assert_eq!(value(&model(&a), "Pivot", "B4"), "2");
}

#[test]
fn a_page_filter_sits_above_the_pivot() {
    let out = create(json!({"rows": ["Product"], "values": ["Amount"], "filters": ["Region"]}));
    assert_eq!(
        cells(&out, "Pivot", &["A1", "B1", "A3", "A4", "B4", "A7", "B7"]),
        [
            "Region",
            "(All)",
            "Row Labels",
            "Coffee",
            "150",
            "Grand Total",
            "360"
        ]
    );
    let t = part_text(&out, TABLE);
    assert!(t.contains(r#"rowPageCount="1" colPageCount="1""#), "{t}");
    assert!(t.contains(r#"<pageFields count="1"><pageField fld="0" hier="-1"/></pageFields>"#));
    assert!(t.contains(r#"<pivotField axis="axisPage" showAll="0">"#));
    assert_round_trip(&out, "Pivot");
}

#[test]
fn each_layout_is_refreshable() {
    for (layout, fdc, header) in [
        ("compact", 1, "Row Labels"),
        ("outline", 2, "Region"),
        ("tabular", 2, "Region"),
    ] {
        let out =
            create(json!({"rows": ["Region", "Product"], "values": ["Amount"], "layout": layout}));
        let t = part_text(&out, TABLE);
        assert!(
            t.contains(&format!(r#"firstDataCol="{fdc}""#)),
            "{layout}: {t}"
        );
        assert_eq!(value(&model(&out), "Pivot", "A3"), header, "{layout}");
        if layout != "compact" {
            assert_eq!(value(&model(&out), "Pivot", "B3"), "Product", "{layout}");
            assert!(t.contains(r#"compact="0" compactData="0""#), "{layout}");
        }
        if layout == "tabular" {
            assert!(
                t.contains(r#"<pivotField axis="axisRow" compact="0" outline="0" showAll="0">"#),
                "{t}"
            );
        }
        let m = model(&out);
        let grand = m
            .sheet("Pivot")
            .unwrap()
            .cells
            .iter()
            .filter(|(_, c)| format!("{c:?}").contains("Grand Total"))
            .count();
        assert_eq!(grand, 1, "{layout}");
        assert_round_trip(&out, "Pivot");
    }
}

#[test]
fn grand_totals_off_and_a_target_cell() {
    let out =
        create(json!({"rows": ["Region"], "values": ["Amount"], "totals": false, "at": "Data!H3"}));
    assert_eq!(
        cells(&out, "Data", &["H3", "H4", "I4", "H7"]),
        ["Row Labels", "East", "110", ""]
    );
    let t = part_text(&out, TABLE);
    assert!(t.contains(r#"rowGrandTotals="0" colGrandTotals="0""#));
    assert!(t.contains(r#"<location ref="H3:I6""#), "{t}");
    assert_round_trip(&out, "Data");
}

#[test]
fn a_changed_source_value_refreshes_into_the_created_pivot() {
    let out = create(json!({"rows": ["Region"], "values": ["Amount"]}));
    let out = run(
        &out,
        json!([
            {"op": "set_cells", "sheet": "Data", "cells": [{"ref": "D2", "value": 1000}]},
            {"op": "refresh_pivot"}
        ]),
    )
    .0
    .bytes;
    assert_eq!(cells(&out, "Pivot", &["B5", "B7"]), ["1090", "1350"]);
}

#[test]
fn a_second_pivot_gets_new_parts_and_cache() {
    let one = create(json!({"rows": ["Region"], "values": ["Amount"]}));
    let two = run(
        &one,
        json!([op(json!({"rows": ["Product"], "values": ["Amount"]}))]),
    )
    .0
    .bytes;
    let mut wb = Workbook::open(two.clone()).unwrap();
    let list = wb.pivot_list().unwrap();
    assert_eq!(list.len(), 2);
    assert_eq!(
        (list[1].sheet.as_str(), list[1].name.as_str()),
        ("Pivot 2", "PivotTable2")
    );
    assert!(part_text(&two, "xl/workbook.xml").contains(r#"<pivotCache cacheId="2""#));
    let p = &wb.inspect(None).unwrap()["pivot_tables"][1];
    assert_eq!(p["rows"], json!(["Product"]));
}

#[test]
fn refusals_name_the_reason() {
    let cases = [
        (
            json!({"rows": ["Region"], "values": ["Amount"], "at": "Data!B2"}),
            "target_overlap",
            "B2",
        ),
        (
            json!({"rows": ["Region"], "values": ["Amount"], "at": "Data!E1"}),
            "target_overlap",
            "F1",
        ),
        (
            json!({"rows": ["Region"], "values": ["Amount"], "at": "Data!A1048575"}),
            "too_big",
            "giới hạn",
        ),
        (
            json!({"rows": ["Nope"], "values": ["Amount"]}),
            "unknown_field",
            "Nope",
        ),
        (
            json!({"rows": ["Region"], "cols": ["Region"], "values": ["Amount"]}),
            "field_twice",
            "Region",
        ),
        (json!({"rows": [], "values": ["Amount"]}), "no_rows", "Hàng"),
        (
            json!({"rows": ["Region"], "values": []}),
            "no_values",
            "Giá trị",
        ),
        (
            json!({"rows": [{"field": "Region", "group": "months"}], "values": ["Amount"]}),
            "group_needs_dates",
            "Region",
        ),
        (
            json!({"rows": ["Region"], "values": ["Amount"], "source": "Data!A1:E9"}),
            "empty_header",
            "E1",
        ),
        (
            json!({"rows": ["Region"], "values": ["Amount"], "source": "Data!A1:D1"}),
            "no_data",
            "dòng dữ liệu",
        ),
    ];
    for (spec, code, word) in cases {
        let e = refused(spec.clone());
        assert!(
            e.contains(&format!("pivot_create_refused[{code}]")),
            "{spec}: {e}"
        );
        assert!(e.contains(word), "{spec}: {e}");
    }
    let e = try_run(
        &source_book(),
        json!([
            {"op": "set_cells", "sheet": "Data", "cells": [{"ref": "B1", "value": "region"}]},
            op(json!({"rows": ["Date"], "values": ["Amount"]}))
        ]),
    )
    .err()
    .expect("refused");
    assert!(e.contains("pivot_create_refused[duplicate_header]"), "{e}");
}

/// Sheet Data: table Sales on A1:B4 (Product A/B/A, Amount 10/20/30), a totals row on A5:B5
/// when `totals`.
fn table_book(totals: bool) -> Vec<u8> {
    use rust_xlsxwriter::{Table, TableColumn, TableFunction, Workbook as Writer};
    let mut wb = Writer::new();
    let s = wb.add_worksheet().set_name("Data").unwrap();
    for (i, (p, a)) in [("A", 10.0), ("B", 20.0), ("A", 30.0)]
        .into_iter()
        .enumerate()
    {
        s.write_string(i as u32 + 1, 0, p).unwrap();
        s.write_number(i as u32 + 1, 1, a).unwrap();
    }
    let amount = TableColumn::new().set_header("Amount");
    let cols = [
        TableColumn::new().set_header("Product"),
        if totals {
            amount.set_total_function(TableFunction::Sum)
        } else {
            amount
        },
    ];
    let t = Table::new()
        .set_name("Sales")
        .set_columns(&cols)
        .set_total_row(totals);
    s.add_table(0, 0, if totals { 4 } else { 3 }, 1, &t)
        .unwrap();
    wb.save_to_buffer().unwrap()
}

#[test]
fn a_pivot_of_a_whole_table_uses_the_table_name_and_follows_its_growth() {
    let book = table_book(false);
    let out = run(
        &book,
        json!([op(
            json!({"source": "Data!$A$1:$B$4", "rows": ["Product"], "values": ["Amount"]})
        )]),
    )
    .0
    .bytes;
    let cache = part_text(&out, CACHE);
    assert!(
        cache.contains(r#"<worksheetSource name="Sales"/>"#),
        "{cache}"
    );
    assert_eq!(
        cells(&out, "Pivot", &["A4", "B4", "A5", "B5", "A6", "B6"]),
        ["A", "40", "B", "20", "Grand Total", "60"]
    );
    // The table grows by a typed row (auto-expansion); a refresh reads it.
    let (grown, report) = run(
        &out,
        json!([
            {"op": "set_cells", "sheet": "Data", "cells": [{"ref": "A5", "value": "B"}, {"ref": "B5", "value": 5}]},
            {"op": "expand_table", "table": "Sales", "cell": "A5"},
            {"op": "refresh_pivot", "sheet": "Pivot"},
        ]),
    );
    assert!(report.problems.is_empty(), "{:?}", report.problems);
    assert_eq!(
        cells(&grown.bytes, "Pivot", &["A5", "B5", "A6", "B6"]),
        ["B", "25", "Grand Total", "65"]
    );
}

#[test]
fn a_tables_block_without_its_totals_row_is_the_table_and_a_part_stays_a_range() {
    let book = table_book(true);
    let spec = |src: &str| {
        json!([op(
            json!({"source": src, "rows": ["Product"], "values": ["Amount"]})
        )])
    };
    let whole = run(&book, spec("Data!A1:B4")).0.bytes;
    assert!(part_text(&whole, CACHE).contains(r#"<worksheetSource name="Sales"/>"#));
    let part = run(&book, spec("Data!A1:B3")).0.bytes;
    assert!(part_text(&part, CACHE).contains(r#"<worksheetSource ref="A1:B3" sheet="Data"/>"#));
}

/// A cache has dates as texts and the cells have numbers: a workbook that counts from 1904 gets the pivots
/// that one with the same days from 1900 gets, and can refresh them.
#[test]
fn a_workbook_that_counts_from_1904_has_the_same_pivots() {
    let from_1904 = {
        let mut p = crate::verifier::package::Package::open(source_book()).unwrap();
        let x = String::from_utf8(p.read("xl/workbook.xml").unwrap()).unwrap();
        assert!(x.contains("<workbookPr"));
        let x = x.replacen("<workbookPr", r#"<workbookPr date1904="1""#, 1);
        p.write("xl/workbook.xml", x.into_bytes());
        let part = "xl/worksheets/sheet1.xml";
        let x = String::from_utf8(p.read(part).unwrap()).unwrap();
        let mut dates = 0;
        // The dates are in C2:C9.
        let cells: Vec<String> = x
            .split_inclusive("</c>")
            .map(|c| {
                let own = c.rfind("<c ").map_or("", |at| &c[at..]);
                let (Some(a), Some(b)) = (own.find("<v>"), own.find("</v>")) else {
                    return c.to_string();
                };
                if !own.starts_with("<c r=\"C") || own.starts_with("<c r=\"C1\"") {
                    return c.to_string();
                }
                dates += 1;
                let n: f64 = own[a + 3..b].parse().unwrap();
                c.replace(&own[a..b], &format!("<v>{}", n - 1462.0))
            })
            .collect();
        assert_eq!(dates, 8);
        p.write(part, cells.concat().into_bytes());
        p.save().unwrap()
    };
    let specs = [
        json!({"rows": [{"field": "Date", "group": "months"}], "values": ["Amount"]}),
        json!({"rows": [{"field": "Date", "group": "years"}], "values": ["Amount"]}),
        json!({"rows": ["Date"], "values": ["Amount"]}),
        json!({"rows": ["Region"], "values": ["Amount"]}),
    ];
    for spec in specs {
        let one = run(&source_book(), json!([op(spec.clone())])).0.bytes;
        let other = run(&from_1904, json!([op(spec.clone())])).0.bytes;
        assert_eq!(part_text(&one, CACHE), part_text(&other, CACHE), "{spec}");
        let records = "xl/pivotCache/pivotCacheRecords1.xml";
        assert_eq!(part_text(&one, records), part_text(&other, records));
        assert_round_trip(&other, "Pivot");
        let same = spec["rows"][0] != "Date";
        let (one, other) = (model(&one), model(&other));
        let mut dates = 0;
        for (at, cell) in &one.sheet("Pivot").unwrap().cells {
            let (a, b) = (&cell.value, &other.sheet("Pivot").unwrap().cells[at].value);
            if a != b {
                let n = |v: &str| v.parse::<f64>().unwrap();
                assert_eq!(n(&a.to_string()) - n(&b.to_string()), 1462.0);
                dates += 1;
            }
        }
        assert_eq!(dates == 0, same, "{spec}");
    }
}
