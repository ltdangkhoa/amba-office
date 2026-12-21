//! Charts with axes: scales, the inner plot rectangle, gridlines, axis lines and tick labels.
//! The series themselves are drawn by [`super::plot`].

use super::data::format_number;
use super::frame::stroke;
use super::label::{label, Label};
use super::model::*;
use super::plot;
use super::scale::{clean, log_scale, nice_scale, Scale};
use super::ticks;
use super::DrawOptions;
use crate::display::{DisplayListBuilder, Path, Rect};
use crate::text::FontLibrary;

/// Gap between tick labels and the plot, points.
pub(crate) const GAP: f32 = 4.0;

/// A value axis with its scale.
pub(crate) struct ValAxis<'c> {
    pub axis: &'c Axis,
    /// The scale; in exponents of `log` on a logarithmic axis.
    pub scale: Scale,
    pub format: String,
    /// Base of a logarithmic axis.
    pub log: Option<f64>,
}

impl ValAxis<'_> {
    /// The axis over values `lo`..`hi` (`pos_lo`: the smallest positive one, for a
    /// logarithmic axis) with the axis' fixed ends and unit.
    pub fn over(axis: &Axis, lo: f64, hi: f64, pos_lo: f64, format: String) -> ValAxis<'_> {
        match axis.log_base {
            Some(base) => ValAxis {
                axis,
                scale: log_scale(pos_lo, hi, base, axis.min, axis.max, axis.major_unit),
                format,
                log: Some(base),
            },
            None => ValAxis {
                axis,
                scale: nice_scale(lo, hi, axis.min, axis.max, axis.major_unit),
                format,
                log: None,
            },
        }
    }

    /// Where `v` falls between the axis' ends (0 to 1); a value at or below zero on a
    /// logarithmic axis sits at its low end.
    pub fn frac(&self, v: f64) -> f64 {
        match self.log {
            Some(b) if v > 0.0 => self.scale.frac(v.ln() / b.ln()),
            Some(_) => 0.0,
            None => self.scale.frac(v),
        }
    }

    /// The values of the major ticks.
    pub fn ticks(&self) -> Vec<f64> {
        match self.log {
            Some(b) => self
                .scale
                .ticks()
                .into_iter()
                .map(|e| clean(b.powf(e)))
                .collect(),
            None => self.scale.ticks(),
        }
    }

    /// The values of the minor ticks: five per major interval, or on a logarithmic axis the
    /// multiples of each power (2·10ⁿ … 9·10ⁿ on base 10).
    pub fn minor_ticks(&self) -> Vec<f64> {
        let lo = self.low();
        let hi = self.high();
        match self.log {
            Some(b) => {
                let k = (b.round() as usize).clamp(2, 10);
                self.ticks()
                    .iter()
                    .take(1000)
                    .flat_map(|p| (2..k).map(move |m| p * m as f64))
                    .filter(|v| *v > lo && *v < hi)
                    .collect()
            }
            None => {
                let minor = self.scale.major / 5.0;
                self.scale
                    .ticks()
                    .iter()
                    .take(1000)
                    .flat_map(|t| (1..5).map(move |k| t + minor * k as f64))
                    .filter(|v| *v < self.scale.max - minor * 1e-6)
                    .collect()
            }
        }
    }

    /// The lowest value shown.
    pub fn low(&self) -> f64 {
        self.log.map_or(self.scale.min, |b| b.powf(self.scale.min))
    }

    /// The highest value shown.
    pub fn high(&self) -> f64 {
        self.log.map_or(self.scale.max, |b| b.powf(self.scale.max))
    }

    /// `v` clamped into the axis.
    pub fn clamp(&self, v: f64) -> f64 {
        v.clamp(self.low().min(self.high()), self.high().max(self.low()))
    }

    /// The value where the crossing axis meets this one (`c:crosses`): zero, or the low end
    /// of a logarithmic axis.
    pub fn cross(&self, crosses: Crosses) -> f64 {
        match crosses {
            Crosses::AutoZero if self.log.is_some() => self.low(),
            Crosses::AutoZero => self.clamp(0.0),
            Crosses::Min => self.low(),
            Crosses::Max => self.high(),
            Crosses::At(v) => self.clamp(v),
        }
    }
}

