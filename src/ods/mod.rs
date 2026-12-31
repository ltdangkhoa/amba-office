//! OpenDocument spreadsheets (`.ods`) converted to an in-memory xlsx package, so the xlsx
//! readers, viewers and editors open them unchanged.
//!
//! The zip is read with the `zip` crate; `content.xml` is streamed, `styles.xml` and
//! `settings.xml` are read whole. Kept: sheet names, order and visibility, values (numbers,
//! percentages, currency, dates, times, booleans, text with `text:span`, `text:s` and line
//! breaks, error results), repeated columns and rows (never expanded past a bound), merged
//! cells, column widths, row heights, hidden rows and columns, number formats of the data
//! styles, fonts, fills, borders, alignment, frozen panes, named ranges, and formulas translated
//! from OpenFormula with the cached result. A formula that cannot be translated keeps its cached
//! value as a constant and is listed in [`Report::unsupported`]; nothing is guessed.
//!
//! Refused with a specific [`OdsError`]: password-protected packages, flat XML (`.fods`),
//! packages without `content.xml`, and other OpenDocument types.
//!
//! Edits are saved back into the `.ods` itself ([`crate::edit::edit_ods_bytes`]): the ops
//! run on the xlsx twin, [`save`] writes what they declared into the original package and
//! keeps every other byte, and [`verify_save`] checks the result.
//!
//! ```no_run
//! let bytes = std::fs::read("book.ods").unwrap();
//! let converted = amba_office::ods::convert(&bytes).unwrap();
//! let book = amba_office::xlsx::read::Workbook::from_bytes(converted.xlsx).unwrap();
//! ```

mod content;
pub(crate) mod dom;
mod formula;
mod gate;
mod model;
mod save;
mod settings;
mod styles;
mod twin;
mod write;
mod xtree;

pub(crate) use gate::verify_save_twin;
pub use gate::{verify_save, SaveCheck};
pub use save::{check_ops, save, SaveError, SaveReport, Saved};
pub(crate) use save::{date_text, prepare, save_prepared, Recache};
pub(crate) use twin::TwinView;

/// Synthetic `.ods` packages for tests and the debug app's QA fixtures. Release builds do not
/// contain it.
#[cfg(any(test, feature = "test-support", debug_assertions))]
#[doc(hidden)]
#[allow(missing_docs)]
pub mod test_writer;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_save;
#[cfg(test)]
mod tests_save_scope;

use std::io::{BufReader, Read};

/// The sheet names of an xlsx package, in tab order (empty when it does not open).
pub(crate) fn sheet_names(xlsx: &[u8]) -> Vec<String> {
    crate::xlsx::read::Workbook::from_bytes(xlsx.to_vec())
        .map(|w| w.sheet_names())
        .unwrap_or_default()
}

/// Sheets of the edited twin `after` the engine left as in `before`: the same worksheet
/// part bytes under the same name, with the shared strings and formats only added to (every
/// index the part uses still means the same).
pub(crate) fn unchanged_sheets(before: &[u8], after: &[u8]) -> std::collections::BTreeSet<String> {
    use crate::zip_limits::{read_all_limited, Limits};
    let mut out = std::collections::BTreeSet::new();
    let (Ok(a), Ok(b)) = (
        read_all_limited(before, &Limits::default()),
        read_all_limited(after, &Limits::default()),
    ) else {
        return out;
    };
    let a: std::collections::BTreeMap<_, _> = a.into_iter().collect();
    let b: std::collections::BTreeMap<_, _> = b.into_iter().collect();
    let kept = |p: &str, f: fn(&[u8], &[u8]) -> bool| match (a.get(p), b.get(p)) {
        (None, None) => true,
        (Some(x), Some(y)) => f(x, y),
        _ => false,
    };
    if !kept("xl/sharedStrings.xml", crate::gate_cells::sst_only_appended)
        || !kept("xl/styles.xml", crate::gate_cells::styles_only_added)
    {
        return out;
    }
    let (Ok(wa), Ok(wb)) = (
        crate::xlsx::read::Workbook::from_bytes(before.to_vec()),
        crate::xlsx::read::Workbook::from_bytes(after.to_vec()),
    ) else {
        return out;
    };
    for e in wb.sheets() {
        let Some(old) = wa.sheets().iter().find(|o| o.name == e.name) else {
            continue;
        };
        let (Some(p), Some(q)) = (&old.part, &e.part) else {
            continue;
        };
        if a.get(p).is_some_and(|x| b.get(q) == Some(x)) {
            out.insert(e.name.clone());
        }
    }
    out
}

