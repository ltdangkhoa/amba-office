//! Insert / delete cells right or left inside a table's columns, Excel parity: over the
//! table's whole height the shift adds table columns (`Column1`, …) or removes them; over
//! part of it, it is refused as Excel refuses it. Every successful edit passes the
//! verification gate (`run`).
//!
//! Fixture `sales_ledger.xlsx`, sheet Ledger: table SalesTbl A1:F202 (Date, Region, Product,
//! Qty, Unit price, Amount; row 202 is its totals row, Amount a calculated column), H2:I201
//! outside it (`F2*Tax_Rate`, `F2`); Analysis!B1 is `SUM(SalesTbl[Amount])`.

use serde_json::json;

use crate::xlsx::test_support::*;

fn table_xml(bytes: &[u8]) -> String {
    part_text(bytes, "xl/tables/table1.xml")
}

fn names(t: &str) -> Vec<String> {
    t.split("<tableColumn ")
        .skip(1)
        .filter_map(|s| s.split("name=\"").nth(1)?.split('"').next())
        .map(String::from)
        .collect()
}

fn shift(op: &str, range: &str, dir: &str, allow: bool) -> serde_json::Value {
    let mut o = json!({ "op": op, "sheet": "Ledger", "range": range, "shift": dir });
    if allow {
        o["allow_ref_errors"] = json!(true);
    }
    json!([o])
}

