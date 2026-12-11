//! Shape geometry: preset shapes (`a:prstGeom`) and custom paths (`a:custGeom`) as paths in a
//! shape's box.
//!
//! Presets with their adjust values (`a:avLst/a:gd fmla="val n"`): rectangles, rounded
//! rectangles, ellipses, lines and straight connectors, elbow connectors, triangles (isosceles
//! and right), the four block arrows, chevrons and pentagons, diamonds, parallelograms,
//! trapezoids, hexagons, octagons, plus signs, and the flowchart shapes that are one of
//! those; more presets (stars, callouts, arcs, brackets, curved arrows, …) are in
//! [`super::presets`]. Any other preset draws as its box and is reported as a fallback.

use crate::verifier::xml::El;

use crate::display::{Path, PathCmd, Rect};

/// One path of a shape's geometry, in page points.
#[derive(Clone, Debug)]
pub(crate) struct GeomPath {
    pub path: Path,
    pub fill: bool,
    pub stroke: bool,
}

/// A shape's geometry and whether it is a line (stroked only, arrowheads apply).
#[derive(Clone, Debug)]
pub(crate) struct Geometry {
    pub paths: Vec<GeomPath>,
    /// The preset was not known and the box was drawn instead.
    pub fallback: Option<String>,
    /// For lines and connectors, the arrowhead anchors: the start point and the point its
    /// segment comes from, then the end point and the point its segment comes from.
    pub ends: Option<[(f32, f32); 4]>,
    /// Where the shape's text goes (the preset's text rectangle), when not its whole box.
    pub text: Option<Rect>,
}

pub(super) fn adj(geom: &El, name: &str, default: f64) -> f64 {
    geom.child("avLst")
        .and_then(|l| l.els().find(|g| g.get("name") == Some(name)))
        .and_then(|g| g.get("fmla"))
        .and_then(|f| f.strip_prefix("val "))
        .and_then(|v| v.trim().parse::<f64>().ok())
        .unwrap_or(default)
}

pub(super) fn poly(pts: &[(f32, f32)]) -> Path {
    let mut p = Path::new();
    for (i, (x, y)) in pts.iter().enumerate() {
        p = if i == 0 {
            p.move_to(*x, *y)
        } else {
            p.line_to(*x, *y)
        };
    }
    p.close()
}

pub(super) fn round_rect(r: Rect, radius: f32) -> Path {
    let rad = radius.clamp(0.0, r.w.min(r.h) / 2.0);
    if rad <= 0.0 {
        return Path::rect(r);
    }
    let k = rad * 0.552_284_8;
    let (x0, y0, x1, y1) = (r.x, r.y, r.right(), r.bottom());
    Path::new()
        .move_to(x0 + rad, y0)
        .line_to(x1 - rad, y0)
        .cubic_to(x1 - rad + k, y0, x1, y0 + rad - k, x1, y0 + rad)
        .line_to(x1, y1 - rad)
        .cubic_to(x1, y1 - rad + k, x1 - rad + k, y1, x1 - rad, y1)
        .line_to(x0 + rad, y1)
        .cubic_to(x0 + rad - k, y1, x0, y1 - rad + k, x0, y1 - rad)
        .line_to(x0, y0 + rad)
        .cubic_to(x0, y0 + rad - k, x0 + rad - k, y0, x0 + rad, y0)
        .close()
}

/// A block arrow pointing right in a `w` × `h` box at the origin; `a1` is the shaft
/// thickness (fraction of `h`), `a2` the head length (fraction of the shorter side).
fn right_arrow(w: f32, h: f32, a1: f32, a2: f32) -> Vec<(f32, f32)> {
    let head = (w.min(h) * a2).min(w);
    let t = h * a1.clamp(0.0, 1.0);
    let (y1, y2, xh) = ((h - t) / 2.0, (h + t) / 2.0, w - head);
    vec![
        (0.0, y1),
        (xh, y1),
        (xh, 0.0),
        (w, h / 2.0),
        (xh, h),
        (xh, y2),
        (0.0, y2),
    ]
}