/// Plot geometry shared by every series.
pub(crate) struct Geo {
    /// The inner plot rectangle (inside the tick labels).
    pub inner: Rect,
    /// Categories run vertically (horizontal bars).
    pub horizontal: bool,
    /// Number of categories.
    pub n: usize,
    /// Categories sit between tick marks (else on them).
    pub between: bool,
    /// Category order reversed.
    pub cat_rev: bool,
    /// Number formatting settings.
    pub fmt: crate::numfmt::FormatOptions,
}

impl Geo {
    /// Length of the category dimension.
    fn cat_len(&self) -> f32 {
        if self.horizontal {
            self.inner.h
        } else {
            self.inner.w
        }
    }

    /// Width of one category slot.
    pub fn slot(&self) -> f32 {
        self.cat_len() / self.n.max(1) as f32
    }

    /// Position of category `i` (its slot's centre, or its tick) along the category dimension.
    pub fn cat_pos(&self, i: f32) -> f32 {
        let len = self.cat_len();
        let mut t = if self.between || self.n < 2 {
            (i + 0.5) / self.n.max(1) as f32
        } else {
            i / (self.n - 1) as f32
        };
        // Columns run left to right; horizontal bars bottom to top.
        if self.cat_rev != self.horizontal {
            t = 1.0 - t;
        }
        if self.horizontal {
            self.inner.y + t * len
        } else {
            self.inner.x + t * len
        }
    }

    /// Position of value `v` of `va` along the value dimension.
    pub fn val_pos(&self, va: &ValAxis<'_>, v: f64) -> f32 {
        let mut t = va.frac(v) as f32;
        if va.axis.reversed {
            t = 1.0 - t;
        }
        if self.horizontal {
            self.inner.x + t * self.inner.w
        } else {
            self.inner.bottom() - t * self.inner.h
        }
    }

    /// The page point of category position `c` and value position `v`.
    pub fn point(&self, c: f32, v: f32) -> (f32, f32) {
        if self.horizontal {
            (v, c)
        } else {
            (c, v)
        }
    }

    /// The value where bars and areas start: where the category axis crosses `va`.
    pub fn base(&self, va: &ValAxis<'_>, crosses: Crosses) -> f64 {
        va.cross(crosses)
    }
}

/// The data range of a group (stacked and percent groups by their stacks).
fn extent(g: &PlotGroup, blanks_zero: bool) -> (f64, f64) {
    let n = g.series.iter().map(|s| s.values.len()).max().unwrap_or(0);
    let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
    let mut see = |v: f64| {
        lo = lo.min(v);
        hi = hi.max(v);
    };
    match g.grouping {
        Grouping::Standard => {
            for s in &g.series {
                for v in s.values.iter().flatten() {
                    see(*v);
                }
                if blanks_zero && s.values.iter().any(Option::is_none) {
                    see(0.0);
                }
            }
        }
        _ => {
            let bar = matches!(g.kind, Kind::Bar { .. });
            for i in 0..n {
                let vals: Vec<f64> = g
                    .series
                    .iter()
                    .map(|s| s.values.get(i).copied().flatten().unwrap_or(0.0))
                    .collect();
                let total: f64 = vals.iter().map(|v| v.abs()).sum();
                let k = if g.grouping == Grouping::PercentStacked && total > 0.0 {
                    1.0 / total
                } else {
                    1.0
                };
                let (mut pos, mut neg, mut cum) = (0.0, 0.0, 0.0);
                for v in vals {
                    let v = v * k;
                    if bar {
                        if v >= 0.0 {
                            pos += v;
                            see(pos);
                        } else {
                            neg += v;
                            see(neg);
                        }
                    } else {
                        cum += v;
                        see(cum);
                    }
                }
                see(0.0);
            }
        }
    }
    (lo, hi)
}

