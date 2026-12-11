//! The chart frame: chart area, title, legend and the plot box, then the plot itself.

use super::label::{label, Label};
use super::model::*;
use super::{axes, pie, radar, surface, xy, DrawOptions};
use crate::color::Rgba;
use crate::display::{DisplayListBuilder, FillRule, Path, Rect, Stroke};
use crate::text::FontLibrary;

/// A stroke for a chart line.
pub(crate) fn stroke(l: &Line) -> Stroke {
    let dash = l
        .dash
        .iter()
        .map(|d| d * l.width.max(0.5))
        .collect::<Vec<_>>();
    if dash.is_empty() {
        Stroke::new(l.width)
    } else {
        Stroke::new(l.width).with_dash(dash, 0.0)
    }
}

/// Draws a chart into `r` (see [`super::draw`]).
pub(crate) fn draw(
    b: &mut DisplayListBuilder,
    fonts: &FontLibrary,
    chart: &Chart,
    r: Rect,
    opts: &DrawOptions,
) {
    if !(r.w > 1.0 && r.h > 1.0) {
        return;
    }
    b.push_clip_rect(r);
    if let Some(f) = chart.style.area_fill.or(opts.background) {
        b.fill_rect(r, f);
    }
    let pad = (r.w.min(r.h) * 0.03).clamp(4.0, 10.0);
    let mut inner = Rect::new(r.x + pad, r.y + pad, r.w - 2.0 * pad, r.h - 2.0 * pad);
    if let Some(t) = &chart.title {
        if let Some(l) = label(fonts, &t.text, &t.style, Some(inner.w)) {
            l.draw(b, inner.x, inner.y);
            if !t.overlay {
                let used = l.h + pad * 0.5;
                inner.y += used;
                inner.h -= used;
            }
        }
    }
    let legend = chart
        .legend
        .as_ref()
        .and_then(|lg| LegendBox::place(fonts, chart, lg, &mut inner, pad));
    let plot_box = match chart.plot_layout {
        Some(m) => Rect::new(r.x + m.x * r.w, r.y + m.y * r.h, m.w * r.w, m.h * r.h),
        None => inner,
    };
    let inner_given = chart.plot_layout.is_some_and(|m| m.inner);
    if plot_box.w > 4.0 && plot_box.h > 4.0 {
        match chart.groups.first().map(|g| g.kind) {
            _ if chart.axes.is_empty() => pie::draw(b, fonts, chart, plot_box, opts),
            Some(k) if k.is_xy() => xy::draw(b, fonts, chart, plot_box, inner_given, opts),
            Some(Kind::Radar { .. }) => radar::draw(b, fonts, chart, plot_box, inner_given, opts),
            Some(Kind::Surface { .. }) => {
                surface::draw(b, fonts, chart, plot_box, inner_given, opts)
            }
            _ if chart.groups.iter().any(is_pie) => {
                // Pies combined with axes: the other groups on their axes, then the pies over
                // the plot area, ignoring the axes (as PowerPoint does).
                let mut pies = chart.clone();
                pies.axes.clear();
                pies.groups.retain(is_pie);
                let mut rest = chart.clone();
                rest.groups.retain(|g| !is_pie(g));
                axes::draw(b, fonts, &rest, plot_box, inner_given, opts);
                pie::draw(b, fonts, &pies, plot_box, opts);
            }
            _ => axes::draw(b, fonts, chart, plot_box, inner_given, opts),
        }
    }
    if let Some(l) = legend {
        l.draw(b);
    }
    b.pop();
    let line = chart.style.area_line.clone().or(opts.border.map(|c| Line {
        width: 0.75,
        color: c,
        dash: Vec::new(),
    }));
    if let Some(l) = line {
        let h = l.width / 2.0;
        b.stroke_rect(
            Rect::new(r.x + h, r.y + h, r.w - l.width, r.h - l.width),
            stroke(&l),
            l.color,
        );
    }
}

/// A legend entry's key.
enum Key {
    Box(Rgba, Option<Line>),
    Line(Option<Line>, Option<Marker>),
}

struct Entry {
    key: Key,
    text: Option<Label>,
}

/// The legend, measured and placed.
struct LegendBox {
    entries: Vec<(Entry, f32, f32)>,
    size: f32,
    clip: Rect,
}

