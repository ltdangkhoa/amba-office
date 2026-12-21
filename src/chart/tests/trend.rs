//! Trendlines (every fit, its equation and R²) and error bars (every amount and end), parsed
//! and drawn.

use super::*;
use crate::chart::{render, DrawOptions, ErrorAmount, ErrorDir, ErrorEnds, Fit, TrendKind};
use crate::color::Rgba;
use crate::display::{DisplayList, Item, PathCmd};
use crate::text::FontLibrary;

const RED: Rgba = Rgba::rgb(0xFF, 0x00, 0x00);
const GREEN: Rgba = Rgba::rgb(0x00, 0x80, 0x00);
const CATS: [&str; 5] = ["A", "B", "C", "D", "E"];

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6 * (1.0 + b.abs())
}

#[test]
fn fits_follow_excel() {
    // y = 2x + 1 exactly.
    let lin: Vec<(f64, f64)> = (1..=5).map(|x| (x as f64, 2.0 * x as f64 + 1.0)).collect();
    let f = Fit::new(TrendKind::Linear, &lin, None).unwrap();
    assert!(close(f.at(10.0), 21.0));
    assert!(close(f.r2.unwrap(), 1.0));
    assert_eq!(f.equation().unwrap(), "y = 2x + 1");
    // With the intercept fixed at 0 the slope fits through the origin.
    let f = Fit::new(TrendKind::Linear, &lin, Some(0.0)).unwrap();
    // Σxy / Σx² = (2·55 + 15) / 55.
    assert!(close(f.at(1.0), 125.0 / 55.0));
    // y = 3e^(0.5x).
    let exp: Vec<(f64, f64)> = (1..=5)
        .map(|x| (x as f64, 3.0 * (0.5 * x as f64).exp()))
        .collect();
    let f = Fit::new(TrendKind::Exponential, &exp, None).unwrap();
    assert!(close(f.at(6.0), 3.0 * 3f64.exp()));
    assert_eq!(f.equation().unwrap(), "y = 3e^0.5x");
    // y = 2 ln x - 1.
    let log: Vec<(f64, f64)> = (1..=5)
        .map(|x| (x as f64, 2.0 * (x as f64).ln() - 1.0))
        .collect();
    let f = Fit::new(TrendKind::Logarithmic, &log, None).unwrap();
    assert!(close(f.at(8.0), 2.0 * 8f64.ln() - 1.0));
    assert_eq!(f.equation().unwrap(), "y = 2ln(x) - 1");
    // y = 4x^1.5.
    let pow: Vec<(f64, f64)> = (1..=5)
        .map(|x| (x as f64, 4.0 * (x as f64).powf(1.5)))
        .collect();
    let f = Fit::new(TrendKind::Power, &pow, None).unwrap();
    assert!(close(f.at(9.0), 108.0));
    assert_eq!(f.equation().unwrap(), "y = 4x^1.5");
    // y = 0.5x² - 2x + 1, and a cubic.
    let quad: Vec<(f64, f64)> = (0..6)
        .map(|x| (x as f64, 0.5 * (x * x) as f64 - 2.0 * x as f64 + 1.0))
        .collect();
    let f = Fit::new(TrendKind::Polynomial(2), &quad, None).unwrap();
    assert!(close(f.at(10.0), 31.0));
    assert_eq!(f.equation().unwrap(), "y = 0.5x² - 2x + 1");
    let cubic: Vec<(f64, f64)> = (0..8)
        .map(|x| (x as f64, (x * x * x) as f64 - x as f64))
        .collect();
    let f = Fit::new(TrendKind::Polynomial(3), &cubic, None).unwrap();
    assert!(close(f.at(10.0), 990.0));
    // Order 6 needs 7 points.
    assert!(Fit::new(TrendKind::Polynomial(6), &quad, None).is_none());
    // Moving average of period 2.
    let f = Fit::new(
        TrendKind::MovingAverage(2),
        &[(1.0, 2.0), (2.0, 4.0), (3.0, 8.0)],
        None,
    )
    .unwrap();
    assert_eq!(f.curve(0.0, 0.0), vec![(2.0, 3.0), (3.0, 6.0)]);
    assert!(f.equation().is_none() && f.r2.is_none());
    // Fits that need positive values refuse others.
    assert!(Fit::new(TrendKind::Exponential, &[(1.0, -1.0), (2.0, 3.0)], None).is_none());
    assert!(Fit::new(TrendKind::Power, &[(0.0, 1.0), (2.0, 3.0)], None).is_none());
    // R² of noisy data is below 1.
    let f = Fit::new(
        TrendKind::Linear,
        &[(1.0, 1.0), (2.0, 3.0), (3.0, 2.0), (4.0, 5.0)],
        None,
    )
    .unwrap();
    let r = f.r2.unwrap();
    assert!(r > 0.5 && r < 1.0, "{r}");
}

