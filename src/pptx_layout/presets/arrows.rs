//! Block arrows beyond the four simple ones: two- and four-way, notched and striped, the
//! U-turn, the four curved arrows and the circular arrow.

use super::{filled, map_geom, shape, Ctx, Pen};
use crate::display::Rect;
use crate::pptx_layout::geom::Geometry;

/// The visual angle (degrees) of the point at parametric angle `t` on an ellipse.
fn vis(rx: f32, ry: f32, t: f32) -> f32 {
    let r = t.to_radians();
    (ry * r.sin())
        .atan2(rx * r.cos())
        .to_degrees()
        .rem_euclid(360.0)
}

pub(super) fn preset(name: &str, c: &Ctx<'_>) -> Option<Geometry> {
    let (w, h, ss) = (c.w, c.h, c.ss);
    let r = c.r;
    // Built in the box turned a quarter (w and h swapped), then swapped back.
    let swap = move |x: f32, y: f32| (r.x + (y - r.y), r.y + (x - r.x));
    let turned = Rect::new(r.x, r.y, r.h, r.w);
    Some(match name {
        "leftRightArrow" => two_way(c, r),
        "upDownArrow" => map_geom(two_way(c, turned), swap),
        "quadArrow" => {
            let dt = ss * c.a("adj1", 22_500.0).clamp(0.0, 1.0) / 2.0;
            let dh = (ss * c.a("adj2", 22_500.0) / 2.0).clamp(dt, ss / 2.0);
            let l = (ss * c.a("adj3", 22_500.0)).clamp(0.0, (ss / 2.0 - dh).max(0.0));
            let (hc, vc) = (w / 2.0, h / 2.0);
            let pts = [
                (hc, 0.0),
                (hc + dh, l),
                (hc + dt, l),
                (hc + dt, vc - dt),
                (w - l, vc - dt),
                (w - l, vc - dh),
                (w, vc),
                (w - l, vc + dh),
                (w - l, vc + dt),
                (hc + dt, vc + dt),
                (hc + dt, h - l),
                (hc + dh, h - l),
                (hc, h),
                (hc - dh, h - l),
                (hc - dt, h - l),
                (hc - dt, vc + dt),
                (l, vc + dt),
                (l, vc + dh),
                (0.0, vc),
                (l, vc - dh),
                (l, vc - dt),
                (hc - dt, vc - dt),
                (hc - dt, l),
                (hc - dh, l),
            ];
            shape(vec![filled(c.pen().poly(&pts).path())], None)
        }
        "notchedRightArrow" | "stripedRightArrow" => {
            let dy1 = h * c.a("adj1", 50_000.0).clamp(0.0, 1.0) / 2.0;
            let dx2 = (ss * c.a("adj2", 50_000.0)).clamp(0.0, w);
            let (x2, y1, y2, vc) = (w - dx2, h / 2.0 - dy1, h / 2.0 + dy1, h / 2.0);
            if name == "notchedRightArrow" {
                let x1 = (dy1 * dx2 / (h / 2.0).max(1e-6)).min(x2);
                let pts = [
                    (0.0, y1),
                    (x2, y1),
                    (x2, 0.0),
                    (w, vc),
                    (x2, h),
                    (x2, y2),
                    (0.0, y2),
                    (x1, vc),
                ];
                shape(vec![filled(c.pen().poly(&pts).path())], None)
            } else {
                let x4 = (ss * 5.0 / 32.0).min(x2);
                let (s1, s2, s3) = (ss / 32.0, ss / 16.0, ss / 8.0);
                let p = c
                    .pen()
                    .poly(&[(0.0, y1), (s1, y1), (s1, y2), (0.0, y2)])
                    .poly(&[(s2, y1), (s3, y1), (s3, y2), (s2, y2)])
                    .poly(&[
                        (x4, y1),
                        (x2, y1),
                        (x2, 0.0),
                        (w, vc),
                        (x2, h),
                        (x2, y2),
                        (x4, y2),
                    ]);
                shape(vec![filled(p.path())], None)
            }
        }
        "uturnArrow" => {
            let th = ss * c.a("adj1", 25_000.0).clamp(0.0, 0.25);
            let aw2 = (ss * c.a("adj2", 25_000.0)).clamp(th / 2.0, ss / 4.0);
            let ah = (ss * c.a("adj3", 25_000.0)).clamp(0.0, h);
            let xc = (w * c.a("adj5", 75_000.0)).clamp(2.0 * aw2, w) - aw2;
            let tip = (h * c.a("adj4", 43_750.0)).clamp(ah + th, h);
            let ro = ((xc + th / 2.0) / 2.0).min(tip - ah).max(th);
            let ri = ro - th;
            let (xo, xi) = (xc + th / 2.0, xc - th / 2.0);
            let p = c
                .pen()
                .mv(0.0, h)
                .ln(0.0, ro)
                .arc(ro, ro, 180.0, 90.0)
                .ln(xo - ro, 0.0)
                .arc(ro, ro, 270.0, 90.0)
                .ln(xo, tip - ah)
                .ln(xc + aw2, tip - ah)
                .ln(xc, tip)
                .ln(xc - aw2, tip - ah)
                .ln(xi, tip - ah)
                .ln(xi, ro)
                .arc(ri, ri, 0.0, -90.0)
                .ln(ro, th)
                .arc(ri, ri, 270.0, -90.0)
                .ln(th, h)
                .close();
            shape(vec![filled(p.path())], None)
        }
        "curvedRightArrow" => curved(c, r),
        "curvedLeftArrow" => {
            let (x0, x1) = (r.x, r.right());
            map_geom(curved(c, r), move |x, y| (x0 + x1 - x, y))
        }
        "curvedDownArrow" => map_geom(curved(c, turned), swap),
        "curvedUpArrow" => {
            let (y0, y1) = (r.y, r.bottom());
            map_geom(curved(c, turned), move |x, y| {
                let (x, y) = swap(x, y);
                (x, y0 + y1 - y)
            })
        }
        "circularArrow" => {
            let th = ss * c.a("adj1", 12_500.0).clamp(0.0, 0.25);
            let head = c.deg("adj2", 1_142_319.0).clamp(0.0, 90.0);
            let en = c.deg("adj3", 20_457_681.0);
            let st = c.deg("adj4", 10_800_000.0);
            let e = (ss * c.a("adj5", 12_500.0)).clamp(0.0, ss / 4.0);
            let (hc, vc) = (w / 2.0, h / 2.0);
            let (rx, ry) = ((w / 2.0 - e).max(0.0), (h / 2.0 - e).max(0.0));
            let (irx, iry) = ((rx - th).max(0.0), (ry - th).max(0.0));
            let mut sw = (en - st).rem_euclid(360.0);
            if sw <= 0.0 {
                sw = 360.0;
            }
            let at = |rx: f32, ry: f32, d: f32| Pen::on_ellipse(hc, vc, rx, ry, d);
            let (sx, sy) = at(rx, ry, st);
            let (ox, oy) = at(rx + e, ry + e, en);
            let (tx, ty) = at((rx + irx) / 2.0, (ry + iry) / 2.0, en + head);
            let (ix, iy) = at((irx - e).max(0.0), (iry - e).max(0.0), en);
            let (jx, jy) = at(irx, iry, en);
            let p = c
                .pen()
                .mv(sx, sy)
                .arc(rx, ry, st, sw)
                .ln(ox, oy)
                .ln(tx, ty)
                .ln(ix, iy)
                .ln(jx, jy)
                .arc(irx, iry, en, -sw)
                .close();
            shape(vec![filled(p.path())], None)
        }
        _ => return None,
    })
}