#[test]
fn inserting_cells_inside_a_table_adds_table_columns() {
    let input = corpus("sales_ledger.xlsx");
    let (out, report) = run(&input, shift("insert_cells", "C1:D202", "right", false));
    assert!(report.problems.is_empty(), "{:?}", report.problems);
    let t = table_xml(&out.bytes);
    assert!(t.contains(r#"ref="A1:H202""#), "{t}");
    assert!(t.contains(r#"<autoFilter ref="A1:H201"/>"#), "{t}");
    assert!(t.contains(r#"<tableColumns count="8">"#), "{t}");
    assert_eq!(
        names(&t),
        [
            "Date",
            "Region",
            "Column1",
            "Column2",
            "Product",
            "Qty",
            "Unit price",
            "Amount"
        ]
    );
    // New ids after the highest one; the totals functions stay with their columns.
    assert!(t.contains(r#"<tableColumn id="7" name="Column1"/>"#), "{t}");
    assert!(t.contains(r#"<tableColumn id="8" name="Column2"/>"#), "{t}");
    assert!(t.contains(r#"name="Qty" totalsRowFunction="sum""#), "{t}");
    assert!(
        t.contains(r#"name="Product" totalsRowLabel="Total""#),
        "{t}"
    );
    let m = model(&out.bytes);
    assert_eq!(value(&m, "Ledger", "C1"), "Column1");
    assert_eq!(value(&m, "Ledger", "D1"), "Column2");
    assert_eq!(value(&m, "Ledger", "E1"), "Product");
    assert_eq!(value(&m, "Ledger", "E202"), "Total");
    assert_eq!(formula(&m, "Ledger", "F202"), "SUBTOTAL(109,[Qty])");
    // The calculated column moved with its cells and keeps naming its columns.
    assert!(
        t.contains("SalesTbl[[#This Row],[Qty]]*SalesTbl[[#This Row],[Unit price]]"),
        "{t}"
    );
    assert_eq!(
        formula(&m, "Ledger", "H2"),
        "SalesTbl[[#ThisRow],[Qty]]*SalesTbl[[#ThisRow],[Unitprice]]"
    );
    // Formulas outside the table: by name unchanged, by cells moved with the band.
    assert_eq!(formula(&m, "Analysis", "B1"), "SUM(SalesTbl[Amount])");
    assert_eq!(formula(&m, "Ledger", "K2"), "H2");
}

#[test]
fn a_band_taller_than_the_table_also_adds_table_columns() {
    let input = corpus("sales_ledger.xlsx");
    let (out, report) = run(&input, shift("insert_cells", "B1:B250", "right", false));
    assert!(report.problems.is_empty(), "{:?}", report.problems);
    let t = table_xml(&out.bytes);
    assert!(t.contains(r#"ref="A1:G202""#), "{t}");
    assert_eq!(names(&t)[1], "Column1");
}

#[test]
fn inserting_at_the_table_edges() {
    let input = corpus("sales_ledger.xlsx");
    // At its first column the table moves whole, as an entire-column insert moves it.
    let (out, _) = run(&input, shift("insert_cells", "A1:A202", "right", false));
    let t = table_xml(&out.bytes);
    assert!(t.contains(r#"ref="B1:G202""#), "{t}");
    assert_eq!(names(&t).len(), 6);
    // At its last column: a new column before Amount.
    let (out, _) = run(&input, shift("insert_cells", "F1:F202", "right", false));
    let t = table_xml(&out.bytes);
    assert!(t.contains(r#"ref="A1:G202""#), "{t}");
    assert_eq!(names(&t)[5], "Column1");
    assert_eq!(names(&t)[6], "Amount");
    // Right after it: the table stays as it is (it does not extend).
    let (out, _) = run(&input, shift("insert_cells", "G1:G202", "right", false));
    let t = table_xml(&out.bytes);
    assert!(t.contains(r#"ref="A1:F202""#), "{t}");
    assert_eq!(names(&t).len(), 6);
}

#[test]
fn a_new_column_name_skips_taken_names() {
    let input = corpus("sales_ledger.xlsx");
    let (once, _) = run(&input, shift("insert_cells", "C1:C202", "right", false));
    let (twice, _) = run(
        &once.bytes,
        shift("insert_cells", "C1:C202", "right", false),
    );
    let t = table_xml(&twice.bytes);
    assert_eq!(names(&t)[2..4], ["Column2", "Column1"]);
}

#[test]
fn deleting_cells_inside_a_table_removes_table_columns() {
    let input = corpus("sales_ledger.xlsx");
    // A column nothing names goes without a question.
    let (out, report) = run(&input, shift("delete_cells", "C1:C202", "left", false));
    assert!(report.problems.is_empty(), "{:?}", report.problems);
    let t = table_xml(&out.bytes);
    assert!(t.contains(r#"ref="A1:E202""#), "{t}");
    assert!(t.contains(r#"<tableColumns count="5">"#), "{t}");
    assert_eq!(names(&t), ["Date", "Region", "Qty", "Unit price", "Amount"]);
    let m = model(&out.bytes);
    assert_eq!(formula(&m, "Ledger", "C202"), "SUBTOTAL(109,[Qty])");
    assert_eq!(formula(&m, "Ledger", "G2"), "E2*Tax_Rate");
    assert_eq!(formula(&m, "Analysis", "B1"), "SUM(SalesTbl[Amount])");
    // Qty is named by the calculated column: #REF! needs allow_ref_errors.
    let e = try_run(&input, shift("delete_cells", "D1:D202", "left", false))
        .err()
        .unwrap();
    assert!(e.contains("#REF!"), "{e}");
    let (out, report) = run(&input, shift("delete_cells", "D1:D202", "left", true));
    assert!(report.problems.is_empty(), "{:?}", report.problems);
    let t = table_xml(&out.bytes);
    assert!(!t.contains(r#"name="Qty""#), "{t}");
    assert!(
        t.contains("#REF!*SalesTbl[[#This Row],[Unit price]]"),
        "{t}"
    );
    let m = model(&out.bytes);
    assert_eq!(
        formula(&m, "Ledger", "E2"),
        "#REF!*SalesTbl[[#ThisRow],[Unitprice]]"
    );
    assert_eq!(formula(&m, "Ledger", "E202"), "SUBTOTAL(109,[Amount])");
}

#[test]
fn deleting_all_but_one_column_and_a_column_named_outside() {
    let input = corpus("sales_ledger.xlsx");
    let e = try_run(&input, shift("delete_cells", "B1:F202", "left", false))
        .err()
        .unwrap();
    assert!(e.contains("#REF!"), "{e}");
    let (out, report) = run(&input, shift("delete_cells", "B1:F202", "left", true));
    assert!(report.problems.is_empty(), "{:?}", report.problems);
    let t = table_xml(&out.bytes);
    assert!(t.contains(r#"ref="A1:A202""#), "{t}");
    assert!(t.contains(r#"<tableColumns count="1">"#), "{t}");
    assert_eq!(names(&t), ["Date"]);
    let m = model(&out.bytes);
    // Analysis names the deleted Amount column.
    assert_eq!(formula(&m, "Analysis", "B1"), "SUM(#REF!)");
    // H2:I201 moved left with the band; they named F, now deleted.
    assert_eq!(formula(&m, "Ledger", "D2"), "#REF!");
}

#[test]
fn deleting_every_column_of_a_table_is_refused() {
    let input = corpus("sales_ledger.xlsx");
    for range in ["A1:F202", "A1:G210"] {
        let e = try_run(&input, shift("delete_cells", range, "left", true))
            .err()
            .unwrap_or_else(|| panic!("{range} not refused"));
        assert!(
            e.contains("would delete every column of table 'SalesTbl'"),
            "{range}: {e}"
        );
    }
}

#[test]
fn part_of_a_tables_height_is_refused() {
    let input = corpus("sales_ledger.xlsx");
    for (op, range, dir) in [
        ("insert_cells", "C2:C10", "right"),
        ("insert_cells", "C1:C201", "right"),
        ("delete_cells", "C2:C202", "left"),
    ] {
        let e = try_run(&input, shift(op, range, dir, true))
            .err()
            .unwrap_or_else(|| panic!("{range} not refused"));
        assert!(e.contains("would cut table 'SalesTbl'"), "{range}: {e}");
        assert!(e.contains("not allowed"), "{range}: {e}");
    }
}
