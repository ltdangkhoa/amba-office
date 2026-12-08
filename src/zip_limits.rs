//! Size limits for zip packages (xlsx, xlsm, xlsb, docx, pptx, ods): how many entries a
//! package may have, how many bytes one entry and the whole package may inflate to, and how
//! far one entry may inflate relative to its compressed size. They guard against zip bombs.
//!
//! Every path that opens a package checks the central directory first ([`check_archive`]),
//! then counts the bytes it really inflates while it reads ([`read_entry_limited`]), so an
//! entry whose header understates its size is still stopped. A package read part by part
//! (edit, save, core properties) checks the entry count, the package total and the ratio
//! when it opens, and each part's own cap only when it reads that part: a part it never
//! reads is copied raw (compressed bytes as they are), never inflated. Entries stored without
//! compression are exempt from the size and ratio caps: they cannot inflate beyond the input
//! the caller already holds, and large media (video in a deck) is usually stored.
//!
//! ```
//! use amba_office::zip_limits::Limits;
//!
//! let small = Limits::default()
//!     .with_max_part_bytes(16 << 20)
//!     .with_max_total_bytes(64 << 20);
//! assert_eq!(small.max_part_bytes, 16 << 20);
//! ```
//!
//! A reader that streams worksheets instead of holding them whole (a viewer) can open
//! [`Limits::VIEW`]: worksheet parts may then inflate up to the package limit, while every
//! other part, the package total and the ratio cap stay as in [`Limits::DEFAULT`].

use std::fmt;
use std::io::{Read, Seek};

use zip::read::ZipFile;
use zip::{CompressionMethod, ZipArchive};

/// Limits for one zip package. Lower them with the builder setters for untrusted input in a
/// constrained process; [`Limits::default`] is meant for a desktop application.
///
/// Defaults, and why:
/// - 10,000 entries: a large deck or workbook has a few thousand parts; more is a sign of a
///   crafted file, and each entry costs a central directory record.
/// - 256 MB per entry, uncompressed: the largest worksheet or document XML seen in practice
///   is tens of MB; this is also the `.xlsb` part cap the crate already had.
/// - 1 GB for the whole package, uncompressed: the `.xlsb` package cap, and about what a
///   desktop process can hold while it parses.
/// - Ratio 200:1 per entry, checked only once an entry inflates past 1 MB: Office XML
///   compresses about 5:1 to 30:1, very repetitive sheets up to about 100:1, while a zip
///   bomb inflates about 1000:1. Small parts (relationships, styles) may compress better and
///   are left alone by the 1 MB floor.
/// - Worksheets have no cap of their own by default ([`Limits::max_worksheet_bytes`] is
///   `None`): they follow the per-entry cap. [`Limits::VIEW`] lifts it for streaming readers.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// The most entries a package may have. Default 10,000.
    pub max_parts: usize,
    /// The most bytes one entry may inflate to. Default 256 MB.
    pub max_part_bytes: u64,
    /// The most bytes all entries of a package may inflate to together. Default 1 GB.
    pub max_total_bytes: u64,
    /// The largest uncompressed:compressed ratio of one entry. Default 200.
    pub max_ratio: u64,
    /// The size up to which an entry may have any ratio. Default 1 MB.
    pub ratio_floor: u64,
    /// The most bytes one worksheet part (`xl/worksheets/*.xml`) may inflate to, in place of
    /// [`Limits::max_part_bytes`], for readers that stream worksheets rather than hold them.
    /// The ratio and package limits still apply. Default `None`: the per-entry cap.
    pub max_worksheet_bytes: Option<u64>,
}

impl Limits {
    /// The default limits (see the type's documentation).
    pub const DEFAULT: Limits = Limits {
        max_parts: 10_000,
        max_part_bytes: 256 << 20,
        max_total_bytes: 1 << 30,
        max_ratio: 200,
        ratio_floor: 1 << 20,
        max_worksheet_bytes: None,
    };

    /// [`Limits::DEFAULT`] for a reader that streams worksheets (a viewer): a worksheet part
    /// may inflate up to the 1 GB package limit, so a sheet of a million rows opens. Entry
    /// count, every other part, the package total and the ratio cap are unchanged. Paths that
    /// hold whole parts in memory (edit, save) keep [`Limits::DEFAULT`].
    pub const VIEW: Limits = Limits {
        max_worksheet_bytes: Some(1 << 30),
        ..Limits::DEFAULT
    };