/// A two-way arrow pointing left and right in the box `b`.
fn two_way(c: &Ctx<'_>, b: Rect) -> Geometry {
    let (w, h) = (b.w, b.h);
    let dy = h * c.a("adj1", 50_000.0).clamp(0.0, 1.0) / 2.0;
    let dx = (c.ss * c.a("adj2", 50_000.0)).clamp(0.0, w / 2.0);
    let (y1, y2, vc) = (h / 2.0 - dy, h / 2.0 + dy, h / 2.0);
    let pts = [
        (0.0, vc),
        (dx, 0.0),
        (dx, y1),
        (w - dx, y1),
        (w - dx, 0.0),
        (w, vc),
        (w - dx, h),
        (w - dx, y2),
        (dx, y2),
        (dx, h),
    ];
    shape(vec![filled(Pen::new(b).poly(&pts).path())], None)
}

/// An arrow curving round the left of the box `b` from its top right corner to a head at the
/// bottom right, pointing right.
fn curved(c: &Ctx<'_>, b: Rect) -> Geometry {
    let (w, h) = (b.w, b.h);
    let th = c.ss * c.a("adj1", 25_000.0).clamp(0.0, 0.5);
    let aw = (c.ss * c.a("adj2", 50_000.0)).clamp(th, c.ss);
    let d = (aw - th) / 2.0;
    let ry = ((h - d) / 2.0).max(th);
    let (irx, iry) = ((w - th).max(1e-3), (ry - th).max(1e-3));
    let ah = (c.ss * c.a("adj3", 25_000.0)).clamp(0.0, irx * 0.95);
    let xh = w - ah;
    // Where each edge meets the head's base (lower half, parametric angle).
    let to = (-ah / w).clamp(-1.0, 1.0).acos().to_degrees();
    let ti = (-ah / irx).clamp(-1.0, 1.0).acos().to_degrees();
    let yo = ry + ry * to.to_radians().sin();
    let yi = ry + iry * ti.to_radians().sin();
    let (vo, vi) = (vis(w, ry, to), vis(irx, iry, ti));
    let p = Pen::new(b)
        .mv(w, 0.0)
        .arc(w, ry, 270.0, vo - 270.0)
        .ln(xh, yo + d)
        .ln(w, (yo + yi) / 2.0)
        .ln(xh, yi - d)
        .ln(xh, yi)
        .arc(irx, iry, vi, 270.0 - vi)
        .close();
    shape(vec![filled(p.path())], None)
}
