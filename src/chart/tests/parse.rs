//! Parsing chart parts into the model.

use super::*;
use crate::chart::{
    AxisKind, Blanks, Crosses, DataSource, Grouping, Kind, LegendPos, Side, SourceCell, Symbol,
    TickLabels,
};
use crate::color::Rgba;

const CATS: [&str; 3] = ["Q1", "Q2", "Q3"];

#[test]
fn a_clustered_column_chart_reads_its_caches_and_series_colours() {
    let red = r#"<c:spPr><a:solidFill><a:srgbClr val="FF0000"/></a:solidFill></c:spPr>"#;
    let c = parse(&part(
        "",
        &columns(
            &(ser(0, "Doanh thu", &CATS, &[2.1, 2.4, 2.2], red)
                + &ser(1, "Chi phí", &CATS, &[1.0, 1.5, 1.2], "")),
            "clustered",
        ),
    ))
    .unwrap();
    assert_eq!(c.groups.len(), 1);
    let g = &c.groups[0];
    assert_eq!(
        g.kind,
        Kind::Bar {
            horizontal: false,
            gap: 150.0,
            overlap: 0.0
        }
    );
    assert_eq!(g.grouping, Grouping::Standard);
    assert_eq!(g.axes, Some((1, 2)));
    assert_eq!(g.series[0].name, "Doanh thu");
    assert_eq!(g.series[0].categories, CATS);
    assert_eq!(g.series[0].values, vec![Some(2.1), Some(2.4), Some(2.2)]);
    assert_eq!(g.series[0].format, "General");
    assert_eq!(g.series[0].fill, Rgba::rgb(0xFF, 0, 0));
    // No spPr: Office's automatic colour, accent2 for the second series.
    assert_eq!(g.series[1].fill, Rgba::rgb(0xED, 0x7D, 0x31));
    assert_eq!(c.axes.len(), 2);
    assert!(c.title.is_none() && c.legend.is_none());
}

#[test]
fn stacked_percent_and_horizontal_bars_and_3d_bars_read_as_bars() {
    let s = ser(0, "A", &CATS, &[1.0, 2.0, 3.0], "") + &ser(1, "B", &CATS, &[3.0, 2.0, 1.0], "");
    let c = parse(&part("", &columns(&s, "stacked"))).unwrap();
    assert_eq!(c.groups[0].grouping, Grouping::Stacked);
    // Stacked bars overlap fully when the file does not say.
    assert!(matches!(c.groups[0].kind, Kind::Bar { overlap, .. } if overlap == 100.0));
    let bar = format!(
        r#"<c:bar3DChart><c:barDir val="bar"/><c:grouping val="percentStacked"/>{s}<c:gapWidth val="50"/><c:overlap val="100"/><c:axId val="1"/><c:axId val="2"/></c:bar3DChart>{AXES}"#
    );
    let c = parse(&part("", &bar)).unwrap();
    assert_eq!(c.groups[0].grouping, Grouping::PercentStacked);
    assert_eq!(
        c.groups[0].kind,
        Kind::Bar {
            horizontal: true,
            gap: 50.0,
            overlap: 100.0
        }
    );
}

