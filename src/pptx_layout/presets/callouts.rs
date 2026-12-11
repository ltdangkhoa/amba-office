//! Callouts: wedge callouts (rectangle, rounded rectangle, ellipse, cloud) whose tail tip is
//! `adj1`/`adj2` (offsets from the centre, fractions of the width and height), the line
//! callouts (`callout1..3`, `borderCallout1..3`, `accentCallout1..3`,
//! `accentBorderCallout1..3`) with their leader lines, and the cloud itself.

use super::{fill_only, filled, map_path, outline, shape, Ctx, Pen};
use crate::display::{Path, Rect};
use crate::pptx_layout::geom::Geometry;

pub(super) fn preset(name: &str, c: &Ctx<'_>) -> Option<Geometry> {
    let (w, h) = (c.w, c.h);
    let tip = || {
        (
            w / 2.0 + w * c.a("adj1", -20_833.0),
            h / 2.0 + h * c.a("adj2", 62_500.0),
        )
    };
    Some(match name {
        "wedgeRectCallout" => shape(vec![filled(wedge_rect(c, tip(), 0.0))], None),
        "wedgeRoundRectCallout" => {
            let rad = c.ss * c.a("adj3", 16_667.0).clamp(0.0, 0.5);
            shape(vec![filled(wedge_rect(c, tip(), rad))], None)
        }
        "wedgeEllipseCallout" => {
            let (cx, cy, rx, ry) = (w / 2.0, h / 2.0, w / 2.0, h / 2.0);
            let (tx, ty) = tip();
            let phi = (ty - cy).atan2(tx - cx).to_degrees();
            let (sx, sy) = Pen::on_ellipse(cx, cy, rx, ry, phi + 11.0);
            let p = c
                .pen()
                .mv(sx, sy)
                .arc(rx, ry, phi + 11.0, 338.0)
                .ln(tx, ty)
                .close()
                .path();
            let k = std::f32::consts::FRAC_1_SQRT_2;
            shape(
                vec![filled(p)],
                c.text(cx - rx * k, cy - ry * k, cx + rx * k, cy + ry * k),
            )
        }
        "cloud" => shape(vec![filled(cloud(c))], cloud_text(c)),
        "cloudCallout" => {
            let (tx, ty) = tip();
            let mut paths = vec![filled(cloud(c))];
            let (dx, dy) = ((tx - w / 2.0) / (w / 2.0), (ty - h / 2.0) / (h / 2.0));
            let len = dx.hypot(dy);
            if len > 1.0 {
                // From the cloud's edge towards the tip: three bubbles, growing smaller.
                let (ex, ey) = (w / 2.0 + w / 2.0 * dx / len, h / 2.0 + h / 2.0 * dy / len);
                for (t, r) in [(1.0, 1.0 / 30.0), (0.6, 1.0 / 16.0), (0.25, 1.0 / 10.0)] {
                    let (bx, by) = (ex + (tx - ex) * t, ey + (ty - ey) * t);
                    let r = c.ss * r;
                    paths.push(filled(c.pen().ellipse(bx, by, r, r, false).path()));
                }
            }
            shape(paths, cloud_text(c))
        }
        _ => return line_callout(name, c),
    })
}

/// A rectangle (corners rounded by `rad`) with a wedge on the side facing `tip`.
fn wedge_rect(c: &Ctx<'_>, tip: (f32, f32), rad: f32) -> Path {
    let (w, h) = (c.w, c.h);
    let (dx, dy) = (tip.0 - w / 2.0, tip.1 - h / 2.0);
    let horizontal = (dx * h).abs() > (dy * w).abs();
    let (x1, x2) = if dx > 0.0 {
        (w * 7.0 / 12.0, w * 10.0 / 12.0)
    } else {
        (w * 2.0 / 12.0, w * 5.0 / 12.0)
    };
    let (y1, y2) = if dy > 0.0 {
        (h * 7.0 / 12.0, h * 10.0 / 12.0)
    } else {
        (h * 2.0 / 12.0, h * 5.0 / 12.0)
    };
    let (top, bottom) = (!horizontal && dy < 0.0, !horizontal && dy >= 0.0);
    let (left, right) = (horizontal && dx < 0.0, horizontal && dx >= 0.0);
    let mut p = c.pen().mv(rad, 0.0);
    if top {
        p = p.ln(x1, 0.0).ln(tip.0, tip.1).ln(x2, 0.0);
    }
    p = p.ln(w - rad, 0.0).arc(rad, rad, 270.0, 90.0);
    if right {
        p = p.ln(w, y1).ln(tip.0, tip.1).ln(w, y2);
    }
    p = p.ln(w, h - rad).arc(rad, rad, 0.0, 90.0);
    if bottom {
        p = p.ln(x2, h).ln(tip.0, tip.1).ln(x1, h);
    }
    p = p.ln(rad, h).arc(rad, rad, 90.0, 90.0);
    if left {
        p = p.ln(0.0, y2).ln(tip.0, tip.1).ln(0.0, y1);
    }
    p.ln(0.0, rad).arc(rad, rad, 180.0, 90.0).close().path()
}

