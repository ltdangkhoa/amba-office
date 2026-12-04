//! Fills and outlines: reading `a:noFill`, `a:solidFill`, `a:gradFill`, `a:blipFill`,
//! `a:pattFill` and `a:ln` (also through theme style references), and painting them on a path.
//!
//! The display list has no gradient paint, so a gradient is drawn as narrow bands of
//! interpolated colour clipped to the shape: 64 bands across a linear gradient, 32 rings for a
//! path (radial) one. Pattern fills show as their foreground and background colours mixed.

use crate::verifier::xml::El;

use super::style::{emu_attr, num_attr};
use super::theme::{is_color, Colors};
use crate::color::Rgba;
use crate::display::{
    Affine, DisplayListBuilder, FillRule, ImageId, LineCap, LineJoin, Path, Rect, Stroke,
};

/// A resolved fill.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Fill {
    None,
    Solid(Rgba),
    /// Colour stops (position 0..=1, colour) and the direction: an angle in degrees for a
    /// linear gradient, `None` for a path (radial) gradient.
    Gradient {
        stops: Vec<(f32, Rgba)>,
        angle: Option<f32>,
    },
    /// A picture: relationship id of the image and the part shown (fractions), if cropped.
    Picture {
        rid: String,
        crop: Option<Rect>,
    },
    /// `a:grpFill`: the enclosing group's fill.
    Group,
}

/// The fill element among `parent`'s children, if any.
pub(crate) fn fill_el(parent: &El) -> Option<&El> {
    parent.els().find(|e| {
        matches!(
            e.local(),
            "noFill" | "solidFill" | "gradFill" | "blipFill" | "pattFill" | "grpFill"
        )
    })
}

/// Reads a fill element (see [`fill_el`]).
pub(crate) fn read_fill(e: &El, colors: &Colors<'_>) -> Option<Fill> {
    Some(match e.local() {
        "noFill" => Fill::None,
        "solidFill" => Fill::Solid(colors.child_color(e)?),
        "gradFill" => {
            let mut stops: Vec<(f32, Rgba)> = e
                .child("gsLst")
                .map(|l| {
                    l.els()
                        .filter_map(|gs| {
                            let pos = num_attr(gs, "pos").unwrap_or(0.0) / 100_000.0;
                            Some((pos as f32, colors.child_color(gs)?))
                        })
                        .collect()
                })
                .unwrap_or_default();
            stops.sort_by(|a, b| a.0.total_cmp(&b.0));
            match stops.len() {
                0 => return None,
                1 => Fill::Solid(stops[0].1),
                _ => Fill::Gradient {
                    angle: if e.child("path").is_some() {
                        None
                    } else {
                        Some(
                            e.child("lin")
                                .and_then(|l| num_attr(l, "ang"))
                                .map(|a| (a / 60_000.0) as f32)
                                .unwrap_or(90.0),
                        )
                    },
                    stops,
                },
            }
        }
        "blipFill" => {
            let rid = e
                .child("blip")
                .and_then(|b| b.attrs.iter().find(|(k, _)| k.ends_with(":embed")))
                .map(|(_, v)| v.clone())?;
            Fill::Picture {
                rid,
                crop: e.child("srcRect").and_then(src_rect),
            }
        }
        "pattFill" => {
            let fg = e.child("fgClr").and_then(|c| colors.child_color(c));
            let bg = e.child("bgClr").and_then(|c| colors.child_color(c));
            match (fg, bg) {
                (Some(f), Some(b)) => Fill::Solid(f.over(b, 0.5)),
                (Some(c), None) | (None, Some(c)) => Fill::Solid(c),
                (None, None) => return None,
            }
        }
        "grpFill" => Fill::Group,
        _ => return None,
    })
}

/// `a:srcRect` (thousandths of a percent cropped from each edge) as the part of the picture
/// shown, in fractions; `None` when nothing is cropped. Negative values (padding) count as 0.
pub(crate) fn src_rect(e: &El) -> Option<Rect> {
    let v = |k: &str| (num_attr(e, k).unwrap_or(0.0) / 100_000.0).clamp(0.0, 1.0) as f32;
    let (l, t, r, b) = (v("l"), v("t"), v("r"), v("b"));
    if l + t + r + b <= 0.0 {
        return None;
    }
    Some(Rect::new(
        l,
        t,
        (1.0 - l - r).max(0.001),
        (1.0 - t - b).max(0.001),
    ))
}

