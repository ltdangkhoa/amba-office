//! Symbols and solids: heart, lightning bolt, sun, moon, smiley face, teardrop, frame,
//! plaque, can, cube, folded corner, ribbons, waves, and the snipped and rounded rectangles.

use super::{filled, map_geom, outline, shape, Ctx};
use crate::pptx_layout::geom::Geometry;

pub(super) fn preset(name: &str, c: &Ctx<'_>) -> Option<Geometry> {
    let (w, h, ss) = (c.w, c.h, c.ss);
    let (hc, vc) = (w / 2.0, h / 2.0);
    Some(match name {
        "heart" => {
            let (dx1, dx2, y1) = (w * 49.0 / 48.0, w * 10.0 / 48.0, -h / 3.0);
            let p = c
                .pen()
                .mv(hc, h / 4.0)
                .cubic(hc + dx2, y1, hc + dx1, h / 4.0, hc, h)
                .cubic(hc - dx1, h / 4.0, hc - dx2, y1, hc, h / 4.0)
                .close();
            shape(
                vec![filled(p.path())],
                c.text(w * 0.2, h * 0.25, w * 0.8, h * 0.65),
            )
        }
        "lightningBolt" => {
            const PTS: [(f32, f32); 11] = [
                (8472.0, 0.0),
                (12_860.0, 6080.0),
                (11_050.0, 6797.0),
                (16_577.0, 12_007.0),
                (14_767.0, 12_877.0),
                (21_600.0, 21_600.0),
                (10_012.0, 14_915.0),
                (12_222.0, 13_987.0),
                (5022.0, 9705.0),
                (7602.0, 8382.0),
                (0.0, 3890.0),
            ];
            let (kx, ky) = (w / 21_600.0, h / 21_600.0);
            let pts: Vec<(f32, f32)> = PTS.iter().map(|(x, y)| (x * kx, y * ky)).collect();
            shape(
                vec![filled(c.pen().poly(&pts).path())],
                c.text(8757.0 * kx, 7437.0 * ky, 13_917.0 * kx, 14_277.0 * ky),
            )
        }
        "sun" => {
            let a = c.a("adj", 25_000.0).clamp(0.125, 0.468_75);
            let rc = 0.5 - a;
            let rb = rc + (0.5 - rc) * 0.3;
            let at = |rad: f32, deg: f32| {
                let t = deg.to_radians();
                (hc + rad * w * t.cos(), vc + rad * h * t.sin())
            };
            let mut p = c.pen().ellipse(hc, vc, rc * w, rc * h, false);
            for i in 0..8 {
                let d = i as f32 * 45.0;
                p = p.poly(&[at(0.5, d), at(rb, d + 9.0), at(rb, d - 9.0)]);
            }
            let k = rc * std::f32::consts::FRAC_1_SQRT_2;
            shape(
                vec![filled(p.path())],
                c.text(hc - k * w, vc - k * h, hc + k * w, vc + k * h),
            )
        }
        "moon" => {
            let g0 = (ss * c.a("adj", 50_000.0)).clamp(0.0, w);
            let p = c
                .pen()
                .mv(w, h)
                .arc(w, vc, 90.0, 180.0)
                .arc((w - g0).max(1e-3), vc, 270.0, -180.0)
                .close();
            shape(
                vec![filled(p.path())],
                c.text(g0 * 0.3, h * 0.2, g0 * 0.9, h * 0.8),
            )
        }
        "smileyFace" => {
            let dy = h * c.a("adj", 4_653.0).clamp(-0.046_53, 0.046_53);
            let (kx, ky) = (w / 21_600.0, h / 21_600.0);
            let (er, ehr) = (1125.0 * kx, 1125.0 * ky);
            let face = c.pen().ellipse(hc, vc, hc, vc, false).path();
            let eyes = c
                .pen()
                .ellipse(6215.0 * kx, 7570.0 * ky, er, ehr, false)
                .ellipse(13_135.0 * kx, 7570.0 * ky, er, ehr, false)
                .path();
            let y4 = 16_515.0 * ky;
            let (y2, y5) = (y4 - dy, y4 + dy * 5.0 / 3.0);
            let mouth = c
                .pen()
                .mv(4969.0 * kx, y2)
                .cubic(8840.0 * kx, y5, 12_760.0 * kx, y5, 16_631.0 * kx, y2)
                .path();
            shape(vec![filled(face), filled(eyes), outline(mouth)], None)
        }
        "teardrop" => {
            let a = c.a("adj", 100_000.0).clamp(0.0, 2.0);
            let (px, py) = (hc + hc * a, vc - vc * a);
            let p = c
                .pen()
                .mv(0.0, vc)
                .arc(hc, vc, 180.0, 90.0)
                .ln(px.min(w), py.max(0.0))
                .ln(w, vc)
                .arc(hc, vc, 0.0, 180.0)
                .close();
            let k = std::f32::consts::FRAC_1_SQRT_2;
            shape(
                vec![filled(p.path())],
                c.text(hc - hc * k, vc - vc * k, hc + hc * k, vc + vc * k),
            )
        }
        "frame" => {
            let d = (ss * c.a("adj1", 12_500.0)).clamp(0.0, ss / 2.0);
            let p = c
                .pen()
                .poly(&[(0.0, 0.0), (w, 0.0), (w, h), (0.0, h)])
                .poly(&[(d, d), (d, h - d), (w - d, h - d), (w - d, d)]);
            shape(vec![filled(p.path())], c.text(d, d, w - d, h - d))
        }
        "plaque" => {
            let x1 = (ss * c.a("adj", 16_667.0)).clamp(0.0, ss / 2.0);
            let p = c
                .pen()
                .mv(0.0, x1)
                .arc(x1, x1, 90.0, -90.0)
                .ln(w - x1, 0.0)
                .arc(x1, x1, 180.0, -90.0)
                .ln(w, h - x1)
                .arc(x1, x1, 270.0, -90.0)
                .ln(x1, h)
                .arc(x1, x1, 0.0, -90.0)
                .close();
            let i = x1 * 0.72;
            shape(vec![filled(p.path())], c.text(i, i, w - i, h - i))
        }
        "can" => {
            let y1 = (ss * c.a("adj", 25_000.0) / 2.0).clamp(0.0, h / 4.0);
            let body = c
                .pen()
                .mv(0.0, y1)
                .arc(hc, y1, 180.0, -180.0)
                .ln(w, h - y1)
                .arc(hc, y1, 0.0, 180.0)
                .close();
            let top = c.pen().ellipse(hc, y1, hc, y1, false);
            shape(
                vec![filled(body.path()), filled(top.path())],
                c.text(0.0, 2.0 * y1, w, h - y1),
            )
        }
        "cube" => {
            let d = (ss * c.a("adj", 25_000.0)).clamp(0.0, ss);
            let front = c.pen().poly(&[(0.0, d), (w - d, d), (w - d, h), (0.0, h)]);
            let top = c.pen().poly(&[(0.0, d), (d, 0.0), (w, 0.0), (w - d, d)]);
            let side = c
                .pen()
                .poly(&[(w - d, d), (w, 0.0), (w, h - d), (w - d, h)]);
            shape(
                vec![
                    filled(front.path()),
                    filled(top.path()),
                    filled(side.path()),
                ],
                c.text(0.0, d, w - d, h),
            )
        }
        "foldedCorner" => {
            let d = (ss * c.a("adj", 16_667.0)).clamp(0.0, ss / 2.0);
            let body = c
                .pen()
                .poly(&[(0.0, 0.0), (w, 0.0), (w, h - d), (w - d, h), (0.0, h)]);
            let fold = c
                .pen()
                .poly(&[(w - d, h), (w - d + d / 5.0, h - d + d / 5.0), (w, h - d)]);
            shape(
                vec![filled(body.path()), filled(fold.path())],
                c.text(0.0, 0.0, w, h - d),
            )
        }
        "ribbon2" => ribbon(c),
        "ribbon" => {
            let (y0, y1) = (c.r.y, c.r.bottom());
            map_geom(ribbon(c), move |x, y| (x, y0 + y1 - y))
        }
        "wave" | "doubleWave" => {
            let double = name == "doubleWave";
            let max = if double { 0.125 } else { 0.2 };
            let y1 = h * c
                .a("adj1", if double { 6_250.0 } else { 12_500.0 })
                .clamp(0.0, max);
            let dx = 2.0 * w * c.a("adj2", 0.0).clamp(-0.1, 0.1);
            let (t0, t1) = (dx.min(0.0).abs(), w - dx.max(0.0));
            let (b0, b1) = (dx.max(0.0), w - dx.min(0.0).abs());
            let d = y1 * 10.0 / 3.0;
            let periods = if double { 2 } else { 1 };
            let mut p = c.pen().mv(t0, y1);
            let step = (t1 - t0) / periods as f32;
            for i in 0..periods {
                let x = t0 + step * i as f32;
                p = p.cubic(
                    x + step / 3.0,
                    y1 - d,
                    x + step * 2.0 / 3.0,
                    y1 + d,
                    x + step,
                    y1,
                );
            }
            p = p.ln(b1, h - y1);
            let step = (b1 - b0) / periods as f32;
            for i in 0..periods {
                let x = b1 - step * i as f32;
                let (yb, yd) = (h - y1, h - y1);
                p = p.cubic(
                    x - step / 3.0,
                    yb + d,
                    x - step * 2.0 / 3.0,
                    yd - d,
                    x - step,
                    yb,
                );
            }
            let p = p.close();
            shape(
                vec![filled(p.path())],
                c.text(t0.max(b0), 2.0 * y1, t1.min(b1), h - 2.0 * y1),
            )
        }
        "snip1Rect" | "round1Rect" => {
            let d = (ss * c.a("adj", 16_667.0)).clamp(0.0, ss / 2.0);
            let p = if name == "snip1Rect" {
                c.pen()
                    .poly(&[(0.0, 0.0), (w - d, 0.0), (w, d), (w, h), (0.0, h)])
            } else {
                c.pen()
                    .mv(0.0, 0.0)
                    .ln(w - d, 0.0)
                    .arc(d, d, 270.0, 90.0)
                    .ln(w, h)
                    .ln(0.0, h)
                    .close()
            };
            shape(vec![filled(p.path())], None)
        }
        "snip2SameRect" | "round2SameRect" => {
            let t = (ss * c.a("adj1", 16_667.0)).clamp(0.0, ss / 2.0);
            let b = (ss * c.a("adj2", 0.0)).clamp(0.0, ss / 2.0);
            let p = if name == "snip2SameRect" {
                c.pen().poly(&[
                    (t, 0.0),
                    (w - t, 0.0),
                    (w, t),
                    (w, h - b),
                    (w - b, h),
                    (b, h),
                    (0.0, h - b),
                    (0.0, t),
                ])
            } else {
                c.pen()
                    .mv(t, 0.0)
                    .ln(w - t, 0.0)
                    .arc(t, t, 270.0, 90.0)
                    .ln(w, h - b)
                    .arc(b, b, 0.0, 90.0)
                    .ln(b, h)
                    .arc(b, b, 90.0, 90.0)
                    .ln(0.0, t)
                    .arc(t, t, 180.0, 90.0)
                    .close()
            };
            shape(vec![filled(p.path())], None)
        }
        _ => return None,
    })
}

