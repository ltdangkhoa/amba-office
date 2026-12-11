//! Surface charts as a top-down contour map: the series are rows of a grid over the
//! categories, each grid cell is split into two triangles, and each triangle is cut into the
//! value bands it crosses (filled) or crossed by contour lines (wireframe). A 3D surface is
//! drawn the same way, as seen from above.

use super::axes::{shows_labels, tick_format, GAP};
use super::data::format_number;
use super::frame::stroke;
use super::label::label;
use super::model::*;
use super::scale::{nice_scale, Scale};
use super::ticks;
use super::DrawOptions;
use crate::color::Rgba;
use crate::display::{DisplayListBuilder, FillRule, Path, Rect, Stroke};
use crate::text::FontLibrary;

/// At most this many bands are drawn.
const MAX_BANDS: usize = 100;

/// A grid node: page position and value.
type Node = (f32, f32, f64);

/// The surface group, its value axis and the scale its bands follow.
fn setup(chart: &Chart) -> Option<(&PlotGroup, Option<&Axis>, Scale, String)> {
    let g = chart.groups.first()?;
    let axis = g
        .axes
        .and_then(|(_, v)| chart.axes.iter().find(|a| a.id == v));
    let (lo, hi) = g
        .series
        .iter()
        .flat_map(|s| s.values.iter().flatten())
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(l, h), v| {
            (l.min(*v), h.max(*v))
        });
    if lo > hi {
        return None;
    }
    let scale = nice_scale(
        lo,
        hi,
        axis.and_then(|a| a.min),
        axis.and_then(|a| a.max),
        axis.and_then(|a| a.major_unit),
    );
    let linked = g
        .series
        .first()
        .map(|s| s.format.clone())
        .unwrap_or_default();
    let format = axis.map_or(linked.clone(), |a| tick_format(a, linked));
    Some((g, axis, scale, format))
}

/// The band edges, lowest first.
fn edges(scale: &Scale) -> Vec<f64> {
    let mut t = scale.ticks();
    t.truncate(MAX_BANDS + 1);
    if t.len() < 2 {
        t = vec![scale.min, scale.max.max(scale.min + 1.0)];
    }
    t
}

fn band_color(g: &PlotGroup, k: usize) -> Rgba {
    g.bands
        .get(k % g.bands.len().max(1))
        .copied()
        .unwrap_or(Rgba::BLACK)
}

/// Legend entries of a surface chart: each band's range ("0-10") and colour.
pub(crate) fn legend(chart: &Chart) -> Vec<(String, Rgba)> {
    let Some((g, _, scale, format)) = setup(chart) else {
        return Vec::new();
    };
    let e = edges(&scale);
    let f = |v: f64| format_number(v, &format, &Default::default());
    e.windows(2)
        .enumerate()
        .map(|(k, w)| (format!("{}-{}", f(w[0]), f(w[1])), band_color(g, k)))
        .collect()
}

/// Keeps the part of polygon `poly` where the value is at least (`above`) or at most `level`.
fn clip(poly: &[Node], level: f64, above: bool) -> Vec<Node> {
    let inside = |n: &Node| if above { n.2 >= level } else { n.2 <= level };
    let mut out = Vec::with_capacity(poly.len() + 2);
    for (i, a) in poly.iter().enumerate() {
        let b = &poly[(i + 1) % poly.len()];
        if inside(a) {
            out.push(*a);
        }
        if inside(a) != inside(b) {
            let t = ((level - a.2) / (b.2 - a.2)) as f32;
            out.push((a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t, level));
        }
    }
    out
}

/// The segment where triangle `tri` crosses `level`, if it does.
fn crossing(tri: &[Node; 3], level: f64) -> Option<((f32, f32), (f32, f32))> {
    let mut pts = Vec::with_capacity(2);
    for i in 0..3 {
        let (a, b) = (tri[i], tri[(i + 1) % 3]);
        if (a.2 < level) != (b.2 < level) {
            let t = ((level - a.2) / (b.2 - a.2)) as f32;
            pts.push((a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t));
        }
    }
    (pts.len() == 2).then(|| (pts[0], pts[1]))
}