#[test]
fn lines_read_markers_smoothing_and_line_colours() {
    let none = r#"<c:marker><c:symbol val="none"/></c:marker>"#;
    let sq = r#"<c:spPr><a:ln w="38100"><a:solidFill><a:schemeClr val="accent6"/></a:solidFill><a:prstDash val="dash"/></a:ln></c:spPr><c:marker><c:symbol val="square"/><c:size val="7"/></c:marker>"#;
    let line = format!(
        r#"<c:lineChart><c:grouping val="standard"/>{}{}{}<c:marker val="1"/><c:axId val="1"/><c:axId val="2"/></c:lineChart>{AXES}"#,
        ser(0, "A", &CATS, &[1.0, 2.0, 3.0], none),
        ser(1, "B", &CATS, &[1.0, 2.0, 3.0], sq)
            .replace("</c:ser>", r#"<c:smooth val="1"/></c:ser>"#),
        ser(2, "C", &CATS, &[1.0, 2.0, 3.0], ""),
    );
    let c = parse(&part("", &line)).unwrap();
    let s = &c.groups[0].series;
    assert_eq!(c.groups[0].kind, Kind::Line);
    assert!(s[0].marker.is_none());
    let m = s[1].marker.unwrap();
    assert_eq!((m.symbol, m.size), (Symbol::Square, 7.0));
    let l = s[1].line.as_ref().unwrap();
    assert_eq!((l.width, l.color), (3.0, Rgba::rgb(0x70, 0xAD, 0x47)));
    assert_eq!(l.dash, vec![3.0, 1.0]);
    assert!(s[1].smooth && !s[0].smooth);
    // The group's markers apply to a series that does not say: automatic ones cycle
    // through Office's shapes (the third is a triangle) at 7 pt.
    let m = s[2].marker.unwrap();
    assert_eq!((m.symbol, m.size), (Symbol::Triangle, 7.0));
    // Default line: 3.75 pt (P-C6) in the automatic colour.
    assert_eq!(s[2].line.as_ref().unwrap().width, 3.75);
    assert_eq!(s[2].fill, Rgba::rgb(0xA5, 0xA5, 0xA5));
}

#[test]
fn pies_vary_colours_per_point_and_doughnuts_keep_their_hole() {
    let dpt = r#"<c:dPt><c:idx val="1"/><c:spPr><a:solidFill><a:srgbClr val="123456"/></a:solidFill></c:spPr></c:dPt>"#;
    let pie = format!(
        r#"<c:pie3DChart><c:varyColors val="1"/>{}<c:firstSliceAng val="90"/></c:pie3DChart>"#,
        ser(0, "Share", &CATS, &[50.0, 30.0, 20.0], dpt)
    );
    let c = parse(&part("", &pie)).unwrap();
    assert!(c.axes.is_empty());
    let s = &c.groups[0].series[0];
    assert_eq!(s.point_fill(0), Rgba::rgb(0x44, 0x72, 0xC4));
    assert_eq!(s.point_fill(1), Rgba::rgb(0x12, 0x34, 0x56));
    assert_eq!(s.point_fill(2), Rgba::rgb(0xA5, 0xA5, 0xA5));
    assert_eq!(
        c.groups[0].kind,
        Kind::Pie {
            first_angle: 90.0,
            hole: None
        }
    );
    // Slices are outlined in the background colour by default.
    assert_eq!(s.line.as_ref().unwrap().color, Rgba::WHITE);
    let dn = format!(
        r#"<c:doughnutChart><c:varyColors val="1"/>{}<c:holeSize val="60"/></c:doughnutChart>"#,
        ser(0, "Share", &CATS, &[50.0, 30.0, 20.0], "")
    );
    let c = parse(&part("", &dn)).unwrap();
    assert!(matches!(c.groups[0].kind, Kind::Pie { hole: Some(h), .. } if h == 60.0));
}

#[test]
fn areas_and_a_combo_with_a_secondary_axis() {
    let area = format!(
        r#"<c:areaChart><c:grouping val="stacked"/>{}<c:axId val="1"/><c:axId val="2"/></c:areaChart>"#,
        ser(0, "A", &CATS, &[1.0, 2.0, 3.0], "")
    );
    let line = format!(
        r#"<c:lineChart><c:grouping val="standard"/>{}<c:axId val="3"/><c:axId val="4"/></c:lineChart>"#,
        ser(1, "Rate", &CATS, &[0.1, 0.2, 0.15], "")
    );
    let second = r#"<c:catAx><c:axId val="3"/><c:scaling/><c:delete val="1"/><c:axPos val="b"/><c:crossAx val="4"/></c:catAx><c:valAx><c:axId val="4"/><c:scaling/><c:delete val="0"/><c:axPos val="r"/><c:numFmt formatCode="0%" sourceLinked="0"/><c:crossAx val="3"/><c:crosses val="max"/></c:valAx>"#;
    let c = parse(&part("", &format!("{area}{line}{AXES}{second}"))).unwrap();
    assert_eq!(c.groups.len(), 2);
    assert_eq!(
        (c.groups[0].kind, c.groups[0].grouping),
        (Kind::Area, Grouping::Stacked)
    );
    assert_eq!(c.groups[1].axes, Some((3, 4)));
    let v2 = c.axes.iter().find(|a| a.id == 4).unwrap();
    assert_eq!(
        (v2.kind, v2.side, v2.crosses),
        (AxisKind::Value, Side::Right, Crosses::Max)
    );
    assert_eq!(v2.format, Some(("0%".into(), false)));
    assert!(c.axes.iter().find(|a| a.id == 3).unwrap().deleted);
}

#[test]
fn colours_past_the_sixth_series_are_darker_accents() {
    let s: String = (0..8)
        .map(|i| ser(i, &format!("S{i}"), &CATS, &[1.0, 2.0, 3.0], ""))
        .collect();
    let c = parse(&part("", &columns(&s, "clustered"))).unwrap();
    let fills: Vec<Rgba> = c.groups[0].series.iter().map(|s| s.fill).collect();
    assert_eq!(fills[0], Rgba::rgb(0x44, 0x72, 0xC4));
    // Series 7 is accent 1 at 60 % luminance: same hue, darker.
    let (a, d) = (fills[0], fills[6]);
    assert!(d.r() < a.r() && d.g() < a.g() && d.b() < a.b(), "{d:?}");
    assert_ne!(fills[6], fills[7]);
}

#[test]
fn data_labels_axes_title_legend_and_layout_are_read() {
    let lbls = r#"<c:dLbls><c:numFmt formatCode="0.0" sourceLinked="0"/><c:dLblPos val="inEnd"/><c:showLegendKey val="0"/><c:showVal val="1"/><c:showCatName val="0"/><c:showSerName val="0"/><c:showPercent val="0"/></c:dLbls>"#;
    let axes = r##"<c:catAx><c:axId val="1"/><c:scaling><c:orientation val="maxMin"/></c:scaling><c:delete val="0"/><c:axPos val="l"/><c:tickLblPos val="low"/><c:crossAx val="2"/><c:crossesAt val="5"/></c:catAx><c:valAx><c:axId val="2"/><c:scaling><c:orientation val="minMax"/><c:max val="10"/><c:min val="-10"/></c:scaling><c:delete val="1"/><c:axPos val="b"/><c:numFmt formatCode="#,##0" sourceLinked="0"/><c:majorUnit val="5"/><c:crossAx val="1"/><c:title><c:tx><c:rich><a:p><a:r><a:t>Tỷ đồng</a:t></a:r></a:p></c:rich></c:tx></c:title></c:valAx>"##;
    let group = format!(
        r#"<c:barChart><c:barDir val="bar"/><c:grouping val="clustered"/>{}<c:axId val="1"/><c:axId val="2"/></c:barChart>{axes}"#,
        ser(0, "A", &CATS, &[1.0, 2.0, 3.0], lbls)
    );
    let title = r#"<c:title><c:tx><c:rich><a:bodyPr/><a:p><a:pPr><a:defRPr sz="1800" b="1"/></a:pPr><a:r><a:t>Doanh thu</a:t></a:r></a:p></c:rich></c:tx><c:overlay val="1"/></c:title><c:legend><c:legendPos val="t"/><c:legendEntry><c:idx val="0"/><c:delete val="1"/></c:legendEntry><c:overlay val="0"/></c:legend>"#;
    let xml = part(title, &group).replace(
        "<c:layout/>",
        r#"<c:layout><c:manualLayout><c:layoutTarget val="inner"/><c:xMode val="edge"/><c:yMode val="edge"/><c:x val="0.1"/><c:y val="0.2"/><c:w val="0.8"/><c:h val="0.6"/></c:manualLayout></c:layout>"#,
    );
    let c = parse(&xml).unwrap();
    let l = c.groups[0].series[0].labels.as_ref().unwrap();
    assert!(l.value && !l.percent && !l.category);
    assert_eq!(l.format.as_deref(), Some("0.0"));
    assert_eq!(l.position.as_deref(), Some("inEnd"));
    let cat = &c.axes[0];
    assert!(cat.reversed);
    assert_eq!(
        (cat.labels, cat.crosses),
        (TickLabels::Low, Crosses::At(5.0))
    );
    let v = &c.axes[1];
    assert!(v.deleted && v.gridlines.is_none());
    assert_eq!(
        (v.min, v.max, v.major_unit),
        (Some(-10.0), Some(10.0), Some(5.0))
    );
    assert_eq!(v.title.as_ref().unwrap().text, "Tỷ đồng");
    let t = c.title.as_ref().unwrap();
    assert_eq!(t.text, "Doanh thu");
    assert!(t.overlay && t.style.bold && t.style.size == 18.0);
    let lg = c.legend.as_ref().unwrap();
    assert_eq!(
        (lg.pos, lg.overlay, lg.hidden.clone()),
        (LegendPos::Top, false, vec![0])
    );
    let m = c.plot_layout.unwrap();
    assert!(m.inner && (m.x - 0.1).abs() < 1e-6 && (m.h - 0.6).abs() < 1e-6);
}

#[test]
fn a_single_series_chart_without_a_title_element_shows_its_series_name() {
    let xml = format!(
        r#"<c:chartSpace {NS}><c:chart><c:plotArea>{}</c:plotArea><c:dispBlanksAs val="zero"/></c:chart></c:chartSpace>"#,
        columns(
            &ser(0, "Doanh thu", &CATS, &[1.0, 2.0, 3.0], ""),
            "clustered"
        )
    );
    let c = parse(&xml).unwrap();
    assert_eq!(c.title.unwrap().text, "Doanh thu");
    assert_eq!(c.blanks, Blanks::Zero);
}

#[test]
fn unsupported_types_empty_charts_and_chartex_are_refused() {
    let stock = r#"<c:ofPieChart><c:ofPieType val="pie"/></c:ofPieChart>"#;
    assert!(
        matches!(parse(&part("", stock)), Err(ChartError::Unsupported(t)) if t == "ofPieChart")
    );
    // Scatter, bubble, radar (TASK-825) and surface charts (P-C6) are drawn; without series
    // they are empty.
    for t in [
        "scatterChart",
        "bubbleChart",
        "radarChart",
        "surfaceChart",
        "surface3DChart",
    ] {
        let x = part("", &format!("<c:{t}/>"));
        assert_eq!(parse(&x), Err(ChartError::Empty), "{t}");
    }
    let x = part("", "<c:ofPieChart/>");
    assert!(matches!(parse(&x), Err(ChartError::Unsupported(_))));
    let empty = columns(&ser(0, "A", &[], &[], ""), "clustered");
    assert_eq!(parse(&part("", &empty)), Err(ChartError::Empty));
    let cx = r#"<cx:chartSpace xmlns:cx="http://schemas.microsoft.com/office/drawing/2014/chartex"><cx:chartData/><cx:chart/></cx:chartSpace>"#;
    assert!(matches!(parse(cx), Err(ChartError::Unsupported(_))));
    assert!(matches!(
        parse(&part("", "")),
        Err(ChartError::Malformed(_))
    ));
}

struct Cells;

impl DataSource for Cells {
    fn cells(&self, reference: &str) -> Option<Vec<SourceCell>> {
        match reference {
            "'Data'!$B$2:$B$3" => Some(vec![
                SourceCell::Number(1500.0, "#,##0".into()),
                SourceCell::Empty,
            ]),
            "'Data'!$A$2:$A$3" => Some(vec![
                SourceCell::Number(46023.0, "dd/mm/yyyy".into()),
                SourceCell::Text("Khác".into()),
            ]),
            _ => None,
        }
    }
}

#[test]
fn literals_and_stored_cells_fill_series_without_a_cache() {
    let lit = r#"<c:ser><c:idx val="0"/><c:order val="0"/><c:tx><c:v>Lit</c:v></c:tx><c:cat><c:strLit><c:ptCount val="2"/><c:pt idx="0"><c:v>a</c:v></c:pt><c:pt idx="1"><c:v>b</c:v></c:pt></c:strLit></c:cat><c:val><c:numLit><c:formatCode>0.0</c:formatCode><c:ptCount val="2"/><c:pt idx="1"><c:v>4</c:v></c:pt></c:numLit></c:val></c:ser>"#;
    let c = parse(&part("", &columns(lit, "clustered"))).unwrap();
    let s = &c.groups[0].series[0];
    assert_eq!((s.name.as_str(), s.format.as_str()), ("Lit", "0.0"));
    assert_eq!(s.values, vec![None, Some(4.0)]);
    assert_eq!(s.categories, vec!["a", "b"]);

    // As the agent's xlsx charts are written: references without caches.
    let nocache = r#"<c:ser><c:idx val="0"/><c:order val="0"/><c:tx><c:v>Bán</c:v></c:tx><c:cat><c:numRef><c:f>'Data'!$A$2:$A$3</c:f></c:numRef></c:cat><c:val><c:numRef><c:f>'Data'!$B$2:$B$3</c:f></c:numRef></c:val></c:ser>"#;
    let xml = part("", &columns(nocache, "clustered"));
    assert_eq!(parse(&xml), Err(ChartError::Empty));
    let c = parse_xml(
        xml.as_bytes(),
        &OfficeTheme,
        Some(&Cells),
        &FormatOptions::default(),
    )
    .unwrap();
    let s = &c.groups[0].series[0];
    assert_eq!(s.values, vec![Some(1500.0), None]);
    assert_eq!(s.format, "#,##0");
    assert_eq!(s.categories, vec!["01/01/2026", "Khác"]);
}
