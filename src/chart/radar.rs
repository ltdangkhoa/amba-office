//! Radar charts: one spoke per category from 12 o'clock clockwise, the value axis as
//! concentric polygons, series as lines (with markers) or filled polygons.

use super::axes::{shows_labels, tick_format, val_labels, ValAxis, GAP};
use super::frame::{draw_marker, stroke};
use super::label::label;
use super::model::*;
use super::plot::{self, LabelJob};
use super::scale::nice_scale;
use super::ticks;
use super::DrawOptions;
use crate::display::{DisplayListBuilder, FillRule, LineCap, LineJoin, Path, Rect};
use crate::text::FontLibrary;

/// The geometry of a radar: centre, outer radius, spoke count and direction.
pub(crate) struct Wheel {
    /// Centre.
    pub cx: f32,
    /// Centre.
    pub cy: f32,
    /// Radius of the scale's maximum.
    pub r: f32,
    /// Number of spokes.
    pub n: usize,
    /// Spokes run counter-clockwise (`c:orientation val="maxMin"` on the category axis).
    pub reversed: bool,
}

impl Wheel {
    /// The angle of spoke `i`, degrees clockwise from 12 o'clock.
    pub fn angle(&self, i: usize) -> f32 {
        let a = 360.0 * i as f32 / self.n.max(1) as f32;
        if self.reversed {
            -a
        } else {
            a
        }
    }

    /// The point on spoke `i` at `frac` of the radius (0 at the centre).
    pub fn point(&self, i: usize, frac: f32) -> (f32, f32) {
        polar(self.cx, self.cy, self.r * frac.max(0.0), self.angle(i))
    }

    /// The polygon through every spoke at `frac` of the radius.
    fn ring(&self, frac: f32) -> Path {
        let mut p = Path::new();
        for i in 0..self.n {
            let (x, y) = self.point(i, frac);
            p = if i == 0 {
                p.move_to(x, y)
            } else {
                p.line_to(x, y)
            };
        }
        p.close()
    }
}

/// The page point at `deg` degrees clockwise from 12 o'clock, `r` from `(cx, cy)`.
fn polar(cx: f32, cy: f32, r: f32, deg: f32) -> (f32, f32) {
    let t = deg.to_radians();
    (cx + r * t.sin(), cy - r * t.cos())
}

