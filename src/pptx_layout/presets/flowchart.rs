//! The flowchart shapes not already drawn as a simpler shape in [`super::super::geom`].

use super::{filled, outline, shape, Ctx};
use crate::pptx_layout::geom::Geometry;

pub(super) fn preset(name: &str, c: &Ctx<'_>) -> Option<Geometry> {
    let (w, h) = (c.w, c.h);
    let (hc, vc) = (w / 2.0, h / 2.0);
    let one = |pts: &[(f32, f32)]| shape(vec![filled(c.pen().poly(pts).path())], None);
    Some(match name {
        "flowChartDocument" => {
            let (kx, ky) = (w / 21_600.0, h / 21_600.0);
            let p = c
                .pen()
                .mv(0.0, 0.0)
                .ln(w, 0.0)
                .ln(w, 17_322.0 * ky)
                .cubic(
                    10_800.0 * kx,
                    17_322.0 * ky,
                    10_800.0 * kx,
                    23_922.0 * ky,
                    0.0,
                    20_172.0 * ky,
                )
                .close();
            shape(vec![filled(p.path())], c.text(0.0, 0.0, w, 17_322.0 * ky))
        }
        "flowChartMultidocument" => {
            // Three pages, each 86 % × 83 % of the box, stepped up and to the right.
            let (pw, ph) = (w * 0.86, h * 0.83);
            let (sx, sy) = ((w - pw) / 2.0, (h - ph) / 2.0);
            let paths = (0..3)
                .rev()
                .map(|i| {
                    let (ox, oy) = (sx * i as f32, h - ph - sy * i as f32);
                    let p = c
                        .pen()
                        .mv(ox, oy)
                        .ln(ox + pw, oy)
                        .ln(ox + pw, oy + ph * 0.86)
                        .cubic(
                            ox + pw / 2.0,
                            oy + ph * 0.86,
                            ox + pw / 2.0,
                            oy + ph * 1.1,
                            ox,
                            oy + ph * 0.93,
                        )
                        .close();
                    filled(p.path())
                })
                .collect();
            shape(paths, c.text(0.0, h - ph, pw, h - ph * 0.14))
        }
        "flowChartManualInput" => one(&[(0.0, h / 5.0), (w, 0.0), (w, h), (0.0, h)]),
        "flowChartManualOperation" => one(&[(0.0, 0.0), (w, 0.0), (w * 0.8, h), (w * 0.2, h)]),
        "flowChartPunchedCard" => {
            one(&[(0.0, h / 5.0), (w / 5.0, 0.0), (w, 0.0), (w, h), (0.0, h)])
        }
        "flowChartPunchedTape" => {
            let (rx, ry) = (w / 4.0, h / 10.0);
            let p = c
                .pen()
                .mv(0.0, ry)
                .arc(rx, ry, 180.0, -180.0)
                .arc(rx, ry, 180.0, 180.0)
                .ln(w, h - ry)
                .arc(rx, ry, 0.0, -180.0)
                .arc(rx, ry, 0.0, 180.0)
                .close();
            shape(vec![filled(p.path())], c.text(0.0, h / 5.0, w, h * 0.8))
        }
        "flowChartSummingJunction" | "flowChartOr" => {
            let circle = c.pen().ellipse(hc, vc, hc, vc, false).path();
            let lines = if name == "flowChartOr" {
                c.pen().mv(hc, 0.0).ln(hc, h).mv(0.0, vc).ln(w, vc)
            } else {
                let (dx, dy) = (
                    hc * std::f32::consts::FRAC_1_SQRT_2,
                    vc * std::f32::consts::FRAC_1_SQRT_2,
                );
                c.pen()
                    .mv(hc - dx, vc - dy)
                    .ln(hc + dx, vc + dy)
                    .mv(hc + dx, vc - dy)
                    .ln(hc - dx, vc + dy)
            };
            shape(vec![filled(circle), outline(lines.path())], None)
        }
        "flowChartCollate" => one(&[(0.0, 0.0), (w, 0.0), (hc, vc), (w, h), (0.0, h), (hc, vc)]),
        "flowChartSort" => {
            let d = c
                .pen()
                .poly(&[(hc, 0.0), (w, vc), (hc, h), (0.0, vc)])
                .path();
            let line = c.pen().mv(0.0, vc).ln(w, vc).path();
            shape(vec![filled(d), outline(line)], None)
        }
        "flowChartMerge" => one(&[(0.0, 0.0), (w, 0.0), (hc, h)]),
        "flowChartOfflineStorage" => {
            let t = c.pen().poly(&[(0.0, 0.0), (w, 0.0), (hc, h)]).path();
            let line = c.pen().mv(w * 0.4, h * 0.8).ln(w * 0.6, h * 0.8).path();
            shape(vec![filled(t), outline(line)], None)
        }
        "flowChartOnlineStorage" => {
            let rx = w / 6.0;
            let p = c
                .pen()
                .mv(rx, 0.0)
                .ln(w, 0.0)
                .arc(rx, vc, 270.0, -180.0)
                .ln(rx, h)
                .arc(rx, vc, 90.0, 180.0)
                .close();
            shape(vec![filled(p.path())], c.text(rx, 0.0, w - rx, h))
        }
        "flowChartDelay" => {
            let p = c
                .pen()
                .mv(0.0, 0.0)
                .ln(hc, 0.0)
                .arc(hc, vc, 270.0, 180.0)
                .ln(0.0, h)
                .close();
            shape(
                vec![filled(p.path())],
                c.text(0.0, h * 0.15, w * 0.85, h * 0.85),
            )
        }
        "flowChartDisplay" => {
            let rx = w / 6.0;
            let p = c
                .pen()
                .mv(0.0, vc)
                .ln(rx, 0.0)
                .ln(w - rx, 0.0)
                .arc(rx, vc, 270.0, 180.0)
                .ln(rx, h)
                .close();
            shape(vec![filled(p.path())], c.text(rx, 0.0, w - rx, h))
        }
        "flowChartMagneticTape" => {
            let ang = h.atan2(w).to_degrees();
            let t = ang.to_radians();
            // The end of the arc at `ang` (a visual angle on the circle's ellipse).
            let k = (hc * vc) / ((vc * t.cos()).hypot(hc * t.sin())).max(1e-6);
            let ib = vc + k * t.sin();
            let p = c
                .pen()
                .mv(hc, h)
                .arc(hc, vc, 90.0, 90.0)
                .arc(hc, vc, 180.0, 90.0)
                .arc(hc, vc, 270.0, 90.0)
                .arc(hc, vc, 0.0, ang)
                .ln(w, ib)
                .ln(w, h)
                .close();
            let i = std::f32::consts::FRAC_1_SQRT_2;
            shape(
                vec![filled(p.path())],
                c.text(hc - hc * i, vc - vc * i, hc + hc * i, vc + vc * i),
            )
        }
        "flowChartMagneticDisk" => {
            let ry = h / 6.0;
            let body = c
                .pen()
                .mv(0.0, ry)
                .arc(hc, ry, 180.0, 180.0)
                .ln(w, h - ry)
                .arc(hc, ry, 0.0, 180.0)
                .close();
            let rim = c.pen().mv(w, ry).arc(hc, ry, 0.0, 180.0);
            shape(
                vec![filled(body.path()), outline(rim.path())],
                c.text(0.0, 2.0 * ry, w, h - ry),
            )
        }
        "flowChartMagneticDrum" => {
            let rx = w / 6.0;
            let body = c
                .pen()
                .mv(rx, 0.0)
                .ln(w - rx, 0.0)
                .arc(rx, vc, 270.0, 180.0)
                .ln(rx, h)
                .arc(rx, vc, 90.0, 180.0)
                .close();
            let rim = c.pen().mv(w - rx, h).arc(rx, vc, 90.0, 180.0);
            shape(
                vec![filled(body.path()), outline(rim.path())],
                c.text(rx, 0.0, w - 2.0 * rx, h),
            )
        }
        _ => return None,
    })
}
