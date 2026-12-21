//! Series of charts with axes: bars, lines and areas, and their data labels.

use super::axes::{Geo, ValAxis};
use super::data::format_number;
use super::frame::{draw_marker, stroke};
use super::label::label;
use super::model::*;
use super::DrawOptions;
use crate::display::{DisplayListBuilder, FillRule, Path, Rect};
use crate::text::FontLibrary;

/// A data label to draw once every series is drawn: text, style, anchor point and placement.
pub(crate) struct LabelJob {
    text: String,
    style: TextStyle,
    x: f32,
    y: f32,
    place: Place,
}

impl LabelJob {
    /// A label at `(x, y)`, above it or below it.
    pub(crate) fn at(text: String, style: TextStyle, (x, y): (f32, f32), above: bool) -> LabelJob {
        LabelJob {
            text,
            style,
            x,
            y,
            place: if above { Place::Above } else { Place::Below },
        }
    }

    /// The data labels of point `i` (value `v`) of a series at `(x, y)`, placed by the
    /// labels' `c:dLblPos` (`t`, `b`, `l`, `ctr`; right of the point otherwise, or
    /// centred on it when `centred`); `None` when the series shows no labels.
    pub(crate) fn point(
        s: &Series,
        i: usize,
        v: f64,
        (x, y): (f32, f32),
        fmt: &crate::numfmt::FormatOptions,
        centred: bool,
    ) -> Option<LabelJob> {
        let l = s.labels.as_ref().filter(|l| l.any())?;
        let place = match l.position.as_deref() {
            Some("t") => Place::Above,
            Some("b") => Place::Below,
            Some("l") => Place::Left,
            Some("ctr") => Place::Center,
            Some("r") => Place::Right,
            _ if centred => Place::Center,
            _ => Place::Right,
        };
        Some(LabelJob {
            text: label_text(fmt, s, l, i, v),
            style: l.style.clone(),
            x,
            y,
            place,
        })
    }
}

/// Where a label sits relative to its anchor.
#[derive(Clone, Copy)]
enum Place {
    Center,
    Above,
    Below,
    Left,
    Right,
}

fn label_text(
    fmt: &crate::numfmt::FormatOptions,
    s: &Series,
    l: &DataLabels,
    i: usize,
    v: f64,
) -> String {
    let mut parts = Vec::new();
    if l.series && !s.name.is_empty() {
        parts.push(s.name.clone());
    }
    if l.category {
        if let Some(c) = s.categories.get(i) {
            parts.push(c.clone());
        }
    }
    if l.value {
        let code = l.format.as_deref().unwrap_or(&s.format);
        parts.push(format_number(v, code, fmt));
    }
    parts.join(&l.separator)
}

/// The value of point `i` as drawn (blanks as zero when asked).
fn value(s: &Series, i: usize, blanks: Blanks) -> Option<f64> {
    match s.values.get(i).copied().flatten() {
        Some(v) => Some(v),
        None if blanks == Blanks::Zero => Some(0.0),
        None => None,
    }
}

/// Draws one plot group's series; data labels are queued in `jobs`.
pub(crate) fn group(
    b: &mut DisplayListBuilder,
    geo: &Geo,
    va: &ValAxis<'_>,
    g: &PlotGroup,
    base: f64,
    blanks: Blanks,
    jobs: &mut Vec<LabelJob>,
) {
    match g.kind {
        Kind::Bar { gap, overlap, .. } => bars(b, geo, va, g, base, gap, overlap, jobs),
        Kind::Line => lines(b, geo, va, g, blanks, jobs),
        Kind::Area => areas(b, geo, va, g, base, jobs),
        Kind::Stock { .. } => super::stock::draw(b, geo, va, g, blanks, jobs),
        _ => {}
    }
}

