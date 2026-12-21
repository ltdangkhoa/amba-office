//! Table Style Options: the totals row on/off and the style flags (`set_table_options`).

use rust_xlsxwriter::{Table, TableColumn, Workbook as Writer};
use serde_json::json;

use crate::xlsx::test_support::*;

/// Sheet Data: table Sales on A1:B4 (Item, Qty 1..3, or text in Qty when `text`), "under"
/// in A5 when `under`.
fn book(text: bool, under: bool) -> Vec<u8> {
    let mut wb = Writer::new();
    let s = wb.add_worksheet().set_name("Data").unwrap();
    for r in 1..4u32 {
        s.write_string(r, 0, format!("Item {r}")).unwrap();
        if text {
            s.write_string(r, 1, format!("q{r}")).unwrap();
        } else {
            s.write_number(r, 1, f64::from(r)).unwrap();
        }
    }
    if under {
        s.write_string(4, 0, "under").unwrap();
    }
    let cols = ["Item", "Qty"].map(|h| TableColumn::new().set_header(h));
    let t = Table::new().set_name("Sales").set_columns(&cols);
    s.add_table(0, 0, 3, 1, &t).unwrap();
    wb.save_to_buffer().unwrap()
}

fn options(input: &[u8], opts: serde_json::Value) -> Vec<u8> {
    let mut op = json!({ "op": "set_table_options", "table": "Sales" });
    for (k, v) in opts.as_object().unwrap() {
        op[k] = v.clone();
    }
    let (out, report) = run(input, json!([op]));
    assert!(report.problems.is_empty(), "{:?}", report.problems);
    out.bytes
}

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

fn table_xml(bytes: &[u8]) -> String {
    part_text(bytes, "xl/tables/table1.xml")
}

#[test]
fn the_totals_row_sums_a_number_column_and_labels_the_first() {
    let out = options(&book(false, false), json!({ "totals_row": true }));
    let m = model(&out);
    assert_eq!(value(&m, "Data", "A5"), "Total");
    assert_eq!(formula(&m, "Data", "B5"), "SUBTOTAL(109,Sales[Qty])");
    assert_eq!(cached(&out, "B5"), "6");
    let t = table_xml(&out);
    assert!(t.contains(r#"ref="A1:B5""#), "{t}");
    assert!(t.contains(r#"totalsRowCount="1""#), "{t}");
    assert!(!t.contains("totalsRowShown=\"0\""), "{t}");
    assert!(t.contains(r#"<autoFilter ref="A1:B4""#), "{t}");
    assert!(t.contains(r#"totalsRowLabel="Total""#), "{t}");
    assert!(t.contains(r#"totalsRowFunction="sum""#), "{t}");
}

#[test]
fn a_text_column_is_counted_and_a_taken_row_below_moves_down() {
    let out = options(&book(true, true), json!({ "totals_row": true }));
    let m = model(&out);
    assert_eq!(formula(&m, "Data", "B5"), "SUBTOTAL(103,Sales[Qty])");
    assert_eq!(cached(&out, "B5"), "3");
    assert_eq!(value(&m, "Data", "A6"), "under");
}

#[test]
fn turning_the_totals_row_off_and_on_again_keeps_the_columns_totals() {
    let on = options(&book(false, false), json!({ "totals_row": true }));
    let off = options(&on, json!({ "totals_row": false }));
    let m = model(&off);
    assert_eq!(value(&m, "Data", "A5"), "");
    assert!(cell(&m, "Data", "B5").is_none_or(|c| c.formula.is_none()));
    let t = table_xml(&off);
    assert!(t.contains(r#"ref="A1:B4""#), "{t}");
    assert!(!t.contains("totalsRowCount"), "{t}");
    assert!(t.contains(r#"totalsRowFunction="sum""#), "{t}");
    let again = options(&off, json!({ "totals_row": true }));
    let m = model(&again);
    assert_eq!(value(&m, "Data", "A5"), "Total");
    assert_eq!(cached(&again, "B5"), "6");
    // Already on: nothing changes.
    let same = options(&again, json!({ "totals_row": true }));
    assert_eq!(table_xml(&same), table_xml(&again));
}

#[test]
fn style_flags_set_the_table_style_info() {
    let out = options(
        &book(false, false),
        json!({ "banded_rows": false, "banded_columns": true, "first_column": true, "last_column": true }),
    );
    let t = table_xml(&out);
    for f in [
        r#"showRowStripes="0""#,
        r#"showColumnStripes="1""#,
        r#"showFirstColumn="1""#,
        r#"showLastColumn="1""#,
    ] {
        assert!(t.contains(f), "{f}: {t}");
    }
    assert!(!t.contains("totalsRowCount"), "{t}");
    // The layout reads them back for the ribbon's check boxes.
    let l = crate::xlsx::view::LayoutTable::parse(t.as_bytes()).unwrap();
    let o = l.style_options.unwrap();
    assert_eq!(
        (
            o.banded_rows,
            o.banded_columns,
            o.first_column,
            o.last_column
        ),
        (false, true, true, true)
    );
}

#[test]
fn an_unknown_table_is_refused() {
    let err = try_run(
        &book(false, false),
        json!([{ "op": "set_table_options", "table": "Nope", "banded_rows": true }]),
    )
    .err()
    .unwrap();
    assert!(err.contains("Nope"), "{err}");
}
