//! Display lists: one page, slide or tile as a flat list of drawing items, with one model for
//! every output.
//!
//! Layout code (Word pages, slides, chart and cell rendering) produces a [`DisplayList`]
//! once; each output then only draws it:
//!
//! * **Raster**: [`render_png`], [`render_pixmap`] and [`paint`] draw it with `tiny-skia`,
//!   glyphs from the font outlines (thumbnails, previews, pixel tests, verification).
//! * **Canvas**: [`encode`] turns it into the compact binary format `AMBD` (specified in
//!   [`codec`]) for a canvas painter in a WebView, which replays the items with the 2D canvas
//!   API. The format is designed for a small `DataView` decoder: little-endian scalars at a
//!   running offset, no alignment, a string table, and item opcodes that map one to one onto
//!   canvas calls.
//! * **PDF**: [`pdf::render_pdf`] writes one page per list, with geometry as PDF paths and
//!   glyph runs as real text in embedded font subsets (selectable, and copyable through a
//!   ToUnicode map).
//!
//! # Model
//!
//! * Coordinates are **points** (1/72 inch), y grows downward, and (0, 0) is the top-left
//!   corner of a page [`DisplayList::width`] × [`DisplayList::height`] points.
//! * Items draw in order (painter's algorithm): filled and stroked rectangles and [`Path`]s
//!   (move, line, quadratic, cubic, close; non-zero or even-odd fill; stroke width, dash,
//!   cap, join), [`GlyphRun`]s, and images with an optional crop.
//! * State is a stack: [`Item::PushClip`] (rectangle or path), [`Item::PushTransform`]
//!   (an [`Affine`] applied after the ones in force) and [`Item::PushOpacity`] (an opacity
//!   group) each last until the matching [`Item::Pop`].
//! * [`Item::Shadow`] draws a soft (blurred) shadow of a filled path under the shape it
//!   belongs to.
//! * Colours are [`crate::color::Rgba`].
//! * Resources are tables indexed by id: fonts ([`crate::text::ResolvedFont`], with what a
//!   canvas needs for its CSS `font` and the face a rasteriser draws) and images (encoded
//!   bytes plus media type, each stored once).
//!
//! A glyph run carries both glyph ids with positions (for raster and PDF output) and its
//! source text (for a canvas `fillText`, and for accessibility and copy).
//!
//! # Hit regions
//!
//! A list may also carry [`HitRegion`]s: page rectangles tagged with the
//! [`crate::location::Location`] they show (a paragraph's text span, a slide shape). They draw
//! nothing; a viewer asks [`DisplayList::hit`] which place is under the pointer. Lists with
//! regions encode as `AMBD` version 2; lists without stay version 1, byte for byte.
//!
//! # Building
//!
//! [`DisplayListBuilder`] adds items with one call each, deduplicates fonts and images, and
//! turns text engine output into items: [`DisplayListBuilder::paragraph`] emits highlights,
//! glyph runs and underline or strike-through rectangles for a
//! [`crate::text::LaidParagraph`] placed anywhere on the page.
//!
//! # Example
//!
//! ```
//! use amba_office::color::Rgba;
//! use amba_office::display::{self, Affine, DisplayListBuilder, Path, Rect, Stroke, FillRule};
//! use amba_office::text::{layout_paragraph, FontLibrary, Paragraph, RunStyle};
//!
//! let fonts = FontLibrary::bundled();
//! let laid = layout_paragraph(&fonts, &Paragraph::plain("Xin chào thế giới", RunStyle::new("Noto Sans", 14.0)), 180.0)?;
//!
//! let mut b = DisplayListBuilder::new(200.0, 100.0);
//! b.fill_rect(Rect::new(0.0, 0.0, 200.0, 100.0), Rgba::WHITE);
//! b.push_clip_rect(Rect::new(10.0, 10.0, 180.0, 80.0));
//! b.paragraph(&laid, 10.0, 10.0);
//! b.push_transform(Affine::translate(100.0, 70.0));
//! b.fill_path(Path::ellipse(Rect::new(-20.0, -10.0, 40.0, 20.0)), FillRule::NonZero, Rgba::rgb(0, 112, 192));
//! b.stroke_rect(Rect::new(-25.0, -15.0, 50.0, 30.0), Stroke::new(1.0).with_dash(vec![3.0, 2.0], 0.0), Rgba::BLACK);
//! let list = b.finish(); // pops the open clip and transform
//!
//! let bytes = display::encode(&list);
//! assert_eq!(&bytes[..4], b"AMBD");
//! assert_eq!(display::decode(&bytes)?, list);
//!
//! let png = display::render_png(&list, &fonts, 2.0)?; // 400 × 200 pixels
//! assert_eq!(&png[..4], b"\x89PNG");
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
//!
//! # Not yet
//!
//! Gradients and pattern fills, blend modes, and decoding images other than PNG in the
//! rasteriser and the PDF writer (other types are skipped there; a canvas decodes them
//! itself).

#![warn(missing_docs)]

mod builder;
pub mod codec;
pub(crate) mod jpeg;
mod model;
#[cfg(feature = "pdf")]
pub mod pdf;
pub(crate) mod png;
pub(crate) mod raster;
pub(crate) mod repeats;
mod shadow;

#[cfg(test)]
mod tests;

pub use builder::DisplayListBuilder;
pub use codec::{decode, encode};
pub use model::{
    css_font, Affine, Anchor, Clip, DisplayList, FillRule, FontId, GlyphRun, HitRegion, Image,
    ImageBytes, ImageId, Item, LineCap, LineJoin, Link, LinkTarget, OutlineEntry, Path, PathCmd,
    Rect, RunGlyph, Stroke,
};
pub use raster::{paint, render_pixmap, render_png, MAX_PIXELS};

/// Most states (clips, transforms, opacity groups) open at once in a valid list.
pub const MAX_DEPTH: usize = 256;

/// Errors of display list decoding, validation and rendering.
#[derive(Debug, Clone, PartialEq)]
pub enum DisplayError {
    /// The bytes do not start with the `AMBD` magic.
    BadMagic,
    /// The format version is not one this reader knows.
    UnsupportedVersion(u16),
    /// The bytes are truncated or malformed (the message says what and where).
    Malformed(String),
    /// The list is not well formed (see [`DisplayList::validate`]).
    Invalid(String),
    /// The renderer failed (pixmap size or PNG encoding).
    Render(String),
}

impl std::fmt::Display for DisplayError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DisplayError::BadMagic => write!(f, "not a display list (bad magic)"),
            DisplayError::UnsupportedVersion(v) => {
                write!(f, "unsupported display list version {v}")
            }
            DisplayError::Malformed(e) => write!(f, "malformed display list: {e}"),
            DisplayError::Invalid(e) => write!(f, "invalid display list: {e}"),
            DisplayError::Render(e) => write!(f, "render failed: {e}"),
        }
    }
}

impl std::error::Error for DisplayError {}