/// Draws a radar chart into `plot_box` (the whole box when its layout is the inner one).
pub(crate) fn draw(
    b: &mut DisplayListBuilder,
    fonts: &FontLibrary,
    chart: &Chart,
    plot_box: Rect,
    inner_given: bool,
    opts: &DrawOptions,
) {
    let Some(g) = chart.groups.first() else {
        return;
    };
    let Some((cid, vid)) = g.axes else { return };
    let cat = chart.axes.iter().find(|a| a.id == cid);
    let Some(va) = chart.axes.iter().find(|a| a.id == vid) else {
        return;
    };
    let n = g
        .series
        .iter()
        .map(|s| s.values.len().max(s.categories.len()))
        .max()
        .unwrap_or(0);
    if n == 0 {
        return;
    }
    let zero = chart.blanks == Blanks::Zero;
    let (lo, hi) = g
        .series
        .iter()
        .flat_map(|s| s.values.iter())
        .filter_map(|v| v.or(zero.then_some(0.0)))
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(l, h), v| {
            (l.min(v), h.max(v))
        });
    let linked = g
        .series
        .first()
        .map(|s| s.format.clone())
        .unwrap_or_default();

    // Category labels outside the wheel decide its radius.
    let cats: Vec<String> = g
        .series
        .iter()
        .map(|s| s.categories.clone())
        .find(|c| !c.is_empty())
        .unwrap_or_default();
    let cat_lbls: Vec<_> = match cat.filter(|c| shows_labels(c)) {
        Some(c) => (0..n)
            .map(|i| label(fonts, cats.get(i).map_or("", String::as_str), &c.text, None))
            .collect(),
        None => Vec::new(),
    };
    let lw = cat_lbls
        .iter()
        .flatten()
        .map(|l| l.w)
        .fold(0.0f32, f32::max);
    let lh = cat_lbls
        .iter()
        .flatten()
        .map(|l| l.h)
        .fold(0.0f32, f32::max);
    let half = plot_box.w.min(plot_box.h) / 2.0;
    let r = if inner_given {
        half
    } else {
        let room = (plot_box.w / 2.0 - lw - GAP).min(plot_box.h / 2.0 - lh - GAP);
        room.max(half * 0.4)
    };
    let wheel = Wheel {
        cx: plot_box.x + plot_box.w / 2.0,
        cy: plot_box.y + plot_box.h / 2.0,
        r,
        n,
        reversed: cat.is_some_and(|c| c.reversed),
    };

    // The value scale: an automatic unit grows (1, 2, 5 × 10ⁿ) until the labels along the
    // first spoke, which is only a radius long, stop overlapping.
    let mut scale = nice_scale(lo, hi, va.min, va.max, va.major_unit);
    if va.major_unit.is_none() {
        let label_h = label(fonts, "0", &va.text, None).map_or(0.0, |l| l.h) * 1.2;
        for _ in 0..8 {
            let steps = ((scale.max - scale.min) / scale.major).round() as f32;
            if steps <= 2.0 || wheel.r / steps >= label_h {
                break;
            }
            let p = 10f64.powf(scale.major.log10().floor());
            let m = scale.major / p;
            let next = p * if m < 1.5 {
                2.0
            } else if m < 3.5 {
                5.0
            } else {
                10.0
            };
            scale = nice_scale(lo, hi, va.min, va.max, Some(next));
        }
    }
    let vax = ValAxis {
        axis: va,
        scale,
        format: tick_format(va, linked),
        log: None,
    };
    let frac = |v: f64| {
        let t = vax.scale.frac(v) as f32;
        if va.reversed {
            1.0 - t
        } else {
            t
        }
    };

    // Plot fill, value gridlines (polygons) and spokes.
    if let Some(f) = chart.style.plot_fill {
        b.fill_path(wheel.ring(1.0), FillRule::NonZero, f);
    }
    if let Some(l) = &va.gridlines {
        for t in vax.scale.ticks() {
            let f = frac(t);
            if f > 0.0 {
                b.stroke_path(wheel.ring(f), stroke(l), l.color);
            }
        }
    }
    if let Some(l) = cat
        .filter(|c| !c.deleted)
        .and_then(|c| c.line.as_ref().or(c.gridlines.as_ref()))
    {
        let mut p = Path::new();
        for i in 0..n {
            let (x, y) = wheel.point(i, 1.0);
            p = p.move_to(wheel.cx, wheel.cy).line_to(x, y);
        }
        b.stroke_path(p, stroke(l), l.color);
    }
    if let Some(l) = va.line.as_ref().filter(|_| !va.deleted) {
        let (x, y) = wheel.point(0, 1.0);
        b.stroke_path(
            Path::new().move_to(wheel.cx, wheel.cy).line_to(x, y),
            stroke(l),
            l.color,
        );
        // Tick marks across the first spoke, "out" towards its labels (the left).
        let t = wheel.angle(0).to_radians();
        let out = (-t.cos(), -t.sin());
        ticks::value_axis(b, &vax, |v| wheel.point(0, frac(v)), out);
    }

    // Series.
    let filled = matches!(g.kind, Kind::Radar { filled: true });
    let mut jobs = Vec::new();
    for s in &g.series {
        let pts: Vec<Option<(f32, f32)>> = (0..n)
            .map(|i| {
                let v = s.values.get(i).copied().flatten();
                let v = v.or(zero.then_some(0.0))?;
                Some(wheel.point(i, frac(v)))
            })
            .collect();
        if filled {
            // Empty points sit at the centre so the polygon stays closed.
            let mut p = Path::new();
            for (i, q) in pts.iter().enumerate() {
                let (x, y) = q.unwrap_or((wheel.cx, wheel.cy));
                p = if i == 0 {
                    p.move_to(x, y)
                } else {
                    p.line_to(x, y)
                };
            }
            let p = p.close();
            b.fill_path(p.clone(), FillRule::NonZero, s.fill);
            if let Some(l) = &s.line {
                b.stroke_path(p, stroke(l), l.color);
            }
        } else if let Some(l) = &s.line {
            let mut st = stroke(l);
            st.join = LineJoin::Round;
            st.cap = LineCap::Round;
            b.stroke_path(outline(&pts, chart.blanks == Blanks::Span), st, l.color);
        }
        for (i, q) in pts.iter().enumerate() {
            let Some((x, y)) = *q else { continue };
            if let Some(m) = &s.marker {
                draw_marker(b, m, x, y);
            }
            let v = s.values.get(i).copied().flatten().unwrap_or(0.0);
            jobs.extend(LabelJob::point(s, i, v, (x, y), &opts.format, false));
        }
    }
    plot::data_labels(b, fonts, &jobs, opts);

    // Value labels along the first spoke, left of it; category labels outside.
    for (t, l) in val_labels(fonts, &vax, opts) {
        let (x, y) = wheel.point(0, frac(t));
        l.draw(b, x - GAP - l.w, y - l.h / 2.0);
    }
    for (i, l) in cat_lbls.iter().enumerate() {
        let Some(l) = l else { continue };
        let a = wheel.angle(i).to_radians();
        let (x, y) = polar(wheel.cx, wheel.cy, wheel.r + GAP, wheel.angle(i));
        // Labels grow away from the wheel: centred above the top spoke, left of the left
        // ones, and so on.
        let (s, c) = (a.sin(), -a.cos());
        l.draw(b, x + (s - 1.0) * l.w / 2.0, y + (c - 1.0) * l.h / 2.0);
    }
}

/// The closed outline through the points of a line series; an empty point breaks it, or is
/// skipped when gaps are spanned.
fn outline(pts: &[Option<(f32, f32)>], span: bool) -> Path {
    let present: Vec<(f32, f32)> = pts.iter().flatten().copied().collect();
    if present.is_empty() {
        return Path::new();
    }
    if span || present.len() == pts.len() {
        let mut p = Path::new().move_to(present[0].0, present[0].1);
        for (x, y) in &present[1..] {
            p = p.line_to(*x, *y);
        }
        return p.close();
    }
    // Segments between neighbours that both have a value, the last back to the first.
    let n = pts.len();
    let mut p = Path::new();
    for i in 0..n {
        if let (Some(a), Some(b)) = (pts[i], pts[(i + 1) % n]) {
            p = p.move_to(a.0, a.1).line_to(b.0, b.1);
        }
    }
    p
}
