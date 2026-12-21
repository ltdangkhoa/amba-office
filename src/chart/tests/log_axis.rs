//! Logarithmic value axes (`c:scaling/c:logBase`): one major step per power, labels at the
//! powers, bars and points placed by their logarithm.

use super::*;
use crate::chart::scale::log_scale;
use crate::chart::{render, AxisKind, DrawOptions};
use crate::color::Rgba;
use crate::display::{DisplayList, Item, PathCmd, Rect};
use crate::text::FontLibrary;

const BLUE: Rgba = Rgba::rgb(0x44, 0x72, 0xC4);

fn log_axes(base: &str, extra: &str) -> String {
    AXES.replace(
        r#"<c:axId val="2"/><c:scaling><c:orientation val="minMax"/>"#,
        &format!(r#"<c:axId val="2"/><c:scaling><c:logBase val="{base}"/><c:orientation val="minMax"/>{extra}"#),
    )
}

fn columns_on(axes: &str, vals: &[f64]) -> String {
    let cats: Vec<String> = (1..=vals.len()).map(|i| format!("C{i}")).collect();
    let cats: Vec<&str> = cats.iter().map(String::as_str).collect();
    part(
        "",
        &format!(
            r#"<c:barChart><c:barDir val="col"/><c:grouping val="clustered"/><c:varyColors val="0"/>{}<c:gapWidth val="150"/><c:axId val="1"/><c:axId val="2"/></c:barChart>{axes}"#,
            ser(0, "S", &cats, vals, "")
        ),
    )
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

fn bars(l: &DisplayList) -> Vec<Rect> {
    l.items
        .iter()
        .filter_map(|i| match i {
            Item::FillRect { rect, color } if *color == BLUE => Some(*rect),
            _ => None,
        })
        .collect()
}

/// Centres of the blue filled shapes (markers).
fn marks(l: &DisplayList) -> Vec<(f32, f32)> {
    let mut out: Vec<(f32, f32)> = bars(l)
        .iter()
        .map(|r| (r.x + r.w / 2.0, r.y + r.h / 2.0))
        .collect();
    for i in &l.items {
        if let Item::FillPath { path, color, .. } = i {
            if *color != BLUE {
                continue;
            }
            let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
            for c in &path.cmds {
                if let PathCmd::MoveTo(x, y) | PathCmd::LineTo(x, y) = *c {
                    x0 = x0.min(x);
                    y0 = y0.min(y);
                    x1 = x1.max(x);
                    y1 = y1.max(y);
                }
            }
            out.push(((x0 + x1) / 2.0, (y0 + y1) / 2.0));
        }
    }
    out
}

#[test]
fn reads_the_base_of_value_axes_only() {
    let c = parse(&columns_on(&log_axes("10", ""), &[1.0, 10.0, 100.0])).unwrap();
    let v = c.axes.iter().find(|a| a.kind == AxisKind::Value).unwrap();
    assert_eq!(v.log_base, Some(10.0));
    let cat = c
        .axes
        .iter()
        .find(|a| a.kind == AxisKind::Category)
        .unwrap();
    assert_eq!(cat.log_base, None);
    // Out of Excel's 2..1000 range: linear.
    let c = parse(&columns_on(&log_axes("1", ""), &[1.0, 10.0])).unwrap();
    assert!(c.axes.iter().all(|a| a.log_base.is_none()));
}

#[test]
fn the_scale_spans_whole_powers() {
    let s = log_scale(3.0, 4500.0, 10.0, None, None, None);
    assert_eq!((s.min, s.max, s.major), (0.0, 4.0, 1.0));
    let s = log_scale(1.0, 100.0, 10.0, None, None, None);
    assert_eq!((s.min, s.max), (0.0, 2.0));
    let s = log_scale(0.02, 0.5, 10.0, None, None, None);
    assert_eq!((s.min, s.max), (-2.0, 0.0));
    let s = log_scale(5.0, 70.0, 2.0, None, None, None);
    assert_eq!((s.min, s.max), (2.0, 7.0));
    // Fixed ends are values; a fixed unit is a factor.
    let s = log_scale(3.0, 4500.0, 10.0, Some(1.0), Some(100_000.0), Some(100.0));
    assert_eq!((s.min, s.max, s.major), (0.0, 5.0, 2.0));
    // No positive data: one decade.
    let s = log_scale(f64::INFINITY, -1.0, 10.0, None, None, None);
    assert_eq!((s.min, s.max), (0.0, 1.0));
}

#[test]
#[cfg_attr(not(feature = "bundled-fonts"), ignore = "needs the bundled fonts")]
fn labels_sit_at_the_powers_and_bars_grow_by_their_logarithm() {
    let fonts = FontLibrary::bundled();
    let opts = DrawOptions::default();
    let l = render(
        &parse(&columns_on(&log_axes("10", ""), &[20.0, 200.0, 2000.0])).unwrap(),
        &fonts,
        400.0,
        300.0,
        &opts,
    );
    let t = texts(&l);
    for s in ["10", "100", "1000", "10000"] {
        assert!(t.iter().any(|x| x == s), "{s} in {t:?}");
    }
    assert!(!t.iter().any(|x| x == "500"), "{t:?}");
    // From the axis at 10, each bar is one decade taller than the last: equal steps.
    let b = bars(&l);
    assert_eq!(b.len(), 3, "{b:?}");
    let d1 = b[1].h - b[0].h;
    let d2 = b[2].h - b[1].h;
    assert!(d1 > 1.0 && (d1 - d2).abs() < 0.5, "{b:?}");
    // The same chart on a linear axis does not grow in equal steps.
    let lin = render(
        &parse(&columns_on(AXES, &[20.0, 200.0, 2000.0])).unwrap(),
        &fonts,
        400.0,
        300.0,
        &opts,
    );
    let b = bars(&lin);
    assert!((b[2].h - b[1].h) > 5.0 * (b[1].h - b[0].h), "{b:?}");
}

#[test]
#[cfg_attr(not(feature = "bundled-fonts"), ignore = "needs the bundled fonts")]
fn a_scatter_on_log_axes_places_points_by_their_logarithm() {
    let xy = r#"<c:scatterChart><c:scatterStyle val="lineMarker"/><c:varyColors val="0"/><c:ser><c:idx val="0"/><c:order val="0"/><c:marker><c:symbol val="square"/><c:size val="5"/><c:spPr><a:solidFill><a:srgbClr val="4472C4"/></a:solidFill><a:ln><a:noFill/></a:ln></c:spPr></c:marker><c:xVal><c:numLit><c:ptCount val="3"/><c:pt idx="0"><c:v>1</c:v></c:pt><c:pt idx="1"><c:v>10</c:v></c:pt><c:pt idx="2"><c:v>100</c:v></c:pt></c:numLit></c:xVal><c:yVal><c:numLit><c:ptCount val="3"/><c:pt idx="0"><c:v>2</c:v></c:pt><c:pt idx="1"><c:v>20</c:v></c:pt><c:pt idx="2"><c:v>200</c:v></c:pt></c:numLit></c:yVal><c:smooth val="0"/></c:ser><c:axId val="1"/><c:axId val="2"/></c:scatterChart><c:valAx><c:axId val="1"/><c:scaling><c:logBase val="10"/><c:orientation val="minMax"/></c:scaling><c:delete val="0"/><c:axPos val="b"/><c:crossAx val="2"/><c:crosses val="autoZero"/><c:crossBetween val="midCat"/></c:valAx><c:valAx><c:axId val="2"/><c:scaling><c:logBase val="10"/><c:orientation val="minMax"/></c:scaling><c:delete val="0"/><c:axPos val="l"/><c:crossAx val="1"/><c:crosses val="autoZero"/><c:crossBetween val="midCat"/></c:valAx>"#;
    let fonts = FontLibrary::bundled();
    let l = render(
        &parse(&part("", xy)).unwrap(),
        &fonts,
        400.0,
        300.0,
        &DrawOptions::default(),
    );
    let pts = marks(&l);
    assert_eq!(pts.len(), 3, "{pts:?}");
    let cx: Vec<f32> = pts.iter().map(|p| p.0).collect();
    let cy: Vec<f32> = pts.iter().map(|p| p.1).collect();
    // Equal steps along both axes.
    assert!(((cx[1] - cx[0]) - (cx[2] - cx[1])).abs() < 0.5, "{cx:?}");
    assert!(((cy[0] - cy[1]) - (cy[1] - cy[2])).abs() < 0.5, "{cy:?}");
}
