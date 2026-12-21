//! Scatter and bubble charts: two value axes, markers, straight or smoothed lines, bubbles.

use super::axes::{far_side, tick_format, val_labels, ValAxis, GAP};
use super::frame::{draw_marker, stroke};
use super::label::Label;
use super::model::*;
use super::plot::{self, polyline, LabelJob};
use super::ticks;
use super::DrawOptions;
use crate::display::{DisplayListBuilder, FillRule, LineCap, LineJoin, Path, Rect};
use crate::text::FontLibrary;

/// Diameter of the largest bubble at `c:bubbleScale` 100, as a share of the plot area's
/// smaller side (Office's default).
const BUBBLE_SHARE: f32 = 0.25;

/// The value axis with id `id`.
fn axis(chart: &Chart, id: i64) -> Option<&Axis> {
    chart
        .axes
        .iter()
        .find(|a| a.id == id && a.kind == AxisKind::Value)
}

/// The points of a series as drawn: (index, x, y); `None` breaks a line.
fn points(s: &Series, blanks: Blanks) -> Vec<Option<(usize, f64, f64)>> {
    (0..s.values.len())
        .map(|i| {
            let x = s.x_values.get(i).copied().flatten()?;
            let y = match s.values[i] {
                Some(v) => v,
                None if blanks == Blanks::Zero => 0.0,
                None => return None,
            };
            Some((i, x, y))
        })
        .collect()
}

/// The axis `a` over `vals`, with its fixed ends and unit (and its logarithmic base).
fn val_axis_of(a: &Axis, vals: impl Iterator<Item = f64>, format: String) -> ValAxis<'_> {
    let (lo, hi, pos) = vals.fold(
        (f64::INFINITY, f64::NEG_INFINITY, f64::INFINITY),
        |(l, h, p), v| (l.min(v), h.max(v), if v > 0.0 { p.min(v) } else { p }),
    );
    ValAxis::over(a, lo, hi, pos, format)
}

/// Where value `v` of `va` falls on a dimension from `start` running `len` (upwards when
/// `up`: the vertical axis grows to the top).
fn at(va: &ValAxis<'_>, v: f64, start: f32, len: f32, up: bool) -> f32 {
    let mut t = va.frac(v) as f32;
    if va.axis.reversed {
        t = 1.0 - t;
    }
    if up {
        start + len - t * len
    } else {
        start + t * len
    }
}

/// Where the other axis crosses `va` (`c:crosses` of the crossing axis).
fn cross(va: &ValAxis<'_>, crosses: Crosses) -> f64 {
    va.cross(crosses)
}

