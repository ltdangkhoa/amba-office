//! Refresh of value-sorted pivots and of date, number and item groups (X2P-P1G).

use serde_json::{json, Value};

use super::fixture::{banded_book, monthly_book, ranked_book};
use crate::xlsx::test_support::{model, part_text, run, try_run, value};
use crate::xlsx::Workbook;

const TABLE: &str = "xl/pivotTables/pivotTable1.xml";
const CACHE: &str = "xl/pivotCache/pivotCacheDefinition1.xml";

fn refresh(book: &[u8], before: Value) -> Vec<u8> {
    let mut ops = before.as_array().cloned().unwrap_or_default();
    ops.push(json!({"op": "refresh_pivot", "sheet": "Pivot"}));
    run(book, json!(ops)).0.bytes
}

fn refused(book: &[u8], before: Value) -> String {
    let mut ops = before.as_array().cloned().unwrap_or_default();
    ops.push(json!({"op": "refresh_pivot"}));
    try_run(book, json!(ops)).err().unwrap()
}

fn with_part(book: &[u8], part: &str, from: &str, to: &str) -> Vec<u8> {
    let mut wb = Workbook::open(book.to_vec()).unwrap();
    let text = String::from_utf8(wb.read_raw(part).unwrap()).unwrap();
    assert!(text.contains(from), "{from}");
    wb.put_raw(part, text.replace(from, to).into_bytes());
    wb.save().unwrap()
}

fn column(book: &[u8], col: &str, rows: std::ops::RangeInclusive<u32>) -> Vec<String> {
    let m = model(book);
    rows.map(|r| value(&m, "Pivot", &format!("{col}{r}")))
        .collect()
}

fn set(sheet: &str, cells: Value) -> Value {
    json!({"op": "set_cells", "sheet": sheet, "cells": cells})
}

fn unchanged_refresh_keeps_the_pivot(book: Vec<u8>) {
    let out = refresh(&book, json!([]));
    assert_eq!(
        model(&book).sheet("Pivot").unwrap().cells,
        model(&out).sheet("Pivot").unwrap().cells
    );
    let items = |x: &[u8]| {
        let t = part_text(x, TABLE);
        t[t.find("<pivotFields").unwrap()..t.find("<dataFields").unwrap()].to_string()
    };
    assert_eq!(items(&book), items(&out));
    let groups = |x: &[u8]| {
        part_text(x, CACHE)
            .replace("&gt;", ">")
            .split("<fieldGroup")
            .skip(1)
            .map(String::from)
            .collect::<Vec<_>>()
    };
    assert_eq!(groups(&book), groups(&out));
}

#[test]
fn every_new_shape_refreshes_unchanged_data_cell_for_cell() {
    for book in [ranked_book(), monthly_book(), banded_book()] {
        let mut wb = Workbook::open(book.clone()).unwrap();
        let list = wb.pivot_list().unwrap();
        assert!(list[0].refreshable, "{:?}", list[0].notice);
        unchanged_refresh_keeps_the_pivot(book);
    }
}

