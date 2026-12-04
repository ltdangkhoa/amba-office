//! Scatter and bubble charts (TASK-825): the model, axis ranges, marker positions, lines and
//! bubble radii.

use super::*;
use crate::chart::{nice_scale, render, DrawOptions, Kind, Symbol};
use crate::color::Rgba;
use crate::display::{DisplayList, Item, Path, PathCmd, Rect};
use crate::text::FontLibrary;

const BLUE: Rgba = Rgba::rgb(0x44, 0x72, 0xC4);
const ORANGE: Rgba = Rgba::rgb(0xED, 0x7D, 0x31);

/// Two value axes: x (id 1, bottom) and y (id 2, left), both with gridlines.
pub(super) const XY_AXES: &str = r#"<c:valAx><c:axId val="1"/><c:scaling><c:orientation val="minMax"/></c:scaling><c:delete val="0"/><c:axPos val="b"/><c:majorGridlines/><c:numFmt formatCode="General" sourceLinked="1"/><c:crossAx val="2"/><c:crosses val="autoZero"/><c:crossBetween val="midCat"/></c:valAx><c:valAx><c:axId val="2"/><c:scaling><c:orientation val="minMax"/></c:scaling><c:delete val="0"/><c:axPos val="l"/><c:majorGridlines/><c:numFmt formatCode="General" sourceLinked="1"/><c:crossAx val="1"/><c:crosses val="autoZero"/><c:crossBetween val="midCat"/></c:valAx>"#;