/// Draws a scatter or bubble chart into `plot_box`.
pub(crate) fn draw(
    b: &mut DisplayListBuilder,
    fonts: &FontLibrary,
    chart: &Chart,
    plot_box: Rect,
    inner_given: bool,
    opts: &DrawOptions,
) {
    let Some((xid, yid)) = chart.groups.first().and_then(|g| g.axes) else {
        return;
    };
    let (Some(xa), Some(ya)) = (axis(chart, xid), axis(chart, yid)) else {
        return;
    };
    let pts: Vec<Vec<Option<(usize, f64, f64)>>> = chart
        .groups
        .iter()
        .flat_map(|g| g.series.iter())
        .map(|s| points(s, chart.blanks))
        .collect();
    let all = || pts.iter().flatten().flatten();
    let first = chart.groups.iter().flat_map(|g| g.series.first()).next();
    let xv = val_axis_of(xa, all().map(|p| p.1), tick_format(xa, String::new()));
    let yv = val_axis_of(
        ya,
        all().map(|p| p.2),
        tick_format(ya, first.map(|s| s.format.clone()).unwrap_or_default()),
    );

    // Measure tick labels and titles, then the inner plot rectangle.
    let xl = val_labels(fonts, &xv, opts);
    let yl = val_labels(fonts, &yv, opts);
    let title = |a: &Axis| {
        a.title
            .as_ref()
            .and_then(|t| super::label::label(fonts, &t.text, &t.style, None))
    };
    let (xt, yt) = (title(xa), title(ya));
    let max = |l: &[(f64, Label)], f: fn(&Label) -> f32| {
        l.iter().map(|(_, l)| f(l)).fold(0.0f32, f32::max)
    };
    let (y_w, y_h) = (max(&yl, |l| l.w), max(&yl, |l| l.h));
    let (x_w, x_h) = (max(&xl, |l| l.w), max(&xl, |l| l.h));
    let y_need = if y_w > 0.0 { y_w + GAP } else { 0.0 } + yt.as_ref().map_or(0.0, |t| t.h + GAP);
    let x_need = if x_h > 0.0 { x_h + GAP } else { 0.0 } + xt.as_ref().map_or(0.0, |t| t.h + GAP);
    let (y_far, x_far) = (far_side(ya), far_side(xa));
    let inner = if inner_given {
        plot_box
    } else {
        // Room for half of the outermost labels past the plot's corners.
        let half_w = (x_w / 2.0).min(plot_box.w * 0.1);
        let half_h = (y_h / 2.0).min(plot_box.h * 0.1);
        let (left, right) = if y_far {
            (half_w, y_need.max(half_w))
        } else {
            (y_need, half_w)
        };
        let (top, bottom) = if x_far {
            (x_need.max(half_h), half_h)
        } else {
            (half_h, x_need.max(half_h))
        };
        Rect::new(
            plot_box.x + left,
            plot_box.y + top,
            (plot_box.w - left - right).max(1.0),
            (plot_box.h - top - bottom).max(1.0),
        )
    };
    let px = |v: f64| at(&xv, v, inner.x, inner.w, false);
    let py = |v: f64| at(&yv, v, inner.y, inner.h, true);

    // Plot area and gridlines.
    if let Some(f) = chart.style.plot_fill {
        b.fill_rect(inner, f);
    }
    if let Some(l) = &xa.gridlines {
        for t in xv.ticks() {
            let x = px(t);
            b.stroke_path(
                Path::new().move_to(x, inner.y).line_to(x, inner.bottom()),
                stroke(l),
                l.color,
            );
        }
    }
    if let Some(l) = &ya.gridlines {
        for t in yv.ticks() {
            let y = py(t);
            b.stroke_path(
                Path::new().move_to(inner.x, y).line_to(inner.right(), y),
                stroke(l),
                l.color,
            );
        }
    }
    if let Some(l) = &chart.style.plot_line {
        b.stroke_rect(inner, stroke(l), l.color);
    }

    // Series.
    b.push_clip_rect(Rect::new(
        inner.x - 1.0,
        inner.y - 1.0,
        inner.w + 2.0,
        inner.h + 2.0,
    ));
    let mut jobs = Vec::new();
    let mut k = 0;
    for g in &chart.groups {
        for s in &g.series {
            let sp = &pts[k];
            k += 1;
            match g.kind {
                Kind::Bubble {
                    scale,
                    show_negative,
                    size_is_width,
                } => {
                    let r_max = inner.w.min(inner.h) * BUBBLE_SHARE / 2.0 * scale / 100.0;
                    bubbles(b, s, sp, r_max, show_negative, size_is_width, &px, &py);
                }
                _ => markers_and_lines(b, s, sp, chart.blanks, &px, &py),
            }
            let map = |x: f64, y: f64| (px(x), py(y));
            let all: Vec<(usize, f64, f64)> = sp.iter().flatten().copied().collect();
            let xy: Vec<(f64, f64)> = all.iter().map(|p| (p.1, p.2)).collect();
            super::trend::trendlines(b, s, &xy, &map, &mut jobs);
            super::trend::error_bars(b, s, &all, &map);
            for (i, x, y) in sp.iter().flatten() {
                jobs.extend(LabelJob::point(
                    s,
                    *i,
                    *y,
                    (px(*x), py(*y)),
                    &opts.format,
                    false,
                ));
            }
        }
    }
    b.pop();
    plot::data_labels(b, fonts, &jobs, opts);

    // Axis lines where each crosses the other.
    if !xa.deleted {
        if let Some(l) = &xa.line {
            let y = py(cross(&yv, xa.crosses));
            b.stroke_path(
                Path::new().move_to(inner.x, y).line_to(inner.right(), y),
                stroke(l),
                l.color,
            );
            let out = if xa.side == Side::Top { -1.0 } else { 1.0 };
            ticks::value_axis(b, &xv, |v| (px(v), y), (0.0, out));
        }
    }
    if !ya.deleted {
        if let Some(l) = &ya.line {
            let x = px(cross(&xv, ya.crosses));
            b.stroke_path(
                Path::new().move_to(x, inner.y).line_to(x, inner.bottom()),
                stroke(l),
                l.color,
            );
            let out = if ya.side == Side::Right { 1.0 } else { -1.0 };
            ticks::value_axis(b, &yv, |v| (x, py(v)), (out, 0.0));
        }
    }

    // Tick labels and titles: x below (or above) the plot, y left (or right) of it.
    for (t, l) in &xl {
        let y = if x_far {
            inner.y - GAP - l.h
        } else {
            inner.bottom() + GAP
        };
        l.draw(b, px(*t) - l.w / 2.0, y);
    }
    for (t, l) in &yl {
        let x = if y_far {
            inner.right() + GAP
        } else {
            inner.x - GAP - l.w
        };
        l.draw(b, x, py(*t) - l.h / 2.0);
    }
    if let Some(t) = &xt {
        let y = if x_far {
            plot_box.y
        } else {
            plot_box.bottom() - t.h
        };
        t.draw(b, inner.x + (inner.w - t.w) / 2.0, y);
    }
    if let Some(t) = &yt {
        let cy = inner.y + inner.h / 2.0;
        if y_far {
            t.draw_turned(b, plot_box.right(), cy, 90.0, -t.w / 2.0, -t.h);
        } else {
            t.draw_turned(b, plot_box.x, cy, -90.0, -t.w / 2.0, 0.0);
        }
    }
}

