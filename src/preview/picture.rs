//! Pixels: the package's own thumbnail, a display list rasterized to fit, and PNG output.

use tiny_skia as sk;

use super::{Error, Limit, Limits, ThumbSource, Thumbnail};
use crate::display::{paint, Affine, DisplayList};
use crate::opc::Parts;
use crate::text::FontLibrary;

/// Largest embedded picture decoded, in pixels (its header is read before anything is
/// allocated).
const MAX_EMBEDDED_PIXELS: u64 = 16_000_000;

/// The package's own thumbnail (`docProps/thumbnail.jpeg` or `.png`, found through the package
/// relationship) when its long side is at least `min(max_px, 256)`, scaled down to fit
/// `max_px`. `None` when there is none, it is too small, or it is not a JPEG or PNG (EMF and
/// WMF thumbnails are not drawn), or it is blank ([`uniform`]: a template's white
/// placeholder), so the page is drawn instead.
pub(super) fn embedded(
    package: &std::sync::Arc<[u8]>,
    limits: &Limits,
    max_px: u32,
) -> Option<Thumbnail> {
    let mut parts = Parts::open_shared(package.clone(), &limits.zip).ok()?;
    let target = parts
        .rels_of("")
        .ok()?
        .into_iter()
        .find(|r| r.kind == "thumbnail" && !r.external)
        .map(|r| r.target.trim_start_matches('/').to_string())?;
    let data = parts.read_raw(&target).ok()?;
    let pixmap = decode(&data)?;
    let long = pixmap.width().max(pixmap.height());
    if long < max_px.min(256) || uniform(&pixmap) {
        return None;
    }
    let (w, h) = fit(
        pixmap.width() as f32,
        pixmap.height() as f32,
        max_px.min(long),
    )?;
    if u64::from(w) * u64::from(h) > limits.max_pixels {
        return None;
    }
    let mut out = sk::Pixmap::new(w, h)?;
    out.fill(sk::Color::WHITE);
    let sx = w as f32 / pixmap.width() as f32;
    let sy = h as f32 / pixmap.height() as f32;
    let paint = sk::PixmapPaint {
        quality: sk::FilterQuality::Bicubic,
        ..sk::PixmapPaint::default()
    };
    out.draw_pixmap(
        0,
        0,
        pixmap.as_ref(),
        &paint,
        sk::Transform::from_scale(sx, sy),
        None,
    );
    Some(Thumbnail {
        width: w,
        height: h,
        rgba: straight(out),
        source: ThumbSource::Embedded,
    })
}

/// Largest difference of a channel from the first sample that still counts as one colour
/// (JPEG noise on a flat area stays within a few levels).
const UNIFORM_TOLERANCE: u8 = 6;

/// Whether `pixmap` is one flat colour (all white, say): a 32 × 32 grid of samples all within
/// [`UNIFORM_TOLERANCE`] of the first.
pub(super) fn uniform(pixmap: &sk::Pixmap) -> bool {
    let (w, h) = (pixmap.width(), pixmap.height());
    let Some(first) = pixmap.pixel(0, 0) else {
        return true;
    };
    let near = |a: u8, b: u8| a.abs_diff(b) <= UNIFORM_TOLERANCE;
    const GRID: u32 = 32;
    for gy in 0..GRID {
        for gx in 0..GRID {
            let x = (gx * 2 + 1) * w / (GRID * 2);
            let y = (gy * 2 + 1) * h / (GRID * 2);
            let Some(p) = pixmap.pixel(x.min(w - 1), y.min(h - 1)) else {
                continue;
            };
            if !(near(p.red(), first.red())
                && near(p.green(), first.green())
                && near(p.blue(), first.blue())
                && near(p.alpha(), first.alpha()))
            {
                return false;
            }
        }
    }
    true
}

