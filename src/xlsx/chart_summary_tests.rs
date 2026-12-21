//! A chart's summary (`view::ChartSummary`) reads what the chart edit ops write, and its
//! fields go back into those ops unchanged.

use serde_json::{json, Value};

use super::chart_edit::CHART_TYPES;
use super::test_support::{run, small_book};
use crate::text::FontLibrary;
use crate::xlsx::view::{sheet_layout, ChartSummary, ViewWorkbook, OTHER_CHART_TYPE};

/// The summary of the chart on Data (anchor 0), read as the grid reads it.
fn summary(bytes: &[u8]) -> ChartSummary {
    let wb = ViewWorkbook::from_bytes(bytes.to_vec()).unwrap();
    let i = wb.sheet_index("Data").unwrap();
    let direct = wb
        .chart_summary(i, 0)
        .unwrap()
        .expect("anchor 0 is a chart");
    let sheet = wb.sheet_at(i).unwrap();
    let drawn = wb
        .sheet_charts_with_summaries(
            i,
            &sheet_layout(&sheet),
            &FontLibrary::bundled(),
            crate::numfmt::Locale::EnUs,
        )
        .unwrap();
    assert_eq!(drawn.len(), 1);
    assert_eq!(drawn[0].1.as_ref(), Some(&direct), "both paths agree");
    direct
}

fn edit(bytes: &[u8], ops: Value) -> Vec<u8> {
    run(bytes, ops).0.bytes
}

fn op(name: &str, rest: Value) -> Value {
    let mut o = json!({ "op": name, "sheet": "Data", "anchor": 0 });
    for (k, v) in rest.as_object().unwrap() {
        o[k] = v.clone();
    }
    json!([o])
}

#[test]
fn the_fixture_chart_reads_as_a_column_chart_with_its_ranges() {
    let s = summary(&small_book());
    assert_eq!(s.kind.as_deref(), Some("column"));
    assert_eq!(s.title, None, "one unnamed series: no automatic title");
    assert_eq!(s.series.len(), 1);
    let ser = &s.series[0];
    assert_eq!(ser.categories.as_deref(), Some("Data!$A$2:$A$5"));
    assert_eq!(ser.values.as_deref(), Some("Data!$D$2:$D$5"));
    assert_eq!((ser.name.as_deref(), ser.name_ref.as_deref()), (None, None));
    assert_eq!(s.axis_titles.category, None);
    assert_eq!(s.axis_titles.value, None);
    let json = serde_json::to_value(&s).unwrap();
    for k in ["title", "type", "legend", "axisTitles", "series"] {
        assert!(json.get(k).is_some(), "{k} in {json}");
    }
    assert!(json["series"][0].get("nameRef").is_some());
    assert!(json["axisTitles"].get("category").is_some());
}

#[test]
fn feeding_the_summary_back_into_the_ops_changes_nothing() {
    let book = edit(
        &small_book(),
        json!([
            { "op": "set_chart_title", "sheet": "Data", "anchor": 0, "text": "Doanh thu" },
            { "op": "set_chart_legend", "sheet": "Data", "anchor": 0, "position": "bottom" },
            { "op": "set_axis_title", "sheet": "Data", "anchor": 0, "axis": "value", "text": "Đồng" },
            { "op": "set_chart_series_range", "sheet": "Data", "anchor": 0, "series": 0,
              "values": "Data!$B$2:$B$5", "name": "Data!$B$1" },
        ]),
    );
    let before = summary(&book);
    let ser = &before.series[0];
    let ser_name = ser.name_ref.clone().or_else(|| ser.name.clone());
    let back = edit(
        &book,
        json!([
            { "op": "set_chart_type", "sheet": "Data", "anchor": 0, "type": before.kind },
            { "op": "set_chart_legend", "sheet": "Data", "anchor": 0, "position": before.legend },
            { "op": "set_chart_title", "sheet": "Data", "anchor": 0, "text": before.title },
            { "op": "set_axis_title", "sheet": "Data", "anchor": 0, "axis": "category",
              "text": before.axis_titles.category },
            { "op": "set_axis_title", "sheet": "Data", "anchor": 0, "axis": "value",
              "text": before.axis_titles.value },
            { "op": "set_chart_series_range", "sheet": "Data", "anchor": 0, "series": 0,
              "values": ser.values, "categories": ser.categories, "name": ser_name },
        ]),
    );
    assert_eq!(summary(&back), before);
}

