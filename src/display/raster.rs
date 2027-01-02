//! Raster output with `tiny-skia`: glyphs are drawn from the font outlines, so the result
//! needs no system font and is the same on every machine.

use std::collections::HashMap;

use rustybuzz::ttf_parser::{GlyphId, OutlineBuilder};
use tiny_skia as sk;

use super::model::{
    Affine, Clip, DisplayList, FillRule, GlyphRun, Item, LineCap, LineJoin, Path, PathCmd, Rect,
    Stroke,
};
use super::DisplayError;
use crate::color::Rgba;
use crate::text::{FaceId, FontLibrary};

/// Slant of synthetic italics: tan(12°).
pub(crate) const SYNTHETIC_SLANT: f32 = 0.2126;
/// Stroke width of synthetic bold, as a fraction of the font size.
pub(crate) const SYNTHETIC_BOLD: f32 = 0.03;
/// Largest pixmap [`render_pixmap`] allocates, in pixels (512 MB of RGBA).
pub const MAX_PIXELS: u64 = 1 << 27;
/// Opacity groups nested deeper than this are drawn with their opacity multiplied into each
/// item instead of through an offscreen layer (bounds memory on hostile input).
const MAX_LAYERS: usize = 8;

/// Renders `list` at `scale` pixels per point onto a transparent pixmap of
/// `ceil(width·scale)` × `ceil(height·scale)` pixels; returns PNG bytes.
///
/// `fonts` must be the library the list's glyph runs were laid out with (fonts are referenced
/// by [`crate::text::FaceId`]); a run whose face is missing is skipped.
pub fn render_png(
    list: &DisplayList,
    fonts: &FontLibrary,
    scale: f32,
) -> Result<Vec<u8>, DisplayError> {
    render_pixmap(list, fonts, scale)?
        .encode_png()
        .map_err(|e| DisplayError::Render(e.to_string()))
}

/// Like [`render_png`], returning the pixmap (premultiplied RGBA) for inspection or further
/// drawing.
pub fn render_pixmap(
    list: &DisplayList,
    fonts: &FontLibrary,
    scale: f32,
) -> Result<sk::Pixmap, DisplayError> {
    let (w, h) = pixel_size(list.width, list.height, scale)?;
    let mut pixmap = sk::Pixmap::new(w, h)
        .ok_or_else(|| DisplayError::Render(format!("bad pixmap size {w}x{h}")))?;
    paint(
        list,
        fonts,
        &mut pixmap.as_mut(),
        Affine::scale(scale, scale),
    );
    Ok(pixmap)
}

/// The pixmap size for a page at a scale, refusing sizes above [`MAX_PIXELS`].
pub(crate) fn pixel_size(width: f32, height: f32, scale: f32) -> Result<(u32, u32), DisplayError> {
    let px = |v: f32| (v * scale).ceil().max(1.0);
    let (w, h) = (px(width), px(height));
    if !(w.is_finite() && h.is_finite()) || w as u64 * h as u64 > MAX_PIXELS || w > u32::MAX as f32
    {
        return Err(DisplayError::Render(format!("pixmap {w}x{h} too large")));
    }
    Ok((w as u32, h as u32))
}

/// Draws `list` onto an existing pixmap through `base` (for example a scale, or a scale and
/// an offset to place a thumbnail).
pub fn paint(
    list: &DisplayList,
    fonts: &FontLibrary,
    target: &mut sk::PixmapMut<'_>,
    base: Affine,
) {
    let mut p = Painter {
        list,
        fonts,
        faces: HashMap::new(),
        outlines: HashMap::new(),
        images: HashMap::new(),
        transform: sk_transform(base),
        mask: None,
        alpha: 1.0,
        layers: Vec::new(),
        stack: Vec::new(),
        size: (target.width(), target.height()),
    };
    for item in &list.items {
        p.item(item, target);
    }
    while !p.stack.is_empty() {
        p.pop(target);
    }
}

enum Frame {
    Clip(Option<sk::Mask>),
    Transform(sk::Transform),
    /// An opacity group drawn into its own layer.
    Layer(f32),
    /// An opacity group too deep for a layer: the previous item alpha multiplier.
    Alpha(f32),
}