/// A JPEG or PNG decoded to a pixmap, its size checked from the header first.
fn decode(data: &[u8]) -> Option<sk::Pixmap> {
    if let Some((w, h, _)) = crate::display::jpeg::jpeg_frame(data) {
        if u64::from(w) * u64::from(h) > MAX_EMBEDDED_PIXELS {
            return None;
        }
        let img = image::load_from_memory_with_format(data, image::ImageFormat::Jpeg)
            .ok()?
            .to_rgba8();
        let size = sk::IntSize::from_wh(img.width(), img.height())?;
        return sk::Pixmap::from_vec(img.into_raw(), size);
    }
    if data.len() >= 24 && data.starts_with(b"\x89PNG\r\n\x1a\n") && &data[12..16] == b"IHDR" {
        let w = u32::from_be_bytes([data[16], data[17], data[18], data[19]]);
        let h = u32::from_be_bytes([data[20], data[21], data[22], data[23]]);
        if w == 0 || h == 0 || u64::from(w) * u64::from(h) > MAX_EMBEDDED_PIXELS {
            return None;
        }
        return sk::Pixmap::decode_png(data).ok();
    }
    None
}

/// The pixel size of a `width` × `height` box scaled so its long side is `max_px`, each side
/// at least 1. `None` for a box that is not finite and positive.
pub(super) fn fit(width: f32, height: f32, max_px: u32) -> Option<(u32, u32)> {
    if !(width.is_finite() && height.is_finite() && width > 0.0 && height > 0.0) {
        return None;
    }
    let scale = max_px as f32 / width.max(height);
    let side = |v: f32| ((v * scale).round() as u32).clamp(1, max_px.max(1));
    Some((side(width), side(height)))
}

/// `list` rasterized on white so its long side is `max_px`. The pixel count is checked
/// against `limits.max_pixels` before the buffer is allocated.
pub(super) fn rasterize(
    list: &DisplayList,
    fonts: &FontLibrary,
    max_px: u32,
    limits: &Limits,
) -> Result<Thumbnail, Error> {
    let (w, h) = fit(list.width, list.height, max_px)
        .ok_or_else(|| Error::Corrupt(format!("bad page size {}x{}", list.width, list.height)))?;
    if u64::from(w) * u64::from(h) > limits.max_pixels {
        return Err(Error::TooLarge(Limit::Pixels));
    }
    let mut pm = sk::Pixmap::new(w, h).ok_or(Error::TooLarge(Limit::Pixels))?;
    pm.fill(sk::Color::WHITE);
    let base = Affine::scale(w as f32 / list.width, h as f32 / list.height);
    paint(list, fonts, &mut pm.as_mut(), base);
    Ok(Thumbnail {
        width: w,
        height: h,
        rgba: straight(pm),
        source: ThumbSource::Rendered,
    })
}

/// The pixmap's pixels as straight (not premultiplied) RGBA.
fn straight(pm: sk::Pixmap) -> Vec<u8> {
    let mut data = pm.take();
    for px in data.as_chunks_mut::<4>().0 {
        let a = px[3];
        if a != 0 && a != 255 {
            for c in &mut px[..3] {
                *c = ((u16::from(*c) * 255 + u16::from(a) / 2) / u16::from(a)).min(255) as u8;
            }
        }
    }
    data
}

/// PNG bytes of straight RGBA pixels.
pub(super) fn png(width: u32, height: u32, rgba: &[u8]) -> Result<Vec<u8>, Error> {
    let size =
        sk::IntSize::from_wh(width, height).ok_or_else(|| Error::Corrupt("empty image".into()))?;
    if rgba.len() as u64 != u64::from(width) * u64::from(height) * 4 {
        return Err(Error::Corrupt(
            "pixel buffer does not match the size".into(),
        ));
    }
    let mut data = rgba.to_vec();
    for px in data.as_chunks_mut::<4>().0 {
        let a = u16::from(px[3]);
        for c in &mut px[..3] {
            *c = ((u16::from(*c) * a + 127) / 255) as u8;
        }
    }
    let pm = sk::Pixmap::from_vec(data, size)
        .ok_or_else(|| Error::Corrupt("pixel buffer does not match the size".into()))?;
    pm.encode_png().map_err(|e| Error::Corrupt(e.to_string()))
}