#[test]
fn every_named_type_reads_back_as_itself() {
    let base = small_book();
    for t in CHART_TYPES {
        let out = edit(&base, op("set_chart_type", json!({ "type": t })));
        let s = summary(&out);
        assert_eq!(s.kind.as_deref(), Some(*t));
        // And the same type again leaves the summary as it was.
        let again = edit(&out, op("set_chart_type", json!({ "type": s.kind })));
        assert_eq!(summary(&again), s, "{t}");
    }
}

#[test]
fn the_summary_follows_each_edit() {
    let base = small_book();
    let s = summary(&edit(
        &base,
        json!([
            { "op": "set_chart_title", "sheet": "Data", "anchor": 0, "text": "Q4 & lãi" },
            { "op": "set_chart_type", "sheet": "Data", "anchor": 0, "type": "bar_stacked" },
            { "op": "set_chart_legend", "sheet": "Data", "anchor": 0, "position": "tr" },
            { "op": "set_axis_title", "sheet": "Data", "anchor": 0, "axis": "category", "text": "Mặt hàng" },
            { "op": "set_axis_title", "sheet": "Data", "anchor": 0, "axis": "value", "text": "Đồng" },
            { "op": "set_chart_series_range", "sheet": "Data", "anchor": 0, "series": 0,
              "values": "B2:B5", "categories": "A2:A5", "name": "Số lượng" },
        ]),
    ));
    assert_eq!(s.title.as_deref(), Some("Q4 & lãi"));
    assert_eq!(s.kind.as_deref(), Some("bar_stacked"));
    assert_eq!(
        s.legend.as_deref(),
        Some("top_right"),
        "the op's word, not c:legendPos"
    );
    assert_eq!(s.axis_titles.category.as_deref(), Some("Mặt hàng"));
    assert_eq!(s.axis_titles.value.as_deref(), Some("Đồng"));
    let ser = &s.series[0];
    assert_eq!(ser.name.as_deref(), Some("Số lượng"));
    assert_eq!(ser.name_ref, None, "a typed name reads no cell");
    // A reference without a sheet is qualified with the chart's sheet.
    assert!(ser.values.as_deref().unwrap().ends_with("B2:B5"), "{ser:?}");
    assert!(
        ser.categories.as_deref().unwrap().ends_with("A2:A5"),
        "{ser:?}"
    );

    // A name read from a cell: the reference and its cached text.
    let named = summary(&edit(
        &base,
        op(
            "set_chart_series_range",
            json!({ "series": 0, "values": "Data!$B$2:$B$5", "name": "Data!$B$1" }),
        ),
    ));
    let ser = &named.series[0];
    assert_eq!(ser.name_ref.as_deref(), Some("Data!$B$1"));
    assert!(
        ser.name.is_some(),
        "the cache gives the shown name: {ser:?}"
    );
    assert_eq!(
        named.title, ser.name,
        "one named series titles the chart itself"
    );

    // Removed: no title, no legend, no axis title.
    let gone = summary(&edit(
        &base,
        json!([
            { "op": "set_chart_title", "sheet": "Data", "anchor": 0, "text": null },
            { "op": "set_chart_legend", "sheet": "Data", "anchor": 0, "position": null },
            { "op": "set_axis_title", "sheet": "Data", "anchor": 0, "axis": "value", "text": "x" },
            { "op": "set_axis_title", "sheet": "Data", "anchor": 0, "axis": "value", "text": null },
        ]),
    ));
    assert_eq!(
        (gone.title, gone.legend, gone.axis_titles.value),
        (None, None, None)
    );
}

#[test]
fn a_scatter_keeps_its_x_and_y_ranges_and_axis_titles() {
    let s = summary(&edit(
        &small_book(),
        json!([
            { "op": "set_chart_type", "sheet": "Data", "anchor": 0, "type": "scatter" },
            { "op": "set_axis_title", "sheet": "Data", "anchor": 0, "axis": "category", "text": "X" },
            { "op": "set_axis_title", "sheet": "Data", "anchor": 0, "axis": "value", "text": "Y" },
        ]),
    ));
    assert_eq!(s.kind.as_deref(), Some("scatter"));
    assert_eq!(s.series[0].categories.as_deref(), Some("Data!$A$2:$A$5"));
    assert_eq!(s.series[0].values.as_deref(), Some("Data!$D$2:$D$5"));
    assert_eq!(s.axis_titles.category.as_deref(), Some("X"));
    assert_eq!(s.axis_titles.value.as_deref(), Some("Y"));
}