fn is_pie(g: &PlotGroup) -> bool {
    matches!(g.kind, Kind::Pie { .. })
}

fn entries(chart: &Chart) -> Vec<(String, Key)> {
    let mut out = Vec::new();
    if let Some(Kind::Surface { wireframe }) = chart.groups.first().map(|g| g.kind) {
        // One entry per band, its value range as the text.
        for (text, color) in surface::legend(chart) {
            let key = match wireframe {
                true => Key::Line(
                    Some(Line {
                        width: 2.0,
                        color,
                        dash: Vec::new(),
                    }),
                    None,
                ),
                false => Key::Box(color, None),
            };
            out.push((text, key));
        }
        return out;
    }
    if chart.axes.is_empty() {
        if let Some(s) = chart.groups.first().and_then(|g| g.series.first()) {
            for (i, c) in s.categories.iter().enumerate() {
                out.push((c.clone(), Key::Box(s.point_fill(i), s.line.clone())));
            }
        }
        return out;
    }
    for g in &chart.groups {
        for s in &g.series {
            let key = match g.kind {
                Kind::Line | Kind::Stock { .. } | Kind::Scatter | Kind::Radar { filled: false } => {
                    Key::Line(s.line.clone(), s.marker)
                }
                _ => Key::Box(s.fill, s.line.clone()),
            };
            out.push((s.name.clone(), key));
        }
    }
    out
}

impl LegendBox {
    fn place(
        fonts: &FontLibrary,
        chart: &Chart,
        lg: &Legend,
        inner: &mut Rect,
        pad: f32,
    ) -> Option<LegendBox> {
        let s = lg.style.size;
        let list: Vec<Entry> = entries(chart)
            .into_iter()
            .enumerate()
            .filter(|(i, _)| !lg.hidden.contains(i))
            .map(|(_, (text, key))| Entry {
                text: label(fonts, &text, &lg.style, None),
                key,
            })
            .collect();
        if list.is_empty() {
            return None;
        }
        let key_w = |e: &Entry| match e.key {
            Key::Box(..) => s * 0.7,
            Key::Line(..) => s * 2.0,
        };
        let gap = s * 0.4;
        let row_h = s * 1.35;
        let ew = |e: &Entry| key_w(e) + gap + e.text.as_ref().map_or(0.0, |t| t.w);
        let mut placed = Vec::new();
        let clip;
        match lg.pos {
            LegendPos::Right | LegendPos::Left | LegendPos::TopRight => {
                let w = list
                    .iter()
                    .map(ew)
                    .fold(0.0f32, f32::max)
                    .min(inner.w * 0.4);
                let fit = ((inner.h / row_h).floor() as usize).max(1);
                let n = list.len().min(fit);
                let h = n as f32 * row_h;
                let x = if lg.pos == LegendPos::Left {
                    inner.x
                } else {
                    inner.right() - w
                };
                let y = if lg.pos == LegendPos::TopRight {
                    inner.y
                } else {
                    inner.y + (inner.h - h) / 2.0
                };
                for (i, e) in list.into_iter().take(n).enumerate() {
                    placed.push((e, x, y + i as f32 * row_h));
                }
                clip = Rect::new(x, y, w, h);
                if !lg.overlay {
                    inner.w -= w + pad;
                    if lg.pos == LegendPos::Left {
                        inner.x += w + pad;
                    }
                }
            }
            LegendPos::Top | LegendPos::Bottom => {
                let space = s;
                let mut rows: Vec<Vec<(Entry, f32)>> = vec![Vec::new()];
                let mut used = 0.0;
                for e in list {
                    let w = ew(&e);
                    let row = rows.last_mut().expect("one row");
                    if !row.is_empty() && used + space + w > inner.w {
                        rows.push(Vec::new());
                        used = 0.0;
                    }
                    let row = rows.last_mut().expect("one row");
                    if !row.is_empty() {
                        used += space;
                    }
                    row.push((e, w));
                    used += w;
                }
                let max_rows = ((inner.h * 0.4 / row_h).floor() as usize).max(1);
                rows.truncate(max_rows);
                let h = rows.len() as f32 * row_h;
                let y0 = if lg.pos == LegendPos::Top {
                    inner.y
                } else {
                    inner.bottom() - h
                };
                for (k, row) in rows.into_iter().enumerate() {
                    let total: f32 =
                        row.iter().map(|(_, w)| *w).sum::<f32>() + space * (row.len() as f32 - 1.0);
                    let mut x = inner.x + ((inner.w - total) / 2.0).max(0.0);
                    for (e, w) in row {
                        placed.push((e, x, y0 + k as f32 * row_h));
                        x += w + space;
                    }
                }
                clip = Rect::new(inner.x, y0, inner.w, h);
                if !lg.overlay {
                    inner.h -= h + pad * 0.5;
                    if lg.pos == LegendPos::Top {
                        inner.y += h + pad * 0.5;
                    }
                }
            }
        }
        Some(LegendBox {
            entries: placed,
            size: s,
            clip,
        })
    }