/// A scatter series: its line (straight or smoothed, broken at gaps unless they are
/// spanned), then its markers.
fn markers_and_lines(
    b: &mut DisplayListBuilder,
    s: &Series,
    pts: &[Option<(usize, f64, f64)>],
    blanks: Blanks,
    px: &dyn Fn(f64) -> f32,
    py: &dyn Fn(f64) -> f32,
) {
    if let Some(l) = &s.line {
        let mut runs: Vec<Vec<(f32, f32)>> = vec![Vec::new()];
        for p in pts {
            match p {
                Some((_, x, y)) => runs.last_mut().expect("a run").push((px(*x), py(*y))),
                None if blanks == Blanks::Span => {}
                None => runs.push(Vec::new()),
            }
        }
        for run in runs.iter().filter(|r| r.len() > 1) {
            let mut st = stroke(l);
            st.join = LineJoin::Round;
            st.cap = LineCap::Round;
            b.stroke_path(polyline(run, s.smooth), st, l.color);
        }
    }
    if let Some(m) = &s.marker {
        for (_, x, y) in pts.iter().flatten() {
            draw_marker(b, m, px(*x), py(*y));
        }
    }
}

/// The radius of a bubble of size `size` when the largest one, `largest`, has `r_max`;
/// `None` for bubbles not drawn (no size, zero, or negative unless shown).
pub(crate) fn bubble_radius(
    size: Option<f64>,
    largest: f64,
    r_max: f32,
    show_negative: bool,
    size_is_width: bool,
) -> Option<f32> {
    let v = size.filter(|v| *v != 0.0 && (*v > 0.0 || show_negative))?;
    if largest <= 0.0 {
        return None;
    }
    let k = v.abs() / largest;
    Some(r_max * if size_is_width { k } else { k.sqrt() } as f32)
}

/// A bubble series: circles in data order; negative sizes (when shown) as outlines only.
#[allow(clippy::too_many_arguments)]
fn bubbles(
    b: &mut DisplayListBuilder,
    s: &Series,
    pts: &[Option<(usize, f64, f64)>],
    r_max: f32,
    show_negative: bool,
    size_is_width: bool,
    px: &dyn Fn(f64) -> f32,
    py: &dyn Fn(f64) -> f32,
) {
    let largest = s
        .sizes
        .iter()
        .flatten()
        .filter(|v| **v > 0.0 || show_negative)
        .fold(0.0f64, |m, v| m.max(v.abs()));
    for (i, x, y) in pts.iter().flatten() {
        let size = s.sizes.get(*i).copied().flatten();
        let Some(r) = bubble_radius(size, largest, r_max, show_negative, size_is_width) else {
            continue;
        };
        let (cx, cy) = (px(*x), py(*y));
        let path = Path::ellipse(Rect::new(cx - r, cy - r, 2.0 * r, 2.0 * r));
        let negative = size.is_some_and(|v| v < 0.0);
        if !negative {
            b.fill_path(path.clone(), FillRule::NonZero, s.point_fill(*i));
        }
        match &s.line {
            Some(l) => b.stroke_path(path, stroke(l), l.color),
            None if negative => {
                b.stroke_path(path, crate::display::Stroke::new(0.75), s.point_fill(*i))
            }
            None => b,
        };
    }
}
