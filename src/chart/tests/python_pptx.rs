//! Chart parts shaped like python-pptx writes them (TASK-808): negative axis ids, an empty
//! `c:scaling`, `c:dLbls` before the axis ids, no `c:crossBetween` or axis `c:numFmt`, and
//! the default text size in the chart space's `c:txPr`. Also series without (or with empty)
//! caches filled from a [`DataSource`].

use super::*;
use crate::chart::{needs_source, render, DataSource, DrawOptions, Kind, SourceCell};
use crate::color::Rgba;
use crate::display::{self, DisplayList};
use crate::text::FontLibrary;

const CATS: [&str; 4] = ["24/10", "25/10", "26/10", "27/10"];
const BLUE: Rgba = Rgba::rgb(0x44, 0x72, 0xC4);
const ORANGE: Rgba = Rgba::rgb(0xED, 0x7D, 0x31);
const RED: Rgba = Rgba::rgb(0xDC, 0x26, 0x26);

const CAT_ID: &str = "-2068027336";
const VAL_ID: &str = "-2113994440";

/// python-pptx's axes: negative ids, `c:scaling` without an orientation, no number format,
/// no `c:crossBetween`.
fn pp_axes(cat: &str, val: &str, val_pos: &str) -> String {
    format!(
        r#"<c:catAx><c:axId val="{cat}"/><c:scaling/><c:delete val="0"/><c:axPos val="b"/><c:majorTickMark val="out"/><c:minorTickMark val="none"/><c:tickLblPos val="nextTo"/><c:crossAx val="{val}"/><c:crosses val="autoZero"/><c:auto val="1"/><c:lblAlgn val="ctr"/><c:lblOffset val="100"/></c:catAx><c:valAx><c:axId val="{val}"/><c:scaling/><c:delete val="0"/><c:axPos val="{val_pos}"/><c:majorGridlines/><c:majorTickMark val="out"/><c:minorTickMark val="none"/><c:tickLblPos val="nextTo"/><c:crossAx val="{cat}"/><c:crosses val="autoZero"/></c:valAx>"#
    )
}

/// A plot group whose data labels come before its axis ids, as python-pptx orders them.
fn pp_group(tag: &str, head: &str, series: &str, cat: &str, val: &str) -> String {
    format!(
        r#"<c:{tag}>{head}{series}<c:dLbls><c:showLegendKey val="0"/><c:showVal val="1"/><c:showCatName val="0"/><c:showSerName val="0"/><c:showPercent val="0"/></c:dLbls><c:axId val="{cat}"/><c:axId val="{val}"/></c:{tag}>"#
    )
}

/// A python-pptx chart space: default text 12 pt at the chart space level, legend at the
/// bottom, `c:externalData` after it.
fn pp_part(plot: &str) -> String {
    format!(
        r#"<c:chartSpace {NS} xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><c:date1904 val="0"/><c:chart><c:autoTitleDeleted val="0"/><c:plotArea><c:layout/>{plot}</c:plotArea><c:legend><c:legendPos val="b"/><c:overlay val="0"/></c:legend><c:dispBlanksAs val="gap"/></c:chart><c:txPr><a:bodyPr/><a:lstStyle/><a:p><a:pPr><a:defRPr sz="1200"/></a:pPr><a:endParaRPr lang="en-US"/></a:p></c:txPr><c:externalData r:id="rId1"><c:autoUpdate val="0"/></c:externalData></c:chartSpace>"#
    )
}

fn two_series() -> String {
    ser(0, "SJC", &CATS, &[138.7, 139.0, 139.7, 138.4], "")
        + &ser(1, "TG", &CATS, &[120.5, 121.0, 122.4, 121.9], "")
}

fn bar() -> String {
    pp_part(&format!(
        "{}{}",
        pp_group(
            "barChart",
            r#"<c:barDir val="col"/><c:grouping val="clustered"/>"#,
            &two_series(),
            CAT_ID,
            VAL_ID
        ),
        pp_axes(CAT_ID, VAL_ID, "l")
    ))
}

fn line() -> String {
    pp_part(&format!(
        "{}{}",
        pp_group(
            "lineChart",
            r#"<c:grouping val="standard"/><c:varyColors val="0"/>"#,
            &two_series(),
            "-2118791784",
            "-2140495176"
        ),
        pp_axes("-2118791784", "-2140495176", "l")
    ))
}

fn area() -> String {
    pp_part(&format!(
        "{}{}",
        pp_group(
            "areaChart",
            r#"<c:grouping val="stacked"/><c:varyColors val="0"/>"#,
            &two_series(),
            "-2101159928",
            "-2100718248"
        ),
        pp_axes("-2101159928", "-2100718248", "l")
    ))
}

