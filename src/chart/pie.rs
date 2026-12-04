//! Pie and doughnut charts.

use super::data::format_number;
use super::frame::stroke;
use super::label::label;
use super::model::*;
use super::DrawOptions;
use crate::display::{DisplayListBuilder, FillRule, Path, Rect};
use crate::text::FontLibrary;

/// The page point at `deg` degrees clockwise from 12 o'clock, `r` from `(cx, cy)`.
fn polar(cx: f32, cy: f32, r: f32, deg: f32) -> (f32, f32) {
    let t = deg.to_radians();
    (cx + r * t.sin(), cy - r * t.cos())
}

/// Appends an arc from `a0` to `a1` degrees (clockwise when `a1 > a0`) as cubic curves; the
/// path must already be at the arc's start.
fn arc(mut p: Path, cx: f32, cy: f32, r: f32, a0: f32, a1: f32) -> Path {
    let segs = ((a1 - a0).abs() / 90.0).ceil().max(1.0) as usize;
    let step = (a1 - a0) / segs as f32;
    for k in 0..segs {
        let s = a0 + step * k as f32;
        let e = s + step;
        let kappa = 4.0 / 3.0 * (step.to_radians() / 4.0).tan();
        let (x0, y0) = polar(cx, cy, r, s);
        let (x3, y3) = polar(cx, cy, r, e);
        // Tangent directions (clockwise from 12 o'clock): d/dθ (sin θ, -cos θ) = (cos θ, sin θ).
        let (ts, te) = (s.to_radians(), e.to_radians());
        let c1 = (x0 + kappa * r * ts.cos(), y0 + kappa * r * ts.sin());
        let c2 = (x3 - kappa * r * te.cos(), y3 - kappa * r * te.sin());
        p = p.cubic_to(c1.0, c1.1, c2.0, c2.1, x3, y3);
    }
    p
}

/// A slice (or ring segment when `r_in > 0`) from `a0` to `a1` degrees.
pub(crate) fn slice(cx: f32, cy: f32, r_in: f32, r_out: f32, a0: f32, a1: f32) -> Path {
    let (sx, sy) = polar(cx, cy, r_out, a0);
    let p = arc(Path::new().move_to(sx, sy), cx, cy, r_out, a0, a1);
    if r_in > 0.0 {
        let (ex, ey) = polar(cx, cy, r_in, a1);
        arc(p.line_to(ex, ey), cx, cy, r_in, a1, a0).close()
    } else {
        p.line_to(cx, cy).close()
    }
}

/// Draws the first pie group: a pie (first series), or a doughnut with one ring per series,
/// the first innermost.
pub(crate) fn draw(
    b: &mut DisplayListBuilder,
    fonts: &FontLibrary,
    chart: &Chart,
    r: Rect,
    opts: &DrawOptions,
) {
    let Some(g) = chart.groups.first() else {
        return;
    };
    let Kind::Pie { first_angle, hole } = g.kind else {
        return;
    };
    let outside = g.series.iter().any(|s| {
        s.labels
            .as_ref()
            .is_some_and(|l| l.any() && l.position.as_deref() == Some("outEnd"))
    });
    let radius = r.w.min(r.h) / 2.0 * if outside { 0.75 } else { 0.95 };
    let (cx, cy) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
    let rings: Vec<&Series> = match hole {
        Some(_) => g.series.iter().collect(),
        None => g.series.iter().take(1).collect(),
    };
    let hole_r = hole.map_or(0.0, |h| radius * h / 100.0);
    let ring_w = (radius - hole_r) / rings.len().max(1) as f32;
    let mut jobs = Vec::new();
    for (k, s) in rings.iter().enumerate() {
        let r_in = hole_r + ring_w * k as f32;
        let r_out = r_in + ring_w;
        let total: f64 = s.values.iter().flatten().map(|v| v.abs()).sum();
        if total <= 0.0 {
            continue;
        }
        let mut a = first_angle;
        for (i, v) in s.values.iter().enumerate() {
            let Some(v) = v.map(f64::abs).filter(|v| *v > 0.0) else {
                continue;
            };
            let sweep = (v / total * 360.0) as f32;
            let path = slice(cx, cy, r_in, r_out, a, a + sweep);
            b.fill_path(path.clone(), FillRule::NonZero, s.point_fill(i));
            if let Some(l) = &s.line {
                b.stroke_path(path, stroke(l), l.color);
            }
            if let Some(l) = s.labels.as_ref().filter(|l| l.any()) {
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
                    parts.push(format_number(s.values[i].unwrap_or(v), code, &opts.format));
                }
                if l.percent {
                    parts.push(format_number(v / total, "0%", &opts.format));
                }
                let mid = a + sweep / 2.0;
                let out = l.position.as_deref() == Some("outEnd");
                let rr = if out {
                    r_out * 1.12
                } else if r_in > 0.0 {
                    (r_in + r_out) / 2.0
                } else {
                    r_out * 0.62
                };
                let (x, y) = polar(cx, cy, rr, mid);
                jobs.push((parts.join(&l.separator), l.style.clone(), x, y, out, mid));
            }
            a += sweep;
        }
    }
    for (text, style, x, y, out, mid) in jobs {
        let Some(l) = label(fonts, &text, &style, None) else {
            continue;
        };
        // Outside labels grow away from the pie.
        let (dx, dy) = if out {
            let s = mid.to_radians().sin();
            let c = -mid.to_radians().cos();
            ((s - 1.0) * l.w / 2.0, (c - 1.0) * l.h / 2.0)
        } else {
            (-l.w / 2.0, -l.h / 2.0)
        };
        l.draw(b, x + dx, y + dy);
    }
}