    /// Sets [`Limits::max_parts`].
    pub fn with_max_parts(mut self, n: usize) -> Self {
        self.max_parts = n;
        self
    }

    /// Sets [`Limits::max_part_bytes`].
    pub fn with_max_part_bytes(mut self, n: u64) -> Self {
        self.max_part_bytes = n;
        self
    }

    /// Sets [`Limits::max_total_bytes`].
    pub fn with_max_total_bytes(mut self, n: u64) -> Self {
        self.max_total_bytes = n;
        self
    }

    /// Sets [`Limits::max_ratio`].
    pub fn with_max_ratio(mut self, n: u64) -> Self {
        self.max_ratio = n;
        self
    }

    /// Sets [`Limits::ratio_floor`].
    pub fn with_ratio_floor(mut self, n: u64) -> Self {
        self.ratio_floor = n;
        self
    }

    /// Sets [`Limits::max_worksheet_bytes`].
    pub fn with_max_worksheet_bytes(mut self, n: Option<u64>) -> Self {
        self.max_worksheet_bytes = n;
        self
    }

    /// The per-entry size cap of the entry `name`.
    fn part_cap(&self, name: &str) -> u64 {
        match self.max_worksheet_bytes {
            Some(n) if is_worksheet(name) => n,
            _ => self.max_part_bytes,
        }
    }

    /// The most bytes the entry `name` of `compressed` bytes may inflate to under the
    /// per-entry and ratio limits.
    fn entry_cap(&self, name: &str, compressed: u64) -> u64 {
        self.part_cap(name).min(self.ratio_cap(compressed))
    }

    /// The most bytes an entry of `compressed` bytes may inflate to under the ratio limit.
    fn ratio_cap(&self, compressed: u64) -> u64 {
        compressed
            .saturating_mul(self.max_ratio)
            .max(self.ratio_floor)
    }

    /// Whether an entry `name` declared as `size` uncompressed bytes is over its per-entry
    /// cap, so it could not be read whole within these limits.
    pub(crate) fn over_part_cap(&self, name: &str, size: u64) -> bool {
        size > self.part_cap(name)
    }
}

/// A worksheet part of a spreadsheet package: `xl/worksheets/<name>.xml` (any case, either
/// slash), not its relationships.
pub(crate) fn is_worksheet(name: &str) -> bool {
    let n = name
        .trim_start_matches(['/', '\\'])
        .replace('\\', "/")
        .to_ascii_lowercase();
    n.strip_prefix("xl/worksheets/")
        .is_some_and(|rest| !rest.contains('/') && rest.ends_with(".xml"))
}

impl Default for Limits {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// Why a package could not be read within its [`Limits`].
#[non_exhaustive]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LimitError {
    /// The package breaks a limit (code `package_too_large`).
    TooLarge(String),
    /// The zip structure or an entry could not be read (code `package_corrupt`).
    Corrupt(String),
}

impl LimitError {
    /// The stable code of a package over its limits.
    pub const TOO_LARGE: &'static str = "package_too_large";

    /// A stable, machine-readable code.
    pub fn code(&self) -> &'static str {
        match self {
            LimitError::TooLarge(_) => Self::TOO_LARGE,
            LimitError::Corrupt(_) => "package_corrupt",
        }
    }
}

impl fmt::Display for LimitError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LimitError::TooLarge(m) => write!(f, "{}: {m}", Self::TOO_LARGE),
            LimitError::Corrupt(m) => f.write_str(m),
        }
    }
}

impl std::error::Error for LimitError {}

impl From<LimitError> for String {
    fn from(e: LimitError) -> Self {
        e.to_string()
    }
}

fn too_large(msg: String) -> LimitError {
    LimitError::TooLarge(msg)
}

/// Checks the entry count and the sizes the central directory declares, before anything is
/// inflated.
pub fn check_archive<R: Read + Seek>(
    zip: &mut ZipArchive<R>,
    limits: &Limits,
) -> Result<(), LimitError> {
    check_declared_with(zip, limits, true)
}

/// [`check_archive`] without the per-entry size cap: the entry count, the package total and
/// the ratio cap still apply to every entry. For a package whose parts are inflated one by
/// one through [`read_entry_limited`] (which applies the per-entry cap to the part it reads)
/// and copied raw otherwise: a part that is never read is never inflated, so its size alone
/// is no risk, and a part that would inflate past the ratio cap is still refused here.
pub(crate) fn check_declared<R: Read + Seek>(
    zip: &mut ZipArchive<R>,
    limits: &Limits,
) -> Result<(), LimitError> {
    check_declared_with(zip, limits, false)
}