pub(super) fn fill_path(path: Path) -> GeomPath {
    GeomPath {
        path,
        fill: true,
        stroke: true,
    }
}

/// The geometry of a shape whose box is `r`, from its `p:spPr`.
pub(crate) fn geometry(sp_pr: Option<&El>, r: Rect) -> Geometry {
    if let Some(c) = sp_pr.and_then(|s| s.child("custGeom")) {
        let paths = custom(c, r);
        if !paths.is_empty() {
            return Geometry {
                paths,
                fallback: None,
                ends: None,
                text: None,
            };
        }
    }
    let prst = sp_pr.and_then(|s| s.child("prstGeom"));
    let name = prst.and_then(|p| p.get("prst")).unwrap_or("rect");
    let g = prst.cloned().unwrap_or_default();
    preset(name, &g, r)
}

fn preset(name: &str, g: &El, r: Rect) -> Geometry {
    let (x, y, w, h) = (r.x, r.y, r.w, r.h);
    let ss = w.min(h);
    let a = |n: &str, d: f64| (adj(g, n, d) / 100_000.0) as f32;
    let at = |pts: Vec<(f32, f32)>| -> Vec<(f32, f32)> {
        pts.into_iter().map(|(px, py)| (x + px, y + py)).collect()
    };
    let one = |path: Path| Geometry {
        paths: vec![fill_path(path)],
        fallback: None,
        ends: None,
        text: None,
    };
    let line = |path: Path, ends: [(f32, f32); 4]| Geometry {
        paths: vec![GeomPath {
            path,
            fill: false,
            stroke: true,
        }],
        fallback: None,
        ends: Some(ends),
        text: None,
    };
    match name {
        "rect" | "flowChartProcess" | "flowChartPredefinedProcess" | "flowChartInternalStorage" => {
            one(Path::rect(r))
        }
        "roundRect" => one(round_rect(r, ss * a("adj", 16_667.0))),
        "flowChartAlternateProcess" => one(round_rect(r, ss * 0.1667)),
        "flowChartTerminator" => one(round_rect(r, h / 2.0)),
        "ellipse" | "flowChartConnector" => one(Path::ellipse(r)),
        "line" | "straightConnector1" => {
            let (p0, p1) = ((x, y), (x + w, y + h));
            line(
                Path::new().move_to(p0.0, p0.1).line_to(p1.0, p1.1),
                [p0, p1, p1, p0],
            )
        }
        "bentConnector2" => {
            let p = Path::new()
                .move_to(x, y)
                .line_to(x + w, y)
                .line_to(x + w, y + h);
            line(p, [(x, y), (x + w, y), (x + w, y + h), (x + w, y)])
        }
        "bentConnector3" => {
            let xm = x + w * a("adj1", 50_000.0);
            let p = Path::new()
                .move_to(x, y)
                .line_to(xm, y)
                .line_to(xm, y + h)
                .line_to(x + w, y + h);
            line(p, [(x, y), (xm, y), (x + w, y + h), (xm, y + h)])
        }
        "curvedConnector3" => {
            let xm = x + w * a("adj1", 50_000.0);
            let p = Path::new()
                .move_to(x, y)
                .cubic_to(xm, y, xm, y + h, x + w, y + h);
            line(p, [(x, y), (xm, y), (x + w, y + h), (xm, y + h)])
        }
        "triangle" | "flowChartExtract" => {
            let ax = w * a("adj", 50_000.0);
            one(poly(&at(vec![(ax, 0.0), (w, h), (0.0, h)])))
        }
        "rtTriangle" => one(poly(&at(vec![(0.0, 0.0), (w, h), (0.0, h)]))),
        "rightArrow" => one(poly(&at(right_arrow(
            w,
            h,
            a("adj1", 50_000.0),
            a("adj2", 50_000.0),
        )))),
        "leftArrow" => {
            let pts = right_arrow(w, h, a("adj1", 50_000.0), a("adj2", 50_000.0));
            one(poly(&at(pts
                .into_iter()
                .map(|(px, py)| (w - px, py))
                .collect())))
        }
        "downArrow" | "upArrow" => {
            // The right arrow in a transposed box, then swapped back.
            let pts = right_arrow(h, w, a("adj1", 50_000.0), a("adj2", 50_000.0));
            let up = name == "upArrow";
            one(poly(&at(pts
                .into_iter()
                .map(|(px, py)| (py, if up { h - px } else { px }))
                .collect())))
        }
        "chevron" => {
            let x1 = (ss * a("adj", 50_000.0)).min(w);
            one(poly(&at(vec![
                (0.0, 0.0),
                (w - x1, 0.0),
                (w, h / 2.0),
                (w - x1, h),
                (0.0, h),
                (x1, h / 2.0),
            ])))
        }
        "homePlate" | "flowChartOffpageConnector" => {
            let x1 = (ss * a("adj", 50_000.0)).min(w);
            one(poly(&at(vec![
                (0.0, 0.0),
                (w - x1, 0.0),
                (w, h / 2.0),
                (w - x1, h),
                (0.0, h),
            ])))
        }
        "diamond" | "flowChartDecision" => one(poly(&at(vec![
            (w / 2.0, 0.0),
            (w, h / 2.0),
            (w / 2.0, h),
            (0.0, h / 2.0),
        ]))),
        "parallelogram" | "flowChartInputOutput" => {
            let x1 = if name == "parallelogram" {
                (ss * a("adj", 25_000.0)).min(w)
            } else {
                w / 5.0
            };
            one(poly(&at(vec![(x1, 0.0), (w, 0.0), (w - x1, h), (0.0, h)])))
        }
        "trapezoid" => {
            let x1 = (ss * a("adj", 25_000.0)).min(w / 2.0);
            one(poly(&at(vec![(x1, 0.0), (w - x1, 0.0), (w, h), (0.0, h)])))
        }
        "hexagon" | "flowChartPreparation" => {
            let x1 = (ss * a("adj", 25_000.0)).min(w / 2.0);
            one(poly(&at(vec![
                (x1, 0.0),
                (w - x1, 0.0),
                (w, h / 2.0),
                (w - x1, h),
                (x1, h),
                (0.0, h / 2.0),
            ])))
        }
        "octagon" => {
            let c = (ss * a("adj", 29_289.0)).min(w.min(h) / 2.0);
            one(poly(&at(vec![
                (c, 0.0),
                (w - c, 0.0),
                (w, c),
                (w, h - c),
                (w - c, h),
                (c, h),
                (0.0, h - c),
                (0.0, c),
            ])))
        }
        "plus" | "mathPlus" => {
            let c = (ss * a("adj", 25_000.0)).min(w.min(h) / 2.0);
            one(poly(&at(vec![
                (c, 0.0),
                (w - c, 0.0),
                (w - c, c),
                (w, c),
                (w, h - c),
                (w - c, h - c),
                (w - c, h),
                (c, h),
                (c, h - c),
                (0.0, h - c),
                (0.0, c),
                (c, c),
            ])))
        }
        other => super::presets::preset(other, g, r).unwrap_or_else(|| Geometry {
            paths: vec![fill_path(Path::rect(r))],
            fallback: Some(other.to_string()),
            ends: None,
            text: None,
        }),
    }
}

