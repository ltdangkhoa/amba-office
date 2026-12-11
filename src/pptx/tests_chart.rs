//! Chart tests: series values/categories with the embedded workbook kept consistent (the
//! xlsx engine writes it; its Excel table follows), new charts, tables.

use std::io::Cursor;

use calamine::{open_workbook_from_rs, Data, Reader, Xlsx};
use serde_json::json;

use super::test_support::*;
use crate::edit_pptx::edit_with;
use crate::gate_pptx::{chart_consistency, verify_pptx_edit};
use crate::pptx::apply::Inputs;
use crate::pptx::ops::parse_ops;

fn sheet(bytes: &[u8], emb: &str) -> calamine::Range<Data> {
    let wb_bytes = parts(bytes).remove(emb).unwrap();
    let mut wb: Xlsx<_> = open_workbook_from_rs(Cursor::new(wb_bytes)).unwrap();
    wb.worksheet_range("Sheet1").unwrap()
}

#[test]
fn chart_series_and_categories_update_the_embedded_workbook() {
    let input = fixture("deck_filled.pptx");
    let e = run(
        &input,
        json!([{ "op": "set_chart_data", "slide": 4, "categories": ["Q1", "Q2", "Q3", "Q4", "Q1 2027"],
            "series": [{ "values": [2.1, 2.4, 2.2, 2.9, 3.3] }, { "name": "Chi phí", "values": [1, 1.1, 1.2, 1.3, 1.4] }],
            "title": "Doanh thu theo quý" }]),
    );
    let mut ch = changed(&input, &e.bytes);
    ch.sort();
    assert_eq!(
        ch,
        vec![
            "ppt/charts/chart1.xml",
            "ppt/embeddings/Microsoft_Excel_Sheet1.xlsx"
        ]
    );
    let m = inspect(&e.bytes);
    let c = &m["slides"][3]["shapes"][1]["chart"];
    assert_eq!(c["title"], "Doanh thu theo quý");
    assert_eq!(c["series"][1]["name"], "Chi phí");
    assert_eq!(c["series"][1]["range"], "Sheet1!$C$2:$C$6");
    let s = sheet(&e.bytes, "ppt/embeddings/Microsoft_Excel_Sheet1.xlsx");
    assert_eq!(s.get_value((5, 0)), Some(&Data::String("Q1 2027".into())));
    assert_eq!(s.get_value((5, 1)), Some(&Data::Float(3.3)));
    assert_eq!(s.get_value((0, 2)), Some(&Data::String("Chi phí".into())));
    assert!(chart_consistency(&parts(&e.bytes), "ppt/charts/chart1.xml").is_empty());
    // Shrinking clears the cells that fell out of the ranges.
    let e2 = run(
        &e.bytes,
        json!([{ "op": "set_chart_data", "slide": 4, "categories": ["H1", "H2"], "series": [{ "values": [4.5, 5.1] }], "remove_other_series": true }]),
    );
    let s = sheet(&e2.bytes, "ppt/embeddings/Microsoft_Excel_Sheet1.xlsx");
    assert!(matches!(s.get_value((3, 1)), None | Some(Data::Empty)));
    assert!(matches!(s.get_value((0, 2)), None | Some(Data::Empty)));
}

#[test]
fn gate_rejects_a_chart_cache_that_contradicts_its_workbook() {
    let input = fixture("deck_filled.pptx");
    let ops = parse_ops(
        &json!([{ "op": "set_chart_data", "slide": 4, "series": [{ "values": [1, 2, 3, 4] }] }]),
    )
    .unwrap();
    let e = edit_with(&input, &ops, &Inputs::default(), false, |deck| {
        let d = deck.doc("ppt/charts/chart1.xml")?;
        d.root.walk_mut(&mut |el| {
            if el.local() == "v" && el.text() == "3" {
                el.set_text("33");
            }
        });
        deck.touch("ppt/charts/chart1.xml");
        Ok(())
    })
    .unwrap();
    let g = verify_pptx_edit(&input, &e.bytes, &e.scope);
    assert!(
        g.problems.iter().any(|p| p.contains("embedded workbook")),
        "{:?}",
        g.problems
    );
}