/// Column letters of a 0-based column.
fn col_name(col: u32) -> String {
    crate::a1::col_idx_to_letters(col as usize + 1)
}

/// The A1 reference of a 0-based cell.
fn a1(row: u32, col: u32) -> String {
    format!("{}{}", col_name(col), row + 1)
}

/// The largest `content.xml` read, uncompressed.
const MAX_CONTENT_BYTES: u64 = 512 * 1024 * 1024;
const SPREADSHEET_MIME: &str = "application/vnd.oasis.opendocument.spreadsheet";

/// Why a file cannot be converted. [`OdsError::code`] is a stable key for localized messages.
#[derive(Debug, Clone, PartialEq)]
pub enum OdsError {
    /// Not an OpenDocument zip package.
    NotOds,
    /// A flat XML OpenDocument file (`.fods`); only the zip package is read.
    FlatXml,
    /// The package is password-protected.
    Encrypted,
    /// The package has no `content.xml`.
    NoContent,
    /// An OpenDocument file that is not a spreadsheet (text, presentation, ...).
    NotSpreadsheet(String),
    /// The XML or the zip is damaged.
    Corrupt(String),
}

impl OdsError {
    /// Stable key for a localized message (`ods_encrypted`, `ods_flat_xml`, ...).
    pub fn code(&self) -> &'static str {
        match self {
            OdsError::NotOds => "ods_not_ods",
            OdsError::FlatXml => "ods_flat_xml",
            OdsError::Encrypted => "ods_encrypted",
            OdsError::NoContent => "ods_no_content",
            OdsError::NotSpreadsheet(_) => "ods_not_spreadsheet",
            OdsError::Corrupt(_) => "ods_corrupt",
        }
    }
}

impl std::fmt::Display for OdsError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            OdsError::NotOds => f.write_str("not an OpenDocument spreadsheet (not a zip package)"),
            OdsError::FlatXml => f.write_str("flat XML OpenDocument files (.fods) are not supported; save it as .ods or .xlsx first"),
            OdsError::Encrypted => f.write_str("the spreadsheet is password-protected; open it in LibreOffice, remove the password and save it again"),
            OdsError::NoContent => f.write_str("the package has no content.xml"),
            OdsError::NotSpreadsheet(mime) => write!(f, "not a spreadsheet (document type {mime})"),
            OdsError::Corrupt(why) => write!(f, "the spreadsheet is damaged: {why}"),
        }
    }
}

impl std::error::Error for OdsError {}

/// A formula kept as its cached value because it could not be translated.
#[derive(Debug, Clone, PartialEq)]
pub struct Unsupported {
    /// Sheet name.
    pub sheet: String,
    /// A1 address of the cell.
    pub cell: String,
    /// What was not translated, e.g. `function ORG.OPENOFFICE.EASTERSUNDAY`.
    pub token: String,
}

/// What the conversion could not keep.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Report {
    /// Formulas kept as their cached value.
    pub unsupported: Vec<Unsupported>,
    /// More than 5,000,000 cells with a value or a formula: the rest were dropped, whole sheets
    /// among them. What refers to them has a wrong value, so such a package is not to be saved.
    pub truncated: bool,
}

/// The converted package and what it could not keep.
pub struct Converted {
    /// The xlsx package bytes.
    pub xlsx: Vec<u8>,
    /// What the conversion dropped.
    pub report: Report,
}

/// Converts `.ods` bytes to an xlsx package.
pub fn to_xlsx(bytes: &[u8]) -> Result<Vec<u8>, OdsError> {
    convert(bytes).map(|c| c.xlsx)
}

/// Converts `.ods` bytes to an xlsx package plus a report of what was not kept.
pub fn convert(bytes: &[u8]) -> Result<Converted, OdsError> {
    convert_by(
        bytes,
        zip::CompressionMethod::Deflated,
        &Default::default(),
        content::MAX_CELLS,
    )
    .map(|c| c.0)
}

/// [`convert`] with stored (uncompressed) zip entries: the xlsx twin of an edit and the
/// gate's read-back never leave memory, so they skip the deflate and the inflate.
pub(crate) fn convert_stored(bytes: &[u8]) -> Result<(Converted, bool), OdsError> {
    convert_by(
        bytes,
        zip::CompressionMethod::Stored,
        &Default::default(),
        content::MAX_CELLS,
    )
}

/// [`convert_stored`] without the columns, rows and cells of the sheets named in `skip`.
pub(crate) fn convert_skipping(
    bytes: &[u8],
    skip: &std::collections::BTreeSet<String>,
) -> Result<Converted, OdsError> {
    convert_by(
        bytes,
        zip::CompressionMethod::Stored,
        skip,
        content::MAX_CELLS,
    )
    .map(|c| c.0)
}