/// The cloud outline of the preset definition (a 43 200 × 43 200 path of eleven arcs).
fn cloud(c: &Ctx<'_>) -> Path {
    const ARCS: [(f32, f32, f32, f32); 11] = [
        (6753.0, 9190.0, -11_429_249.0, 7_426_832.0),
        (5333.0, 7267.0, -8_646_143.0, 5_396_714.0),
        (4365.0, 5945.0, -8_748_475.0, 5_983_381.0),
        (4857.0, 6595.0, -7_859_164.0, 7_034_504.0),
        (5333.0, 7273.0, -4_722_533.0, 6_541_615.0),
        (6775.0, 9220.0, -2_776_035.0, 7_816_140.0),
        (5785.0, 7867.0, 37_501.0, 6_842_000.0),
        (6752.0, 9215.0, 1_347_096.0, 6_910_353.0),
        (7720.0, 10_543.0, 3_974_558.0, 4_542_661.0),
        (4360.0, 5918.0, -16_496_525.0, 8_804_134.0),
        (4345.0, 5945.0, -14_809_710.0, 9_151_131.0),
    ];
    // Arc angles are in the path's own square space: draw there, then stretch to the box.
    let mut p = Pen::new(Rect::new(0.0, 0.0, 43_200.0, 43_200.0)).mv(3900.0, 14_370.0);
    for (wr, hr, st, sw) in ARCS {
        p = p.arc(wr, hr, st / 60_000.0, sw / 60_000.0);
    }
    let (r, k) = (c.r, 1.0 / 43_200.0);
    map_path(p.close().path(), |x, y| {
        (r.x + x * k * r.w, r.y + y * k * r.h)
    })
}

fn cloud_text(c: &Ctx<'_>) -> Option<Rect> {
    let (kx, ky) = (c.w / 21_600.0, c.h / 21_600.0);
    c.text(2977.0 * kx, 3262.0 * ky, 17_087.0 * kx, 17_337.0 * ky)
}

/// Line callouts: a box (outlined for `border*`) and a leader through one to three bends;
/// `accent*` adds a bar at the leader's start.
fn line_callout(name: &str, c: &Ctx<'_>) -> Option<Geometry> {
    let (border, accent, rest) = if let Some(r) = name.strip_prefix("accentBorderCallout") {
        (true, true, r)
    } else if let Some(r) = name.strip_prefix("accentCallout") {
        (false, true, r)
    } else if let Some(r) = name.strip_prefix("borderCallout") {
        (true, false, r)
    } else {
        (false, false, name.strip_prefix("callout")?)
    };
    let defaults: &[f64] = match rest {
        "1" => &[18_750.0, -8_333.0, 112_500.0, -38_333.0],
        "2" => &[
            18_750.0, -8_333.0, 18_750.0, -16_667.0, 112_500.0, -46_667.0,
        ],
        "3" => &[
            18_750.0, -8_333.0, 18_750.0, -16_667.0, 100_000.0, -16_667.0, 112_963.0, -8_333.0,
        ],
        _ => return None,
    };
    let pts: Vec<(f32, f32)> = defaults
        .chunks(2)
        .enumerate()
        .map(|(i, d)| {
            let y = c.h * c.a(&format!("adj{}", 2 * i + 1), d[0]);
            let x = c.w * c.a(&format!("adj{}", 2 * i + 2), d[1]);
            (x, y)
        })
        .collect();
    let rect = c
        .pen()
        .poly(&[(0.0, 0.0), (c.w, 0.0), (c.w, c.h), (0.0, c.h)])
        .path();
    let mut paths = vec![if border {
        filled(rect)
    } else {
        fill_only(rect)
    }];
    if accent {
        let x = pts[0].0;
        paths.push(outline(c.pen().mv(x, 0.0).ln(x, c.h).path()));
    }
    let mut leader = c.pen().mv(pts[0].0, pts[0].1);
    for (x, y) in &pts[1..] {
        leader = leader.ln(*x, *y);
    }
    paths.push(outline(leader.path()));
    Some(shape(paths, None))
}