/// A theme style reference (`a:fillRef`, `a:bgRef`) resolved through the theme's lists:
/// `idx` 1.. into the fill styles, 1001.. into the background fills; `phClr` is the
/// reference's own colour.
pub(crate) fn style_fill(r: &El, colors: &Colors<'_>) -> Option<Fill> {
    let idx: usize = r.get("idx")?.parse().ok()?;
    let ph = colors.child_color(r);
    let c = colors.with_ph(ph);
    let list = if idx >= 1001 {
        &colors.theme.fmt.bg_fills
    } else {
        &colors.theme.fmt.fills
    };
    let i = if idx >= 1001 {
        idx - 1001
    } else {
        idx.checked_sub(1)?
    };
    match list.get(i) {
        Some(e) => read_fill(e, &c),
        None if idx == 0 => Some(Fill::None),
        None => ph.map(Fill::Solid),
    }
}

/// An arrowhead at a line end.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Arrow {
    /// Width and length as multiples of the line width.
    pub w: f32,
    pub len: f32,
}

/// An outline, with every property optional until [`LineSpec::finish`].
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct LineSpec {
    pub width: Option<f32>,
    /// `Some(None)` is `a:noFill`.
    pub color: Option<Option<Rgba>>,
    pub dash: Option<Vec<f32>>,
    pub cap: Option<LineCap>,
    pub join: Option<LineJoin>,
    pub head: Option<Option<Arrow>>,
    pub tail: Option<Option<Arrow>>,
}

fn arrow(e: &El) -> Option<Arrow> {
    if matches!(e.get("type"), None | Some("none")) {
        return None;
    }
    let size = |k: &str| match e.get(k) {
        Some("sm") => 2.0,
        Some("lg") => 5.0,
        _ => 3.0,
    };
    Some(Arrow {
        w: size("w"),
        len: size("len"),
    })
}

impl LineSpec {
    /// Reads `a:ln`.
    pub fn read(ln: &El, colors: &Colors<'_>) -> LineSpec {
        let mut s = LineSpec {
            width: emu_attr(ln, "w"),
            cap: ln.get("cap").map(|c| match c {
                "rnd" => LineCap::Round,
                "sq" => LineCap::Square,
                _ => LineCap::Butt,
            }),
            ..LineSpec::default()
        };
        for c in ln.els() {
            match c.local() {
                "noFill" => s.color = Some(None),
                "solidFill" => s.color = Some(colors.child_color(c)),
                "gradFill" => {
                    if let Some(Fill::Gradient { stops, .. }) = read_fill(c, colors) {
                        s.color = Some(stops.first().map(|s| s.1));
                    }
                }
                "prstDash" => {
                    s.dash = Some(match c.get("val").unwrap_or("solid") {
                        "dot" => vec![1.0, 1.0],
                        "sysDot" => vec![1.0, 1.0],
                        "dash" => vec![4.0, 3.0],
                        "sysDash" => vec![3.0, 1.0],
                        "lgDash" => vec![8.0, 3.0],
                        "dashDot" | "sysDashDot" => vec![4.0, 3.0, 1.0, 3.0],
                        "lgDashDot" => vec![8.0, 3.0, 1.0, 3.0],
                        "lgDashDotDot" | "sysDashDotDot" => vec![8.0, 3.0, 1.0, 3.0, 1.0, 3.0],
                        _ => vec![],
                    })
                }
                "round" => s.join = Some(LineJoin::Round),
                "bevel" => s.join = Some(LineJoin::Bevel),
                "miter" => s.join = Some(LineJoin::Miter),
                "headEnd" => s.head = Some(arrow(c)),
                "tailEnd" => s.tail = Some(arrow(c)),
                _ => {}
            }
        }
        s
    }

    /// A theme line style reference (`a:lnRef idx`): the theme's `a:ln` with `phClr` as the
    /// reference's colour.
    pub fn style_ref(r: &El, colors: &Colors<'_>) -> Option<LineSpec> {
        let idx: usize = r.get("idx")?.parse().ok()?;
        if idx == 0 {
            return None;
        }
        let ph = r
            .els()
            .find(|e| is_color(e))
            .and_then(|c| colors.resolve(c));
        let c = colors.with_ph(ph);
        Some(match colors.theme.fmt.lines.get(idx - 1) {
            Some(ln) => LineSpec::read(ln, &c),
            None => LineSpec {
                width: Some(0.75 * idx as f32),
                color: Some(ph),
                ..LineSpec::default()
            },
        })
    }

    pub fn merge(&mut self, o: &LineSpec) {
        macro_rules! take {
            ($($f:ident),*) => { $( if o.$f.is_some() { self.$f = o.$f.clone(); } )* };
        }
        take!(width, color, dash, cap, join, head, tail);
    }

    /// The stroke and its colour; `None` when there is no visible line.
    pub fn finish(&self) -> Option<(Stroke, Rgba)> {
        let color = self.color.flatten()?;
        let width = self.width.unwrap_or(0.75).max(0.0);
        let mut stroke = Stroke::new(width.max(0.25));
        stroke.cap = self.cap.unwrap_or_default();
        stroke.join = self.join.unwrap_or(LineJoin::Round);
        if let Some(d) = self.dash.as_ref().filter(|d| !d.is_empty()) {
            stroke.dash = d.iter().map(|v| v * width.max(0.5)).collect();
        }
        Some((stroke, color))
    }
}

