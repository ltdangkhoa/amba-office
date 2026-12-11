//! Stars with 4 to 32 points, and the regular polygons (pentagon to dodecagon). Their points
//! are stretched to fill the box, as the `hf`/`vf` factors of the definitions do.

use std::f32::consts::PI;

use super::{filled, shape, Ctx};
use crate::pptx_layout::geom::Geometry;

/// Points and the default inner radius (`adj`, of the outer radius × 50 000).
fn star_spec(name: &str) -> Option<(usize, f64)> {
    Some(match name {
        "star4" => (4, 12_500.0),
        "star5" => (5, 19_098.0),
        "star6" => (6, 28_868.0),
        "star7" => (7, 34_601.0),
        "star8" => (8, 37_500.0),
        "star10" => (10, 42_533.0),
        "star12" => (12, 37_500.0),
        "star16" => (16, 37_500.0),
        "star24" => (24, 37_500.0),
        "star32" => (32, 37_500.0),
        _ => return None,
    })
}

pub(super) fn preset(name: &str, c: &Ctx<'_>) -> Option<Geometry> {
    if let Some((n, def)) = star_spec(name) {
        let inner = c.a("adj", def).clamp(0.0, 0.5) * 2.0;
        let pts: Vec<(f32, f32)> = (0..2 * n)
            .map(|i| {
                let t = -PI / 2.0 + PI * i as f32 / n as f32;
                let k = if i % 2 == 0 { 1.0 } else { inner };
                (k * t.cos(), k * t.sin())
            })
            .collect();
        let k = inner * (PI / n as f32).cos().min(0.75);
        return Some(fitted(c, &pts, k));
    }
    let sides = match name {
        "pentagon" => 5,
        "heptagon" => 7,
        "decagon" => 10,
        "dodecagon" => 12,
        _ => return None,
    };
    // Even polygons have a flat top, odd ones a corner at the top.
    let turn = if sides % 2 == 0 {
        PI / sides as f32
    } else {
        0.0
    };
    let pts: Vec<(f32, f32)> = (0..sides)
        .map(|i| {
            let t = -PI / 2.0 + turn + 2.0 * PI * i as f32 / sides as f32;
            (t.cos(), t.sin())
        })
        .collect();
    Some(fitted(c, &pts, 0.7))
}

/// The polygon `pts` (around the unit circle) stretched to fill the box; the text sits in the
/// centred square of half-size `k` (in the same units).
fn fitted(c: &Ctx<'_>, pts: &[(f32, f32)], k: f32) -> Geometry {
    let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for (x, y) in pts {
        x0 = x0.min(*x);
        y0 = y0.min(*y);
        x1 = x1.max(*x);
        y1 = y1.max(*y);
    }
    let sx = c.w / (x1 - x0).max(1e-6);
    let sy = c.h / (y1 - y0).max(1e-6);
    let m = |x: f32, y: f32| ((x - x0) * sx, (y - y0) * sy);
    let mapped: Vec<(f32, f32)> = pts.iter().map(|(x, y)| m(*x, *y)).collect();
    let (l, t) = m(-k, -k);
    let (r, b) = m(k, k);
    shape(
        vec![filled(c.pen().poly(&mapped).path())],
        c.text(l, t, r, b),
    )
}