fn num_ref(tag: &str, vals: &[f64]) -> String {
    let mut s = format!(
        r#"<c:{tag}><c:numRef><c:f>Sheet1!$A$2</c:f><c:numCache><c:formatCode>General</c:formatCode><c:ptCount val="{}"/>"#,
        vals.len()
    );
    for (k, v) in vals.iter().enumerate() {
        s += &format!(r#"<c:pt idx="{k}"><c:v>{v}</c:v></c:pt>"#);
    }
    s + &format!("</c:numCache></c:numRef></c:{tag}>")
}

/// A scatter (or bubble) series as python-pptx writes it: `extra` after `c:tx` (spPr,
/// marker, dLbls), `tail` after `c:yVal` (smooth, bubbleSize); `xs` empty for no `c:xVal`.
pub(super) fn xy_ser(i: usize, xs: &[f64], ys: &[f64], extra: &str, tail: &str) -> String {
    let x = if xs.is_empty() {
        String::new()
    } else {
        num_ref("xVal", xs)
    };
    format!(
        r#"<c:ser><c:idx val="{i}"/><c:order val="{i}"/><c:tx><c:v>S{i}</c:v></c:tx>{extra}{x}{}{tail}</c:ser>"#,
        num_ref("yVal", ys)
    )
}

pub(super) fn scatter(style: &str, series: &str) -> String {
    part(
        "",
        &format!(
            r#"<c:scatterChart><c:scatterStyle val="{style}"/><c:varyColors val="0"/>{series}<c:axId val="1"/><c:axId val="2"/></c:scatterChart>{XY_AXES}"#
        ),
    )
}

pub(super) fn bubble(group_extra: &str, series: &str) -> String {
    part(
        "",
        &format!(
            r#"<c:bubbleChart><c:varyColors val="0"/>{series}{group_extra}<c:axId val="1"/><c:axId val="2"/></c:bubbleChart>{XY_AXES}"#
        ),
    )
}

pub(super) const NO_LINE: &str = r#"<c:spPr><a:ln w="28575"><a:noFill/></a:ln></c:spPr>"#;

pub(super) fn draw(xml: &str) -> DisplayList {
    let opts = DrawOptions {
        background: Some(Rgba::WHITE),
        ..DrawOptions::default()
    };
    let l = render(
        &parse(xml).unwrap(),
        &FontLibrary::bundled(),
        480.0,
        320.0,
        &opts,
    );
    l.validate().unwrap();
    l
}

/// The bounding box of a path's points.
pub(super) fn bbox(p: &Path) -> Rect {
    let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    let mut see = |x: f32, y: f32| {
        x0 = x0.min(x);
        y0 = y0.min(y);
        x1 = x1.max(x);
        y1 = y1.max(y);
    };
    for c in &p.cmds {
        match *c {
            PathCmd::MoveTo(x, y) | PathCmd::LineTo(x, y) => see(x, y),
            PathCmd::QuadTo(_, _, x, y) | PathCmd::CubicTo(_, _, _, _, x, y) => see(x, y),
            PathCmd::Close => {}
        }
    }
    Rect::new(x0, y0, x1 - x0, y1 - y0)
}

pub(super) fn fills(l: &DisplayList, c: Rgba) -> Vec<Path> {
    l.items
        .iter()
        .filter_map(|i| match i {
            Item::FillPath { path, color, .. } if *color == c => Some(path.clone()),
            _ => None,
        })
        .collect()
}

pub(super) fn strokes(l: &DisplayList, c: Rgba) -> Vec<Path> {
    l.items
        .iter()
        .filter_map(|i| match i {
            Item::StrokePath { path, color, .. } if *color == c => Some(path.clone()),
            _ => None,
        })
        .collect()
}

/// The inner plot rectangle, from the outermost gridlines (two-point strokes).
fn plot_rect(l: &DisplayList) -> Rect {
    let mut xs = Vec::new();
    let mut ys = Vec::new();
    for i in &l.items {
        let Item::StrokePath { path, .. } = i else {
            continue;
        };
        if let [PathCmd::MoveTo(a, b), PathCmd::LineTo(c, d)] = path.cmds[..] {
            if (a - c).abs() < 0.01 {
                xs.push(a);
            } else if (b - d).abs() < 0.01 {
                ys.push(b);
            }
        }
    }
    let (x0, x1) = (
        xs.iter().copied().fold(f32::MAX, f32::min),
        xs.iter().copied().fold(f32::MIN, f32::max),
    );
    let (y0, y1) = (
        ys.iter().copied().fold(f32::MAX, f32::min),
        ys.iter().copied().fold(f32::MIN, f32::max),
    );
    Rect::new(x0, y0, x1 - x0, y1 - y0)
}

fn centre(r: Rect) -> (f32, f32) {
    (r.x + r.w / 2.0, r.y + r.h / 2.0)
}

#[test]
fn scatter_reads_x_and_y_values_markers_and_line_looks() {
    let circle = r#"<c:marker><c:symbol val="circle"/><c:size val="9"/></c:marker>"#;
    let xml = scatter(
        "lineMarker",
        &(xy_ser(0, &[1.0, 2.0, 4.0], &[10.0, 20.0, 40.0], NO_LINE, "")
            + &xy_ser(
                1,
                &[1.0, 2.0, 4.0],
                &[5.0, 6.0, 7.0],
                "",
                r#"<c:smooth val="0"/>"#,
            )
            + &xy_ser(
                2,
                &[1.0, 2.0, 4.0],
                &[1.0, 3.0, 2.0],
                circle,
                r#"<c:smooth val="1"/>"#,
            )),
    );
    let c = parse(&xml).unwrap();
    let g = &c.groups[0];
    assert_eq!(g.kind, Kind::Scatter);
    assert_eq!(g.axes, Some((1, 2)));
    let s = &g.series;
    assert_eq!(s[0].x_values, vec![Some(1.0), Some(2.0), Some(4.0)]);
    assert_eq!(s[0].values, vec![Some(10.0), Some(20.0), Some(40.0)]);
    assert_eq!(s[0].categories, ["1", "2", "4"]);
    // Markers only: no line, an automatic diamond in the series colour.
    assert!(s[0].line.is_none());
    let m = s[0].marker.unwrap();
    assert_eq!((m.symbol, m.fill), (Symbol::Diamond, BLUE));
    // Straight line with the second automatic marker (a square).
    assert_eq!(s[1].line.as_ref().unwrap().color, ORANGE);
    assert_eq!(s[1].marker.unwrap().symbol, Symbol::Square);
    assert!(!s[1].smooth);
    // Smooth line with its own marker.
    assert!(s[2].smooth);
    assert_eq!(s[2].marker.unwrap().symbol, Symbol::Circle);
    assert_eq!(s[2].marker.unwrap().size, 9.0);
}

#[test]
fn scatter_styles_and_missing_or_text_x_values() {
    // `smoothMarker` smooths series that do not say; `marker` draws no line.
    let c = parse(&scatter(
        "smoothMarker",
        &xy_ser(0, &[1.0, 2.0], &[3.0, 4.0], "", ""),
    ))
    .unwrap();
    assert!(c.groups[0].series[0].smooth && c.groups[0].series[0].line.is_some());
    let c = parse(&scatter(
        "marker",
        &xy_ser(0, &[1.0, 2.0], &[3.0, 4.0], "", ""),
    ))
    .unwrap();
    assert!(c.groups[0].series[0].line.is_none() && c.groups[0].series[0].marker.is_some());
    // No `c:xVal`: x counts 1, 2, 3.
    let c = parse(&scatter(
        "lineMarker",
        &xy_ser(0, &[], &[3.0, 4.0, 5.0], "", ""),
    ))
    .unwrap();
    assert_eq!(
        c.groups[0].series[0].x_values,
        vec![Some(1.0), Some(2.0), Some(3.0)]
    );
    // Text x values count too, and keep their text as labels.
    let text_x = r#"<c:xVal><c:strRef><c:f>Sheet1!$A$2</c:f><c:strCache><c:ptCount val="2"/><c:pt idx="0"><c:v>Hà Nội</c:v></c:pt><c:pt idx="1"><c:v>Huế</c:v></c:pt></c:strCache></c:strRef></c:xVal>"#;
    let c = parse(&scatter(
        "lineMarker",
        &xy_ser(0, &[], &[3.0, 4.0], text_x, ""),
    ))
    .unwrap();
    let s = &c.groups[0].series[0];
    assert_eq!(s.x_values, vec![Some(1.0), Some(2.0)]);
    assert_eq!(s.categories, ["Hà Nội", "Huế"]);
}

#[test]
fn scatter_markers_sit_at_their_x_and_y_on_auto_scaled_axes() {
    let lbl = r#"<c:dLbls><c:showVal val="1"/></c:dLbls>"#;
    let xml = scatter(
        "lineMarker",
        &xy_ser(
            0,
            &[1.0, 2.0, 4.0],
            &[10.0, 20.0, 40.0],
            &format!("{NO_LINE}{lbl}"),
            "",
        ),
    );
    let l = draw(&xml);
    let inner = plot_rect(&l);
    let (xs, ys) = (
        nice_scale(1.0, 4.0, None, None, None),
        nice_scale(10.0, 40.0, None, None, None),
    );
    assert_eq!((xs.min, xs.max, ys.min, ys.max), (0.0, 4.5, 0.0, 45.0));
    let marks: Vec<(f32, f32)> = fills(&l, BLUE).iter().map(|p| centre(bbox(p))).collect();
    assert_eq!(marks.len(), 3, "{marks:?}");
    for ((x, y), (vx, vy)) in marks.iter().zip([(1.0, 10.0), (2.0, 20.0), (4.0, 40.0)]) {
        let ex = inner.x + (vx / 4.5) as f32 * inner.w;
        let ey = inner.bottom() - (vy / 45.0) as f32 * inner.h;
        assert!(
            (x - ex).abs() < 0.05 && (y - ey).abs() < 0.05,
            "{x},{y} vs {ex},{ey}"
        );
    }
    // No line: every blue stroke is a closed marker outline.
    assert!(strokes(&l, BLUE)
        .iter()
        .all(|p| p.cmds.last() == Some(&PathCmd::Close)));
    let t = texts(&l);
    for s in ["0", "4.5", "45", "40"] {
        assert!(t.contains(&s.to_string()), "{s} in {t:?}");
    }
}

#[test]
fn scatter_lines_are_straight_or_smooth_and_fixed_scales_win() {
    let xs = [0.0, 1.0, 2.0, 3.0];
    let ys = [1.0, 3.0, 2.0, 4.0];
    let open = |l: &DisplayList| {
        strokes(l, BLUE)
            .into_iter()
            .filter(|p| p.cmds.last() != Some(&PathCmd::Close))
            .collect::<Vec<_>>()
    };
    let straight = draw(&scatter("lineMarker", &xy_ser(0, &xs, &ys, "", "")));
    let line = open(&straight);
    assert_eq!(line.len(), 1);
    assert!(line[0].cmds[1..]
        .iter()
        .all(|c| matches!(c, PathCmd::LineTo(..))));
    let smooth = draw(&scatter(
        "lineMarker",
        &xy_ser(0, &xs, &ys, "", r#"<c:smooth val="1"/>"#),
    ));
    let line = open(&smooth);
    assert_eq!(line.len(), 1);
    assert_eq!(
        line[0]
            .cmds
            .iter()
            .filter(|c| matches!(c, PathCmd::CubicTo(..)))
            .count(),
        3
    );
    // Fixed min, max and unit on the y axis.
    let fixed = scatter("lineMarker", &xy_ser(0, &xs, &ys, "", "")).replace(
        r#"<c:axId val="2"/><c:scaling><c:orientation val="minMax"/>"#,
        r#"<c:axId val="2"/><c:scaling><c:orientation val="minMax"/><c:max val="8"/><c:min val="-2"/>"#,
    );
    let t = texts(&draw(&fixed));
    assert!(
        t.contains(&"-2".to_string()) && t.contains(&"8".to_string()),
        "{t:?}"
    );
}

#[test]
fn bubbles_scale_by_area_or_width_and_hide_negative_sizes() {
    let sizes = |v: &[f64]| {
        let mut s = format!(
            r#"<c:bubbleSize><c:numRef><c:f>Sheet1!$C$2</c:f><c:numCache><c:formatCode>General</c:formatCode><c:ptCount val="{}"/>"#,
            v.len()
        );
        for (k, x) in v.iter().enumerate() {
            s += &format!(r#"<c:pt idx="{k}"><c:v>{x}</c:v></c:pt>"#);
        }
        s + r#"</c:numCache></c:numRef></c:bubbleSize><c:bubble3D val="0"/>"#
    };
    let ser = xy_ser(
        0,
        &[1.0, 2.0, 3.0],
        &[2.0, 4.0, 3.0],
        "",
        &sizes(&[1.0, 4.0, -2.0]),
    );
    let xml = bubble(
        r#"<c:bubbleScale val="100"/><c:showNegBubbles val="0"/>"#,
        &ser,
    );
    let c = parse(&xml).unwrap();
    assert_eq!(
        c.groups[0].kind,
        Kind::Bubble {
            scale: 100.0,
            show_negative: false,
            size_is_width: false
        }
    );
    assert_eq!(
        c.groups[0].series[0].sizes,
        vec![Some(1.0), Some(4.0), Some(-2.0)]
    );
    // Semi-transparent accent 1.
    let fill = Rgba((BLUE.0 & !0xFF) | 0xBF);
    assert_eq!(c.groups[0].series[0].fill, fill);

    let radii = |xml: &str| -> (Vec<f32>, Rect, usize) {
        let l = draw(xml);
        let r = fills(&l, fill).iter().map(|p| bbox(p).w / 2.0).collect();
        // Outlines: one per bubble drawn, in the opaque series colour.
        let outlines = strokes(&l, BLUE).len();
        (r, plot_rect(&l), outlines)
    };
    let (r, inner, outlines) = radii(&xml);
    assert_eq!((r.len(), outlines), (2, 2), "{r:?}");
    // Area: four times the size is twice the radius; the largest is 25 % of the smaller side.
    assert!((r[1] / r[0] - 2.0).abs() < 0.01, "{r:?}");
    assert!((r[1] * 2.0 - inner.w.min(inner.h) * 0.25).abs() < 0.05);
    // Width: four times the radius; half the scale halves the largest bubble.
    let w = xml.replace(
        r#"<c:bubbleScale val="100"/>"#,
        r#"<c:bubbleScale val="50"/><c:sizeRepresents val="w"/>"#,
    );
    let (r, inner, _) = radii(&w);
    assert!((r[1] / r[0] - 4.0).abs() < 0.01, "{r:?}");
    assert!((r[1] * 2.0 - inner.w.min(inner.h) * 0.125).abs() < 0.05);
    // Negative bubbles shown: an outline only, sized by the absolute value.
    let neg = xml.replace(
        r#"<c:showNegBubbles val="0"/>"#,
        r#"<c:showNegBubbles val="1"/>"#,
    );
    let (r, _, outlines) = radii(&neg);
    assert_eq!((r.len(), outlines), (2, 3));
}

#[test]
fn scatter_combined_with_columns_stays_unsupported() {
    let xml = part(
        "",
        &format!(
            r#"<c:scatterChart><c:scatterStyle val="lineMarker"/>{}<c:axId val="1"/><c:axId val="2"/></c:scatterChart>{}"#,
            xy_ser(0, &[1.0], &[2.0], "", ""),
            columns(&ser(1, "B", &["Q1"], &[1.0], ""), "clustered")
        ),
    );
    assert!(matches!(parse(&xml), Err(ChartError::Unsupported(_))));
}

pub(super) fn texts(l: &DisplayList) -> Vec<String> {
    l.items
        .iter()
        .filter_map(|i| match i {
            Item::Glyphs(g) => Some(g.text.clone()),
            _ => None,
        })
        .collect()
}
