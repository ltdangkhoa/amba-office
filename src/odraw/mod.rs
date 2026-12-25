//! OfficeArt drawings ([MS-ODRAW]): the shapes and pictures of `.ppt`, `.doc` and `.xls`.
//!
//! The three binary formats store their drawings in the same record language. This module
//! reads it once for all of them:
//!
//! - [`records`]: the record tree. Every record has an 8-byte header (version, instance,
//!   type, length); version `0xF` marks a container. The `.ppt` document stream uses the same
//!   header, so the PowerPoint reader parses its own records with [`records::parse`] too.
//!   Each [`Record`] keeps its raw bytes, so a later writer can copy untouched records
//!   byte-identical and re-encode only the containers that changed.
//! - [`blip`]: the BLIP store (`OfficeArtBStoreContainer`) and the pictures in it: PNG, JPEG,
//!   DIB (returned as a BMP file), TIFF, PICT, and EMF/WMF metafiles (inflated with zlib when
//!   compressed). A store entry either embeds its picture (`.xls`) or points into a delay
//!   stream (the `Pictures` stream of `.ppt`, the `Data` or `WordDocument` stream of `.doc`).
//! - [`shape`]: the shape tree of a drawing (`OfficeArtDgContainer`): groups, shapes, their
//!   type, flags, property table (`fopt`, with the secondary and tertiary tables) and the
//!   host-specific client anchor, client data and client text box, which are returned as raw
//!   records for the host format to interpret.
//! - [`to_dml`]: DrawingML for a shape: `a:xfrm`, `a:prstGeom` (the preset shape types),
//!   fills, lines, shadow and text box insets. Hosts wrap it in `p:sp`, `pic:pic` or
//!   `xdr:sp`.
//!
//! # Owned and opaque
//!
//! Owned (read into the model): containers, the shape tree, `FSP`, `FSPGR`, the property
//! tables, client anchors, the BLIP store. Everything else (solver rules, split-menu colours,
//! callouts, unknown records) is kept as raw records and never interpreted.
//!
//! # Safety on hostile input
//!
//! Lengths are checked against their container before use, nesting is limited by
//! [`Limits::max_depth`], the number of records by [`Limits::max_records`], and inflated
//! metafiles by [`Limits::max_inflated`]. Nothing panics on malformed input; problems are
//! [`OdrawError`] values.
//!
//! ```
//! use amba_office::odraw::{records, Limits};
//!
//! // A container (type 0xF004) holding one atom (type 0xF00A, 8 bytes).
//! let mut bytes = vec![0x0F, 0x00, 0x04, 0xF0, 16, 0, 0, 0];
//! bytes.extend([0x22, 0x00, 0x0A, 0xF0, 8, 0, 0, 0]);
//! bytes.extend([1, 4, 0, 0, 0, 0x0A, 0, 0]);
//! let tree = records::parse(&bytes, 0, &Limits::default()).unwrap();
//! assert_eq!(tree[0].children[0].rec_type, 0xF00A);
//! assert_eq!(tree[0].children[0].instance, 2);
//! ```

pub mod blip;
pub mod records;
pub mod shape;
pub mod to_dml;
pub mod write;

#[cfg(test)]
mod tests;

pub use blip::{Blip, BlipKind, BlipStore};
pub(crate) use blip::{Decoder, Lost};
pub use records::Record;
pub use shape::{Color, Drawing, Props, Shape};

/// Bounds on the work one drawing may cause.
#[derive(Debug, Clone)]
pub struct Limits {
    /// Deepest container nesting accepted. Default 32.
    pub max_depth: usize,
    /// Most records in one parse. Default 1,000,000.
    pub max_records: usize,
    /// Largest inflated metafile, in bytes. Default 64 MB.
    pub max_inflated: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Limits {
            max_depth: 32,
            max_records: 1_000_000,
            max_inflated: 64 * 1024 * 1024,
        }
    }
}

/// Why a drawing cannot be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OdrawError {
    /// A length or offset points outside its container.
    Corrupt(String),
    /// Over a [`Limits`] value.
    Limit(String),
}

impl std::fmt::Display for OdrawError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            OdrawError::Corrupt(m) => write!(f, "damaged drawing: {m}"),
            OdrawError::Limit(m) => write!(f, "drawing over a limit: {m}"),
        }
    }
}

impl std::error::Error for OdrawError {}

/// Little-endian `u16` at `at`, 0 when out of range.
pub(crate) fn u16_at(b: &[u8], at: usize) -> u16 {
    b.get(at..at.wrapping_add(2))
        .map(|s| u16::from_le_bytes([s[0], s[1]]))
        .unwrap_or(0)
}

/// Little-endian `u32` at `at`, 0 when out of range.
pub(crate) fn u32_at(b: &[u8], at: usize) -> u32 {
    b.get(at..at.wrapping_add(4))
        .map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
        .unwrap_or(0)
}

/// UTF-16LE code units of `b` (a trailing odd byte is ignored).
pub(crate) fn utf16_units(b: &[u8]) -> Vec<u16> {
    b.as_chunks::<2>()
        .0
        .iter()
        .map(|c| u16::from_le_bytes(*c))
        .collect()
}

/// Little-endian `i32` at `at`, 0 when out of range.
pub(crate) fn i32_at(b: &[u8], at: usize) -> i32 {
    u32_at(b, at) as i32
}
