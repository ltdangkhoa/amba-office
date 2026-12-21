//! Chart edits round trip: edit → save → reopen, and the parsed model and the drawn display
//! list show the change.

use serde_json::{json, Value};

use super::test_support::{run, small_book, try_run};
use crate::chart::{self, AxisKind, Grouping, Kind, LegendPos, OfficeTheme};
use crate::display::{DisplayList, Item};
use crate::numfmt::{FormatOptions, Locale};
use crate::text::FontLibrary;
use crate::xlsx::view::{sheet_layout, ViewWorkbook};

/// The chart rust_xlsxwriter put on Data (anchor 0 of its drawing).
const DATA_CHART: &str = "xl/charts/chart1.xml";

fn part(bytes: &[u8], name: &str) -> String {
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes.to_vec())).unwrap();
    let mut s = String::new();
    std::io::Read::read_to_string(&mut z.by_name(name).unwrap(), &mut s).unwrap();
    s
}

fn model(bytes: &[u8]) -> chart::Chart {
    chart::parse_xml(
        part(bytes, DATA_CHART).as_bytes(),
        &OfficeTheme,
        None,
        &FormatOptions::default(),
    )
    .unwrap_or_else(|e| panic!("{e}: {}", part(bytes, DATA_CHART)))
}

fn err(r: Result<crate::edit::Edited, String>) -> String {
    r.err().expect("the op is refused")
}

/// The fixture with its Data chart reading Qty by Item, cached (the part rust_xlsxwriter
/// writes has no caches, which the model alone cannot draw).
fn base() -> Vec<u8> {
    run(
        &small_book(),
        json!([{ "op": "set_chart_series_range", "sheet": "Data", "anchor": 0, "series": 0,
                 "values": "Data!$B$2:$B$5", "categories": "Data!$A$2:$A$5" }]),
    )
    .0
    .bytes
}

fn edit(ops: Value) -> Vec<u8> {
    run(&base(), ops).0.bytes
}

/// The Data sheet's chart as the grid draws it.
fn drawn(bytes: &[u8]) -> DisplayList {
    let wb = ViewWorkbook::from_bytes(bytes.to_vec()).unwrap();
    let i = wb.sheet_index("Data").unwrap();
    let sheet = wb.sheet_at(i).unwrap();
    let charts = wb
        .sheet_charts(
            i,
            &sheet_layout(&sheet),
            &FontLibrary::bundled(),
            Locale::EnUs,
        )
        .unwrap();
    assert_eq!(charts.len(), 1);
    assert!(charts[0].native, "the edited chart is drawn natively");
    charts[0].list.clone()
}