fn lerp(a: Rgba, b: Rgba, t: f32) -> Rgba {
    let m = |x: u8, y: u8| {
        (x as f32 + (y as f32 - x as f32) * t)
            .round()
            .clamp(0.0, 255.0) as u32
    };
    Rgba(
        (m(a.r(), b.r()) << 24)
            | (m(a.g(), b.g()) << 16)
            | (m(a.b(), b.b()) << 8)
            | m(a.a(), b.a()),
    )
}

/// The colour of a gradient at `t` (0..=1).
pub(crate) fn gradient_at(stops: &[(f32, Rgba)], t: f32) -> Rgba {
    let first = stops[0];
    if t <= first.0 {
        return first.1;
    }
    for w in stops.windows(2) {
        let (a, b) = (w[0], w[1]);
        if t <= b.0 {
            let span = (b.0 - a.0).max(1e-6);
            return lerp(a.1, b.1, (t - a.0) / span);
        }
    }
    stops[stops.len() - 1].1
}

/// Paints `fill` inside `path` whose bounding box is `bbox`; `image` is a picture fill's image,
/// already added to the builder (a picture fill without one draws nothing).
pub(crate) fn paint_fill(
    b: &mut DisplayListBuilder,
    path: &Path,
    bbox: Rect,
    fill: &Fill,
    image: Option<ImageId>,
) {
    match fill {
        Fill::None | Fill::Group => {}
        Fill::Solid(c) => {
            if c.a() > 0 {
                b.fill_path(path.clone(), FillRule::NonZero, *c);
            }
        }
        Fill::Gradient { stops, angle } => {
            b.push_clip_path(path.clone(), FillRule::NonZero);
            match angle {
                Some(ang) => linear_bands(b, bbox, stops, *ang),
                None => radial_rings(b, bbox, stops),
            }
            b.pop();
        }
        Fill::Picture { crop, .. } => {
            if let Some(id) = image {
                b.push_clip_path(path.clone(), FillRule::NonZero);
                b.draw_image(id, bbox, *crop);
                b.pop();
            }
        }
    }
}

fn linear_bands(b: &mut DisplayListBuilder, r: Rect, stops: &[(f32, Rgba)], angle: f32) {
    const BANDS: usize = 64;
    let (cx, cy) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
    let rad = angle.to_radians();
    // Extent of the box along the gradient direction, and across it.
    let along = (r.w * rad.cos()).abs() + (r.h * rad.sin()).abs();
    let across = (r.w * r.w + r.h * r.h).sqrt() + 2.0;
    b.push_transform(Affine::translate(cx, cy).then_after(Affine::rotate(angle)));
    let step = along / BANDS as f32;
    for i in 0..BANDS {
        let t = (i as f32 + 0.5) / BANDS as f32;
        let x = -along / 2.0 + i as f32 * step;
        b.fill_rect(
            Rect::new(x, -across / 2.0, step + 0.6, across),
            gradient_at(stops, t),
        );
    }
    b.pop();
}

fn radial_rings(b: &mut DisplayListBuilder, r: Rect, stops: &[(f32, Rgba)]) {
    const RINGS: usize = 32;
    let (cx, cy) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
    // Stop 0 is the centre; the outermost ring reaches the box's corners.
    let (rx, ry) = (r.w / 2.0 * 1.415, r.h / 2.0 * 1.415);
    for i in (0..RINGS).rev() {
        let t = (i as f32 + 1.0) / RINGS as f32;
        let e = Rect::new(cx - rx * t, cy - ry * t, 2.0 * rx * t, 2.0 * ry * t);
        b.fill_path(Path::ellipse(e), FillRule::NonZero, gradient_at(stops, t));
    }
}

/// An arrowhead at `tip`, pointing away from `from`.
pub(crate) fn paint_arrow(
    b: &mut DisplayListBuilder,
    tip: (f32, f32),
    from: (f32, f32),
    a: Arrow,
    stroke: &Stroke,
    color: Rgba,
) {
    let (dx, dy) = (tip.0 - from.0, tip.1 - from.1);
    let len = (dx * dx + dy * dy).sqrt();
    if len < 1e-3 {
        return;
    }
    let (ux, uy) = (dx / len, dy / len);
    let lw = stroke.width.max(0.75);
    let (l, w) = (a.len * lw, a.w * lw / 2.0);
    let base = (tip.0 - ux * l, tip.1 - uy * l);
    let p = Path::new()
        .move_to(tip.0, tip.1)
        .line_to(base.0 - uy * w, base.1 + ux * w)
        .line_to(base.0 + uy * w, base.1 - ux * w)
        .close();
    b.fill_path(p, FillRule::NonZero, color);
}