/// Trendlines and error bars of the series of a column, bar, line or area group with
/// standard grouping (Excel offers neither on stacked groups), drawn over the series.
pub(crate) fn extras(
    b: &mut DisplayListBuilder,
    geo: &Geo,
    va: &ValAxis<'_>,
    g: &PlotGroup,
    jobs: &mut Vec<LabelJob>,
) {
    if g.grouping != Grouping::Standard
        || !matches!(g.kind, Kind::Bar { .. } | Kind::Line | Kind::Area)
    {
        return;
    }
    for (j, s) in g.series.iter().enumerate() {
        if s.trendlines.is_empty() && s.error_bars.is_empty() {
            continue;
        }
        let shift = match g.kind {
            Kind::Bar { gap, overlap, .. } => {
                bar_centre_shift(geo, g.series.len(), gap, overlap, j)
            }
            _ => 0.0,
        };
        let map =
            |x: f64, v: f64| geo.point(geo.cat_pos((x - 1.0) as f32) + shift, geo.val_pos(va, v));
        let pts: Vec<(usize, f64, f64)> = s
            .values
            .iter()
            .take(geo.n)
            .enumerate()
            .filter_map(|(i, v)| v.map(|v| (i, i as f64 + 1.0, v)))
            .collect();
        let xy: Vec<(f64, f64)> = pts.iter().map(|p| (p.1, p.2)).collect();
        super::trend::trendlines(b, s, &xy, &map, jobs);
        super::trend::error_bars(b, s, &pts, &map);
    }
}

/// Where the centre of bar `j` of a cluster of `k` sits from its category's position.
fn bar_centre_shift(geo: &Geo, k: usize, gap: f32, overlap: f32, j: usize) -> f32 {
    let k = k.max(1) as f32;
    let o = overlap / 100.0;
    let bar_w = geo.slot() / (k - (k - 1.0) * o + gap / 100.0);
    let cluster = bar_w * (k - (k - 1.0) * o);
    let off = j as f32 * bar_w * (1.0 - o);
    if geo.horizontal != geo.cat_rev {
        cluster / 2.0 - off - bar_w / 2.0
    } else {
        -cluster / 2.0 + off + bar_w / 2.0
    }
}

/// Per-category stack totals for stacked and percent groups: (scale factor per category).
fn percent_factors(g: &PlotGroup, n: usize) -> Vec<f64> {
    (0..n)
        .map(|i| {
            let t: f64 = g
                .series
                .iter()
                .map(|s| s.values.get(i).copied().flatten().unwrap_or(0.0).abs())
                .sum();
            if g.grouping == Grouping::PercentStacked && t > 0.0 {
                1.0 / t
            } else {
                1.0
            }
        })
        .collect()
}

