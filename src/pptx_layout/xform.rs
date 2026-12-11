//! Box transforms of the shape walk: rotation and flips about a box's centre, and the
//! axis-aligned box around a transformed rectangle.

use crate::display::{Affine, Rect};

/// Rotation and flips of a box about its centre.
pub(super) fn spin(r: Rect, rot: f32, flip_h: bool, flip_v: bool) -> Affine {
    if rot == 0.0 && !flip_h && !flip_v {
        return Affine::IDENTITY;
    }
    let (cx, cy) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
    Affine::translate(cx, cy)
        .then_after(Affine::rotate(rot))
        .then_after(Affine::scale(
            if flip_h { -1.0 } else { 1.0 },
            if flip_v { -1.0 } else { 1.0 },
        ))
        .then_after(Affine::translate(-cx, -cy))
}

/// The axis-aligned box around `r` mapped by `t`.
pub(super) fn aabb(t: &Affine, r: Rect) -> Rect {
    let pts = [
        (r.x, r.y),
        (r.right(), r.y),
        (r.x, r.bottom()),
        (r.right(), r.bottom()),
    ]
    .map(|(x, y)| t.apply(x, y));
    let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for (x, y) in pts {
        x0 = x0.min(x);
        y0 = y0.min(y);
        x1 = x1.max(x);
        y1 = y1.max(y);
    }
    Rect::new(x0, y0, x1 - x0, y1 - y0)
}
