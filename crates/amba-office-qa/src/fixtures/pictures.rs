//! The pictures the test documents and decks hold: solid colours and bands, drawn here.

use std::path::Path;

/// A 4×4 solid PNG of colour `rgb` (generated, a few dozen bytes).
pub fn solid_png(rgb: [u8; 3]) -> Result<Vec<u8>, String> {
    let mut pm = tiny_skia::Pixmap::new(4, 4).ok_or("png: no pixmap")?;
    pm.fill(tiny_skia::Color::from_rgba8(rgb[0], rgb[1], rgb[2], 255));
    pm.encode_png().map_err(|e| e.to_string())
}

/// A 240×120 px solid PNG: 180×90 pt at 96 dpi, big enough to click and drag by its corners.
fn wide_png() -> Result<Vec<u8>, String> {
    let mut pm = tiny_skia::Pixmap::new(240, 120).ok_or("png: no pixmap")?;
    pm.fill(tiny_skia::Color::from_rgba8(30, 140, 90, 255));
    pm.encode_png().map_err(|e| e.to_string())
}

/// An 800 × 600 PNG with colour bands (decoding it costs what a real photo's size does).
pub fn banded_png(w: u32, h: u32) -> Result<Vec<u8>, String> {
    let mut pm = tiny_skia::Pixmap::new(w, h).ok_or("png: no pixmap")?;
    let bands = 12;
    for b in 0..bands {
        let rect = tiny_skia::Rect::from_xywh(
            0.0,
            (b * h / bands) as f32,
            w as f32,
            (h / bands + 1) as f32,
        )
        .ok_or("png: bad band")?;
        let mut paint = tiny_skia::Paint::default();
        paint.set_color_rgba8(
            (40 + b * 17) as u8,
            (200 - b * 11) as u8,
            (90 + b * 13) as u8,
            255,
        );
        pm.fill_rect(rect, &paint, tiny_skia::Transform::identity(), None);
    }
    pm.encode_png().map_err(|e| e.to_string())
}

/// Writes the picture file of `kind`; `None` when it is not one of these.
pub(super) fn write(kind: &str, path: &Path) -> Option<Result<(), String>> {
    let png = match kind {
        "pic-png" => solid_png([30, 90, 200]),
        "pic-png-wide" => wide_png(),
        _ => return None,
    };
    Some(png.and_then(|b| std::fs::write(path, b).map_err(|e| e.to_string())))
}
