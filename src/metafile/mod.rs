//! Windows metafiles (WMF and EMF) drawn into a display list.
//!
//! Old `.doc`, `.ppt` and `.xls` files store charts, logos and OLE previews as metafiles (the
//! `OfficeArt` BLIP types `EMF` and `WMF`). [`render`] plays one on a GDI model and returns a
//! [`DisplayList`], so the canvas viewers and the PDF writer draw it like any other page:
//!
//! * **WMF** (MS-WMF): the placeable header, window and viewport mapping, pens, brushes and
//!   fonts, lines, polygons, rectangles, ellipses, arcs, pies, chords, text, DIB pictures,
//!   `SaveDC`/`RestoreDC` and `IntersectClipRect`.
//! * **EMF** (MS-EMF): the equivalent records, path brackets (fill, stroke, clip), Bézier
//!   curves, world transforms, extended pens and fonts, `StretchDIBits` and the BitBlt family.
//!   EMF+ comments are opaque: the EMF fallback records are drawn.
//!
//! Text goes through the text engine with its font fallback. Records the player does not know
//! are skipped and counted ([`Report::skipped`]). The player never panics on hostile input:
//! sizes, counts and nesting are bounded by [`Limits`], and a file over a limit is refused with
//! [`MetafileError::Limit`] so the caller can show a labelled placeholder that says why.
//!
//! # Limits
//!
//! | Limit | Default |
//! |---|---|
//! | file size | 64 MiB |
//! | records | 1,000,000 |
//! | drawing items | 1,000,000 |
//! | object table entries | 65,536 |
//! | `SaveDC` nesting | 256 |
//! | pixels of one bitmap | 2^25 |
//! | pixels of all bitmaps | 2^27 |
//! | points of one record, commands of one path | 2^20 |
//! | characters of text drawn (later text is skipped) | 2^18 |
//!
//! # Not yet
//!
//! Regions, raster operations other than copying (XOR and NOT modes), gradient fills, pattern
//! brushes (drawn as a flat grey), palettes, `EMF+` records, and text from run-length bitmaps.

mod dib;
mod emf;
mod gdi;
mod wmf;

#[cfg(any(test, feature = "test-support", debug_assertions))]
pub mod writer;

#[cfg(test)]
mod tests;

use crate::display::DisplayList;
use crate::text::FontLibrary;

/// The two metafile formats.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Windows metafile.
    Wmf,
    /// Enhanced metafile.
    Emf,
}

/// Bounds on what [`render`] accepts (see the module docs).
#[derive(Clone, Debug)]
pub struct Limits {
    /// Largest file, bytes.
    pub max_bytes: usize,
    /// Most records played.
    pub max_records: usize,
    /// Most display items produced.
    pub max_items: usize,
    /// Largest object table (handles).
    pub max_objects: usize,
    /// Deepest `SaveDC` nesting.
    pub max_save_depth: usize,
    /// Most pixels in one bitmap.
    pub max_bitmap_pixels: u64,
    /// Most pixels in all bitmaps together.
    pub max_total_pixels: u64,
    /// Most points in one record and commands in one path.
    pub max_path_cmds: usize,
    /// Most characters of text laid out; text past it is skipped and counted.
    pub max_text_chars: usize,
}

impl Default for Limits {
    fn default() -> Limits {
        Limits {
            max_bytes: 64 << 20,
            max_records: 1_000_000,
            max_items: 1_000_000,
            max_objects: 65_536,
            max_save_depth: 256,
            max_bitmap_pixels: 1 << 25,
            max_total_pixels: 1 << 27,
            max_path_cmds: 1 << 20,
            max_text_chars: 1 << 18,
        }
    }
}

/// Why a metafile was not drawn.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MetafileError {
    /// Not a WMF or EMF, or its header is unusable.
    Malformed(&'static str),
    /// A [`Limits`] bound was exceeded.
    Limit(&'static str),
    /// Nothing in the file draws anything (for instance an `EMF+`-only file).
    Empty,
}

impl std::fmt::Display for MetafileError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            MetafileError::Malformed(e) => write!(f, "{e}"),
            MetafileError::Limit(e) => write!(f, "over the limit: {e}"),
            MetafileError::Empty => write!(f, "nothing to draw"),
        }
    }
}

impl std::error::Error for MetafileError {}

/// What playing a metafile did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Report {
    /// Records played.
    pub records: usize,
    /// Records (or parts of records) skipped because the player does not draw them.
    pub skipped: usize,
    /// The record stream ended early (cut off or damaged); what came before was drawn.
    pub truncated: bool,
}

/// A drawn metafile.
#[derive(Clone, Debug)]
pub struct Rendered {
    /// The picture: its size in points is the metafile's frame.
    pub list: DisplayList,
    /// What was skipped.
    pub report: Report,
}

/// The format of `bytes`, from its header.
pub fn sniff(bytes: &[u8]) -> Option<Kind> {
    if emf::is_emf(bytes) {
        Some(Kind::Emf)
    } else if wmf::is_wmf(bytes) {
        Some(Kind::Wmf)
    } else {
        None
    }
}

/// Checks that `bytes` can be played within `limits` without drawing it: the header, the
/// record framing and the record count. Converters use it to decide between embedding a
/// metafile and a labelled placeholder.
pub fn check(bytes: &[u8], limits: &Limits) -> Result<Kind, MetafileError> {
    if bytes.len() > limits.max_bytes {
        return Err(MetafileError::Limit("file too large"));
    }
    match sniff(bytes) {
        Some(Kind::Emf) => emf::check(bytes, limits).map(|()| Kind::Emf),
        Some(Kind::Wmf) => wmf::check(bytes, limits).map(|()| Kind::Wmf),
        None => Err(MetafileError::Malformed("not a metafile")),
    }
}

/// Plays `bytes` (a WMF or an EMF) into a display list sized as the metafile's frame, in
/// points. `fonts` serve the text records.
pub fn render(
    bytes: &[u8],
    fonts: &FontLibrary,
    limits: &Limits,
) -> Result<Rendered, MetafileError> {
    if bytes.len() > limits.max_bytes {
        return Err(MetafileError::Limit("file too large"));
    }
    let (list, report) = match sniff(bytes) {
        Some(Kind::Emf) => emf::render(bytes, fonts, limits)?,
        Some(Kind::Wmf) => wmf::render(bytes, fonts, limits)?,
        None => return Err(MetafileError::Malformed("not a metafile")),
    };
    if list.items.is_empty() {
        return Err(MetafileError::Empty);
    }
    Ok(Rendered { list, report })
}

pub(crate) fn u16_at(d: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(
        d.get(at..at.checked_add(2)?)?.try_into().ok()?,
    ))
}

pub(crate) fn u32_at(d: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(
        d.get(at..at.checked_add(4)?)?.try_into().ok()?,
    ))
}

pub(crate) fn i16_at(d: &[u8], at: usize) -> Option<i16> {
    u16_at(d, at).map(|v| v as i16)
}

pub(crate) fn i32_at(d: &[u8], at: usize) -> Option<i32> {
    u32_at(d, at).map(|v| v as i32)
}

pub(crate) fn f32_at(d: &[u8], at: usize) -> Option<f32> {
    u32_at(d, at).map(f32::from_bits)
}