const C: &str = r#"xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main""#;

fn part(plot: &str, rest: &str) -> String {
    format!(
        r#"<c:chartSpace {C}><c:chart>{rest}<c:plotArea>{plot}</c:plotArea></c:chart></c:chartSpace>"#
    )
}

fn ser(f: &str) -> String {
    format!(
        r#"<c:ser><c:idx val="0"/><c:order val="0"/><c:val><c:numRef><c:f>{f}</c:f></c:numRef></c:val></c:ser>"#
    )
}

#[test]
fn combos_3d_and_other_plots_are_other_and_typed_data_has_no_range() {
    let combo = part(
        &format!(
            r#"<c:barChart><c:barDir val="col"/>{}<c:axId val="1"/><c:axId val="2"/></c:barChart><c:lineChart>{}<c:axId val="1"/><c:axId val="2"/></c:lineChart>"#,
            ser("S!$A$1:$A$3"),
            ser("S!$B$1:$B$3")
        ),
        "",
    );
    let s = ChartSummary::from_xml(combo.as_bytes()).unwrap();
    assert_eq!(s.kind.as_deref(), Some(OTHER_CHART_TYPE));
    let vals: Vec<_> = s.series.iter().map(|x| x.values.as_deref()).collect();
    assert_eq!(
        vals,
        [Some("S!$A$1:$A$3"), Some("S!$B$1:$B$3")],
        "plot order"
    );
    assert_eq!(s.title, None, "no title element over two series");
    assert_eq!(s.legend, None);

    for plot in [
        "bar3DChart",
        "radarChart",
        "bubbleChart",
        "stockChart",
        "surfaceChart",
    ] {
        let x = part(&format!("<c:{plot}>{}</c:{plot}>", ser("S!$A$1:$A$3")), "");
        let s = ChartSummary::from_xml(x.as_bytes()).unwrap();
        assert_eq!(s.kind.as_deref(), Some(OTHER_CHART_TYPE), "{plot}");
    }
    // Defaults: barDir col, grouping clustered; a legend without legendPos is on the right;
    // an empty c:title over two series is Excel's "Chart Title".
    let plain = part(
        &format!(
            "<c:barChart>{}{}</c:barChart>",
            ser("S!A1:A2"),
            ser("S!B1:B2")
        ),
        "<c:title/><c:legend/>",
    );
    let s = ChartSummary::from_xml(plain.as_bytes()).unwrap();
    assert_eq!(s.kind.as_deref(), Some("column"));
    assert_eq!(s.legend.as_deref(), Some("right"));
    assert_eq!(s.title.as_deref(), Some("Chart Title"));
    // Literal data reads no cells.
    let lit = part(
        r#"<c:pieChart><c:ser><c:tx><c:v>Typed</c:v></c:tx><c:val><c:numLit><c:ptCount val="1"/><c:pt idx="0"><c:v>1</c:v></c:pt></c:numLit></c:val></c:ser></c:pieChart>"#,
        r#"<c:autoTitleDeleted val="1"/>"#,
    );
    let s = ChartSummary::from_xml(lit.as_bytes()).unwrap();
    assert_eq!(s.kind.as_deref(), Some("pie"));
    assert_eq!(s.series[0].values, None);
    assert_eq!(s.series[0].name.as_deref(), Some("Typed"));
    assert_eq!(s.title, None, "the automatic title was deleted");
    assert_eq!(s.axis_titles.category, None, "a pie has no axes");
    // No plot: no type. Not a chart: no summary.
    let empty = format!(r#"<c:chartSpace {C}><c:chart/></c:chartSpace>"#);
    assert_eq!(ChartSummary::from_xml(empty.as_bytes()).unwrap().kind, None);
    assert!(ChartSummary::from_xml(b"<worksheet/>").is_none());
    assert!(ChartSummary::from_xml(b"not xml").is_none());
}

#[test]
fn an_anchor_that_is_not_a_chart_has_no_summary() {
    let wb = ViewWorkbook::from_bytes(small_book()).unwrap();
    let data = wb.sheet_index("Data").unwrap();
    assert!(
        wb.chart_summary(data, 1).unwrap().is_none(),
        "past the last anchor"
    );
    let summary_sheet = wb.sheet_index("Summary").unwrap();
    assert!(
        wb.chart_summary(summary_sheet, 0).unwrap().is_none(),
        "no drawing"
    );
    assert!(wb.chart_summary(99, 0).unwrap().is_none());
}
