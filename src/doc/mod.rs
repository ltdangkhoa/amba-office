//! Legacy Word 97–2003 documents (`.doc`, [MS-DOC]) converted to an in-memory docx package,
//! so the docx layout engine and the Word page view open them unchanged (read-only).
//!
//! The compound file is read by [`crate::cfb`]. From the `WordDocument` and table streams
//! this module reads:
//!
//! - the FIB of every version from Word 97 on (`fib.rs`), and the piece table, including
//!   fast-saved (complex) files and 8-bit (Windows-1252) pieces (`piece.rs`);
//! - character and paragraph properties from the CHPX/PAPX formatted disk pages (`fkp.rs`),
//!   with their sprms mapped to `w:rPr`/`w:pPr` (`sprm.rs`): fonts from `SttbfFfn`, sizes,
//!   bold, italic, underline, strike, caps, colours, highlight, shading, spacing, indents,
//!   alignment, tabs, keep-together, keep-with-next and widow control;
//! - the style sheet with `basedOn` inheritance (`stsh.rs`);
//! - sections: page size, margins, orientation, columns and break type;
//! - tables: row and cell sprms (`sprmTDefTable` widths, legacy and vertical merges, row
//!   and cell borders, shading, row height, alignment);
//! - lists: `PlfLst`/`PlfLfo` to `numbering.xml` with start-at overrides (`lists.rs`).
//!
//! - headers and footers per section (first page, odd and even), footnotes and endnotes,
//!   comments with their authors and ranges (`subdoc.rs`, `story.rs`);
//! - fields as complex fields (instruction and result), `HYPERLINK` fields inside one
//!   paragraph as hyperlinks, and bookmarks;
//! - tracked changes (`sprmCFRMark`, `sprmCFRMarkDel`, paragraph marks included) with their
//!   authors (`SttbfRMark`) and dates, as insertions and deletions;
//! - nested tables, and the property modifiers of fast-saved pieces (`Prm0` and `Prm1`);
//! - inline pictures (`PICF` in the `Data` stream), floating pictures, shapes and text boxes
//!   (`PlcfSpa`, `OfficeArtContent` and the text box story), read by `draw.rs` with
//!   [`crate::odraw`] and written as `wp:inline` and `wp:anchor` with position, wrap and
//!   z-order. EMF and WMF pictures are kept and drawn by
//!   [`crate::metafile`]; a PICT, or a metafile that cannot be drawn, is a labelled placeholder.
//!
//! A group is written member by member, each at its place in the group's rectangle.
//!
//! Not converted (listed in [`Report::left`] when the file has them): WordArt and pictures
//! that cannot be read.
//!
//! Refused with a specific [`DocError`]: encrypted files, Word 6/95 or older, and damaged
//! structures. The text-recovery preview of the app stays the fallback for those.
//!
//! # Limits on hostile input
//!
//! PLC element counts come from their byte lengths, never from count fields; every sprm loop
//! is bounded by its `grpprl`; at most 2^20 pieces; field nesting at most 64; the main text is
//! never longer than the `WordDocument` stream; `basedOn` chains stop at 64 or on a cycle.
//! Nothing here panics on malformed input.
//!
//! ```no_run
//! let bytes = std::fs::read("letter.doc").unwrap();
//! let converted = amba_office::doc::convert(&bytes).unwrap();
//! std::fs::write("letter.docx", converted.docx).unwrap();
//! ```

mod draw;
mod fib;
mod fkp;
mod frame;
mod lists;
mod model;
mod piece;
mod plc;
pub mod save;
mod sprm;
mod story;
mod stsh;
mod subdoc;
mod xml;
mod xml_body;
mod xml_draw;
mod xml_parts;

#[cfg(any(test, feature = "test-support", debug_assertions))]
#[allow(missing_docs)]
pub mod test_draw;
#[cfg(any(test, feature = "test-support", debug_assertions))]
#[allow(missing_docs)]
pub mod test_frames;
#[cfg(any(test, feature = "test-support", debug_assertions))]
#[allow(missing_docs)]
pub mod test_render;
#[cfg(any(test, feature = "test-support", debug_assertions))]
#[allow(missing_docs)]
mod test_stories;
/// Synthetic `.doc` files for tests and the debug app's QA fixtures. Release builds do not
/// contain it.
#[cfg(any(test, feature = "test-support", debug_assertions))]
#[doc(hidden)]
#[allow(missing_docs)]
pub mod test_writer;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_draw;
#[cfg(test)]
mod tests_render;
#[cfg(test)]
mod tests_stories;

pub use fib::StoryLengths;
pub use model::Story;
pub use save::{save, save_with_base, SaveError, SaveReport, Saved};

use crate::cfb::{propset, Compound, Limits};