/// `a:custGeom`: each `a:path` scaled from its own `w` × `h` into the box. Points given as
/// guide names (not numbers) end the path there.
fn custom(c: &El, r: Rect) -> Vec<GeomPath> {
    let mut out = Vec::new();
    let Some(list) = c.child("pathLst") else {
        return out;
    };
    for p in list.els().filter(|e| e.local() == "path") {
        let pw = p
            .get("w")
            .and_then(|v| v.parse::<f32>().ok())
            .unwrap_or(0.0);
        let ph = p
            .get("h")
            .and_then(|v| v.parse::<f32>().ok())
            .unwrap_or(0.0);
        let sx = if pw > 0.0 { r.w / pw } else { 1.0 / 12_700.0 };
        let sy = if ph > 0.0 { r.h / ph } else { 1.0 / 12_700.0 };
        let pt = |e: &El| -> Option<(f32, f32)> {
            let x = e.get("x")?.parse::<f32>().ok()?;
            let y = e.get("y")?.parse::<f32>().ok()?;
            Some((r.x + x * sx, r.y + y * sy))
        };
        let mut path = Path::new();
        let mut cur = (r.x, r.y);
        let mut start = cur;
        'cmds: for cmd in p.els() {
            let pts: Vec<(f32, f32)> = cmd.els().filter_map(pt).collect();
            match cmd.local() {
                "moveTo" if !pts.is_empty() => {
                    path = path.move_to(pts[0].0, pts[0].1);
                    cur = pts[0];
                    start = cur;
                }
                "lnTo" if !pts.is_empty() => {
                    path = path.line_to(pts[0].0, pts[0].1);
                    cur = pts[0];
                }
                "quadBezTo" if pts.len() >= 2 => {
                    path = path.quad_to(pts[0].0, pts[0].1, pts[1].0, pts[1].1);
                    cur = pts[1];
                }
                "cubicBezTo" if pts.len() >= 3 => {
                    path =
                        path.cubic_to(pts[0].0, pts[0].1, pts[1].0, pts[1].1, pts[2].0, pts[2].1);
                    cur = pts[2];
                }
                "arcTo" => {
                    let n = |k: &str| cmd.get(k).and_then(|v| v.parse::<f32>().ok());
                    let (Some(wr), Some(hr), Some(st), Some(sw)) =
                        (n("wR"), n("hR"), n("stAng"), n("swAng"))
                    else {
                        break 'cmds;
                    };
                    let (cmds, end) = arc(cur, wr * sx, hr * sy, st / 60_000.0, sw / 60_000.0);
                    path.cmds.extend(cmds);
                    cur = end;
                }
                "close" => {
                    path = path.close();
                    cur = start;
                }
                _ => break 'cmds,
            }
        }
        if path.cmds.len() > 1 {
            out.push(GeomPath {
                path,
                fill: p.get("fill") != Some("none"),
                stroke: !matches!(p.get("stroke"), Some("0" | "false")),
            });
        }
    }
    out
}