/// Columns on the primary axes and a line on a secondary value axis, all ids negative.
fn combo() -> String {
    let cols = pp_group(
        "barChart",
        r#"<c:barDir val="col"/><c:grouping val="clustered"/>"#,
        &ser(0, "Mua", &CATS, &[10.0, 20.0, 30.0, 40.0], ""),
        CAT_ID,
        VAL_ID,
    );
    let red = r#"<c:spPr><a:ln w="28575"><a:solidFill><a:srgbClr val="DC2626"/></a:solidFill></a:ln></c:spPr>"#;
    let line = pp_group(
        "lineChart",
        r#"<c:grouping val="standard"/>"#,
        &ser(1, "Tỷ lệ", &CATS, &[0.1, 0.4, 0.2, 0.3], red),
        "-1",
        "-2",
    );
    let second = r#"<c:catAx><c:axId val="-1"/><c:scaling/><c:delete val="1"/><c:axPos val="b"/><c:crossAx val="-2"/></c:catAx><c:valAx><c:axId val="-2"/><c:scaling/><c:delete val="0"/><c:axPos val="r"/><c:crossAx val="-1"/><c:crosses val="max"/></c:valAx>"#;
    pp_part(&format!(
        "{cols}{line}{}{second}",
        pp_axes(CAT_ID, VAL_ID, "l")
    ))
}

fn draw(xml: &str) -> DisplayList {
    let fonts = FontLibrary::bundled();
    let opts = DrawOptions {
        background: Some(Rgba::WHITE),
        ..DrawOptions::default()
    };
    render(&parse(xml).unwrap(), &fonts, 480.0, 300.0, &opts)
}

/// Pixels of colour `c` (within a small tolerance for anti-aliasing) in the raster.
fn count(l: &DisplayList, c: Rgba) -> usize {
    let p = display::render_pixmap(l, &FontLibrary::bundled(), 1.0).unwrap();
    let near = |a: u8, b: u8| a.abs_diff(b) <= 6;
    p.pixels()
        .iter()
        .map(|px| px.demultiply())
        .filter(|px| near(px.red(), c.r()) && near(px.green(), c.g()) && near(px.blue(), c.b()))
        .count()
}

#[test]
fn negative_axis_ids_keep_the_axes_of_every_kind() {
    for (name, xml) in [
        ("bar", bar()),
        ("line", line()),
        ("area", area()),
        ("combo", combo()),
    ] {
        let c = parse(&xml).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert!(!c.axes.is_empty(), "{name}");
        for g in &c.groups {
            let (cat, val) = g.axes.unwrap();
            assert!(cat < 0 && val < 0, "{name}: {:?}", g.axes);
            assert!(c.axes.iter().any(|a| a.id == cat), "{name}");
            assert!(c.axes.iter().any(|a| a.id == val), "{name}");
        }
        for a in &c.axes {
            assert!(c.axes.iter().any(|b| b.id == a.cross_axis), "{name}");
        }
    }
    let c = parse(&bar()).unwrap();
    let cat = c.axes.iter().find(|a| a.id == -2068027336).unwrap();
    assert_eq!(cat.cross_axis, -2113994440);
    assert_eq!(parse(&combo()).unwrap().axes.len(), 4);
}

#[test]
fn python_pptx_defaults_resolve_like_office() {
    let c = parse(&bar()).unwrap();
    // An empty `c:scaling` is minMax with automatic bounds; no `c:numFmt` or
    // `c:crossBetween` leaves the source format and the type's default.
    for a in &c.axes {
        assert!(!a.reversed && a.min.is_none() && a.max.is_none());
        assert!(a.format.is_none() && a.between.is_none());
    }
    // `c:dLbls` before the axis ids is still the group's labels.
    assert!(c.groups[0]
        .series
        .iter()
        .all(|s| s.labels.as_ref().is_some_and(|l| l.value)));
    // The chart space's 12 pt default reaches axes, legend and labels.
    assert_eq!(c.style.text.size, 12.0);
    assert!(c.axes.iter().all(|a| a.text.size == 12.0));
    assert_eq!(c.legend.as_ref().unwrap().style.size, 12.0);
    let l = c.groups[0].series[0].labels.as_ref().unwrap();
    assert_eq!(l.style.size, 12.0);
}