fn value_axes<'c>(chart: &'c Chart) -> Vec<ValAxis<'c>> {
    let mut out: Vec<ValAxis<'c>> = Vec::new();
    for g in &chart.groups {
        let Some((_, vid)) = g.axes else { continue };
        if out.iter().any(|v| v.axis.id == vid) {
            continue;
        }
        let Some(axis) = chart.axes.iter().find(|a| a.id == vid) else {
            continue;
        };
        let groups: Vec<&PlotGroup> = chart
            .groups
            .iter()
            .filter(|g| g.axes.map(|a| a.1) == Some(vid))
            .collect();
        let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
        for g in &groups {
            let (l, h) = extent(g, chart.blanks == Blanks::Zero);
            lo = lo.min(l);
            hi = hi.max(h);
        }
        let percent = groups
            .iter()
            .all(|g| g.grouping == Grouping::PercentStacked);
        let (fmin, fmax) = if percent {
            (
                axis.min.or((lo < 0.0).then_some(-1.0)),
                axis.max.or((hi > 0.0).then_some(1.0)),
            )
        } else {
            (axis.min, axis.max)
        };
        let (scale, log) = match axis.log_base {
            Some(base) if !percent => {
                let pos_lo = groups
                    .iter()
                    .flat_map(|g| g.series.iter())
                    .flat_map(|s| s.values.iter().flatten())
                    .copied()
                    .filter(|v| *v > 0.0)
                    .fold(f64::INFINITY, f64::min);
                let scale = log_scale(pos_lo, hi, base, axis.min, axis.max, axis.major_unit);
                (scale, Some(base))
            }
            _ => (nice_scale(lo, hi, fmin, fmax, axis.major_unit), None),
        };
        let linked = groups
            .iter()
            .flat_map(|g| g.series.first())
            .map(|s| s.format.clone())
            .find(|f| !f.is_empty())
            .unwrap_or_default();
        let format = if percent && !matches!(axis.format, Some((_, false))) {
            "0%".into()
        } else {
            tick_format(axis, linked)
        };
        out.push(ValAxis {
            axis,
            scale,
            format,
            log,
        });
    }
    out
}

/// The number format of an axis' tick labels: its own code, unless linked to the source
/// (`linked`, the format of the data it measures).
pub(crate) fn tick_format(axis: &Axis, linked: String) -> String {
    match &axis.format {
        Some((code, false)) => code.clone(),
        Some((code, true)) if linked.is_empty() => code.clone(),
        _ => linked,
    }
}

pub(crate) fn shows_labels(a: &Axis) -> bool {
    !a.deleted && a.labels != TickLabels::None
}

/// Tick labels of a value axis.
pub(crate) fn val_labels(
    fonts: &FontLibrary,
    va: &ValAxis<'_>,
    opts: &DrawOptions,
) -> Vec<(f64, Label)> {
    if !shows_labels(va.axis) {
        return Vec::new();
    }
    va.ticks()
        .into_iter()
        .filter_map(|t| {
            let text = format_number(t, &va.format, &opts.format);
            label(fonts, &text, &va.axis.text, None).map(|l| (t, l))
        })
        .collect()
}

/// Whether a value axis' labels go on the far side (right, or top for horizontal bars).
pub(crate) fn far_side(a: &Axis) -> bool {
    match a.labels {
        TickLabels::High => true,
        TickLabels::Low => false,
        _ => matches!(a.side, Side::Right | Side::Top),
    }
}

