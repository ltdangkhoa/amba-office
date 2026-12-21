//! Convert to Range (`convert_table_to_range`).

use rust_xlsxwriter::{Formula, Table, TableColumn, Workbook as Writer};
use serde_json::json;

use crate::xlsx::test_support::*;

/// Sheet Data: table Sales on A1:C4 (Item, Qty 1..3, Double = `[@Qty]*2`), `=SUM(Sales[Qty])`
/// in E1; sheet Other: `=SUM(Sales[Double])` in A1; a name `Qtys` = `Sales[Qty]`.
fn book() -> Vec<u8> {
    let mut wb = Writer::new();
    let s = wb.add_worksheet().set_name("Data").unwrap();
    for r in 1..4u32 {
        s.write_string(r, 0, format!("Item {r}")).unwrap();
        s.write_number(r, 1, f64::from(r)).unwrap();
    }
    s.write_formula(0, 4, "=SUM(Sales[Qty])").unwrap();
    let cols = [
        TableColumn::new().set_header("Item"),
        TableColumn::new().set_header("Qty"),
        TableColumn::new()
            .set_header("Double")
            .set_formula(Formula::new("=[@Qty]*2")),
    ];
    let t = Table::new().set_name("Sales").set_columns(&cols);
    s.add_table(0, 0, 3, 2, &t).unwrap();
    let o = wb.add_worksheet().set_name("Other").unwrap();
    o.write_formula(0, 0, "=SUM(Sales[Double])").unwrap();
    wb.define_name("Qtys", "=Sales[Qty]").unwrap();
    wb.save_to_buffer().unwrap()
}

fn cached(bytes: &[u8], sheet: &str, at: &str) -> String {
    let s = part_text(bytes, sheet);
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

#[test]
fn the_table_goes_and_structured_refs_become_a1() {
    let (out, report) = run(
        &book(),
        json!([{ "op": "convert_table_to_range", "table": "Sales" }]),
    );
    assert!(report.problems.is_empty(), "{:?}", report.problems);
    let out = out.bytes;
    let m = model(&out);
    // Cells stay.
    assert_eq!(value(&m, "Data", "A1"), "Item");
    assert_eq!(value(&m, "Data", "B4"), "3");
    // Formulas read the same cells as absolute references.
    assert_eq!(formula(&m, "Data", "E1"), "SUM($B$2:$B$4)");
    assert_eq!(formula(&m, "Data", "C3"), "$B3*2");
    assert_eq!(formula(&m, "Other", "A1"), "SUM(Data!$C$2:$C$4)");
    assert_eq!(cached(&out, "xl/worksheets/sheet1.xml", "E1"), "6");
    assert_eq!(cached(&out, "xl/worksheets/sheet2.xml", "A1"), "12");
    let wbx = part_text(&out, "xl/workbook.xml");
    assert!(wbx.contains(">Data!$B$2:$B$4<"), "{wbx}");
    // The table part, its relationship, content type and tablePart are gone.
    assert!(!parts(&out).contains_key("xl/tables/table1.xml"));
    assert!(!part_text(&out, "[Content_Types].xml").contains("/xl/tables/"));
    let sheet = part_text(&out, "xl/worksheets/sheet1.xml");
    assert!(!sheet.contains("tablePart"), "{sheet}");
    let rels = part_text(&out, "xl/worksheets/_rels/sheet1.xml.rels");
    assert!(!rels.contains("tables/"), "{rels}");
}

#[test]
fn an_unknown_table_is_refused() {
    let e = try_run(
        &book(),
        json!([{ "op": "convert_table_to_range", "table": "Nope" }]),
    )
    .err()
    .expect("refused");
    assert!(e.contains("no Excel table named 'Nope'"), "{e}");
}

#[test]
fn a_pivot_on_the_table_reads_its_range() {
    let out = run(
        &crate::xlsx::pivot::fixture::source_book(),
        json!([
            { "op": "create_table", "sheet": "Data", "range": "A1:D9" },
            { "op": "create_pivot", "source": "Data!A1:D9",
              "pivot": { "rows": ["Region"], "values": ["Amount"] } },
            { "op": "convert_table_to_range", "table": "Table1" }
        ]),
    )
    .0
    .bytes;
    let c = part_text(&out, "xl/pivotCache/pivotCacheDefinition1.xml");
    assert!(c.contains(r#"ref="A1:D9""#), "{c}");
    assert!(c.contains(r#"sheet="Data""#), "{c}");
    assert!(!c.contains(r#"name="Table1""#), "{c}");
}