#[test]
fn python_pptx_bar_line_area_and_combo_draw_natively() {
    // Bars: both series' fills cover a good share of the plot.
    let l = draw(&bar());
    assert!(count(&l, BLUE) > 2_000, "{}", count(&l, BLUE));
    assert!(count(&l, ORANGE) > 2_000);
    // Lines: stroked in both colours.
    let l = draw(&line());
    assert!(count(&l, BLUE) > 150, "{}", count(&l, BLUE));
    assert!(count(&l, ORANGE) > 150);
    // Stacked areas: large filled regions.
    let l = draw(&area());
    assert!(count(&l, BLUE) > 10_000, "{}", count(&l, BLUE));
    assert!(count(&l, ORANGE) > 300);
    // Combo: blue columns and the red line on its secondary axis.
    let l = draw(&combo());
    assert!(count(&l, BLUE) > 2_000);
    assert!(count(&l, RED) > 150, "{}", count(&l, RED));
}

/// Cells by reference, as a workbook would store them.
struct Cells {
    preferred: bool,
}

impl DataSource for Cells {
    fn cells(&self, reference: &str) -> Option<Vec<SourceCell>> {
        let n = |v: f64| SourceCell::Number(v, "General".into());
        Some(match reference {
            "Sheet1!$A$2:$A$4" => ["Q1", "Q2", "Q3"]
                .iter()
                .map(|s| SourceCell::Text(s.to_string()))
                .collect(),
            "Sheet1!$B$1" => vec![SourceCell::Text("Doanh thu".into())],
            "Sheet1!$B$2:$B$4" => vec![n(5.0), n(7.0), n(9.0)],
            _ => return None,
        })
    }

    fn preferred(&self) -> bool {
        self.preferred
    }
}

/// A python-pptx column chart whose references have `cache` (empty for none).
fn refs_only(cache: &str) -> String {
    let ser = format!(
        r#"<c:ser><c:idx val="0"/><c:order val="0"/><c:tx><c:strRef><c:f>Sheet1!$B$1</c:f></c:strRef></c:tx><c:cat><c:strRef><c:f>Sheet1!$A$2:$A$4</c:f></c:strRef></c:cat><c:val><c:numRef><c:f>Sheet1!$B$2:$B$4</c:f>{cache}</c:numRef></c:val></c:ser>"#
    );
    pp_part(&format!(
        "{}{}",
        pp_group(
            "barChart",
            r#"<c:barDir val="col"/><c:grouping val="clustered"/>"#,
            &ser,
            CAT_ID,
            VAL_ID
        ),
        pp_axes(CAT_ID, VAL_ID, "l")
    ))
}

fn with(xml: &str, data: &dyn DataSource) -> Result<Chart, ChartError> {
    parse_xml(
        xml.as_bytes(),
        &OfficeTheme,
        Some(data),
        &FormatOptions::default(),
    )
}

#[test]
fn missing_or_empty_caches_read_the_workbook_cells() {
    let empty =
        r#"<c:numCache><c:formatCode>General</c:formatCode><c:ptCount val="0"/></c:numCache>"#;
    for cache in ["", empty] {
        let xml = refs_only(cache);
        let root = crate::verifier::xml::parse(xml.as_bytes()).unwrap().root;
        assert!(needs_source(&root));
        let c = with(&xml, &Cells { preferred: false }).unwrap();
        let s = &c.groups[0].series[0];
        assert_eq!(s.values, vec![Some(5.0), Some(7.0), Some(9.0)]);
        assert_eq!(s.categories, vec!["Q1", "Q2", "Q3"]);
        assert_eq!(s.name, "Doanh thu");
        assert!(matches!(c.groups[0].kind, Kind::Bar { .. }));
    }
    // Neither a cache nor a source: nothing to draw, so the caller keeps its stand-in.
    assert_eq!(parse(&refs_only("")).unwrap_err(), ChartError::Empty);
    // Cached parts need no source.
    let root = crate::verifier::xml::parse(bar().as_bytes()).unwrap().root;
    assert!(!needs_source(&root));
}

#[test]
fn a_cache_wins_over_a_copy_and_the_home_workbook_wins_over_a_cache() {
    let cached = r#"<c:numCache><c:formatCode>General</c:formatCode><c:ptCount val="3"/><c:pt idx="0"><c:v>1</c:v></c:pt><c:pt idx="1"><c:v>2</c:v></c:pt><c:pt idx="2"><c:v>3</c:v></c:pt></c:numCache>"#;
    let xml = refs_only(cached);
    let copy = with(&xml, &Cells { preferred: false }).unwrap();
    assert_eq!(
        copy.groups[0].series[0].values,
        vec![Some(1.0), Some(2.0), Some(3.0)]
    );
    let home = with(&xml, &Cells { preferred: true }).unwrap();
    assert_eq!(
        home.groups[0].series[0].values,
        vec![Some(5.0), Some(7.0), Some(9.0)]
    );
}