#[test]
fn a_value_sort_reorders_items_when_the_totals_change() {
    // B drops from 30 to 1: C 20, A 15, B 1.
    let out = refresh(
        &ranked_book(),
        json!([set("Data", json!([{"ref": "B3", "value": 1}]))]),
    );
    assert_eq!(column(&out, "A", 4..=7), ["C", "A", "B", "Grand Total"]);
    assert_eq!(column(&out, "B", 4..=7), ["20", "15", "1", "36"]);
    assert!(part_text(&out, TABLE)
        .contains(r#"<rowItems count="4"><i><x v="2"/></i><i><x/></i><i><x v="1"/></i>"#));
}

#[test]
fn value_sort_ties_follow_excel() {
    // A and C tie at 20: descending lists them in reverse item order (C, A), as Excel does.
    let out = refresh(
        &ranked_book(),
        json!([set("Data", json!([{"ref": "B2", "value": 15}]))]),
    );
    assert_eq!(column(&out, "A", 4..=6), ["B", "C", "A"]);
}

#[test]
fn a_value_sort_out_of_order_or_on_a_missing_field_is_refused() {
    // Saved items in label order do not match the value sort: the guard refuses.
    let book = with_part(
        &ranked_book(),
        TABLE,
        r#"<i><x v="1"/></i><i><x v="2"/></i><i><x/></i>"#,
        r#"<i><x/></i><i><x v="1"/></i><i><x v="2"/></i>"#,
    );
    assert!(refused(&book, json!([])).contains("[layout]"));
    let book = with_part(
        &ranked_book(),
        TABLE,
        r#"selected="0"><x v="0"/>"#,
        r#"selected="0"><x v="3"/>"#,
    );
    assert!(refused(&book, json!([])).contains("[value_sort]"));
}

#[test]
fn a_date_in_a_new_month_adds_its_month_under_its_year() {
    // A row inserted inside the source grows the range; 2024-06-10 lands in 2024 › Jun.
    let out = refresh(
        &monthly_book(),
        json!([
            {"op": "insert_rows", "sheet": "Data", "before": 7, "count": 1},
            set("Data", json!([{"ref": "A7", "value": 45453}, {"ref": "B7", "value": 12}]))
        ]),
    );
    assert_eq!(
        column(&out, "A", 4..=12),
        [
            "2024",
            "Jan",
            "Feb",
            "Jun",
            "Nov",
            "2025",
            "Jan",
            "Mar",
            "Grand Total"
        ]
    );
    assert_eq!(value(&model(&out), "Pivot", "B7"), "12");
    assert_eq!(value(&model(&out), "Pivot", "B12"), "92");
    assert!(part_text(&out, TABLE).contains(r#"<location ref="A3:B12""#));
    // The range stays 2024-01-15 … 2025-03-05, so the group items are kept.
    assert!(part_text(&out, CACHE).contains(r#"<s v=">3/5/2025"/></groupItems>"#));
}

#[test]
fn a_date_past_an_automatic_end_moves_the_range_and_adds_its_year() {
    let out = refresh(
        &monthly_book(),
        json!([set("Data", json!([{"ref": "A7", "value": 46054}]))]),
    );
    // 46054 = 2026-02-01.
    assert_eq!(column(&out, "A", 8..=11), ["2025", "Jan", "2026", "Feb"]);
    let cache = part_text(&out, CACHE);
    assert!(
        cache.contains(r#"endDate="2026-02-01T00:00:00""#),
        "{cache}"
    );
    assert!(cache.contains(r#"<s v="2025"/><s v="2026"/><s v=">2/1/2026"/></groupItems>"#));
    assert!(cache.contains(r#"maxDate="2026-02-01T00:00:00""#));
    let t = part_text(&out, TABLE);
    assert!(t.contains(r#"<items count="5"><item x="0"/><item x="1"/><item x="2"/><item x="3"/><item x="4"/></items>"#), "{t}");
}

#[test]
fn a_date_past_a_fixed_end_goes_to_the_after_bucket() {
    let book = with_part(
        &monthly_book(),
        CACHE,
        r#"<rangePr groupBy="years""#,
        r#"<rangePr autoEnd="0" groupBy="years""#,
    );
    let book = with_part(
        &book,
        CACHE,
        r#"<rangePr groupBy="months""#,
        r#"<rangePr autoEnd="0" groupBy="months""#,
    );
    let out = refresh(
        &book,
        json!([set("Data", json!([{"ref": "A7", "value": 46054}]))]),
    );
    assert_eq!(column(&out, "A", 10..=11), [">3/5/2025", ">3/5/2025"]);
    assert!(part_text(&out, CACHE).contains(r#"endDate="2025-03-05T00:00:00""#));
}

#[test]
fn tampered_date_groups_are_refused() {
    // A cached date moved to another month: the saved cells no longer match.
    let book = with_part(
        &monthly_book(),
        CACHE,
        r#"<d v="2024-02-03T00:00:00"/>"#,
        r#"<d v="2024-03-03T00:00:00"/>"#,
    );
    assert!(refused(&book, json!([])).contains("[layout]"));
    // Group items that do not fit the range, or a range without bounds.
    let book = with_part(&monthly_book(), CACHE, r#"<s v="2025"/>"#, "");
    assert!(refused(&book, json!([])).contains("[date_grouping]"));
    let book = with_part(
        &monthly_book(),
        CACHE,
        r#"groupBy="months" startDate="2024-01-15T00:00:00""#,
        r#"groupBy="months""#,
    );
    assert!(refused(&book, json!([])).contains("[date_grouping]"));
    // Labels in a style the range does not give cannot be rewritten when the range moves.
    let book = with_part(
        &monthly_book(),
        CACHE,
        r#"<s v="&lt;1/15/2024"/><s v="2024"/>"#,
        r#"<s v="&lt;Jan 2024"/><s v="2024"/>"#,
    );
    let err = refused(
        &book,
        json!([set("Data", json!([{"ref": "A7", "value": 46054}]))]),
    );
    assert!(err.contains("[group_labels]"), "{err}");
}

#[test]
fn number_bands_move_with_an_automatic_end() {
    // 8 becomes 40: a new band 33-42 and the after label follows (>43).
    let out = refresh(
        &banded_book(),
        json!([set("Data", json!([{"ref": "B6", "value": 40}]))]),
    );
    assert_eq!(
        column(&out, "A", 4..=8),
        ["3-12", "13-22", "23-32", "33-42", "Grand Total"]
    );
    assert_eq!(column(&out, "B", 4..=8), ["2", "1", "1", "1", "5"]);
    let cache = part_text(&out, CACHE);
    assert!(
        cache.contains(r#"<rangePr startNum="3" endNum="40" groupInterval="10"/>"#),
        "{cache}"
    );
    assert!(cache.contains(r#"<s v="33-42"/><s v=">43"/></groupItems>"#));
}

#[test]
fn a_number_below_a_fixed_start_goes_to_the_before_bucket() {
    let book = with_part(
        &banded_book(),
        CACHE,
        "<rangePr ",
        r#"<rangePr autoStart="0" "#,
    );
    let out = refresh(
        &book,
        json!([set("Data", json!([{"ref": "B2", "value": 1}]))]),
    );
    assert_eq!(column(&out, "A", 4..=5), ["<3", "3-12"]);
    assert_eq!(column(&out, "B", 4..=5), ["1", "2"]);
}

#[test]
fn tampered_number_bands_are_refused() {
    let records = "xl/pivotCache/pivotCacheRecords1.xml";
    let book = with_part(
        &banded_book(),
        records,
        r#"<x v="2"/></r>"#,
        r#"<x v="3"/></r>"#,
    );
    assert!(refused(&book, json!([])).contains("[layout]"));
    let book = with_part(
        &banded_book(),
        CACHE,
        r#"groupInterval="10""#,
        r#"groupInterval="5""#,
    );
    assert!(refused(&book, json!([])).contains("[number_grouping]"));
}