/// An elliptical arc from `cur` (which lies on the ellipse at `start` degrees), sweeping
/// `sweep` degrees clockwise, as cubic curves; returns the commands and the end point.
pub(super) fn arc(
    cur: (f32, f32),
    rx: f32,
    ry: f32,
    start: f32,
    sweep: f32,
) -> (Vec<PathCmd>, (f32, f32)) {
    // DrawingML angles are on the ellipse's "visual" angle; use the parametric form.
    let param = |deg: f32| {
        let t = deg.to_radians();
        (t.sin() * rx).atan2(t.cos() * ry)
    };
    let t0 = param(start);
    let (cx, cy) = (cur.0 - rx * t0.cos(), cur.1 - ry * t0.sin());
    // The end is at visual angle start + sweep: the same parametric turn only on a circle.
    let turns = (sweep / 360.0).trunc();
    let rest = sweep - turns * 360.0;
    let mut d = param(start + sweep) - t0;
    let tau = std::f32::consts::TAU;
    if rest > 0.0 && d <= 0.0 {
        d += tau;
    } else if rest < 0.0 && d >= 0.0 {
        d -= tau;
    } else if rest == 0.0 {
        d = 0.0;
    }
    let t1 = t0 + d + turns * tau;
    let n = (((t1 - t0).abs().to_degrees() / 90.0).ceil() as usize).max(1);
    let dt = (t1 - t0) / n as f32;
    let k = 4.0 / 3.0 * (dt / 4.0).tan();
    let mut out = Vec::with_capacity(n);
    let mut a = t0;
    let mut end = cur;
    for _ in 0..n {
        let b = a + dt;
        let (ca, sa, cb, sb) = (a.cos(), a.sin(), b.cos(), b.sin());
        let p1 = (cx + rx * (ca - k * sa), cy + ry * (sa + k * ca));
        let p2 = (cx + rx * (cb + k * sb), cy + ry * (sb - k * cb));
        end = (cx + rx * cb, cy + ry * sb);
        out.push(PathCmd::CubicTo(p1.0, p1.1, p2.0, p2.1, end.0, end.1));
        a = b;
    }
    (out, end)
}