#[allow(clippy::too_many_arguments)]
fn bars(
    b: &mut DisplayListBuilder,
    geo: &Geo,
    va: &ValAxis<'_>,
    g: &PlotGroup,
    base: f64,
    gap: f32,
    overlap: f32,
    jobs: &mut Vec<LabelJob>,
) {
    let stacked = g.grouping != Grouping::Standard;
    let k = if stacked { 1 } else { g.series.len().max(1) } as f32;
    let o = if stacked { 1.0 } else { overlap / 100.0 };
    let slot = geo.slot();
    let bar_w = slot / (k - (k - 1.0) * o + gap / 100.0);
    let cluster = bar_w * (k - (k - 1.0) * o);
    let factors = percent_factors(g, geo.n);
    let mut pos = vec![0.0f64; geo.n];
    let mut neg = vec![0.0f64; geo.n];
    for (j, s) in g.series.iter().enumerate() {
        let off = if stacked {
            0.0
        } else {
            j as f32 * bar_w * (1.0 - o)
        };
        for i in 0..geo.n.min(s.values.len()) {
            let Some(raw) = s.values[i] else { continue };
            let v = raw * factors[i];
            let (from, to) = if stacked {
                let acc = if v >= 0.0 { &mut pos[i] } else { &mut neg[i] };
                let from = *acc;
                *acc += v;
                (from, *acc)
            } else {
                (base, v)
            };
            let c0 = geo.cat_pos(i as f32) - cluster / 2.0 + off;
            // Horizontal bars run bottom to top, so the cluster's first bar is the lowest.
            let c0 = if geo.horizontal != geo.cat_rev {
                geo.cat_pos(i as f32) + cluster / 2.0 - off - bar_w
            } else {
                c0
            };
            let (p0, p1) = (geo.val_pos(va, from), geo.val_pos(va, to));
            let r = if geo.horizontal {
                Rect::new(p0.min(p1), c0, (p1 - p0).abs(), bar_w)
            } else {
                Rect::new(c0, p0.min(p1), bar_w, (p1 - p0).abs())
            };
            b.fill_rect(r, s.point_fill(i));
            if let Some(l) = &s.line {
                b.stroke_rect(r, stroke(l), l.color);
            }
            if let Some(l) = s.labels.as_ref().filter(|l| l.any()) {
                let up = to >= from;
                let cc = if geo.horizontal {
                    r.y + r.h / 2.0
                } else {
                    r.x + r.w / 2.0
                };
                let default = if stacked { "ctr" } else { "outEnd" };
                let (vp, place) = match l.position.as_deref().unwrap_or(default) {
                    "ctr" => ((p0 + p1) / 2.0, Place::Center),
                    "inBase" => (p0, Place::Center),
                    "inEnd" => (p1, Place::Center),
                    _ => (
                        p1,
                        match (geo.horizontal, up) {
                            (false, true) => Place::Above,
                            (false, false) => Place::Below,
                            (true, true) => Place::Right,
                            (true, false) => Place::Left,
                        },
                    ),
                };
                // Inside-end and inside-base labels sit half a label inside the bar.
                let inset = match l.position.as_deref() {
                    Some("inEnd") => -1.0,
                    Some("inBase") => 1.0,
                    _ => 0.0,
                } * if up { 1.0 } else { -1.0 }
                    * l.style.size
                    * 0.8;
                let vp = if geo.horizontal {
                    vp + inset
                } else {
                    vp - inset
                };
                let (x, y) = geo.point(cc, vp);
                jobs.push(LabelJob {
                    text: label_text(&geo.fmt, s, l, i, raw),
                    style: l.style.clone(),
                    x,
                    y,
                    place,
                });
            }
        }
    }
}

/// A path through points; a smooth one uses Catmull-Rom curves.
pub(crate) fn polyline(pts: &[(f32, f32)], smooth: bool) -> Path {
    let mut p = Path::new().move_to(pts[0].0, pts[0].1);
    for k in 1..pts.len() {
        let (x, y) = pts[k];
        if smooth && pts.len() > 2 {
            let p0 = if k >= 2 { pts[k - 2] } else { pts[k - 1] };
            let p1 = pts[k - 1];
            let p3 = pts.get(k + 1).copied().unwrap_or((x, y));
            let c1 = (p1.0 + (x - p0.0) / 6.0, p1.1 + (y - p0.1) / 6.0);
            let c2 = (x - (p3.0 - p1.0) / 6.0, y - (p3.1 - p1.1) / 6.0);
            p = p.cubic_to(c1.0, c1.1, c2.0, c2.1, x, y);
        } else {
            p = p.line_to(x, y);
        }
    }
    p
}