struct Painter<'a> {
    list: &'a DisplayList,
    fonts: &'a FontLibrary,
    faces: HashMap<(FaceId, Option<u32>), Option<rustybuzz::Face<'a>>>,
    /// Glyph outlines in font units, by face, `wght` and glyph id (`None`: no outline).
    outlines: HashMap<(FaceId, Option<u32>, u16), Option<sk::Path>>,
    images: HashMap<u32, Option<sk::Pixmap>>,
    transform: sk::Transform,
    mask: Option<sk::Mask>,
    alpha: f32,
    layers: Vec<sk::Pixmap>,
    stack: Vec<Frame>,
    size: (u32, u32),
}

impl<'a> Painter<'a> {
    fn draw(
        &mut self,
        target: &mut sk::PixmapMut<'_>,
        f: impl FnOnce(&mut sk::PixmapMut<'_>, Option<&sk::Mask>),
    ) {
        let mask = self.mask.as_ref();
        draw_on(&mut self.layers, target, |pm| f(pm, mask));
    }

    fn paint_of(&self, color: Rgba) -> sk::Paint<'static> {
        let mut paint = sk::Paint::default();
        let a = (color.a() as f32 * self.alpha).round() as u8;
        paint.set_color_rgba8(color.r(), color.g(), color.b(), a);
        paint.anti_alias = true;
        paint
    }

    fn item(&mut self, item: &Item, target: &mut sk::PixmapMut<'_>) {
        let t = self.transform;
        match item {
            Item::FillRect { rect, color } => {
                if let Some(r) = sk_rect(*rect) {
                    let paint = self.paint_of(*color);
                    self.draw(target, |pm, m| pm.fill_rect(r, &paint, t, m));
                }
            }
            Item::StrokeRect {
                rect,
                stroke,
                color,
            } => {
                if let Some(path) = sk_path(&Path::rect(*rect)) {
                    self.stroke(target, &path, stroke, *color);
                }
            }
            Item::FillPath { path, rule, color } => {
                if let Some(path) = sk_path(path) {
                    let paint = self.paint_of(*color);
                    let rule = sk_rule(*rule);
                    self.draw(target, |pm, m| pm.fill_path(&path, &paint, rule, t, m));
                }
            }
            Item::StrokePath {
                path,
                stroke,
                color,
            } => {
                if let Some(path) = sk_path(path) {
                    self.stroke(target, &path, stroke, *color);
                }
            }
            Item::Glyphs(run) => self.glyphs(target, run),
            Item::Image { image, dest, crop } => self.image(target, image.0, *dest, *crop),
            Item::PushClip(clip) => {
                let (path, rule) = match clip {
                    Clip::Rect(r) => (sk_path(&Path::rect(*r)), sk::FillRule::Winding),
                    Clip::Path(p, rule) => (sk_path(p), sk_rule(*rule)),
                };
                let (w, h) = self.size;
                let mut mask = match &self.mask {
                    Some(m) => m.clone(),
                    None => {
                        let mut m = sk::Mask::new(w, h).expect("mask has the target's size");
                        m.data_mut().fill(255);
                        m
                    }
                };
                match path {
                    Some(path) => mask.intersect_path(&path, rule, true, t),
                    // An empty or degenerate clip region hides everything.
                    None => mask.clear(),
                }
                let prev = self.mask.replace(mask);
                self.stack.push(Frame::Clip(prev));
            }
            Item::PushTransform(a) => {
                self.stack.push(Frame::Transform(t));
                self.transform = t.pre_concat(sk_transform(*a));
            }
            Item::PushOpacity(a) => {
                let a = a.clamp(0.0, 1.0);
                if self.layers.len() < MAX_LAYERS {
                    let (w, h) = self.size;
                    self.layers
                        .push(sk::Pixmap::new(w, h).expect("layer has the target's size"));
                    self.stack.push(Frame::Layer(a));
                } else {
                    self.stack.push(Frame::Alpha(self.alpha));
                    self.alpha *= a;
                }
            }
            Item::Pop => self.pop(target),
            Item::Shadow {
                path,
                rule,
                dx,
                dy,
                blur,
                color,
            } => {
                let dev = t.pre_translate(*dx, *dy);
                let Some(p) = sk_path(path).and_then(|p| p.transform(dev)) else {
                    return;
                };
                let scale = (t.sx * t.sy - t.kx * t.ky).abs().sqrt();
                let shadow = super::shadow::shadow_pixmap(
                    &p,
                    sk_rule(*rule),
                    blur * scale / 2.0,
                    *color,
                    self.alpha,
                    self.size,
                );
                if let Some((pix, x, y)) = shadow {
                    let paint = sk::PixmapPaint::default();
                    let id = sk::Transform::identity();
                    self.draw(target, |pm, m| {
                        pm.draw_pixmap(x, y, pix.as_ref(), &paint, id, m)
                    });
                }
            }
        }
    }

