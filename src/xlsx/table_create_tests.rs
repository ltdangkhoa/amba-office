//! Insert ▸ Table (Ctrl+T) over a selection (`create_table`).

use rust_xlsxwriter::Workbook as Writer;
use serde_json::{json, Value};

use crate::xlsx::test_support::*;

/// Sheet Data: A1 "Name", B1 empty, C1 "name", D1 7 (a number), rows 2..3 of values.
fn book() -> Vec<u8> {
    let mut wb = Writer::new();
    let s = wb.add_worksheet().set_name("Data").unwrap();
    s.write_string(0, 0, "Name").unwrap();
    s.write_string(0, 2, "name").unwrap();
    s.write_number(0, 3, 7.0).unwrap();
    for r in 1..3u32 {
        for c in 0..4u16 {
            s.write_number(r, c, f64::from(r * 10 + u32::from(c)))
                .unwrap();
        }
    }
    s.write_string(5, 0, "below").unwrap();
    wb.save_to_buffer().unwrap()
}

fn apply(input: &[u8], ops: Value) -> Vec<u8> {
    let (out, report) = run(input, ops);
    assert!(report.problems.is_empty(), "{:?}", report.problems);
    out.bytes
}

fn refused(input: &[u8], ops: Value) -> String {
    match try_run(input, ops) {
        Ok(_) => panic!("expected a refusal"),
        Err(e) => e,
    }
}

#[test]
fn headers_are_made_distinct_and_written_into_the_cells() {
    let out = apply(
        &book(),
        json!([{ "op": "create_table", "sheet": "Data", "range": "A1:D3" }]),
    );
    let m = model(&out);
    assert_eq!(value(&m, "Data", "A1"), "Name");
    assert_eq!(value(&m, "Data", "B1"), "Column1");
    assert_eq!(value(&m, "Data", "C1"), "name2");
    assert_eq!(value(&m, "Data", "D1"), "7");
    let t = part_text(&out, "xl/tables/table1.xml");
    assert!(t.contains(r#"name="Table1""#), "{t}");
    assert!(t.contains(r#"ref="A1:D3""#), "{t}");
    assert!(t.contains(r#"<autoFilter ref="A1:D3""#), "{t}");
    assert!(
        t.contains(r#"<tableStyleInfo name="TableStyleMedium2""#),
        "{t}"
    );
    for n in ["Name", "Column1", "name2", "7"] {
        assert!(t.contains(&format!(r#"name="{n}""#)), "{n}: {t}");
    }
    let s = part_text(&out, "xl/worksheets/sheet1.xml");
    // D1 became text, as a header cell.
    let d1 = &s[s.find(r#"<c r="D1""#).unwrap()..];
    assert!(d1[..d1.find("/c>").unwrap()].contains(r#"t="s""#), "{d1}");
    assert!(part_text(&out, "[Content_Types].xml").contains("/xl/tables/table1.xml"));
    assert!(part_text(&out, "xl/worksheets/_rels/sheet1.xml.rels").contains("tables/table1.xml"));
}

#[test]
fn without_headers_a_column_row_is_inserted_above() {
    let out = apply(
        &book(),
        json!([
            { "op": "create_table", "sheet": "Data", "range": "A2:D3", "has_headers": false },
            { "op": "create_table", "sheet": "Data", "range": "F1:F1" }
        ]),
    );
    let m = model(&out);
    assert_eq!(value(&m, "Data", "A1"), "Name");
    assert_eq!(value(&m, "Data", "A2"), "Column1");
    assert_eq!(value(&m, "Data", "D2"), "Column4");
    assert_eq!(value(&m, "Data", "A3"), "10");
    assert_eq!(value(&m, "Data", "D4"), "23");
    assert_eq!(value(&m, "Data", "A7"), "below");
    let t = part_text(&out, "xl/tables/table1.xml");
    assert!(t.contains(r#"ref="A2:D4""#), "{t}");
    assert!(t.contains(r#"name="Column4""#), "{t}");
    // A one-row selection takes the empty row below as its data row.
    let t2 = part_text(&out, "xl/tables/table2.xml");
    assert!(t2.contains(r#"name="Table2""#), "{t2}");
    assert!(t2.contains(r#"ref="F1:F2""#), "{t2}");
    assert_eq!(value(&m, "Data", "F1"), "Column1");
}

#[test]
fn overlap_and_merged_cells_are_refused() {
    let p = refused(
        &book(),
        json!([
            { "op": "create_table", "sheet": "Data", "range": "A1:B3" },
            { "op": "create_table", "sheet": "Data", "range": "B2:C4" }
        ]),
    );
    assert!(p.contains("overlaps table"), "{p}");
    let p = refused(
        &book(),
        json!([
            { "op": "merge_cells", "sheet": "Data", "range": "A2:B2" },
            { "op": "create_table", "sheet": "Data", "range": "A1:D3" }
        ]),
    );
    assert!(p.contains("merged cells"), "{p}");
}

#[test]
fn a_pivot_table_is_refused() {
    let p = refused(
        &crate::xlsx::pivot::fixture::source_book(),
        json!([
            { "op": "create_pivot", "source": "Data!A1:D9",
              "pivot": { "rows": ["Region"], "values": ["Amount"] } },
            { "op": "create_table", "sheet": "Pivot", "range": "A3:B4" }
        ]),
    );
    assert!(p.contains("pivot table"), "{p}");
}
