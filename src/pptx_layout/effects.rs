//! Shape effects: the outer shadow (`a:outerShdw`) of a shape's own `a:effectLst`, or of the
//! theme effect style its `p:style/a:effectRef` names. An empty `a:effectLst` means no
//! effects. Distance, direction, blur, colour with alpha, the `sx`/`sy` scale and its `algn`
//! anchor are drawn; skew (`kx`/`ky`), glow, soft edges, inner shadows, reflections and 3D
//! are not.

use crate::color::Rgba;
use crate::display::{Affine, DisplayListBuilder, FillRule, Path, PathCmd, Rect};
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
    /// current units.
    pub(crate) fn paint(
        &self,
        b: &mut DisplayListBuilder,
        paths: &[&Path],
        r: Rect,
        ctm: Affine,
        scale: f32,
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
        let scaled = |p: &Path| -> Path {
            if self.sx == 1.0 && self.sy == 1.0 {
                return p.clone();
            }
            let m = |x: f32, y: f32| (ax + (x - ax) * self.sx, ay + (y - ay) * self.sy);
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