/// Draws a surface chart into `plot_box`.
pub(crate) fn draw(
    b: &mut DisplayListBuilder,
    fonts: &FontLibrary,
    chart: &Chart,
    plot_box: Rect,
    inner_given: bool,
    _opts: &DrawOptions,
) {
    let Some((g, _, scale, _)) = setup(chart) else {
        return;
    };
    let cat = g
        .axes
        .and_then(|(c, _)| chart.axes.iter().find(|a| a.id == c));
    let mut rows: Vec<&Series> = g.series.iter().collect();
    if rows.len() == 1 {
        rows.push(rows[0]);
    }
    let n = rows.iter().map(|s| s.values.len()).max().unwrap_or(0);
    if n == 0 || n.saturating_mul(rows.len()) > 250_000 {
        return;
    }
    let cols = n.max(2);

    // Category labels under the plot, series names left of it.
    let text = cat.map_or(&chart.style.text, |a| &a.text);
    let show = cat.is_some_and(shows_labels);
    let cat_lbls: Vec<_> = (0..n)
        .map(|i| {
            let t = rows[0].categories.get(i).map_or("", String::as_str);
            show.then(|| label(fonts, t, text, None)).flatten()
        })
        .collect();
    let ser_lbls: Vec<_> = g
        .series
        .iter()
        .map(|s| show.then(|| label(fonts, &s.name, text, None)).flatten())
        .collect();
    let max = |it: &mut dyn Iterator<Item = f32>| it.fold(0.0f32, f32::max);
    let cat_h = max(&mut cat_lbls.iter().flatten().map(|l| l.h));
    let ser_w = max(&mut ser_lbls.iter().flatten().map(|l| l.w)).min(plot_box.w * 0.3);
    let half_w = max(&mut cat_lbls.iter().flatten().map(|l| l.w)) / 2.0;
    let inner = if inner_given {
        plot_box
    } else {
        let left = if ser_w > 0.0 { ser_w + GAP } else { 0.0 }.max(half_w.min(plot_box.w * 0.1));
        let bottom = if cat_h > 0.0 { cat_h + GAP } else { 0.0 };
        let right = half_w.min(plot_box.w * 0.1);
        let top = cat_h / 2.0;
        Rect::new(
            plot_box.x + left,
            plot_box.y + top,
            (plot_box.w - left - right).max(1.0),
            (plot_box.h - top - bottom).max(1.0),
        )
    };
    let x_at = |i: usize| inner.x + inner.w * i as f32 / (cols - 1) as f32;
    let y_at = |j: usize| inner.bottom() - inner.h * j as f32 / (rows.len() - 1) as f32;
    let node = |i: usize, j: usize| -> Option<Node> {
        let s = rows[j];
        let v = s
            .values
            .get(i.min(s.values.len().saturating_sub(1)))
            .copied()??;
        Some((x_at(i), y_at(j), scale.clamp(v)))
    };
    if let Some(f) = chart.style.plot_fill {
        b.fill_rect(inner, f);
    }

    let e = edges(&scale);
    let nb = e.len() - 1;
    let wireframe = matches!(g.kind, Kind::Surface { wireframe: true });
    let mut paths: Vec<Path> = vec![Path::new(); if wireframe { nb + 1 } else { nb }];
    for j in 0..rows.len() - 1 {
        for i in 0..cols - 1 {
            let corners = [
                node(i, j),
                node(i + 1, j),
                node(i + 1, j + 1),
                node(i, j + 1),
            ];
            let [Some(a), Some(c1), Some(c2), Some(d)] = corners else {
                continue;
            };
            for tri in [[a, c1, c2], [a, c2, d]] {
                if wireframe {
                    for (k, level) in e.iter().enumerate() {
                        if let Some((p, q)) = crossing(&tri, *level) {
                            let path = std::mem::take(&mut paths[k]);
                            paths[k] = path.move_to(p.0, p.1).line_to(q.0, q.1);
                        }
                    }
                    continue;
                }
                for k in 0..nb {
                    let mut poly = tri.to_vec();
                    if k > 0 {
                        poly = clip(&poly, e[k], true);
                    }
                    if k + 1 < nb {
                        poly = clip(&poly, e[k + 1], false);
                    }
                    if poly.len() < 3 {
                        continue;
                    }
                    let mut path = std::mem::take(&mut paths[k]).move_to(poly[0].0, poly[0].1);
                    for p in &poly[1..] {
                        path = path.line_to(p.0, p.1);
                    }
                    paths[k] = path.close();
                }
            }
        }
    }
    for (k, path) in paths.into_iter().enumerate() {
        let color = band_color(g, k);
        if wireframe {
            b.stroke_path(path, Stroke::new(1.0), color);
        } else {
            // A hairline in the band's own colour hides the seams between its triangles.
            b.fill_path(path.clone(), FillRule::NonZero, color);
            b.stroke_path(path, Stroke::new(0.5), color);
        }
    }

    // The category axis along the bottom with its tick marks, then the labels.
    if let Some(a) = cat.filter(|a| !a.deleted) {
        if let Some(l) = &a.line {
            let y = inner.bottom();
            let p = Path::new().move_to(inner.x, y).line_to(inner.right(), y);
            b.stroke_path(p, stroke(l), l.color);
        }
        let pts: Vec<(f32, f32)> = (0..cols).map(|i| (x_at(i), inner.bottom())).collect();
        ticks::draw(b, a, a.major_ticks, ticks::TICK, &pts, (0.0, 1.0));
    }
    for (i, l) in cat_lbls.iter().enumerate() {
        if let Some(l) = l {
            l.draw(b, x_at(i) - l.w / 2.0, inner.bottom() + GAP);
        }
    }
    for (j, l) in ser_lbls.iter().enumerate() {
        if let Some(l) = l.as_ref().filter(|_| g.series.len() > 1) {
            l.draw(b, inner.x - GAP - l.w.min(ser_w), y_at(j) - l.h / 2.0);
        }
    }
}
