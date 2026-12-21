//! Shape effects: the outer shadow (`a:outerShdw`) of a shape's own `a:effectLst`, or of the
//! theme effect style its `p:style/a:effectRef` names. An empty `a:effectLst` means no
//! effects. Distance, direction, blur, colour with alpha, the `sx`/`sy` scale and its `algn`
//! anchor are drawn; skew (`kx`/`ky`), glow, soft edges, inner shadows and reflections are not.
//!
//! The shadow follows ECMA-376 §20.1.8.49: `blurRad` is the blur radius in EMU (the list's
//! blur distance, a Gaussian of σ = radius / 2 in every painter), `dist` and `dir` the offset,
//! `algn` the anchor of a scaled shadow; a colour without `a:alpha` is opaque. The shadow is
//! drawn before the fill, so it shows only where the fill does not cover it.
//!
//! 3D (`a:sp3d` with `a:scene3d`) is approximated for the front cameras only
//! (`orthographicFront`, or no `a:scene3d`, with no camera rotation); any other camera, depth,
//! extrusion and material stay undrawn:
//! - `contourW` / `a:contourClr`: a band of that width in that colour around the outline,
//!   outside the shape (a stroke twice as wide under the fill); the shadow is cast by the shape
//!   grown by the band.
//! - `a:bevelT` with a width: a light band of that width inside the edges facing the light
//!   rig's direction (`a:lightRig/@dir`, top-left for `t`) and a darker one inside the
//!   opposite edges, whatever the bevel's preset. Bottom bevels are not drawn.

use crate::color::Rgba;
use crate::display::{
    Affine, DisplayListBuilder, FillRule, LineCap, LineJoin, Path, PathCmd, Rect, Stroke,
};
use crate::verifier::xml::El;

use super::style::num_attr;
use super::theme::Colors;

/// An outer shadow, lengths in EMU and angles in degrees.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct OuterShadow {
    pub dist: f32,
    pub dir: f32,
    pub blur: f32,
    pub color: Rgba,
    pub sx: f32,
    pub sy: f32,
    /// The scale's anchor as fractions of the box (`algn`, default bottom centre).
    pub anchor: (f32, f32),
    /// The offset turns with the shape (`rotWithShape`, default true).
    pub rot_with_shape: bool,
}

/// The outer shadow from the nearest `spPr` with an effect list, else the theme effect style
/// of `style`'s `a:effectRef`.
pub(crate) fn outer_shadow(
    sp_prs: &[&El],
    style: Option<&El>,
    colors: &Colors<'_>,
) -> Option<OuterShadow> {
    for s in sp_prs {
        if let Some(list) = s.child("effectLst") {
            return read(list, colors);
        }
        if s.child("effectDag").is_some() {
            return None;
        }
    }
    let r = style?.child("effectRef")?;
    let idx: usize = r.get("idx")?.parse().ok()?;
    let style = colors.theme.fmt.effects.get(idx.checked_sub(1)?)?;
    let c = colors.with_ph(colors.child_color(r));
    read(style.child("effectLst")?, &c)
}

fn read(list: &El, colors: &Colors<'_>) -> Option<OuterShadow> {
    let o = list.child("outerShdw")?;
    let n = |k: &str, d: f64| num_attr(o, k).unwrap_or(d) as f32;
    let anchor = match o.get("algn").unwrap_or("b") {
        "tl" => (0.0, 0.0),
        "t" => (0.5, 0.0),
        "tr" => (1.0, 0.0),
        "l" => (0.0, 0.5),
        "ctr" => (0.5, 0.5),
        "r" => (1.0, 0.5),
        "bl" => (0.0, 1.0),
        "br" => (1.0, 1.0),
        _ => (0.5, 1.0),
    };
    let sh = OuterShadow {
        dist: n("dist", 0.0).max(0.0),
        dir: n("dir", 0.0) / 60_000.0,
        blur: n("blurRad", 0.0).max(0.0),
        color: colors.child_color(o).unwrap_or(Rgba(0x0000_00FF)),
        sx: n("sx", 100_000.0) / 100_000.0,
        sy: n("sy", 100_000.0) / 100_000.0,
        anchor,
        rot_with_shape: !matches!(o.get("rotWithShape"), Some("0" | "false")),
    };
    (sh.color.a() > 0).then_some(sh)
}