/// Draws a chart with axes into `plot_box`.
pub(crate) fn draw(
    b: &mut DisplayListBuilder,
    fonts: &FontLibrary,
    chart: &Chart,
    plot_box: Rect,
    inner_given: bool,
    opts: &DrawOptions,
) {
    let vals = value_axes(chart);
    let Some(primary) = vals.first() else { return };
    let horizontal = chart.groups.iter().any(|g| {
        matches!(
            g.kind,
            Kind::Bar {
                horizontal: true,
                ..
            }
        )
    });
    let cat_id = chart.groups.iter().find_map(|g| g.axes.map(|a| a.0));
    let Some(cat) = chart.axes.iter().find(|a| Some(a.id) == cat_id) else {
        return;
    };
    let n = chart
        .groups
        .iter()
        .flat_map(|g| {
            g.series
                .iter()
                .map(|s| s.values.len().max(s.categories.len()))
        })
        .max()
        .unwrap_or(0)
        .max(1);
    let cats: Vec<String> = chart
        .groups
        .iter()
        .flat_map(|g| g.series.iter())
        .map(|s| s.categories.clone())
        .find(|c| !c.is_empty())
        .unwrap_or_default();
    let has_bars = chart
        .groups
        .iter()
        .any(|g| matches!(g.kind, Kind::Bar { .. }));
    let between = has_bars || primary.axis.between.unwrap_or(true);

    // Measure tick labels and titles.
    let val_lbls: Vec<Vec<(f64, Label)>> =
        vals.iter().map(|v| val_labels(fonts, v, opts)).collect();
    let cat_lbls: Vec<Option<Label>> = if shows_labels(cat) {
        (0..n)
            .map(|i| {
                label(
                    fonts,
                    cats.get(i).map_or("", String::as_str),
                    &cat.text,
                    None,
                )
            })
            .collect()
    } else {
        Vec::new()
    };
    let cat_w = cat_lbls
        .iter()
        .flatten()
        .map(|l| l.w)
        .fold(0.0f32, f32::max);
    let cat_h = cat_lbls
        .iter()
        .flatten()
        .map(|l| l.h)
        .fold(0.0f32, f32::max);
    let title_of = |a: &Axis| {
        a.title
            .as_ref()
            .and_then(|t| label(fonts, &t.text, &t.style, None))
    };
    let cat_title = title_of(cat);
    let val_titles: Vec<Option<Label>> = vals.iter().map(|v| title_of(v.axis)).collect();

    // Space around the inner plot rectangle: (near, far) on the value-label dimension.
    let mut near = 0.0f32;
    let mut far = 0.0f32;
    for (k, va) in vals.iter().enumerate() {
        let size = val_lbls[k]
            .iter()
            .map(|(_, l)| if horizontal { l.h } else { l.w })
            .fold(0.0f32, f32::max);
        let t = val_titles[k].as_ref().map_or(0.0, |l| l.h + GAP);
        let need = if size > 0.0 { size + GAP } else { 0.0 } + t;
        if far_side(va.axis) {
            far = far.max(need);
        } else {
            near = near.max(need);
        }
    }
    let half = val_lbls
        .iter()
        .flatten()
        .map(|(_, l)| if horizontal { l.w } else { l.h })
        .fold(0.0f32, f32::max)
        / 2.0;
    let cat_title_h = cat_title.as_ref().map_or(0.0, |l| l.h + GAP);
    let mut rotate = false;
    let mut step = 1usize;
    let inner = if inner_given {
        plot_box
    } else if horizontal {
        let left = if cat_w > 0.0 {
            cat_w.min(plot_box.w * 0.4) + GAP
        } else {
            0.0
        } + cat_title_h;
        Rect::new(
            plot_box.x + left,
            plot_box.y + far.max(half.min(plot_box.h * 0.1)),
            (plot_box.w - left - half).max(1.0),
            (plot_box.h - near - far.max(half.min(plot_box.h * 0.1))).max(1.0),
        )
    } else {
        // Categories on the tick marks (`midCat`, lines and areas): the first and last
        // labels are centred on the plot's edges, so keep room for their halves.
        let edge = |l: Option<&Option<Label>>| {
            l.and_then(Option::as_ref)
                .filter(|_| !between)
                .map_or(0.0, |l| l.w / 2.0)
        };
        let left = (edge(cat_lbls.first()) - near).clamp(0.0, plot_box.w * 0.1);
        let right = (edge(cat_lbls.last()) - far).clamp(0.0, plot_box.w * 0.1);
        let near = near + left;
        let w = (plot_box.w - near - far - right).max(1.0);
        let slot = w / n as f32;
        let mut bottom = if cat_h > 0.0 { cat_h + GAP } else { 0.0 };
        if cat_w > slot * 0.95 && cat_h > 0.0 {
            rotate = true;
            let need = (cat_w + cat_h) * std::f32::consts::FRAC_1_SQRT_2;
            bottom = need.min(plot_box.h * 0.4) + GAP;
            step = ((cat_h * 1.5) / slot).ceil().max(1.0) as usize;
        }
        let top = half.min(plot_box.h * 0.1);
        Rect::new(
            plot_box.x + near,
            plot_box.y + top,
            w,
            (plot_box.h - top - bottom - cat_title_h).max(1.0),
        )
    };
    if horizontal && !inner_given && cat_h > 0.0 {
        step = ((cat_h * 1.1) / (inner.h / n as f32)).ceil().max(1.0) as usize;
    }
    let geo = Geo {
        inner,
        horizontal,
        n,
        between,
        cat_rev: cat.reversed,
        fmt: opts.format,
    };

    // Plot area, gridlines.
    if let Some(f) = chart.style.plot_fill {
        b.fill_rect(inner, f);
    }
    if let Some(l) = &cat.gridlines {
        for i in 0..=n {
            let c = if geo.between {
                geo.cat_pos(i as f32 - 0.5)
            } else if i < n {
                geo.cat_pos(i as f32)
            } else {
                continue;
            };
            let (p0, p1) = if horizontal {
                ((inner.x, c), (inner.right(), c))
            } else {
                ((c, inner.y), (c, inner.bottom()))
            };
            b.stroke_path(
                Path::new().move_to(p0.0, p0.1).line_to(p1.0, p1.1),
                stroke(l),
                l.color,
            );
        }
    }
    for va in &vals {
        let Some(l) = &va.axis.gridlines else {
            continue;
        };
        for t in va.ticks() {
            let p = geo.val_pos(va, t);
            let path = if horizontal {
                Path::new().move_to(p, inner.y).line_to(p, inner.bottom())
            } else {
                Path::new().move_to(inner.x, p).line_to(inner.right(), p)
            };
            b.stroke_path(path, stroke(l), l.color);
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
    let mut order: Vec<&PlotGroup> = chart.groups.iter().collect();
    order.sort_by_key(|g| match g.kind {
        Kind::Area => 0,
        Kind::Bar { .. } => 1,
        _ => 2,
    });
    let crosses_for = |vid: i64| {
        chart
            .axes
            .iter()
            .find(|a| a.cross_axis == vid && a.kind != AxisKind::Value)
            .map_or(Crosses::AutoZero, |a| a.crosses)
    };
    let mut label_jobs = Vec::new();
    for g in &order {
        let Some(va) = g
            .axes
            .and_then(|(_, v)| vals.iter().find(|x| x.axis.id == v))
        else {
            continue;
        };
        let base = geo.base(va, crosses_for(va.axis.id));
        plot::group(b, &geo, va, g, base, chart.blanks, &mut label_jobs);
        plot::extras(b, &geo, va, g, &mut label_jobs);
    }
    b.pop();
    plot::data_labels(b, fonts, &label_jobs, opts);

    // Axis lines.
    let cat_cross = geo.val_pos(primary, geo.base(primary, cat.crosses));
    if !cat.deleted {
        if let Some(l) = &cat.line {
            let path = if horizontal {
                Path::new()
                    .move_to(cat_cross, inner.y)
                    .line_to(cat_cross, inner.bottom())
            } else {
                Path::new()
                    .move_to(inner.x, cat_cross)
                    .line_to(inner.right(), cat_cross)
            };
            b.stroke_path(path, stroke(l), l.color);
        }
        // Major tick marks between categories (or on them, `midCat`).
        let pts: Vec<(f32, f32)> = (0..=n)
            .filter_map(|i| match geo.between {
                true => Some(geo.cat_pos(i as f32 - 0.5)),
                false => (i < n).then(|| geo.cat_pos(i as f32)),
            })
            .map(|c| geo.point(c, cat_cross))
            .collect();
        let out = match (horizontal, cat.side) {
            (false, Side::Top) => (0.0, -1.0),
            (false, _) => (0.0, 1.0),
            (true, Side::Right) => (1.0, 0.0),
            (true, _) => (-1.0, 0.0),
        };
        ticks::draw(b, cat, cat.major_ticks, ticks::TICK, &pts, out);
    }
    for va in &vals {
        if va.axis.deleted {
            continue;
        }
        let Some(l) = &va.axis.line else { continue };
        let at_far = matches!(va.axis.crosses, Crosses::Max) || far_side(va.axis);
        let p = if horizontal {
            if at_far {
                inner.y
            } else {
                inner.bottom()
            }
        } else if at_far {
            inner.right()
        } else {
            inner.x
        };
        let path = if horizontal {
            Path::new().move_to(inner.x, p).line_to(inner.right(), p)
        } else {
            Path::new().move_to(p, inner.y).line_to(p, inner.bottom())
        };
        b.stroke_path(path, stroke(l), l.color);
        let away = if at_far { -1.0 } else { 1.0 };
        let at = |v: f64| geo.point(p, geo.val_pos(va, v));
        let out = if horizontal {
            (0.0, away)
        } else {
            (-away, 0.0)
        };
        ticks::value_axis(b, va, at, out);
    }

    // Value tick labels and titles.
    for (k, va) in vals.iter().enumerate() {
        let fs = far_side(va.axis);
        for (t, l) in &val_lbls[k] {
            let p = geo.val_pos(va, *t);
            if horizontal {
                let y = if fs {
                    inner.y - GAP - l.h
                } else {
                    inner.bottom() + GAP
                };
                l.draw(b, p - l.w / 2.0, y);
            } else {
                let x = if fs {
                    inner.right() + GAP
                } else {
                    inner.x - GAP - l.w
                };
                l.draw(b, x, p - l.h / 2.0);
            }
        }
        if let Some(t) = &val_titles[k] {
            if horizontal {
                let y = if fs {
                    plot_box.y
                } else {
                    plot_box.bottom() - t.h
                };
                t.draw(b, inner.x + (inner.w - t.w) / 2.0, y);
            } else {
                let x = if fs { plot_box.right() } else { plot_box.x };
                let cy = inner.y + inner.h / 2.0;
                let deg = if fs { 90.0 } else { -90.0 };
                let dy = if fs { -t.h } else { 0.0 };
                t.draw_turned(b, x, cy, deg, -t.w / 2.0, dy);
            }
        }
    }

    // Category tick labels and title.
    let low = cat.labels == TickLabels::Low;
    let high = cat.labels == TickLabels::High;
    for (i, l) in cat_lbls.iter().enumerate() {
        let Some(l) = l else { continue };
        if i % step != 0 {
            continue;
        }
        let c = geo.cat_pos(i as f32);
        if horizontal {
            let edge = if high {
                inner.right() + GAP
            } else if low {
                inner.x - GAP
            } else {
                cat_cross.min(inner.x) - GAP
            };
            let x = if high {
                edge
            } else {
                edge - l.w.min(plot_box.w * 0.4)
            };
            l.draw(b, x, c - l.h / 2.0);
        } else {
            let y = if high {
                inner.y - GAP - l.h
            } else if low {
                inner.bottom() + GAP
            } else {
                cat_cross.max(inner.bottom()) + GAP
            };
            if rotate {
                // Turned 45° counter-clockwise, ending at the slot's centre.
                l.draw_turned(b, c, y, -45.0, -l.w, 0.0);
            } else {
                l.draw(b, c - l.w / 2.0, y);
            }
        }
    }
    if let Some(t) = &cat_title {
        if horizontal {
            t.draw_turned(
                b,
                plot_box.x,
                inner.y + inner.h / 2.0,
                -90.0,
                -t.w / 2.0,
                0.0,
            );
        } else {
            t.draw(b, inner.x + (inner.w - t.w) / 2.0, plot_box.bottom() - t.h);
        }
    }
}