fn texts(l: &DisplayList) -> Vec<String> {
    l.items
        .iter()
        .filter_map(|i| match i {
            Item::Glyphs(g) => Some(g.text.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn sets_and_removes_the_title() {
    let out = edit(
        json!([{ "op": "set_chart_title", "sheet": "Data", "anchor": 0, "text": "Doanh thu & lãi" }]),
    );
    let m = model(&out);
    assert_eq!(
        m.title.as_ref().map(|t| t.text.as_str()),
        Some("Doanh thu & lãi")
    );
    // Changed again, the text is replaced (the run properties stay).
    let again = run(
        &out,
        json!([{ "op": "set_chart_title", "sheet": "Data", "anchor": 0, "text": "Q4" }]),
    )
    .0
    .bytes;
    assert_eq!(model(&again).title.map(|t| t.text), Some("Q4".into()));
    let none = run(
        &again,
        json!([{ "op": "set_chart_title", "sheet": "Data", "anchor": 0, "text": null }]),
    )
    .0
    .bytes;
    assert!(model(&none).title.is_none());
    assert!(part(&none, DATA_CHART).contains("<c:autoTitleDeleted val=\"1\"/>"));
}

#[test]
#[cfg_attr(not(feature = "bundled-fonts"), ignore = "needs the bundled fonts")]
fn the_drawn_chart_shows_the_new_title_legend_and_axis_title() {
    let out = edit(json!([
        { "op": "set_chart_title", "sheet": "Data", "anchor": 0, "text": "Doanh thu" },
        { "op": "set_axis_title", "sheet": "Data", "anchor": 0, "axis": "value", "text": "Đồng" },
        { "op": "set_axis_title", "sheet": "Data", "anchor": 0, "axis": "category", "text": "Mặt hàng" },
        { "op": "set_chart_legend", "sheet": "Data", "anchor": 0, "position": "top" },
    ]));
    let t = texts(&drawn(&out));
    for s in ["Doanh thu", "Đồng", "Mặt hàng"] {
        assert!(t.iter().any(|x| x == s), "{s} in {t:?}");
    }
}

#[test]
fn moves_and_removes_the_legend() {
    let out = edit(
        json!([{ "op": "set_chart_legend", "sheet": "Data", "anchor": 0, "position": "bottom" }]),
    );
    assert_eq!(model(&out).legend.map(|l| l.pos), Some(LegendPos::Bottom));
    let tr = run(
        &out,
        json!([{ "op": "set_chart_legend", "sheet": "Data", "anchor": 0, "position": "tr" }]),
    )
    .0
    .bytes;
    assert_eq!(model(&tr).legend.map(|l| l.pos), Some(LegendPos::TopRight));
    let none = run(
        &tr,
        json!([{ "op": "set_chart_legend", "sheet": "Data", "anchor": 0, "position": null }]),
    )
    .0
    .bytes;
    assert!(model(&none).legend.is_none());
    let back = run(
        &none,
        json!([{ "op": "set_chart_legend", "sheet": "Data", "anchor": 0, "position": "left" }]),
    )
    .0
    .bytes;
    assert_eq!(model(&back).legend.map(|l| l.pos), Some(LegendPos::Left));
    let e = try_run(
        &small_book(),
        json!([{ "op": "set_chart_legend", "sheet": "Data", "anchor": 0, "position": "middle" }]),
    );
    assert!(err(e).contains("legend position"));
}

#[test]
fn sets_and_removes_axis_titles() {
    let out = edit(json!([
        { "op": "set_axis_title", "sheet": "Data", "anchor": 0, "axis": "value", "text": "Amount" },
        { "op": "set_axis_title", "sheet": "Data", "anchor": 0, "axis": "x", "text": "Item" },
    ]));
    let m = model(&out);
    let title = |k: AxisKind| {
        m.axes
            .iter()
            .find(|a| a.kind == k)
            .and_then(|a| a.title.as_ref())
            .map(|t| t.text.clone())
    };
    assert_eq!(title(AxisKind::Value).as_deref(), Some("Amount"));
    assert_eq!(title(AxisKind::Category).as_deref(), Some("Item"));
    let none = run(&out, json!([{ "op": "set_axis_title", "sheet": "Data", "anchor": 0, "axis": "value", "text": null }])).0.bytes;
    let m = model(&none);
    assert!(m
        .axes
        .iter()
        .find(|a| a.kind == AxisKind::Value)
        .unwrap()
        .title
        .is_none());
    let e = try_run(
        &small_book(),
        json!([{ "op": "set_axis_title", "sheet": "Data", "anchor": 0, "axis": "depth", "text": "z" }]),
    );
    assert!(err(e).contains("unknown axis"));
}

#[test]
fn points_a_series_at_new_ranges_with_caches() {
    let out = edit(
        json!([{ "op": "set_chart_series_range", "sheet": "Data", "anchor": 0, "series": 0,
                            "values": "B2:B5", "categories": "Data!$A$2:$A$5", "name": "Data!$B$1" }]),
    );
    let xml = part(&out, DATA_CHART);
    assert!(
        xml.contains("<c:f>'Data'!B2:B5</c:f>") || xml.contains("<c:f>Data!B2:B5</c:f>"),
        "{xml}"
    );
    let m = model(&out);
    let s = &m.groups[0].series[0];
    assert_eq!(
        s.values,
        vec![Some(10.0), Some(20.0), Some(30.0), Some(40.0)]
    );
    assert_eq!(s.categories, vec!["Item 1", "Item 2", "Item 3", "Item 4"]);
    assert_eq!(s.name, "Qty");
    // A literal name; a series that is not there is refused.
    let lit = run(&out, json!([{ "op": "set_chart_series_range", "sheet": "Data", "anchor": 0, "series": 0, "values": "Data!$C$2:$C$5", "name": "Giá" }])).0.bytes;
    let m = model(&lit);
    assert_eq!(m.groups[0].series[0].name, "Giá");
    assert_eq!(m.groups[0].series[0].values, vec![Some(2.5); 4]);
    let e = try_run(
        &out,
        json!([{ "op": "set_chart_series_range", "sheet": "Data", "anchor": 0, "series": 3, "values": "B2:B5" }]),
    );
    assert!(err(e).contains("no series 3"));
    let e = try_run(
        &out,
        json!([{ "op": "set_chart_series_range", "sheet": "Data", "anchor": 0, "series": 0, "values": "B2:" }]),
    );
    assert!(e.is_err());
}

/// A chart type, a test of the kind it parses as, and its grouping.
type Want = (&'static str, fn(&Kind) -> bool, Grouping);

#[test]
fn changes_the_type_through_every_family_and_back() {
    let wants: &[Want] = &[
        (
            "column",
            |k| {
                matches!(
                    k,
                    Kind::Bar {
                        horizontal: false,
                        ..
                    }
                )
            },
            Grouping::Standard,
        ),
        (
            "column_stacked",
            |k| {
                matches!(
                    k,
                    Kind::Bar {
                        horizontal: false,
                        ..
                    }
                )
            },
            Grouping::Stacked,
        ),
        (
            "column_percent",
            |k| {
                matches!(
                    k,
                    Kind::Bar {
                        horizontal: false,
                        ..
                    }
                )
            },
            Grouping::PercentStacked,
        ),
        (
            "bar",
            |k| {
                matches!(
                    k,
                    Kind::Bar {
                        horizontal: true,
                        ..
                    }
                )
            },
            Grouping::Standard,
        ),
        (
            "bar_stacked",
            |k| {
                matches!(
                    k,
                    Kind::Bar {
                        horizontal: true,
                        ..
                    }
                )
            },
            Grouping::Stacked,
        ),
        (
            "bar_percent",
            |k| {
                matches!(
                    k,
                    Kind::Bar {
                        horizontal: true,
                        ..
                    }
                )
            },
            Grouping::PercentStacked,
        ),
        ("line", |k| matches!(k, Kind::Line), Grouping::Standard),
        (
            "line_stacked",
            |k| matches!(k, Kind::Line),
            Grouping::Stacked,
        ),
        (
            "line_percent",
            |k| matches!(k, Kind::Line),
            Grouping::PercentStacked,
        ),
        ("area", |k| matches!(k, Kind::Area), Grouping::Standard),
        (
            "area_stacked",
            |k| matches!(k, Kind::Area),
            Grouping::Stacked,
        ),
        (
            "area_percent",
            |k| matches!(k, Kind::Area),
            Grouping::PercentStacked,
        ),
        (
            "pie",
            |k| matches!(k, Kind::Pie { hole: None, .. }),
            Grouping::Standard,
        ),
        (
            "doughnut",
            |k| matches!(k, Kind::Pie { hole: Some(_), .. }),
            Grouping::Standard,
        ),
        (
            "scatter",
            |k| matches!(k, Kind::Scatter),
            Grouping::Standard,
        ),
    ];
    assert_eq!(wants.len(), super::chart_edit::CHART_TYPES.len());
    // Each type from the column chart, then on to the next one (pie → doughnut → scatter →
    // back to column rebuilds the axes).
    let mut chain = base();
    for (kind, is, grouping) in wants {
        let one =
            edit(json!([{ "op": "set_chart_type", "sheet": "Data", "anchor": 0, "type": kind }]));
        chain = run(
            &chain,
            json!([{ "op": "set_chart_type", "sheet": "Data", "anchor": 0, "type": kind }]),
        )
        .0
        .bytes;
        for bytes in [&one, &chain] {
            let m = model(bytes);
            assert_eq!(m.groups.len(), 1, "{kind}");
            let g = &m.groups[0];
            assert!(is(&g.kind), "{kind}: {:?}", g.kind);
            assert_eq!(g.grouping, *grouping, "{kind}");
            assert_eq!(g.series.len(), 1, "{kind}");
            // Values survive every hop (a scatter reads its categories' text as 1, 2, 3…).
            assert_eq!(g.series[0].values.iter().flatten().count(), 4, "{kind}");
            let axes = m.axes.iter().filter(|a| !a.deleted).count();
            if matches!(*kind, "pie" | "doughnut") {
                assert_eq!(axes, 0, "{kind}");
            } else {
                assert_eq!(axes, 2, "{kind}");
            }
        }
    }
    let back = run(
        &chain,
        json!([{ "op": "set_chart_type", "sheet": "Data", "anchor": 0, "type": "column" }]),
    )
    .0
    .bytes;
    let m = model(&back);
    assert!(matches!(
        m.groups[0].kind,
        Kind::Bar {
            horizontal: false,
            ..
        }
    ));
    assert_eq!(
        m.groups[0].series[0].categories,
        vec!["Item 1", "Item 2", "Item 3", "Item 4"]
    );
    let e = try_run(
        &small_book(),
        json!([{ "op": "set_chart_type", "sheet": "Data", "anchor": 0, "type": "funnel" }]),
    );
    assert!(err(e).contains("unknown chart type"));
}

#[test]
#[cfg_attr(not(feature = "bundled-fonts"), ignore = "needs the bundled fonts")]
fn every_type_draws_natively() {
    for kind in super::chart_edit::CHART_TYPES {
        let out =
            edit(json!([{ "op": "set_chart_type", "sheet": "Data", "anchor": 0, "type": kind }]));
        let l = drawn(&out);
        assert!(!l.items.is_empty(), "{kind}");
    }
}

#[test]
fn works_on_a_chart_the_agent_added_and_refuses_what_is_not_a_chart() {
    let out = edit(json!([
        { "op": "add_chart", "sheet": "Summary", "type": "pie", "title": "Mix", "anchor": "D2",
          "series": [{ "categories": "Data!$A$2:$A$5", "values": "Data!$B$2:$B$5" }] },
        { "op": "set_chart_type", "sheet": "Summary", "anchor": 0, "type": "bar_stacked" },
        { "op": "set_chart_title", "sheet": "Summary", "anchor": 0, "text": "Mix 2" },
    ]));
    let xml = part(&out, "xl/charts/chart2.xml");
    let m = chart::parse_xml(
        xml.as_bytes(),
        &OfficeTheme,
        None,
        &FormatOptions::default(),
    )
    .unwrap();
    assert!(matches!(
        m.groups[0].kind,
        Kind::Bar {
            horizontal: true,
            ..
        }
    ));
    assert_eq!(m.title.map(|t| t.text).as_deref(), Some("Mix 2"));
    assert_eq!(m.axes.len(), 2);
    // No such object, no drawing, not a chart.
    let e = try_run(
        &small_book(),
        json!([{ "op": "set_chart_title", "sheet": "Data", "anchor": 4, "text": "x" }]),
    );
    assert!(err(e).contains("no drawing object 4"));
    let e = try_run(
        &small_book(),
        json!([{ "op": "set_chart_title", "sheet": "Summary", "anchor": 0, "text": "x" }]),
    );
    assert!(err(e).contains("has no drawing"));
    let pic = crate::xlsx::view::tests_drawings::drawings_book();
    let e = try_run(
        &pic,
        json!([{ "op": "set_chart_title", "sheet": "Sheet1", "anchor": 0, "text": "x" }]),
    );
    assert!(err(e).contains("is not a chart"));
}