#[test]
fn python_pptx_charts_with_excel_tables() {
    let input = host_corpus!("templates/pptx/python-pptx-cht-series.pptx");
    let m = inspect(&input);
    let c = &m["slides"][0]["shapes"][0]["chart"];
    let n_series = c["series"].as_array().unwrap().len();
    let cats = c["series"][0]["categories"].as_array().unwrap().len();
    let mut series: Vec<serde_json::Value> = (0..n_series + 1)
        .map(|k| json!({ "name": format!("S{k}"), "values": vec![k as f64; cats + 2] }))
        .collect();
    series[0]["name"] = json!("Doanh số");
    let cats_v: Vec<String> = (0..cats + 2).map(|i| format!("C{i}")).collect();
    let e = run(
        &input,
        json!([{ "op": "set_chart_data", "slide": 1, "categories": cats_v, "series": series }]),
    );
    let p = parts(&e.bytes);
    let emb = p
        .keys()
        .find(|k| k.starts_with("ppt/embeddings/") && changed(&input, &e.bytes).contains(k))
        .unwrap()
        .clone();
    let wb = p[&emb].clone();
    let t = crate::verifier::package::read_all(&wb).unwrap();
    let table = String::from_utf8(t["xl/tables/table1.xml"].clone()).unwrap();
    assert!(
        table.contains(&format!("count=\"{}\"", n_series + 2)),
        "{table}"
    );
    assert!(table.contains("name=\"Doanh số\""), "{table}");
    // Pie and doughnut charts (datalabels fixture).
    let pie = host_corpus!("templates/pptx/python-pptx-cht-datalabels.pptx");
    let e = run(
        &pie,
        json!([{ "op": "set_chart_data", "slide": 5, "categories": ["A", "B", "C"], "series": [{ "values": [50, 30, 20] }] }]),
    );
    assert_eq!(
        inspect(&e.bytes)["slides"][4]["shapes"][0]["chart"]["series"][0]["values"],
        json!([50.0, 30.0, 20.0])
    );
    // Scatter charts are refused with a pointer.
    let sc = host_corpus!("templates/pptx/python-pptx-cht-series.pptx");
    let err = try_run_with(
        &sc,
        json!([{ "op": "set_chart_data", "slide": 5, "series": [{ "values": [1, 2, 3] }] }]),
        &[],
    )
    .err()
    .unwrap();
    assert!(
        err.contains("scatterChart") && err.contains("office_script"),
        "{err}"
    );
}