    fn pop(&mut self, target: &mut sk::PixmapMut<'_>) {
        match self.stack.pop() {
            Some(Frame::Clip(prev)) => self.mask = prev,
            Some(Frame::Transform(prev)) => self.transform = prev,
            Some(Frame::Alpha(prev)) => self.alpha = prev,
            Some(Frame::Layer(opacity)) => {
                let layer = self.layers.pop().expect("a layer frame has a layer");
                let paint = sk::PixmapPaint {
                    opacity: opacity * self.alpha,
                    ..sk::PixmapPaint::default()
                };
                // The group's items were already clipped; composite it whole.
                match self.layers.last_mut() {
                    Some(parent) => parent.draw_pixmap(
                        0,
                        0,
                        layer.as_ref(),
                        &paint,
                        sk::Transform::identity(),
                        None,
                    ),
                    None => target.draw_pixmap(
                        0,
                        0,
                        layer.as_ref(),
                        &paint,
                        sk::Transform::identity(),
                        None,
                    ),
                }
            }
            None => {}
        }
    }

    fn stroke(
        &mut self,
        target: &mut sk::PixmapMut<'_>,
        path: &sk::Path,
        stroke: &Stroke,
        color: Rgba,
    ) {
        let paint = self.paint_of(color);
        let s = sk_stroke(stroke);
        let t = self.transform;
        self.draw(target, |pm, m| pm.stroke_path(path, &paint, &s, t, m));
    }

    fn glyphs(&mut self, target: &mut sk::PixmapMut<'_>, run: &GlyphRun) {
        let Some(font) = self.list.fonts.get(run.font.0 as usize) else {
            return;
        };
        let fonts = self.fonts;
        let key = (font.face, font.wght.map(f32::to_bits));
        let Some(face) = self
            .faces
            .entry(key)
            .or_insert_with(|| fonts.face(font.face, font.wght))
        else {
            return;
        };
        let k = run.size / face.units_per_em() as f32;
        let paint = self.paint_of(run.color);
        let slant = if font.synthetic_italic {
            SYNTHETIC_SLANT
        } else {
            0.0
        };
        let bold = font.synthetic_bold.then(|| sk::Stroke {
            width: SYNTHETIC_BOLD * run.size / k,
            ..sk::Stroke::default()
        });
        for g in &run.glyphs {
            let Some(face) = self.faces.get(&key).and_then(Option::as_ref) else {
                return;
            };
            let path = self
                .outlines
                .entry((key.0, key.1, g.id))
                .or_insert_with(|| {
                    let mut b = PathSink(sk::PathBuilder::new());
                    face.outline_glyph(GlyphId(g.id), &mut b)?;
                    b.0.finish()
                });
            let Some(path) = path.as_ref() else { continue };
            // Font units (y-up) to points (y-down), with the optional slant: x' = x + slant·y.
            let local = sk::Transform::from_row(k, 0.0, slant * k, -k, run.x + g.x, run.y + g.y);
            let t = self.transform.pre_concat(local);
            let mask = self.mask.as_ref();
            draw_on(&mut self.layers, target, |pm| {
                pm.fill_path(path, &paint, sk::FillRule::Winding, t, mask);
                if let Some(stroke) = &bold {
                    pm.stroke_path(path, &paint, stroke, t, mask);
                }
            });
        }
    }

    fn image(&mut self, target: &mut sk::PixmapMut<'_>, id: u32, dest: Rect, crop: Option<Rect>) {
        let list = self.list;
        let decoded = self.images.entry(id).or_insert_with(|| {
            let img = list.images.get(id as usize)?;
            // PNG and JPEG are decoded here; other types are skipped (a canvas decodes them).
            match img.mime.as_str() {
                "image/png" => super::png::decode_png(&img.data, super::png::MAX_PNG_PIXELS),
                "image/jpeg" | "image/jpg" => decode_jpeg(&img.data),
                _ => None,
            }
        });
        let (Some(img), Some(r)) = (decoded.as_ref(), sk_rect(dest)) else {
            return;
        };
        let crop = crop.unwrap_or(Rect::new(0.0, 0.0, 1.0, 1.0));
        let (iw, ih) = (img.width() as f32, img.height() as f32);
        let (cw, ch) = (crop.w * iw, crop.h * ih);
        if cw <= 0.0 || ch <= 0.0 {
            return;
        }
        let (sx, sy) = (dest.w / cw, dest.h / ch);
        let pattern = sk::Transform::from_row(
            sx,
            0.0,
            0.0,
            sy,
            dest.x - crop.x * iw * sx,
            dest.y - crop.y * ih * sy,
        );
        let paint = sk::Paint {
            anti_alias: true,
            shader: sk::Pattern::new(
                img.as_ref(),
                sk::SpreadMode::Pad,
                sk::FilterQuality::Bilinear,
                self.alpha,
                pattern,
            ),
            ..sk::Paint::default()
        };
        let t = self.transform;
        let mask = self.mask.as_ref();
        match self.layers.last_mut() {
            Some(layer) => layer.fill_rect(r, &paint, t, mask),
            None => target.fill_rect(r, &paint, t, mask),
        }
    }
}