impl OuterShadow {
    /// Draws the shadow of `paths` (in the box `r`) under the shape about to be drawn.
    /// `ctm` is the transform in force (the shape's turn included); `scale` maps EMU to the
    /// current units; `grow` (current units) widens the casting shape on every side about the
    /// box's centre (a 3D contour around it).
    pub(crate) fn paint(
        &self,
        b: &mut DisplayListBuilder,
        paths: &[&Path],
        r: Rect,
        ctm: Affine,
        scale: f32,
        grow: f32,
    ) {
        let d = self.dist * scale;
        let (s, c) = self.dir.to_radians().sin_cos();
        let (mut dx, mut dy) = (d * c, d * s);
        if !self.rot_with_shape {
            // Fixed on the page: undo the turn (and flips) in force.
            let det = ctm.a * ctm.d - ctm.b * ctm.c;
            if det.abs() > 1e-6 {
                let (px, py) = (dx, dy);
                dx = (ctm.d * px - ctm.c * py) / det;
                dy = (-ctm.b * px + ctm.a * py) / det;
            }
        }
        let (ax, ay) = (r.x + self.anchor.0 * r.w, r.y + self.anchor.1 * r.h);
        let (cx, cy) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
        let g = grow.max(0.0);
        let (gx, gy) = (
            if r.w > 0.0 {
                (r.w + 2.0 * g) / r.w
            } else {
                1.0
            },
            if r.h > 0.0 {
                (r.h + 2.0 * g) / r.h
            } else {
                1.0
            },
        );
        let scaled = |p: &Path| -> Path {
            if self.sx == 1.0 && self.sy == 1.0 && g == 0.0 {
                return p.clone();
            }
            let m = |x: f32, y: f32| {
                let (x, y) = (cx + (x - cx) * gx, cy + (y - cy) * gy);
                (ax + (x - ax) * self.sx, ay + (y - ay) * self.sy)
            };
            let cmds = p
                .cmds
                .iter()
                .map(|cmd| match *cmd {
                    PathCmd::MoveTo(x, y) => {
                        let (x, y) = m(x, y);
                        PathCmd::MoveTo(x, y)
                    }
                    PathCmd::LineTo(x, y) => {
                        let (x, y) = m(x, y);
                        PathCmd::LineTo(x, y)
                    }
                    PathCmd::QuadTo(x1, y1, x, y) => {
                        let ((x1, y1), (x, y)) = (m(x1, y1), m(x, y));
                        PathCmd::QuadTo(x1, y1, x, y)
                    }
                    PathCmd::CubicTo(x1, y1, x2, y2, x, y) => {
                        let ((x1, y1), (x2, y2), (x, y)) = (m(x1, y1), m(x2, y2), m(x, y));
                        PathCmd::CubicTo(x1, y1, x2, y2, x, y)
                    }
                    PathCmd::Close => PathCmd::Close,
                })
                .collect();
            Path { cmds }
        };
        for p in paths {
            b.shadow(
                scaled(p),
                FillRule::NonZero,
                (dx, dy),
                self.blur * scale,
                self.color,
            );
        }
    }
}

/// The front-camera approximation of a shape's `a:sp3d` (see the module docs), lengths in
/// EMU.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Solid3d {
    /// Contour width and colour.
    pub contour: Option<(f32, Rgba)>,
    /// Top bevel width.
    pub bevel: Option<f32>,
    /// Unit direction the bevel's light band faces (`(-1, -1)`-ish: top-left).
    pub light: (f32, f32),
}