/// Why a file cannot be converted. [`DocError::code`] is a stable key for localized messages.
#[derive(Debug, Clone, PartialEq)]
pub enum DocError {
    /// Not a compound file with a Word 97–2003 `WordDocument` stream.
    NotDoc,
    /// The document is password-protected.
    Encrypted,
    /// Word 6.0/95 or older.
    TooOld,
    /// A structure is damaged.
    Corrupt(String),
    /// A size, count or depth limit was exceeded.
    Limit(String),
}

impl DocError {
    /// Stable key for a localized message (`doc_encrypted`, `doc_too_old`, ...).
    pub fn code(&self) -> &'static str {
        match self {
            DocError::NotDoc => "doc_not_word97",
            DocError::Encrypted => "doc_encrypted",
            DocError::TooOld => "doc_too_old",
            DocError::Corrupt(_) => "doc_corrupt",
            DocError::Limit(_) => "doc_limit",
        }
    }
}

impl std::fmt::Display for DocError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DocError::NotDoc => f.write_str("not a Word 97-2003 document (no WordDocument stream)"),
            DocError::Encrypted => f.write_str("the document is password-protected"),
            DocError::TooOld => f.write_str("Word 6.0/95 or older documents are not supported"),
            DocError::Corrupt(why) => write!(f, "the document is damaged: {why}"),
            DocError::Limit(why) => write!(f, "the document is over a limit: {why}"),
        }
    }
}

impl std::error::Error for DocError {}

/// What the conversion found and what it left out.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Report {
    /// `nFib` of the file (0x00C1 for Word 97, 0x0101 for 2002, 0x010C for 2003).
    pub n_fib: u16,
    /// A fast-saved file (several pieces).
    pub complex: bool,
    /// Paragraphs of the main text, table cell and row marks included.
    pub paragraphs: usize,
    /// Tables written.
    pub tables: usize,
    /// Story lengths in characters.
    pub stories: Vec<Story>,
    /// PICT pictures, and EMF/WMF ones that cannot be drawn, shown as a labelled placeholder.
    pub metafile_placeholders: usize,
    /// Content kinds the file has that are not converted.
    pub left: Vec<&'static str>,
}

/// A converted document.
#[derive(Debug, Clone)]
pub struct Converted {
    /// The docx package.
    pub docx: Vec<u8>,
    /// What was converted and what was left.
    pub report: Report,
}

/// Converts a `.doc` to a docx package.
pub fn convert(bytes: &[u8]) -> Result<Converted, DocError> {
    let file = Compound::open(bytes, &Limits::default()).map_err(|e| match e {
        crate::cfb::CfbError::Limit(m) => DocError::Limit(m),
        crate::cfb::CfbError::NotCfb => DocError::NotDoc,
        e => DocError::Corrupt(e.to_string()),
    })?;
    let wd = file.stream("WordDocument").map_err(|_| DocError::NotDoc)?;
    let fib = fib::Fib::parse(&wd)?;
    if fib.encrypted {
        return Err(DocError::Encrypted);
    }
    let table = file
        .stream(if fib.table_1 { "1Table" } else { "0Table" })
        .map_err(|_| DocError::Corrupt("the table stream is missing".into()))?;
    let summary = file
        .stream("\u{5}SummaryInformation")
        .ok()
        .and_then(|s| propset::read_summary(&s).ok());
    // Inline pictures live in the `Data` stream; a file without one has none.
    let data = file.stream("Data").unwrap_or_default();
    convert_with_data(&wd, &table, &data, summary.as_ref())
}

/// Converts from the `WordDocument` and table streams, without a `Data` stream.
#[cfg(test)]
fn convert_streams(
    wd: &[u8],
    table: &[u8],
    summary: Option<&propset::Summary>,
) -> Result<Converted, DocError> {
    convert_with_data(wd, table, &[], summary)
}

/// Converts from the `WordDocument`, table and `Data` streams.
fn convert_with_data(
    wd: &[u8],
    table: &[u8],
    data: &[u8],
    summary: Option<&propset::Summary>,
) -> Result<Converted, DocError> {
    let fib = fib::Fib::parse(wd)?;
    if fib.encrypted {
        return Err(DocError::Encrypted);
    }
    // Every Word document ends its main text with a paragraph mark.
    if fib.ccp.text == 0 {
        return Err(DocError::Corrupt("the FIB gives no main text".into()));
    }
    let mut report = Report {
        n_fib: fib.n_fib,
        complex: fib.complex,
        ..Report::default()
    };
    let model = model::read(&fib, wd, table, data)?;
    report.paragraphs = model.paras.len();
    report.stories = model.stories.clone();
    let (title, author) = summary
        .map(|s| (s.title.as_deref(), s.author.as_deref()))
        .unwrap_or((None, None));
    let (docx, tables) = xml_parts::package(&model, title, author).map_err(DocError::Corrupt)?;
    report.tables = tables;
    report.metafile_placeholders = model.art.metafiles.get();
    if model.art.skipped.get() > 0 {
        report.left.push("WordArt and unreadable pictures");
    }
    Ok(Converted { docx, report })
}