pub(crate) fn lines(
    b: &mut DisplayListBuilder,
    geo: &Geo,
    va: &ValAxis<'_>,
    g: &PlotGroup,
    blanks: Blanks,
    jobs: &mut Vec<LabelJob>,
) {
    let stacked = g.grouping != Grouping::Standard;
    let factors = percent_factors(g, geo.n);
    let mut cum = vec![0.0f64; geo.n];
    for s in &g.series {
        let mut runs: Vec<Vec<(f32, f32)>> = vec![Vec::new()];
        let mut pts = Vec::new();
        for i in 0..geo.n.min(s.values.len()) {
            let v = if stacked {
                s.values[i].map(|v| {
                    cum[i] += v * factors[i];
                    cum[i]
                })
            } else {
                value(s, i, blanks)
            };
            let Some(v) = v else {
                if blanks == Blanks::Gap {
                    runs.push(Vec::new());
                }
                continue;
            };
            let p = geo.point(geo.cat_pos(i as f32), geo.val_pos(va, v));
            runs.last_mut().expect("a run").push(p);
            pts.push((i, p, s.values[i].unwrap_or(0.0)));
        }
        if let Some(l) = &s.line {
            for run in runs.iter().filter(|r| r.len() > 1) {
                let mut st = stroke(l);
                st.join = crate::display::LineJoin::Round;
                st.cap = crate::display::LineCap::Round;
                b.stroke_path(polyline(run, s.smooth), st, l.color);
            }
        }
        for (i, (x, y), raw) in pts {
            if let Some(m) = &s.marker {
                draw_marker(b, m, x, y);
            }
            if let Some(l) = s.labels.as_ref().filter(|l| l.any()) {
                let place = match l.position.as_deref() {
                    Some("t") => Place::Above,
                    Some("b") => Place::Below,
                    Some("l") => Place::Left,
                    Some("ctr") => Place::Center,
                    _ => Place::Right,
                };
                jobs.push(LabelJob {
                    text: label_text(&geo.fmt, s, l, i, raw),
                    style: l.style.clone(),
                    x,
                    y,
                    place,
                });
            }
        }
    }
}

fn areas(
    b: &mut DisplayListBuilder,
    geo: &Geo,
    va: &ValAxis<'_>,
    g: &PlotGroup,
    base: f64,
    jobs: &mut Vec<LabelJob>,
) {
    let stacked = g.grouping != Grouping::Standard;
    let factors = percent_factors(g, geo.n);
    let mut lower: Vec<f64> = vec![if stacked { 0.0 } else { base }; geo.n];
    for s in &g.series {
        let n = geo.n.min(s.values.len());
        if n == 0 {
            continue;
        }
        let upper: Vec<f64> = (0..n)
            .map(|i| {
                let v = s.values[i].unwrap_or(0.0) * factors[i];
                if stacked {
                    lower[i] + v
                } else {
                    v
                }
            })
            .collect();
        let at = |i: usize, v: f64| geo.point(geo.cat_pos(i as f32), geo.val_pos(va, v));
        let mut path = Path::new();
        for (i, v) in upper.iter().enumerate() {
            let (x, y) = at(i, *v);
            path = if i == 0 {
                path.move_to(x, y)
            } else {
                path.line_to(x, y)
            };
        }
        for i in (0..n).rev() {
            let (x, y) = at(i, lower[i]);
            path = path.line_to(x, y);
        }
        let path = path.close();
        b.fill_path(path.clone(), FillRule::NonZero, s.fill);
        if let Some(l) = &s.line {
            b.stroke_path(path, stroke(l), l.color);
        }
        if let Some(l) = s.labels.as_ref().filter(|l| l.any()) {
            for i in 0..n {
                let Some(raw) = s.values[i] else { continue };
                let (x, y) = at(i, (upper[i] + lower[i]) / 2.0);
                jobs.push(LabelJob {
                    text: label_text(&geo.fmt, s, l, i, raw),
                    style: l.style.clone(),
                    x,
                    y,
                    place: Place::Center,
                });
            }
        }
        if stacked {
            lower[..n].copy_from_slice(&upper);
        }
    }
}

/// Draws queued data labels.
pub(crate) fn data_labels(
    b: &mut DisplayListBuilder,
    fonts: &FontLibrary,
    jobs: &[LabelJob],
    _opts: &DrawOptions,
) {
    for j in jobs {
        let Some(l) = label(fonts, &j.text, &j.style, None) else {
            continue;
        };
        let g = 2.0;
        let (x, y) = match j.place {
            Place::Center => (j.x - l.w / 2.0, j.y - l.h / 2.0),
            Place::Above => (j.x - l.w / 2.0, j.y - l.h - g),
            Place::Below => (j.x - l.w / 2.0, j.y + g),
            Place::Left => (j.x - l.w - g - 2.0, j.y - l.h / 2.0),
            Place::Right => (j.x + g + 2.0, j.y - l.h / 2.0),
        };
        l.draw(b, x, y);
    }
}