/// The 3D look of the nearest `spPr` with an `a:sp3d`, when its camera looks straight on.
pub(crate) fn solid_3d(sp_prs: &[&El], colors: &Colors<'_>) -> Option<Solid3d> {
    let pr = sp_prs.iter().find(|s| s.child("sp3d").is_some())?;
    let sp3d = pr.child("sp3d")?;
    let scene = pr.child("scene3d");
    if let Some(camera) = scene.and_then(|s| s.child("camera")) {
        let front = matches!(camera.get("prst"), Some("orthographicFront"));
        let turned = camera.child("rot").is_some_and(|r| {
            ["lat", "lon", "rev"]
                .iter()
                .any(|k| num_attr(r, k).is_some_and(|v| v != 0.0))
        });
        if !front || turned {
            return None;
        }
    }
    let contour = num_attr(sp3d, "contourW")
        .map(|w| w as f32)
        .filter(|w| *w > 0.0)
        .and_then(|w| {
            let c = colors.child_color(sp3d.child("contourClr")?)?;
            (c.a() > 0).then_some((w, c))
        });
    let bevel = sp3d.child("bevelT").and_then(|b| {
        let w = num_attr(b, "w").unwrap_or(76_200.0) as f32;
        let h = num_attr(b, "h").unwrap_or(76_200.0) as f32;
        (w > 0.0 && h > 0.0).then_some(w)
    });
    let dir = scene
        .and_then(|s| s.child("lightRig"))
        .and_then(|l| l.get("dir"))
        .unwrap_or("t");
    let light = match dir {
        "tr" => (1.0, -1.0),
        "r" | "br" => (1.0, 1.0),
        "b" => (1.0, 1.0),
        "bl" => (-1.0, 1.0),
        _ => (-1.0, -1.0),
    };
    (contour.is_some() || bevel.is_some()).then_some(Solid3d {
        contour,
        bevel,
        light,
    })
}

/// `p` moved by (`dx`, `dy`).
fn shifted(p: &Path, dx: f32, dy: f32) -> Vec<PathCmd> {
    p.cmds
        .iter()
        .map(|c| match *c {
            PathCmd::MoveTo(x, y) => PathCmd::MoveTo(x + dx, y + dy),
            PathCmd::LineTo(x, y) => PathCmd::LineTo(x + dx, y + dy),
            PathCmd::QuadTo(x1, y1, x, y) => PathCmd::QuadTo(x1 + dx, y1 + dy, x + dx, y + dy),
            PathCmd::CubicTo(x1, y1, x2, y2, x, y) => {
                PathCmd::CubicTo(x1 + dx, y1 + dy, x2 + dx, y2 + dy, x + dx, y + dy)
            }
            PathCmd::Close => PathCmd::Close,
        })
        .collect()
}

/// Light band of a top bevel: white at this alpha.
const BEVEL_LIGHT: Rgba = Rgba(0xFFFF_FF59);
/// Dark band of a top bevel: black at this alpha.
const BEVEL_DARK: Rgba = Rgba(0x0000_0033);

impl Solid3d {
    /// The contour band's width in current units (`scale` maps EMU to them).
    pub(crate) fn grow(&self, scale: f32) -> f32 {
        self.contour.map_or(0.0, |(w, _)| w * scale)
    }

    /// The contour around `paths`, drawn before their fill.
    pub(crate) fn paint_contour(&self, b: &mut DisplayListBuilder, paths: &[&Path], scale: f32) {
        let Some((w, color)) = self.contour else {
            return;
        };
        let mut stroke = Stroke::new(2.0 * w * scale);
        stroke.join = LineJoin::Round;
        stroke.cap = LineCap::Round;
        for p in paths {
            b.stroke_path((*p).clone(), stroke.clone(), color);
        }
    }

    /// The bevel's light and dark bands inside `paths` (in the box `r`), drawn after their
    /// fill: each path minus itself moved by the band width, clipped to the path.
    pub(crate) fn paint_bevel(
        &self,
        b: &mut DisplayListBuilder,
        paths: &[&Path],
        r: Rect,
        scale: f32,
    ) {
        let Some(w) = self.bevel else {
            return;
        };
        let d = (w * scale).min(r.w.min(r.h) / 4.0);
        if d <= 0.0 {
            return;
        }
        let (lx, ly) = self.light;
        for p in paths {
            b.push_clip_path((*p).clone(), FillRule::NonZero);
            for (sign, color) in [(-1.0, BEVEL_LIGHT), (1.0, BEVEL_DARK)] {
                // The band facing the light is the path less its copy moved away from it.
                let mut cmds = p.cmds.clone();
                cmds.extend(shifted(p, sign * lx * d, sign * ly * d));
                b.fill_path(Path { cmds }, FillRule::EvenOdd, color);
            }
            b.pop();
        }
    }
}
