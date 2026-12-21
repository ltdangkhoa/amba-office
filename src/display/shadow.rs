//! Soft shadows for the raster output: the shape's coverage in a mask, blurred with three box
//! passes (close to a Gaussian), then tinted into a small pixmap composited at its place.

use tiny_skia as sk;

use crate::color::Rgba;

/// Largest standard deviation drawn, in pixels (bounds work on hostile input).
const MAX_SIGMA: f32 = 64.0;

/// The tinted, blurred shadow of `path` (already in device pixels) and where its top-left
/// corner goes; `None` when it falls outside a `size` target or has no area.
pub(super) fn shadow_pixmap(
    path: &sk::Path,
    rule: sk::FillRule,
    sigma: f32,
    color: Rgba,
    alpha: f32,
    size: (u32, u32),
) -> Option<(sk::Pixmap, i32, i32)> {
    let sigma = if sigma.is_finite() {
        sigma.clamp(0.0, MAX_SIGMA)
    } else {
        0.0
    };
    let margin = (sigma * 3.0).ceil();
    let b = path.bounds();
    let x0 = (b.left() - margin).floor().max(-margin);
    let y0 = (b.top() - margin).floor().max(-margin);
    let x1 = (b.right() + margin).ceil().min(size.0 as f32 + margin);
    let y1 = (b.bottom() + margin).ceil().min(size.1 as f32 + margin);
    if x1 <= x0 || y1 <= y0 || x1 <= 0.0 || y1 <= 0.0 {
        return None;
    }
    let (w, h) = ((x1 - x0) as u32, (y1 - y0) as u32);
    let mut mask = sk::Mask::new(w, h)?;
    mask.fill_path(path, rule, true, sk::Transform::from_translate(-x0, -y0));
    let data = mask.data_mut();
    let r = box_radius(sigma);
    if r > 0 {
        for _ in 0..3 {
            blur_pass(data, w as usize, h as usize, r, true);
            blur_pass(data, w as usize, h as usize, r, false);
        }
    }
    let mut pix = sk::Pixmap::new(w, h)?;
    let a = color.a() as f32 / 255.0 * alpha.clamp(0.0, 1.0);
    let (cr, cg, cb) = (color.r() as f32, color.g() as f32, color.b() as f32);
    for (px, cov) in pix
        .data_mut()
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(mask.data())
    {
        let k = a * *cov as f32 / 255.0;
        if k > 0.0 {
            px[0] = (cr * k).round() as u8;
            px[1] = (cg * k).round() as u8;
            px[2] = (cb * k).round() as u8;
            px[3] = (255.0 * k).round() as u8;
        }
    }
    Some((pix, x0 as i32, y0 as i32))
}

/// Radius of each of three box passes that together approximate a Gaussian of `sigma`.
///
/// A box of width `w = 2r + 1` has variance `(w² − 1) / 12 = r(r + 1) / 3`; three passes add up
/// to `r(r + 1)`, so `σ² = r(r + 1)` and `r = (√(4σ² + 1) − 1) / 2`.
fn box_radius(sigma: f32) -> usize {
    (((4.0 * sigma * sigma + 1.0).sqrt() - 1.0) / 2.0).round() as usize
}

/// One box blur pass of radius `r` over rows (`horizontal`) or columns, edges treated as 0.
fn blur_pass(data: &mut [u8], w: usize, h: usize, r: usize, horizontal: bool) {
    let (lines, len, step, stride) = if horizontal {
        (h, w, 1, w)
    } else {
        (w, h, w, 1)
    };
    let div = (2 * r + 1) as u32;
    let mut line = vec![0u8; len];
    for l in 0..lines {
        let base = l * stride;
        for (i, v) in line.iter_mut().enumerate() {
            *v = data[base + i * step];
        }
        let mut sum: u32 = line.iter().take(r.min(len)).map(|v| *v as u32).sum();
        for i in 0..len {
            if i + r < len {
                sum += line[i + r] as u32;
            }
            if i > r {
                sum -= line[i - r - 1] as u32;
            }
            data[base + i * step] = ((sum + div / 2) / div) as u8;
        }
    }
}