    fn draw(&self, b: &mut DisplayListBuilder) {
        let s = self.size;
        let row_h = s * 1.35;
        b.push_clip_rect(self.clip);
        for (e, x, y) in &self.entries {
            let cy = y + row_h / 2.0;
            let key_w = match &e.key {
                Key::Box(fill, line) => {
                    let k = s * 0.7;
                    let r = Rect::new(*x, cy - k / 2.0, k, k);
                    b.fill_rect(r, *fill);
                    if let Some(l) = line.as_ref().filter(|l| l.color != Rgba::WHITE) {
                        b.stroke_rect(r, Stroke::new(l.width.min(1.0)), l.color);
                    }
                    k
                }
                Key::Line(line, marker) => {
                    let w = s * 2.0;
                    if let Some(l) = line {
                        b.stroke_path(
                            Path::new().move_to(*x, cy).line_to(x + w, cy),
                            stroke(&Line {
                                width: l.width.min(3.0),
                                ..l.clone()
                            }),
                            l.color,
                        );
                    }
                    if let Some(m) = marker {
                        draw_marker(b, m, x + w / 2.0, cy);
                    }
                    w
                }
            };
            if let Some(t) = &e.text {
                t.draw(b, x + key_w + s * 0.4, cy - t.h / 2.0);
            }
        }
        b.pop();
    }
}

/// Draws a marker centred on `(x, y)`.
pub(crate) fn draw_marker(b: &mut DisplayListBuilder, m: &Marker, x: f32, y: f32) {
    let r = m.size / 2.0;
    let path = match m.symbol {
        Symbol::Circle => Path::ellipse(Rect::new(x - r, y - r, 2.0 * r, 2.0 * r)),
        Symbol::Square => Path::rect(Rect::new(x - r, y - r, 2.0 * r, 2.0 * r)),
        Symbol::Diamond => Path::new()
            .move_to(x, y - r)
            .line_to(x + r, y)
            .line_to(x, y + r)
            .line_to(x - r, y)
            .close(),
        Symbol::Triangle => Path::new()
            .move_to(x, y - r)
            .line_to(x + r, y + r)
            .line_to(x - r, y + r)
            .close(),
        Symbol::Dot => {
            let d = r * 0.5;
            Path::ellipse(Rect::new(x - d, y - d, 2.0 * d, 2.0 * d))
        }
        // Strokes only: crosses, the asterisk and the dash.
        Symbol::X | Symbol::Star | Symbol::Plus | Symbol::Dash => {
            let mut p = Path::new();
            if matches!(m.symbol, Symbol::X | Symbol::Star) {
                p = p
                    .move_to(x - r, y - r)
                    .line_to(x + r, y + r)
                    .move_to(x - r, y + r)
                    .line_to(x + r, y - r);
            }
            if matches!(m.symbol, Symbol::Plus | Symbol::Star) {
                p = p.move_to(x, y - r).line_to(x, y + r);
            }
            if matches!(m.symbol, Symbol::Plus | Symbol::Dash) {
                p = p.move_to(x - r, y).line_to(x + r, y);
            }
            b.stroke_path(p, Stroke::new(1.0), m.line);
            return;
        }
    };
    b.fill_path(path.clone(), FillRule::NonZero, m.fill);
    b.stroke_path(path, Stroke::new(0.75), m.line);
}
