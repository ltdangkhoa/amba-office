//! Excel binary workbooks (`.xlsb`, BIFF12) converted to an in-memory xlsx package, so the
//! xlsx readers, viewers and editors open them unchanged (BIN13).
//!
//! The zip package is read with per-part size caps; each `.bin` part is a BIFF12 record
//! stream ([MS-XLSB]) decoded by our own reader (`records`: framing and BEGIN/END nesting
//! checks). The decoded workbook fills the same model as the `.xls` converter
//! ([`crate::xls`]) and is written by the same xlsx writer, so both produce packages of the
//! same shape. Kept: sheet names, order and visibility, cell values (shared strings with
//! rich text, inline strings, numbers, booleans, errors), number formats and the 1904 date
//! system, fonts, fills, borders, alignment and protection, merges, column widths, row
//! heights, hidden rows and columns, frozen panes, gridlines, the active sheet, defined
//! names, and formulas (shared and array formulas too) decoded from their `ptg` tokens
//! (`ptg12`) with the cached result. A formula with a token the decoder does not know
//! keeps its cached value as a constant and is listed in [`Report::unsupported`]; nothing
//! is guessed. Theme colours are resolved to RGB through the package's theme.
//!
//! Notes and hyperlinks are carried into the twin (the `notes` module), threaded comments
//! and their persons as the XML parts they are (the `threads` module).
//! Not kept in the twin (counted in the [`Report`]): chart sheets and macro sheets (written
//! as empty worksheets), VBA macros, and every record the converter does not
//! read ([`Report::opaque_records`]; the same records, hyperlinks and comment anchors among
//! them, make up the ledger of a part, so a save keeps them).
//!
//! Edits are saved back into the original package by [`save`] (BIN13): only the dirty
//! worksheet, shared string and styles parts are re-encoded, record by record, and
//! [`verify_save`] checks the result before it is written. Inserted or deleted rows and
//! columns, merges and sheet operations are replayed on the records first (BIN15, with the
//! same reference shifter as `.xls`).
//! Password-protected packages are refused with [`XlsbError::Encrypted`].
//!
//! ```no_run
//! let bytes = std::fs::read("book.xlsb").unwrap();
//! let converted = amba_office::xlsb::convert(&bytes).unwrap();
//! let book = amba_office::xlsx::read::Workbook::from_bytes(converted.xlsx).unwrap();
//! ```

mod convert;
mod gate;
mod links_out;
mod notes;
mod notes_out;
mod objects_out;
mod order;
mod pivots_out;
pub(crate) mod ptg12;
mod ranges;
pub(crate) mod records;
mod save;
mod sheet;
mod sheet_out;
mod structure;
mod styles;
mod styles_out;
mod threads;

pub use gate::verify_save;
pub use save::save;
pub(crate) use save::{is_structural, save_with_base};

use std::collections::BTreeMap;

use sha2::{Digest, Sha256};

pub use crate::xls::Unsupported;

/// A synthetic BIFF12 workbook with a pivot table, like `test_writer`'s.
#[cfg(any(test, feature = "test-support", debug_assertions))]
#[doc(hidden)]
#[allow(missing_docs)]
pub mod test_pivot;
/// Synthetic BIFF12 workbooks for tests (the app's tests use it through `test-support`) and
/// for the debug app's QA fixtures. Release builds do not contain it.
#[cfg(any(test, feature = "test-support", debug_assertions))]
#[doc(hidden)]
#[allow(missing_docs)]
pub mod test_writer;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_links;
#[cfg(test)]
mod tests_malformed;
#[cfg(test)]
mod tests_notes;
#[cfg(test)]
mod tests_objects;
#[cfg(test)]
mod tests_pivots;
#[cfg(test)]
mod tests_rich;
#[cfg(test)]
mod tests_save;
#[cfg(test)]
mod tests_structure;
#[cfg(test)]
mod tests_threads;

/// Why a file cannot be converted. [`XlsbError::code`] is a stable key for localized
/// messages.
#[derive(Debug, Clone, PartialEq)]
pub enum XlsbError {
    /// Not a zip package with a BIFF12 workbook part.
    NotXlsb,
    /// The package is password-protected (an encrypted OLE2 container).
    Encrypted,
    /// A part is damaged or over the size limits.
    Corrupt(String),
}

impl XlsbError {
    /// Stable key for a localized message (`xlsb_not_xlsb`, `xlsb_encrypted`, ...).
    pub fn code(&self) -> &'static str {
        match self {
            XlsbError::NotXlsb => "xlsb_not_xlsb",
            XlsbError::Encrypted => "xlsb_encrypted",
            XlsbError::Corrupt(_) => "xlsb_corrupt",
        }
    }
}

impl std::fmt::Display for XlsbError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            XlsbError::NotXlsb => f.write_str("not an Excel binary workbook (no xl/workbook.bin)"),
            XlsbError::Encrypted => f.write_str("the workbook is password-protected; open it in Excel, remove the password and save it again"),
            XlsbError::Corrupt(why) => write!(f, "the workbook is damaged: {why}"),
        }
    }
}

impl std::error::Error for XlsbError {}

/// What the conversion could not keep.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Report {
    /// Formulas kept as their cached value.
    pub unsupported: Vec<Unsupported>,
    /// The package has a VBA project; xlsx has no macros, so it is dropped.
    pub macros_dropped: bool,
    /// Chart sheets, dialog sheets and macro sheets, written as empty worksheets.
    pub emptied_sheets: Vec<String>,
    /// Hyperlinks whose target is missing (no relationship and no location), not kept.
    pub hyperlinks_left: usize,
    /// Records of the converted parts the converter does not read (the ledger entries).
    pub opaque_records: usize,
}

/// The converted package and what it could not keep.
pub struct Converted {
    /// The xlsx package bytes.
    pub xlsx: Vec<u8>,
    /// What the conversion dropped.
    pub report: Report,
}

/// Converts `.xlsb` bytes to an xlsx package.
pub fn to_xlsx(bytes: &[u8]) -> Result<Vec<u8>, XlsbError> {
    convert(bytes).map(|c| c.xlsx)
}

/// Converts `.xlsb` bytes to an xlsx package plus a report of what was not kept.
pub fn convert(bytes: &[u8]) -> Result<Converted, XlsbError> {
    convert::run(bytes)
}

/// The opaque records of one part, as a multiset keyed by (part, record type, SHA-256 of
/// the body without its cell ranges, [`ranges::masked`]; the gate checks those apart), each with the indexes of its records in the part (the anchors).
pub(crate) type Ledger = BTreeMap<(String, u16, [u8; 32]), Vec<usize>>;

/// The [`Ledger`] of a part: every record [`records::known`] does not cover. A save that
/// keeps opaque records must give the same keys with the same counts.
pub(crate) fn ledger(part: &str, part_bytes: &[u8]) -> Result<Ledger, XlsbError> {
    let mut out = Ledger::new();
    for rec in records::Records::new(part_bytes) {
        let rec = rec?;
        if records::known(rec.rt) {
            continue;
        }
        let body = part_bytes.get(rec.body.clone()).unwrap_or_default();
        let hash: [u8; 32] = Sha256::digest(ranges::masked(rec.rt, body)).into();
        out.entry((part.to_string(), rec.rt, hash))
            .or_default()
            .push(rec.index);
    }
    Ok(out)
}