fn trend_xml(kind: &str, extra: &str) -> String {
    format!(
        r#"<c:trendline><c:spPr><a:ln w="19050"><a:solidFill><a:srgbClr val="FF0000"/></a:solidFill></a:ln></c:spPr><c:trendlineType val="{kind}"/>{extra}<c:dispRSqr val="1"/><c:dispEq val="1"/></c:trendline>"#
    )
}

fn line_chart(series_extra: &str, vals: &[f64]) -> String {
    part(
        "",
        &format!(
            r#"<c:lineChart><c:grouping val="standard"/><c:varyColors val="0"/>{}<c:marker val="1"/><c:axId val="1"/><c:axId val="2"/></c:lineChart>{AXES}"#,
            ser(0, "S", &CATS, vals, series_extra)
        ),
    )
}

fn strokes(l: &DisplayList, c: Rgba) -> Vec<Vec<(f32, f32)>> {
    l.items
        .iter()
        .filter_map(|i| match i {
            Item::StrokePath { path, color, .. } if *color == c => Some(
                path.cmds
                    .iter()
                    .filter_map(|c| match *c {
                        PathCmd::MoveTo(x, y) | PathCmd::LineTo(x, y) => Some((x, y)),
                        _ => None,
                    })
                    .collect(),
            ),
            _ => None,
        })
        .collect()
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

fn draw(xml: &str) -> DisplayList {
    render(
        &parse(xml).unwrap(),
        &FontLibrary::bundled(),
        400.0,
        300.0,
        &DrawOptions::default(),
    )
}

#[test]
fn parses_trendlines_and_error_bars() {
    let xml = line_chart(
        &(trend_xml(
            "poly",
            r#"<c:order val="3"/><c:forward val="1.5"/><c:backward val="0.5"/><c:intercept val="2"/>"#,
        ) + r#"<c:trendline><c:trendlineType val="movingAvg"/><c:period val="3"/></c:trendline>"#
            + r#"<c:errBars><c:errDir val="y"/><c:errBarType val="plus"/><c:errValType val="percentage"/><c:noEndCap val="1"/><c:val val="10"/></c:errBars>"#),
        &[1.0, 2.0, 3.0, 4.0, 5.0],
    );
    let c = parse(&xml).unwrap();
    let s = &c.groups[0].series[0];
    assert_eq!(s.trendlines.len(), 2);
    let t = &s.trendlines[0];
    assert_eq!(t.kind, TrendKind::Polynomial(3));
    assert_eq!((t.forward, t.backward, t.intercept), (1.5, 0.5, Some(2.0)));
    assert!(t.show_equation && t.show_r2);
    assert_eq!(t.line.as_ref().unwrap().color, RED);
    assert_eq!(t.line.as_ref().unwrap().width, 1.5);
    // The default line: the series colour, dotted.
    let d = &s.trendlines[1];
    assert_eq!(d.kind, TrendKind::MovingAverage(3));
    assert_eq!(d.line.as_ref().unwrap().color, s.fill);
    assert!(!d.line.as_ref().unwrap().dash.is_empty());
    let e = &s.error_bars[0];
    assert_eq!(
        (e.dir, e.ends, e.no_end_cap),
        (ErrorDir::Y, ErrorEnds::Plus, true)
    );
    assert_eq!(e.amount, ErrorAmount::Percent(10.0));
}

#[test]
#[cfg_attr(not(feature = "bundled-fonts"), ignore = "needs the bundled fonts")]
fn a_linear_trendline_is_drawn_through_the_fit_with_its_labels() {
    // 1, 3, 5, 7, 9: y = 2x - 1 over categories 1..5, extended one category forward.
    let xml = line_chart(
        &trend_xml("linear", r#"<c:forward val="1"/>"#),
        &[1.0, 3.0, 5.0, 7.0, 9.0],
    );
    let l = draw(&xml);
    let t = texts(&l);
    assert!(t.iter().any(|x| x == "y = 2x - 1"), "{t:?}");
    assert!(t.iter().any(|x| x == "R² = 1"), "{t:?}");
    let red = strokes(&l, RED);
    assert_eq!(red.len(), 1, "{red:?}");
    let line = &red[0];
    assert_eq!(line.len(), 2);
    // The series' own line (accent 1) runs through the same points; the trendline starts
    // at the first one and goes on past the last.
    let blue = strokes(&l, Rgba::rgb(0x44, 0x72, 0xC4));
    let series = blue.iter().max_by_key(|p| p.len()).unwrap();
    assert!((line[0].0 - series[0].0).abs() < 0.01 && (line[0].1 - series[0].1).abs() < 0.01);
    let last = series.last().unwrap();
    assert!(line[1].0 > last.0 + 1.0, "{line:?} {series:?}");
    // On the straight line through the series' points.
    let slope = (last.1 - series[0].1) / (last.0 - series[0].0);
    let want = series[0].1 + slope * (line[1].0 - series[0].0);
    assert!((line[1].1 - want).abs() < 0.5, "{} vs {want}", line[1].1);
}

#[test]
#[cfg_attr(not(feature = "bundled-fonts"), ignore = "needs the bundled fonts")]
fn every_fit_draws_a_line() {
    for (kind, extra, n) in [
        ("exp", "", 65),
        ("log", "", 65),
        ("poly", r#"<c:order val="2"/>"#, 65),
        ("power", "", 65),
        ("movingAvg", r#"<c:period val="2"/>"#, 4),
    ] {
        let l = draw(&line_chart(
            &trend_xml(kind, extra),
            &[2.0, 3.0, 5.0, 9.0, 17.0],
        ));
        let red = strokes(&l, RED);
        assert_eq!(red.len(), 1, "{kind}");
        assert_eq!(red[0].len(), n, "{kind}");
    }
}

fn bars_chart(err: &str, vals: &[f64]) -> String {
    part(
        "",
        &columns(&ser(0, "S", &CATS[..vals.len()], vals, err), "clustered"),
    )
}

fn err_xml(kind: &str, ends: &str, val: &str, extra: &str) -> String {
    format!(
        r#"<c:errBars><c:errDir val="y"/><c:errBarType val="{ends}"/><c:errValType val="{kind}"/>{extra}<c:val val="{val}"/><c:spPr><a:ln w="12700"><a:solidFill><a:srgbClr val="008000"/></a:solidFill></a:ln></c:spPr></c:errBars>"#
    )
}

/// The vertical segments of the error bar path (x, y0, y1), caps left out.
fn bars_of(l: &DisplayList) -> Vec<(f32, f32, f32)> {
    let mut out = Vec::new();
    for p in strokes(l, GREEN) {
        for seg in p.chunks(2) {
            if seg.len() == 2 && (seg[0].0 - seg[1].0).abs() < 0.01 {
                out.push((seg[0].0, seg[0].1.min(seg[1].1), seg[0].1.max(seg[1].1)));
            }
        }
    }
    out
}

#[test]
fn error_spans_follow_excel() {
    use crate::chart::trend::error_span;
    let parsed = |x: &str| {
        parse(&bars_chart(x, &[10.0, 20.0, 30.0])).unwrap().groups[0].series[0].error_bars[0]
            .clone()
    };
    let all = [10.0, 20.0, 30.0];
    let e = parsed(&err_xml("fixedVal", "both", "2", ""));
    assert_eq!(error_span(&e, 1, 20.0, &all), Some((18.0, 22.0)));
    let e = parsed(&err_xml("percentage", "plus", "10", ""));
    assert_eq!(error_span(&e, 2, 30.0, &all), Some((30.0, 33.0)));
    let e = parsed(&err_xml("fixedVal", "minus", "5", ""));
    assert_eq!(error_span(&e, 0, 10.0, &all), Some((5.0, 10.0)));
    // One standard deviation (10) around the mean (20), at every point.
    let e = parsed(&err_xml("stdDev", "both", "1", ""));
    let (lo, hi) = error_span(&e, 0, 10.0, &all).unwrap();
    assert!(close(lo, 10.0) && close(hi, 30.0));
    // The standard error: 10 / √3, around each point.
    let e = parsed(&err_xml("stdErr", "both", "1", ""));
    let (lo, hi) = error_span(&e, 2, 30.0, &all).unwrap();
    assert!(close(hi - 30.0, 10.0 / 3f64.sqrt()) && close(30.0 - lo, 10.0 / 3f64.sqrt()));
    // Custom amounts from literals; a point without one draws nothing.
    let cust = r#"<c:plus><c:numLit><c:ptCount val="3"/><c:pt idx="0"><c:v>1</c:v></c:pt><c:pt idx="1"><c:v>2</c:v></c:pt></c:numLit></c:plus><c:minus><c:numLit><c:ptCount val="3"/><c:pt idx="0"><c:v>3</c:v></c:pt></c:numLit></c:minus>"#;
    let e = parsed(&err_xml("cust", "both", "1", cust));
    assert_eq!(error_span(&e, 0, 10.0, &all), Some((7.0, 11.0)));
    assert_eq!(error_span(&e, 1, 20.0, &all), Some((20.0, 22.0)));
    assert_eq!(error_span(&e, 2, 30.0, &all), None);
}

#[test]
#[cfg_attr(not(feature = "bundled-fonts"), ignore = "needs the bundled fonts")]
fn error_bars_are_drawn_at_each_bar_with_caps() {
    let l = draw(&bars_chart(
        &err_xml("fixedVal", "both", "5", ""),
        &[10.0, 20.0, 30.0],
    ));
    let bars = bars_of(&l);
    assert_eq!(bars.len(), 3, "{bars:?}");
    // Every bar spans the same 10 units; the axis runs 0..35 in steps of 5, so 10 units are
    // the same length everywhere.
    let len: Vec<f32> = bars.iter().map(|b| b.2 - b.1).collect();
    assert!(
        (len[0] - len[1]).abs() < 0.1 && (len[1] - len[2]).abs() < 0.1,
        "{len:?}"
    );
    // Caps: a horizontal segment at each end of each bar.
    let caps = strokes(&l, GREEN)
        .iter()
        .flat_map(|p| p.chunks(2).map(|s| s.to_vec()).collect::<Vec<_>>())
        .filter(|s| s.len() == 2 && (s[0].1 - s[1].1).abs() < 0.01 && (s[0].0 - s[1].0).abs() > 1.0)
        .count();
    assert_eq!(caps, 6);
    // No caps with noEndCap.
    let l = draw(&bars_chart(
        &err_xml("fixedVal", "both", "5", r#"<c:noEndCap val="1"/>"#),
        &[10.0, 20.0, 30.0],
    ));
    let segs: usize = strokes(&l, GREEN).iter().map(|p| p.len() / 2).sum();
    assert_eq!(segs, 3);
}

#[test]
#[cfg_attr(not(feature = "bundled-fonts"), ignore = "needs the bundled fonts")]
fn a_scatter_draws_trendlines_and_x_and_y_error_bars() {
    let xy = r#"<c:scatterChart><c:scatterStyle val="lineMarker"/><c:varyColors val="0"/><c:ser><c:idx val="0"/><c:order val="0"/><c:spPr><a:ln><a:noFill/></a:ln></c:spPr><c:trendline><c:spPr><a:ln><a:solidFill><a:srgbClr val="FF0000"/></a:solidFill></a:ln></c:spPr><c:trendlineType val="linear"/><c:dispEq val="1"/></c:trendline><c:errBars><c:errDir val="x"/><c:errBarType val="both"/><c:errValType val="fixedVal"/><c:val val="0.5"/><c:spPr><a:ln><a:solidFill><a:srgbClr val="008000"/></a:solidFill></a:ln></c:spPr></c:errBars><c:errBars><c:errDir val="y"/><c:errBarType val="both"/><c:errValType val="fixedVal"/><c:val val="1"/><c:spPr><a:ln><a:solidFill><a:srgbClr val="008000"/></a:solidFill></a:ln></c:spPr></c:errBars><c:xVal><c:numLit><c:ptCount val="3"/><c:pt idx="0"><c:v>1</c:v></c:pt><c:pt idx="1"><c:v>2</c:v></c:pt><c:pt idx="2"><c:v>3</c:v></c:pt></c:numLit></c:xVal><c:yVal><c:numLit><c:ptCount val="3"/><c:pt idx="0"><c:v>2</c:v></c:pt><c:pt idx="1"><c:v>4</c:v></c:pt><c:pt idx="2"><c:v>6</c:v></c:pt></c:numLit></c:yVal></c:ser><c:axId val="1"/><c:axId val="2"/></c:scatterChart><c:valAx><c:axId val="1"/><c:scaling><c:orientation val="minMax"/></c:scaling><c:delete val="0"/><c:axPos val="b"/><c:crossAx val="2"/><c:crosses val="autoZero"/><c:crossBetween val="midCat"/></c:valAx><c:valAx><c:axId val="2"/><c:scaling><c:orientation val="minMax"/></c:scaling><c:delete val="0"/><c:axPos val="l"/><c:crossAx val="1"/><c:crosses val="autoZero"/><c:crossBetween val="midCat"/></c:valAx>"#;
    let c = parse(&part("", xy)).unwrap();
    let s = &c.groups[0].series[0];
    assert_eq!(
        s.error_bars.iter().map(|e| e.dir).collect::<Vec<_>>(),
        vec![ErrorDir::X, ErrorDir::Y]
    );
    let l = draw(&part("", xy));
    assert!(texts(&l).iter().any(|t| t == "y = 2x"), "{:?}", texts(&l));
    assert_eq!(strokes(&l, RED).len(), 1);
    // Two paths (X and Y), each with three bars and six caps.
    let green = strokes(&l, GREEN);
    assert_eq!(green.len(), 2);
    for p in &green {
        assert_eq!(p.len(), 2 * 9, "{p:?}");
    }
}