/// Runs `f` on the innermost open layer, or on `target` when no opacity group is open.
/// Largest JPEG decoded, in pixels.
const MAX_JPEG_PIXELS: u64 = 40_000_000;

/// A JPEG decoded to an opaque pixmap (no alpha, so already premultiplied).
fn decode_jpeg(data: &[u8]) -> Option<sk::Pixmap> {
    let (w, h, _) = super::jpeg::jpeg_frame(data)?;
    if u64::from(w) * u64::from(h) > MAX_JPEG_PIXELS {
        return None;
    }
    let img = image::load_from_memory_with_format(data, image::ImageFormat::Jpeg)
        .ok()?
        .to_rgba8();
    let size = sk::IntSize::from_wh(img.width(), img.height())?;
    sk::Pixmap::from_vec(img.into_raw(), size)
}

fn draw_on(
    layers: &mut [sk::Pixmap],
    target: &mut sk::PixmapMut<'_>,
    f: impl FnOnce(&mut sk::PixmapMut<'_>),
) {
    match layers.last_mut() {
        Some(layer) => f(&mut layer.as_mut()),
        None => f(target),
    }
}

fn sk_transform(a: Affine) -> sk::Transform {
    sk::Transform::from_row(a.a, a.b, a.c, a.d, a.e, a.f)
}

fn sk_rect(r: Rect) -> Option<sk::Rect> {
    sk::Rect::from_xywh(r.x, r.y, r.w, r.h)
}

fn sk_rule(r: FillRule) -> sk::FillRule {
    match r {
        FillRule::NonZero => sk::FillRule::Winding,
        FillRule::EvenOdd => sk::FillRule::EvenOdd,
    }
}

fn sk_path(p: &Path) -> Option<sk::Path> {
    let mut b = sk::PathBuilder::new();
    for c in &p.cmds {
        match *c {
            PathCmd::MoveTo(x, y) => b.move_to(x, y),
            PathCmd::LineTo(x, y) => b.line_to(x, y),
            PathCmd::QuadTo(x1, y1, x, y) => b.quad_to(x1, y1, x, y),
            PathCmd::CubicTo(x1, y1, x2, y2, x, y) => b.cubic_to(x1, y1, x2, y2, x, y),
            PathCmd::Close => b.close(),
        }
    }
    b.finish()
}

fn sk_stroke(s: &Stroke) -> sk::Stroke {
    let dash = if s.dash.is_empty() {
        None
    } else {
        // tiny-skia needs an even number of entries (canvas repeats an odd list twice).
        let mut d = s.dash.clone();
        if d.len() % 2 == 1 {
            d.extend_from_within(..);
        }
        sk::StrokeDash::new(d, s.dash_offset)
    };
    sk::Stroke {
        width: s.width,
        miter_limit: s.miter_limit,
        line_cap: match s.cap {
            LineCap::Butt => sk::LineCap::Butt,
            LineCap::Round => sk::LineCap::Round,
            LineCap::Square => sk::LineCap::Square,
        },
        line_join: match s.join {
            LineJoin::Miter => sk::LineJoin::Miter,
            LineJoin::Round => sk::LineJoin::Round,
            LineJoin::Bevel => sk::LineJoin::Bevel,
        },
        dash,
    }
}

/// Collects a glyph outline from `ttf-parser` into a `tiny-skia` path (font units, y-up).
struct PathSink(sk::PathBuilder);

impl OutlineBuilder for PathSink {
    fn move_to(&mut self, x: f32, y: f32) {
        self.0.move_to(x, y);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.0.line_to(x, y);
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        self.0.quad_to(x1, y1, x, y);
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        self.0.cubic_to(x1, y1, x2, y2, x, y);
    }
    fn close(&mut self) {
        self.0.close();
    }
}