/// A ribbon whose middle panel is raised (`ribbon2`): tails with notched ends at both sides,
/// drawn without the rolled curls of the definition.
fn ribbon(c: &Ctx<'_>) -> Geometry {
    let (w, h) = (c.w, c.h);
    let dy = h * c.a("adj1", 16_667.0).clamp(0.0, 0.333_33);
    let half = w * c.a("adj2", 50_000.0).clamp(0.25, 0.75) / 2.0;
    let (x2, x3, wt) = (w / 2.0 - half, w / 2.0 + half, w / 8.0);
    let mid = (dy + h) / 2.0;
    let body = c.pen().poly(&[
        (0.0, dy),
        (x2, dy),
        (x2, 0.0),
        (x3, 0.0),
        (x3, dy),
        (w, dy),
        (w - wt, mid),
        (w, h),
        (x3 - wt, h),
        (x3 - wt, h - dy),
        (x2 + wt, h - dy),
        (x2 + wt, h),
        (0.0, h),
        (wt, mid),
    ]);
    let folds = c
        .pen()
        .mv(x2, dy)
        .ln(x2, h - dy)
        .ln(x2 + wt, h - dy)
        .mv(x3, dy)
        .ln(x3, h - dy)
        .ln(x3 - wt, h - dy);
    shape(
        vec![filled(body.path()), outline(folds.path())],
        c.text(x2, 0.0, x3, h - dy),
    )
}