/// The package, and whether the format of some empty cells was left out ([`content::MAX_CELLS`]).
fn convert_by(
    bytes: &[u8],
    method: zip::CompressionMethod,
    skip: &std::collections::BTreeSet<String>,
    max_cells: usize,
) -> Result<(Converted, bool), OdsError> {
    let mut zip = open_package(bytes)?;
    check_package(&mut zip)?;

    let mut stylesheet = styles::StyleSheet::default();
    if let Some(xml) = entry(&mut zip, "styles.xml", 64 * 1024 * 1024)? {
        let root = dom::parse(&xml).map_err(|e| OdsError::Corrupt(format!("styles.xml: {e}")))?;
        for section in root.elements() {
            stylesheet.add(section);
        }
    }
    let view = match entry(&mut zip, "settings.xml", 16 * 1024 * 1024)? {
        Some(xml) => dom::parse(&xml)
            .map(|root| settings::read(&root))
            .unwrap_or_default(),
        None => settings::Settings::default(),
    };

    let mut report = Report::default();
    let mut book = {
        let file = zip
            .by_name("content.xml")
            .map_err(|_| OdsError::NoContent)?;
        let mut reader =
            quick_xml::Reader::from_reader(BufReader::new(file.take(MAX_CONTENT_BYTES)));
        content::read(&mut reader, stylesheet, &mut report, skip, max_cells)?
    };
    for (i, sheet) in book.sheets.iter_mut().enumerate() {
        if let Some(v) = view.sheets.get(&sheet.name) {
            sheet.frozen = v.frozen;
            sheet.show_grid = v.show_grid.or(view.show_grid).unwrap_or(true);
        } else {
            sheet.show_grid = view.show_grid.unwrap_or(true);
        }
        if view.active.as_deref() == Some(sheet.name.as_str()) {
            book.active = i;
        }
    }
    if book.sheets.is_empty() {
        return Err(OdsError::Corrupt("the spreadsheet has no sheets".into()));
    }
    let xlsx = write::package_of(&book, method).map_err(|e| OdsError::Corrupt(e.to_string()))?;
    Ok((Converted { xlsx, report }, book.formats_cut))
}

type Package<'a> = zip::ZipArchive<std::io::Cursor<&'a [u8]>>;

fn open_package(bytes: &[u8]) -> Result<Package<'_>, OdsError> {
    let head: &[u8] = &bytes[..bytes.len().min(512)];
    let text = String::from_utf8_lossy(head);
    let trimmed = text.trim_start_matches('\u{feff}').trim_start();
    if trimmed.starts_with("<?xml") || trimmed.starts_with("<office:document") {
        return Err(OdsError::FlatXml);
    }
    if !bytes.starts_with(b"PK") {
        return Err(OdsError::NotOds);
    }
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes))
        .map_err(|e| OdsError::Corrupt(e.to_string()))?;
    let limits = crate::zip_limits::Limits::default();
    crate::zip_limits::check_archive(&mut zip, &limits)
        .map_err(|e| OdsError::Corrupt(e.to_string()))?;
    Ok(zip)
}

/// The document type, encryption and `content.xml` checks.
fn check_package(zip: &mut Package<'_>) -> Result<(), OdsError> {
    if let Some(mime) = entry(zip, "mimetype", 1024)? {
        let mime = String::from_utf8_lossy(&mime).trim().to_string();
        if !mime.is_empty() && !mime.starts_with(SPREADSHEET_MIME) {
            return Err(OdsError::NotSpreadsheet(mime));
        }
    }
    if let Some(manifest) = entry(zip, "META-INF/manifest.xml", 16 * 1024 * 1024)? {
        if String::from_utf8_lossy(&manifest).contains("manifest:encryption-data") {
            return Err(OdsError::Encrypted);
        }
    }
    zip.by_name("content.xml")
        .map(|_| ())
        .map_err(|_| OdsError::NoContent)
}

/// A small part of the package, `None` when absent.
fn entry(zip: &mut Package<'_>, name: &str, max: u64) -> Result<Option<Vec<u8>>, OdsError> {
    let Ok(file) = zip.by_name(name) else {
        return Ok(None);
    };
    let mut out = Vec::new();
    file.take(max + 1)
        .read_to_end(&mut out)
        .map_err(|e| OdsError::Corrupt(format!("{name}: {e}")))?;
    if out.len() as u64 > max {
        return Err(OdsError::Corrupt(format!("{name} is too large")));
    }
    Ok(Some(out))
}
