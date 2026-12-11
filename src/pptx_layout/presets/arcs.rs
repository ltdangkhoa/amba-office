//! Arcs and rings: arc, pie, chord, block arc, donut, the "no" symbol, and the brackets and
//! braces (single and paired).

use super::{fill_only, filled, map_path, outline, shape, Ctx, Pen};
use crate::display::{Path, Rect};
use crate::pptx_layout::geom::{round_rect, Geometry};

/// Clockwise sweep from `st` to `en` degrees, in (0, 360].
fn sweep(st: f32, en: f32) -> f32 {
    let s = (en - st).rem_euclid(360.0);
    if s <= 0.0 {
        360.0
    } else {
        s
    }
}

pub(super) fn preset(name: &str, c: &Ctx<'_>) -> Option<Geometry> {
    let (w, h, ss) = (c.w, c.h, c.ss);
    let (hc, vc, rx, ry) = (w / 2.0, h / 2.0, w / 2.0, h / 2.0);
    let at = |deg: f32| Pen::on_ellipse(hc, vc, rx, ry, deg);
    Some(match name {
        "arc" | "pie" | "chord" => {
            let (d1, d2) = match name {
                "arc" => (16_200_000.0, 0.0),
                "pie" => (0.0, 16_200_000.0),
                _ => (2_700_000.0, 16_200_000.0),
            };
            let (st, en) = (c.deg("adj1", d1), c.deg("adj2", d2));
            let sw = sweep(st, en);
            let (sx, sy) = at(st);
            let curve = |p: Pen| p.mv(sx, sy).arc(rx, ry, st, sw);
            let wedge = curve(c.pen()).ln(hc, vc).close().path();
            match name {
                "arc" => shape(vec![fill_only(wedge), outline(curve(c.pen()).path())], None),
                "pie" => shape(vec![filled(wedge)], None),
                _ => shape(vec![filled(curve(c.pen()).close().path())], None),
            }
        }
        "blockArc" => {
            let (st, en) = (c.deg("adj1", 10_800_000.0), c.deg("adj2", 0.0));
            let d = ss * c.a("adj3", 25_000.0).clamp(0.0, 0.5);
            let (irx, iry) = ((rx - d).max(0.0), (ry - d).max(0.0));
            let sw = sweep(st, en);
            let (sx, sy) = at(st);
            let (ix, iy) = Pen::on_ellipse(hc, vc, irx, iry, en);
            let p = c
                .pen()
                .mv(sx, sy)
                .arc(rx, ry, st, sw)
                .ln(ix, iy)
                .arc(irx, iry, en, -sw)
                .close()
                .path();
            shape(vec![filled(p)], None)
        }
        "donut" => {
            let d = ss * c.a("adj", 25_000.0).clamp(0.0, 0.5);
            let p = c
                .pen()
                .ellipse(hc, vc, rx, ry, false)
                .ellipse(hc, vc, (rx - d).max(0.0), (ry - d).max(0.0), true)
                .path();
            let k = std::f32::consts::FRAC_1_SQRT_2;
            shape(
                vec![filled(p)],
                c.text(hc - rx * k, vc - ry * k, hc + rx * k, vc + ry * k),
            )
        }
        "noSmoking" => {
            // On a unit circle (a 2 × 2 box), then stretched to the shape's box.
            let t = (c.a("adj", 18_750.0) * 2.0).clamp(0.0, 1.0);
            let ri = 1.0 - t;
            let delta = (t / 2.0 / ri.max(1e-6))
                .clamp(-1.0, 1.0)
                .asin()
                .to_degrees();
            let mut p = Pen::new(Rect::new(0.0, 0.0, 2.0, 2.0)).ellipse(1.0, 1.0, 1.0, 1.0, false);
            if ri > 0.0 {
                for st in [225.0 - delta, 45.0 - delta] {
                    let (x, y) = Pen::on_ellipse(1.0, 1.0, ri, ri, st);
                    p = p.mv(x, y).arc(ri, ri, st, -(180.0 - 2.0 * delta)).close();
                }
            }
            let r = c.r;
            let path = map_path(p.path(), |x, y| (r.x + x * rx, r.y + y * ry));
            shape(vec![filled(path)], None)
        }
        "leftBracket" | "rightBracket" => {
            let y1 = (ss * c.a("adj", 8_333.0)).clamp(0.0, h / 2.0);
            let curve = |p: Pen| {
                p.mv(w, h)
                    .arc(w, y1, 90.0, 90.0)
                    .ln(0.0, y1)
                    .arc(w, y1, 180.0, 90.0)
            };
            let paths = vec![
                fill_only(curve(c.pen()).close().path()),
                outline(curve(c.pen()).path()),
            ];
            mirrored(c, shape(paths, None), name == "rightBracket")
        }
        "leftBrace" | "rightBrace" => {
            let y3 = h * c.a("adj2", 50_000.0).clamp(0.0, 1.0);
            let y1 = (ss * c.a("adj1", 8_333.0)).clamp(0.0, y3.min(h - y3) / 2.0);
            let curve = |p: Pen| {
                p.mv(w, h)
                    .arc(w / 2.0, y1, 90.0, 90.0)
                    .ln(w / 2.0, y3 + y1)
                    .arc(w / 2.0, y1, 0.0, -90.0)
                    .arc(w / 2.0, y1, 90.0, -90.0)
                    .ln(w / 2.0, y1)
                    .arc(w / 2.0, y1, 180.0, 90.0)
            };
            let paths = vec![
                fill_only(curve(c.pen()).close().path()),
                outline(curve(c.pen()).path()),
            ];
            mirrored(c, shape(paths, None), name == "rightBrace")
        }
        "bracketPair" => {
            let rad = (ss * c.a("adj", 16_667.0)).clamp(0.0, ss / 2.0);
            let left = c
                .pen()
                .mv(rad, h)
                .arc(rad, rad, 90.0, 90.0)
                .ln(0.0, rad)
                .arc(rad, rad, 180.0, 90.0);
            let both = left
                .mv(w - rad, 0.0)
                .arc(rad, rad, 270.0, 90.0)
                .ln(w, h - rad)
                .arc(rad, rad, 0.0, 90.0);
            let paths = vec![fill_only(round_rect(c.r, rad)), outline(both.path())];
            let i = rad * 0.29;
            shape(paths, c.text(i, i, w - i, h - i))
        }
        "bracePair" => {
            let d = (ss * c.a("adj", 8_333.0)).clamp(0.0, ss / 4.0);
            let left = |p: Pen| {
                p.arc(d, d, 90.0, 90.0)
                    .ln(d, vc + d)
                    .arc(d, d, 0.0, -90.0)
                    .arc(d, d, 90.0, -90.0)
                    .ln(d, d)
                    .arc(d, d, 180.0, 90.0)
            };
            let right = |p: Pen| {
                p.arc(d, d, 270.0, 90.0)
                    .ln(w - d, vc - d)
                    .arc(d, d, 180.0, -90.0)
                    .arc(d, d, 270.0, -90.0)
                    .ln(w - d, h - d)
                    .arc(d, d, 0.0, 90.0)
            };
            let fill = right(left(c.pen().mv(2.0 * d, h)).ln(w - 2.0 * d, 0.0)).close();
            let strokes = right(left(c.pen().mv(2.0 * d, h)).mv(w - 2.0 * d, 0.0));
            let paths = vec![fill_only(fill.path()), outline(strokes.path())];
            let i = d * 2.0;
            shape(paths, c.text(i, i * 0.5, w - i, h - i * 0.5))
        }
        _ => return None,
    })
}

/// The geometry, mirrored left to right when `flip`.
fn mirrored(c: &Ctx<'_>, g: Geometry, flip: bool) -> Geometry {
    if !flip {
        return g;
    }
    let (x0, x1) = (c.r.x, c.r.right());
    let flip_path = |p: Path| map_path(p, |x, y| (x0 + x1 - x, y));
    Geometry {
        paths: g
            .paths
            .into_iter()
            .map(|gp| super::GeomPath {
                path: flip_path(gp.path),
                ..gp
            })
            .collect(),
        ..g
    }
}
