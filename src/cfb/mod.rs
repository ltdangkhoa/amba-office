//! Compound files (OLE2, [MS-CFB]): the container of `.xls`, `.doc` and `.ppt`, and of the
//! encrypted package of every Office format.
//!
//! - [`Compound`]: a lenient reader. It lists storages and streams and reads a stream by path
//!   (case-insensitive, `/Storage/Stream` or `Stream`). It reads files that other readers
//!   reject: Excel and Word often leave the directory's red-black tree out of name order, so
//!   children are found by walking the sibling links without assuming any order. Version 3
//!   (512-byte) and version 4 (4096-byte) sectors, the DIFAT chain and the mini stream are
//!   supported.
//! - [`Writer`]: builds a version 3 file from storages and streams. The directory is a
//!   valid red-black tree in name order, so strict readers (the `cfb` crate, Excel, Word)
//!   accept the output. CLSIDs, state bits and timestamps can be kept from a source file
//!   ([`Writer::copy_of`]).
//! - [`validate`]: a strict structural check (FAT chains, cross-links, cycles, sizes, the
//!   directory tree, sector counts) that reports every problem it finds.
//! - [`propset`]: the property set of `\u{5}SummaryInformation` ([MS-OLEPS]): title, subject,
//!   author, keywords, comments and last author, in codepage 1200 (UTF-16), 65001 or 1252.
//!
//! # Safety on hostile input
//!
//! Every length and offset read from a file is checked before use: sector chains are bounded
//! by the number of sectors in the file (a longer chain is a cycle), a stream cannot be
//! larger than the file, the directory is limited by [`Limits::max_entries`], storages nest at
//! most 64 deep, the paths of the entries and the streams together have a limit too, and the
//! tree walks are iterative with a visited set. Nothing in this module panics on malformed input;
//! problems are [`CfbError`] values.
//!
//! # Leniency and strictness
//!
//! The reader is strict only where nothing can be read (no signature, no root entry, an
//! absurd sector size) and lenient elsewhere, as POI and LibreOffice are: a FAT or mini FAT
//! chain that loops, leaves the file or the FAT ends there; a stream size past the end of
//! the file is clamped to it; a DIFAT or FAT sector past the end is dropped. Every such
//! repair is bounded by the file size and noted in [`Compound::repairs`]; [`repairs`] reads a
//! whole file to list them. A leniently read file opens read-only-safe; a save writes a clean
//! container through the normal gates. [`validate`] reports each repair as an error.
//!
//! Not supported: writing version 4 files (streams over 2 GB are refused) and the
//! transacted-mode features of the format.
//!
//! ```
//! use amba_office::cfb::{Compound, Limits, Writer};
//!
//! let bytes = Writer::new().stream("Workbook", b"BIFF".to_vec()).finish().unwrap();
//! let file = Compound::open(&bytes, &Limits::default()).unwrap();
//! assert_eq!(file.stream("/workbook").unwrap(), b"BIFF");
//! ```

mod dir;
pub mod propset;
mod read;
mod validate;
mod write;

#[cfg(test)]
mod tests;

pub use read::Compound;
pub use validate::{validate, Issue, Severity, ValidationReport};
pub use write::Writer;

/// What the lenient reader had to repair to read every stream of `bytes` (empty for a sound
/// file). `Err` when the bytes cannot be opened at all.
pub fn repairs(bytes: &[u8]) -> Result<Vec<&'static str>, CfbError> {
    let c = Compound::open(bytes, &Limits::default())?;
    for e in c.entries().filter(|e| e.kind == Kind::Stream) {
        c.stream(&e.path)?;
    }
    Ok(c.repairs())
}

/// Size limits that bound the work and memory one file can cause.
#[derive(Debug, Clone)]
pub struct Limits {
    /// The largest input accepted, in bytes. Default 200 MB.
    pub max_input_bytes: u64,
    /// The most directory entries accepted. Default 65,536.
    pub max_entries: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Limits {
            max_input_bytes: 200 * 1024 * 1024,
            max_entries: 65_536,
        }
    }
}

/// Why a compound file cannot be read or written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CfbError {
    /// The bytes are not a compound file (no signature, or shorter than a header).
    NotCfb,
    /// The file's tables are damaged: a cycle, an offset outside the file, a bad size.
    Corrupt(String),
    /// The file is over a [`Limits`] value.
    Limit(String),
    /// No stream at this path.
    NotFound(String),
    /// A name or request the writer cannot encode.
    Invalid(String),
}

impl std::fmt::Display for CfbError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CfbError::NotCfb => f.write_str("not a compound file"),
            CfbError::Corrupt(m) => write!(f, "damaged compound file: {m}"),
            CfbError::Limit(m) => write!(f, "compound file over a limit: {m}"),
            CfbError::NotFound(p) => write!(f, "no stream at {p}"),
            CfbError::Invalid(m) => write!(f, "invalid compound file request: {m}"),
        }
    }
}

impl std::error::Error for CfbError {}

/// What a directory entry is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// The root storage (path `/`).
    Root,
    /// A storage (folder).
    Storage,
    /// A stream (file).
    Stream,
}

/// One storage or stream of a compound file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// Full path from the root, `/Storage/Stream`; the root is `/`.
    pub path: String,
    /// Root, storage or stream.
    pub kind: Kind,
    /// Stream size in bytes (the mini stream's size for the root, 0 for storages).
    pub size: u64,
    /// The object class id (all zero when none).
    pub clsid: [u8; 16],
    /// User-defined state bits.
    pub state_bits: u32,
    /// Creation time, a Windows FILETIME (0 when not set).
    pub created: u64,
    /// Modification time, a Windows FILETIME (0 when not set).
    pub modified: u64,
}

pub(crate) const SIGNATURE: [u8; 8] = [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];
pub(crate) const FREE: u32 = 0xFFFF_FFFF;
pub(crate) const END_OF_CHAIN: u32 = 0xFFFF_FFFE;
pub(crate) const FAT_SECTOR: u32 = 0xFFFF_FFFD;
pub(crate) const DIFAT_SECTOR: u32 = 0xFFFF_FFFC;
/// Sector numbers from here up are markers, not sectors.
pub(crate) const MAX_REGULAR: u32 = 0xFFFF_FFFA;
pub(crate) const MINI_CUTOFF: u32 = 4096;

pub(crate) fn u32_at(b: &[u8], at: usize) -> u32 {
    b.get(at..at.wrapping_add(4))
        .map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
        .unwrap_or(FREE)
}

pub(crate) fn u16_at(b: &[u8], at: usize) -> u16 {
    b.get(at..at.wrapping_add(2))
        .map(|s| u16::from_le_bytes([s[0], s[1]]))
        .unwrap_or(0)
}
