//! Stock charts (`c:stockChart`): high-low lines, up and down bars, and the series' own lines
//! and markers on top, as PowerPoint draws them.

use crate::verifier::xml::El;

use super::axes::{Geo, ValAxis};
use super::model::*;
use super::plot::LabelJob;
use super::style::{num, Paint};
use crate::display::{DisplayListBuilder, Path, Rect, Stroke};

/// The stock-only parts of a `c:stockChart` group.
pub(crate) fn kind(g: &El, paint: &Paint<'_>) -> Kind {
    let grey = paint.text_grey(75_000, 25_000);
    let line_of = |sp: Option<&El>, width: f32| -> Option<StockLine> {
        match paint.line(sp, width) {
            Some(Some(l)) => Some(StockLine {
                width: l.width,
                color: l.color,
            }),
            Some(None) => None,
            None => Some(StockLine { width, color: grey }),
        }
    };
    let hi_low = g
        .child("hiLowLines")
        .and_then(|h| line_of(h.child("spPr"), 0.75));
    let up_down = g.child("upDownBars").map(|u| {
        let fill = |name: &str, default: &str| {
            let sp = u.child(name).and_then(|b| b.child("spPr"));
            paint
                .fill(sp)
                .unwrap_or_else(|| paint.theme.scheme_color(default))
        };
        let outline_sp = u
            .child("upBars")
            .and_then(|b| b.child("spPr"))
            .filter(|sp| sp.child("ln").is_some())
            .or_else(|| u.child("downBars").and_then(|b| b.child("spPr")));
        UpDownBars {
            gap: num(u, "gapWidth").unwrap_or(150.0).clamp(0.0, 500.0) as f32,
            up: fill("upBars", "lt1"),
            down: fill("downBars", "dk1"),
            outline: line_of(outline_sp, 0.75),
        }
    });
    Kind::Stock { hi_low, up_down }
}

/// The value of series `s` at category `i`.
fn at(s: &Series, i: usize) -> Option<f64> {
    s.values.get(i).copied().flatten()
}

/// Draws a stock group: high-low lines, then up and down bars, then the series' lines and
/// markers (the close's markers stay visible on top).
pub(crate) fn draw(
    b: &mut DisplayListBuilder,
    geo: &Geo,
    va: &ValAxis<'_>,
    g: &PlotGroup,
    blanks: Blanks,
    jobs: &mut Vec<LabelJob>,
) {
    let Kind::Stock { hi_low, up_down } = g.kind else {
        return;
    };
    if let Some(l) = hi_low {
        let mut p = Path::new();
        let mut any = false;
        for i in 0..geo.n {
            let vals: Vec<f64> = g.series.iter().filter_map(|s| at(s, i)).collect();
            if vals.len() < 2 {
                continue;
            }
            let lo = vals.iter().copied().fold(f64::INFINITY, f64::min);
            let hi = vals.iter().copied().fold(f64::NEG_INFINITY, f64::max);
            let c = geo.cat_pos(i as f32);
            let (x0, y0) = geo.point(c, geo.val_pos(va, lo));
            let (x1, y1) = geo.point(c, geo.val_pos(va, hi));
            p = p.move_to(x0, y0).line_to(x1, y1);
            any = true;
        }
        if any {
            b.stroke_path(p, Stroke::new(l.width), l.color);
        }
    }
    if let (Some(u), Some(open), Some(close)) = (up_down, g.series.first(), g.series.last()) {
        if g.series.len() >= 2 {
            let w = geo.slot() / (1.0 + u.gap / 100.0);
            for i in 0..geo.n {
                let (Some(o), Some(c)) = (at(open, i), at(close, i)) else {
                    continue;
                };
                let mid = geo.cat_pos(i as f32);
                let (p0, p1) = (geo.val_pos(va, o), geo.val_pos(va, c));
                let r = if geo.horizontal {
                    Rect::new(p0.min(p1), mid - w / 2.0, (p1 - p0).abs(), w)
                } else {
                    Rect::new(mid - w / 2.0, p0.min(p1), w, (p1 - p0).abs())
                };
                if let Some(f) = if c >= o { u.up } else { u.down } {
                    b.fill_rect(r, f);
                }
                if let Some(l) = u.outline {
                    b.stroke_rect(r, Stroke::new(l.width), l.color);
                }
            }
        }
    }
    super::plot::lines(b, geo, va, g, blanks, jobs);
}