#[test]
fn velis_chart_and_new_chart_types() {
    let input = host_corpus!("templates/pptx/velis-sample.pptx");
    let e = run(
        &input,
        json!([
            { "op": "set_chart_data", "slide": 8, "categories": ["Hà Nội", "TP.HCM", "Đà Nẵng"], "series": [
                { "name": "2025", "values": [1, 2, 3] }, { "name": "2026", "values": [2, 3, 4] }], "remove_other_series": true },
            { "op": "add_chart", "slide": 2, "type": "pie", "categories": ["A", "B"], "series": [{ "name": "Share", "values": [60, 40] }], "x": 0, "y": 0, "cx": 3000000, "cy": 2000000 },
            { "op": "add_chart", "slide": 3, "type": "line", "title": "Trend", "categories": ["1", "2"], "series": [{ "values": [1, 2] }, { "values": [2, 1] }] }
        ]),
    );
    let m = inspect(&e.bytes);
    let s8 = m["slides"][7]["shapes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["kind"] == "chart")
        .unwrap()
        .clone();
    assert_eq!(s8["chart"]["series"].as_array().unwrap().len(), 2);
    assert_eq!(
        s8["chart"]["series"][0]["categories"],
        json!(["Hà Nội", "TP.HCM", "Đà Nẵng"])
    );
    assert!(try_run_with(&input, json!([{ "op": "add_chart", "slide": 2, "type": "pie", "categories": ["A"], "series": [{ "values": [1] }, { "values": [2] }] }]), &[]).is_err());
}

#[test]
fn table_cells_and_rows_keep_cell_formatting() {
    let input = fixture("deck_filled.pptx");
    let e = run(
        &input,
        json!([
            { "op": "set_table", "slide": 3, "rows": [["Malaysia", "2.0", "+5%"]], "start_row": 4 },
            { "op": "add_table_rows", "slide": 3, "rows": [["Total", "10.9", "+17%"]] },
            { "op": "delete_table_rows", "slide": 3, "from": 2 }
        ]),
    );
    let m = inspect(&e.bytes);
    let t = &m["slides"][2]["shapes"][1]["table"];
    assert_eq!(t["rows"], 4);
    assert_eq!(t["cells"][2], json!(["Malaysia", "2.0", "+5%"]));
    assert_eq!(t["cells"][3], json!(["Total", "10.9", "+17%"]));
    let x = part_text(&e.bytes, "ppt/slides/slide3.xml");
    assert!(x.contains(r#"<a:rPr sz="1800"/><a:t>Total</a:t>"#), "{x}");
    assert_eq!(changed(&input, &e.bytes), vec!["ppt/slides/slide3.xml"]);
    assert!(try_run_with(
        &input,
        json!([{ "op": "set_table", "slide": 3, "rows": [["a", "b", "c", "d"]] }]),
        &[]
    )
    .is_err());
}

#[test]
fn table_rows_above_and_columns_in_and_out_pass_the_gate() {
    let input = fixture("deck_filled.pptx");
    let before = inspect(&input)["slides"][2]["shapes"][1]["table"].clone();
    let cols = before["cols"].as_u64().unwrap() as usize;
    let e = run(
        &input,
        json!([
            { "op": "add_table_rows", "slide": 3, "rows": [["Top"]], "after": 0 },
            { "op": "add_table_columns", "slide": 3, "after": 1 },
            { "op": "add_table_columns", "slide": 3, "after": 0, "count": 2 }
        ]),
    );
    let t = &inspect(&e.bytes)["slides"][2]["shapes"][1]["table"];
    assert_eq!(t["rows"], before["rows"].as_u64().unwrap() + 1);
    assert_eq!(t["cols"], cols as u64 + 3);
    assert_eq!(t["cells"][0][2], "Top");
    assert_eq!(t["cells"][1][2], before["cells"][0][0]);
    assert_eq!(t["cells"][1][3], "");
    let e2 = run(
        &e.bytes,
        json!([
            { "op": "delete_table_columns", "slide": 3, "from": 1, "count": 2 },
            { "op": "delete_table_columns", "slide": 3, "from": 2 },
            { "op": "delete_table_rows", "slide": 3, "from": 1 }
        ]),
    );
    assert_eq!(
        inspect(&e2.bytes)["slides"][2]["shapes"][1]["table"],
        before
    );
    assert!(try_run_with(
        &input,
        json!([{ "op": "delete_table_columns", "slide": 3, "from": 1, "count": cols }]),
        &[]
    )
    .is_err());
}

#[test]
fn data_labels_on_bar_and_pie() {
    let input = host_corpus!("templates/pptx/python-pptx-cht-datalabels.pptx");
    let e = run(
        &input,
        json!([
            { "op": "set_data_labels", "slide": 1, "show_value": true, "position": "outEnd", "number_format": "0.0" },
            { "op": "set_data_labels", "slide": 5, "show_percent": true, "show_category": true }
        ]),
    );
    let mut ch = changed(&input, &e.bytes);
    ch.sort();
    assert_eq!(ch, vec!["ppt/charts/chart1.xml", "ppt/charts/chart5.xml"]);
    let x = part_text(&e.bytes, "ppt/charts/chart1.xml");
    assert!(
        x.contains(r#"<c:dLblPos val="outEnd"/>"#) && x.contains(r#"formatCode="0.0""#),
        "{x}"
    );
    let err = try_run_with(
        &input,
        json!([{ "op": "set_data_labels", "slide": 5, "position": "t" }]),
        &[],
    )
    .err()
    .unwrap();
    assert!(err.contains("bestFit"), "{err}");
}
