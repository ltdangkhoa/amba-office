//! Verification renderer: laid-out paragraphs to a PNG. The paragraphs become a
//! [`crate::display::DisplayList`], drawn by the display list rasteriser (`tiny-skia`, glyph
//! outlines from the font files). Meant for eyeballing and pixel tests.

use tiny_skia::Pixmap;

use super::fonts::FontLibrary;
use super::output::LaidParagraph;
use super::TextError;
use crate::display::{self, Affine, DisplayListBuilder};

/// Draws `paragraphs` stacked top to bottom (each one [`LaidParagraph::height`] tall) on a
/// white page `width` points wide, at `scale` pixels per point; returns PNG bytes.
pub fn render_png(
    lib: &FontLibrary,
    paragraphs: &[LaidParagraph],
    width: f32,
    scale: f32,
) -> Result<Vec<u8>, TextError> {
    render_pixmap(lib, paragraphs, width, scale)?
        .encode_png()
        .map_err(|e| TextError::Render(e.to_string()))
}

/// Like [`render_png`], returning the pixmap (premultiplied RGBA) for pixel inspection.
pub fn render_pixmap(
    lib: &FontLibrary,
    paragraphs: &[LaidParagraph],
    width: f32,
    scale: f32,
) -> Result<Pixmap, TextError> {
    let height: f32 = paragraphs.iter().map(|p| p.height).sum();
    let mut b = DisplayListBuilder::new(width, height);
    b.paragraphs(paragraphs, 0.0, 0.0);
    let list = b.finish();
    let (w, h) = display::raster::pixel_size(width, height, scale)
        .map_err(|e| TextError::Render(e.to_string()))?;
    let mut pixmap =
        Pixmap::new(w, h).ok_or_else(|| TextError::Render(format!("bad pixmap size {w}x{h}")))?;
    pixmap.fill(tiny_skia::Color::WHITE);
    display::paint(
        &list,
        lib,
        &mut pixmap.as_mut(),
        Affine::scale(scale, scale),
    );
    Ok(pixmap)
}
