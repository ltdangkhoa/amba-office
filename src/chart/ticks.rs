//! Axis tick marks (`c:majorTickMark`, `c:minorTickMark`), shared by the painters of charts
//! with axes, scatter charts and radar charts.

use super::frame::stroke;
use super::model::{Axis, TickMark};
use super::scale::Scale;
use crate::display::{DisplayListBuilder, Path};

/// Length of a major tick mark, points (Office's 3.75 pt); a minor one is half as long.
pub(crate) const TICK: f32 = 3.75;

/// Draws tick marks of `kind` across an axis line at `points`; `out` is the unit vector
/// pointing away from the plot area. Nothing is drawn for a deleted axis or one without a
/// line.
pub(crate) fn draw(
    b: &mut DisplayListBuilder,
    axis: &Axis,
    kind: TickMark,
    len: f32,
    points: &[(f32, f32)],
    out: (f32, f32),
) {
    let Some(l) = axis.line.as_ref().filter(|_| !axis.deleted) else {
        return;
    };
    let (outer, inner) = match kind {
        TickMark::Out => (len, 0.0),
        TickMark::In => (0.0, len),
        TickMark::Cross => (len, len),
        TickMark::None => return,
    };
    if points.is_empty() {
        return;
    }
    let mut p = Path::new();
    for &(x, y) in points {
        p = p
            .move_to(x - out.0 * inner, y - out.1 * inner)
            .line_to(x + out.0 * outer, y + out.1 * outer);
    }
    b.stroke_path(p, stroke(l), l.color);
}

/// Major and minor tick marks of a value axis whose tick `v` sits at `at(v)` on the axis
/// line; minor marks split each major interval in five.
pub(crate) fn value_axis(
    b: &mut DisplayListBuilder,
    axis: &Axis,
    scale: &Scale,
    at: impl Fn(f64) -> (f32, f32),
    out: (f32, f32),
) {
    let majors = scale.ticks();
    if axis.minor_ticks != TickMark::None {
        let minor = scale.major / 5.0;
        let pts: Vec<(f32, f32)> = majors
            .iter()
            .take(1000)
            .flat_map(|t| (1..5).map(move |k| t + minor * k as f64))
            .filter(|v| *v < scale.max - minor * 1e-6)
            .map(&at)
            .collect();
        draw(b, axis, axis.minor_ticks, TICK / 2.0, &pts, out);
    }
    let pts: Vec<(f32, f32)> = majors.into_iter().map(&at).collect();
    draw(b, axis, axis.major_ticks, TICK, &pts, out);
}