fn check_declared_with<R: Read + Seek>(
    zip: &mut ZipArchive<R>,
    limits: &Limits,
    per_part: bool,
) -> Result<(), LimitError> {
    if zip.len() > limits.max_parts {
        return Err(too_large(format!(
            "{} entries, the limit is {}",
            zip.len(),
            limits.max_parts
        )));
    }
    let mut total = 0u64;
    for i in 0..zip.len() {
        let f = zip
            .by_index_raw(i)
            .map_err(|e| LimitError::Corrupt(e.to_string()))?;
        if f.compression() == CompressionMethod::Stored {
            continue;
        }
        let size = f.size();
        let name = f.name().map(|n| n.to_string()).unwrap_or_default();
        let cap = if per_part {
            limits.entry_cap(&name, f.compressed_size())
        } else {
            limits.ratio_cap(f.compressed_size())
        };
        if size > cap {
            return Err(entry_error(&name, size, f.compressed_size(), limits));
        }
        total = total.saturating_add(size);
        if total > limits.max_total_bytes {
            return Err(total_error(limits));
        }
    }
    Ok(())
}

/// Reads one entry, counting the bytes it really inflates to against `limits` and against
/// `total` (the bytes read from the same package so far, updated).
pub fn read_entry_limited<R: Read>(
    file: &mut ZipFile<'_, R>,
    limits: &Limits,
    total: &mut u64,
) -> Result<Vec<u8>, LimitError> {
    let name = file.name().map(|n| n.to_string()).unwrap_or_default();
    let corrupt = |e: std::io::Error| LimitError::Corrupt(format!("{name}: {e}"));
    let mut out = Vec::new();
    if file.compression() == CompressionMethod::Stored {
        file.read_to_end(&mut out).map_err(corrupt)?;
        return Ok(out);
    }
    let compressed = file.compressed_size();
    let cap = limits.entry_cap(&name, compressed);
    if file.size() > cap {
        return Err(entry_error(&name, file.size(), compressed, limits));
    }
    let left = limits.max_total_bytes.saturating_sub(*total);
    file.take(cap.min(left).saturating_add(1))
        .read_to_end(&mut out)
        .map_err(corrupt)?;
    let n = out.len() as u64;
    if n > cap {
        return Err(entry_error(&name, n, compressed, limits));
    }
    *total += n;
    if *total > limits.max_total_bytes {
        return Err(total_error(limits));
    }
    Ok(out)
}

/// Every non-directory entry of a package, by name in package order, read within `limits`.
pub fn read_all_limited(
    bytes: &[u8],
    limits: &Limits,
) -> Result<Vec<(String, Vec<u8>)>, LimitError> {
    let mut zip = ZipArchive::new(std::io::Cursor::new(bytes))
        .map_err(|e| LimitError::Corrupt(format!("not a zip package: {e}")))?;
    check_archive(&mut zip, limits)?;
    let mut total = 0;
    let mut out = Vec::with_capacity(zip.len());
    for i in 0..zip.len() {
        let mut f = zip
            .by_index(i)
            .map_err(|e| LimitError::Corrupt(e.to_string()))?;
        if f.is_dir() {
            continue;
        }
        let mut data = read_entry_limited(&mut f, limits, &mut total)?;
        // Every part is held at once: drop the spare capacity reading left (up to half).
        data.shrink_to_fit();
        let name = f
            .name()
            .map_err(|e| LimitError::Corrupt(e.to_string()))?
            .to_string();
        out.push((name, data));
    }
    Ok(out)
}

fn entry_error(name: &str, size: u64, compressed: u64, limits: &Limits) -> LimitError {
    let part_cap = limits.part_cap(name);
    if size > part_cap {
        too_large(format!(
            "{name} inflates past {part_cap} bytes, the per-part limit"
        ))
    } else {
        too_large(format!(
            "{name} inflates more than {}:1 ({compressed} compressed bytes)",
            limits.max_ratio
        ))
    }
}

fn total_error(limits: &Limits) -> LimitError {
    too_large(format!(
        "the parts inflate past {} bytes, the package limit",
        limits.max_total_bytes
    ))
}

#[cfg(test)]
mod tests;
