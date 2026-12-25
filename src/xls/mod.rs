//! Legacy Excel 97–2003 workbooks (`.xls`, BIFF8) converted to an in-memory xlsx package, so
//! the xlsx readers, viewers and editors open them unchanged.
//!
//! The OLE2 container is read by [`crate::cfb`] (lenient about directory order); the `Workbook`
//! stream is decoded by our own BIFF8 record reader ([MS-XLS]). Kept: sheet names, order and visibility, cell values (shared
//! strings with rich text, numbers, booleans, errors), number formats and the 1904 date
//! system, fonts, fills, borders, alignment, merges, column widths, row heights, hidden rows
//! and columns, frozen panes, defined names, and formulas decoded from their `ptg` tokens with
//! the cached result. A formula with a token the decoder does not know keeps its cached value
//! as a constant and is listed in [`Report::unsupported`]; nothing is guessed.
//!
//! Pictures on worksheets are kept (PNG, JPEG, DIB, TIFF, and EMF and WMF as metafiles the
//! viewer draws; a PICT, or a metafile it cannot draw, is a labelled box) with
//! the cells they are anchored on; text boxes and simple shapes are drawn, embedded charts and
//! chart sheets become DrawingML charts drawn by [`crate::chart`]; other shapes are counted in
//! [`Report::shapes_left`].
//!
//! Refused with a specific [`XlsError`]: password-protected files (open them through
//! [`crate::offcrypto::unlock`] first; Excel's default password "VelvetSweatshop" is opened
//! here without asking) and BIFF5 or older. VBA macros are dropped and flagged in
//! [`Report::macros_dropped`].
//!
//! ```no_run
//! let bytes = std::fs::read("book.xls").unwrap();
//! let converted = amba_office::xls::convert(&bytes).unwrap();
//! let book = amba_office::xlsx::read::Workbook::from_bytes(converted.xlsx).unwrap();
//! ```

pub(crate) mod anchors;
pub(crate) mod biff_write;
mod chart;
mod chart_out;
pub(crate) mod compile;
pub(crate) mod cond_formats;
pub mod drawing_edit;
pub(crate) mod formula;
pub(crate) mod functions;
pub(crate) mod globals;
pub(crate) mod layout_out;
pub(crate) mod marks;
pub(crate) mod pictures;
mod pictures_out;
pub(crate) mod pivots;
pub(crate) mod ranges;
pub(crate) mod recache;
mod records;
mod save;
pub(crate) mod sheet;
pub(crate) mod shift;
mod structure;
mod styles_out;
mod text_boxes;
pub(crate) mod write;
mod xf_ext;

pub(crate) use recache::{cached_of, same as same_cached};
pub(crate) use save::{canonical_formula, is_cell_table, substream, workbook, Raw, XFCRC, XFEXT};
pub(crate) use styles_out::check as check_styles;

/// The sheet name a BOUNDSHEET record body holds, `None` when the body is too short.
pub(crate) fn sheet_name(boundsheet: &[u8]) -> Option<String> {
    (boundsheet.len() >= 8).then(|| structure::bound_name(boundsheet))
}

/// How many XF records a `Workbook` stream holds (0 when it cannot be read).
pub(crate) fn xf_count(stream: &[u8]) -> usize {
    globals::read(stream).map_or(0, |b| b.xfs.len())
}
pub(crate) use layout_out::{diff as layout_diff, of_sheet as layout_of_sheet};
pub(crate) use save::save_with_base;
pub use save::{save, SaveError, SaveReport, Saved};

/// Synthetic BIFF8 books for tests (the app's tests use it through `test-support`) and for the
/// debug app's QA fixtures. Release builds do not contain it.
#[cfg(any(test, feature = "test-support", debug_assertions))]
#[doc(hidden)]
#[allow(missing_docs)]
pub mod test_writer;
#[cfg(any(test, feature = "test-support", debug_assertions))]
#[doc(hidden)]
#[allow(missing_docs)]
pub mod test_writer_art;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_charts;
#[cfg(test)]
mod tests_drawing;
#[cfg(test)]
mod tests_drawing_edit;
#[cfg(test)]
mod tests_formula;
#[cfg(test)]
mod tests_layout;
#[cfg(test)]
mod tests_pictures;
#[cfg(test)]
mod tests_pivots;
#[cfg(test)]
mod tests_recache;
#[cfg(test)]
mod tests_save;
#[cfg(test)]
mod tests_shapes;
#[cfg(test)]
mod tests_text_boxes;

/// Why a file cannot be converted. [`XlsError::code`] is a stable key for localized messages.
#[derive(Debug, Clone, PartialEq)]
pub enum XlsError {
    /// Not an OLE2 file, or no `Workbook` stream in it.
    NotXls,
    /// The workbook is password-protected (FILEPASS).
    Encrypted,
    /// Excel 5.0/95 (BIFF5) or older; only BIFF8 (Excel 97–2003) is read.
    TooOld,
    /// The record stream is damaged.
    Corrupt(String),
}

impl XlsError {
    /// Stable key for a localized message (`xls_encrypted`, `xls_too_old`, ...).
    pub fn code(&self) -> &'static str {
        match self {
            XlsError::NotXls => "xls_not_biff8",
            XlsError::Encrypted => "xls_encrypted",
            XlsError::TooOld => "xls_too_old",
            XlsError::Corrupt(_) => "xls_corrupt",
        }
    }
}

impl std::fmt::Display for XlsError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            XlsError::NotXls => f.write_str("not an Excel 97-2003 workbook (no Workbook stream)"),
            XlsError::Encrypted => f.write_str("the workbook is password-protected; open it in Excel, remove the password and save it again"),
            XlsError::TooOld => f.write_str("Excel 5.0/95 or older workbooks are not supported; save it as .xlsx in Excel first"),
            XlsError::Corrupt(why) => write!(f, "the workbook is damaged: {why}"),
        }
    }
}

impl std::error::Error for XlsError {}

/// A formula kept as its cached value because one of its tokens could not be decoded.
#[derive(Debug, Clone, PartialEq)]
pub struct Unsupported {
    /// Sheet name; empty for a defined name.
    pub sheet: String,
    /// A1 address of the cell, or `name:<defined name>`.
    pub cell: String,
    /// The token, e.g. `ptgTbl`, `ptgElfLel`, `func#255`, `externalRef`.
    pub token: String,
}

/// What the conversion could not keep.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Report {
    /// Formulas kept as their cached value.
    pub unsupported: Vec<Unsupported>,
    /// The file has a VBA project; xlsx has no macros, so it is dropped.
    pub macros_dropped: bool,
    /// Excel 4 macro sheets, and chart sheets without a chart, written as empty worksheets (a
    /// chart sheet is a worksheet holding its chart).
    pub emptied_sheets: Vec<String>,
    /// Pictures kept on worksheets (a PICT, or an EMF or WMF that cannot be drawn, as a labelled box).
    pub pictures: usize,
    /// Shapes not drawn (office-art shapes and groups that are not yet carried).
    pub shapes_left: usize,
    /// Pivot tables, kept as in the file and listed in the twin (`xl/legacyPivots.xml`).
    pub pivots: usize,
}

/// The converted package and what it could not keep.
pub struct Converted {
    /// The xlsx package bytes.
    pub xlsx: Vec<u8>,
    /// What the conversion dropped.
    pub report: Report,
}

/// Converts BIFF8 bytes to an xlsx package.
pub fn to_xlsx(bytes: &[u8]) -> Result<Vec<u8>, XlsError> {
    convert(bytes).map(|c| c.xlsx)
}

/// Converts BIFF8 bytes to an xlsx package plus a report of what was not kept.
pub fn convert(bytes: &[u8]) -> Result<Converted, XlsError> {
    if let Some(u) = crate::offcrypto::unlock_default(bytes) {
        return convert(&u.plain);
    }
    let (stream, has_vba) = workbook_stream(bytes)?;
    let mut book = globals::read(&stream)?;
    book.macros |= has_vba;
    let mut report = Report {
        macros_dropped: book.macros,
        ..Report::default()
    };
    check_shared(&stream, &book.sheets)?;
    let names: Vec<String> = book.sheets.iter().map(|s| s.name.clone()).collect();
    let mut sheets = Vec::with_capacity(book.sheets.len());
    let mut art = pictures::Pictures::new(book.palette.clone(), book.drawing_group.len());
    let store = pictures::store(&book.drawing_group);
    for meta in &book.sheets {
        let parsed = match meta.kind {
            globals::SheetKind::Worksheet => {
                sheet::read(&stream, meta, &book, &names, &mut report)?
            }
            globals::SheetKind::Chart => {
                chart_sheet(&stream, meta, &book, &names).unwrap_or_else(|| {
                    report.emptied_sheets.push(meta.name.clone());
                    sheet::Sheet::default()
                })
            }
            _ => {
                report.emptied_sheets.push(meta.name.clone());
                sheet::Sheet::default()
            }
        };
        sheets.push(parsed);
    }
    for s in &mut sheets {
        let read = art.read(&store, &s.drawing, &s.objects);
        s.pictures.extend(read);
        report.pictures += s.pictures.len();
    }
    report.shapes_left = art.shapes_left;
    let defined = globals::defined_names(&book, &names, &mut report);
    // The pivots as the twin lists them; a pivot that cannot be read is left out, not guessed.
    let pivots = pivots::read(&stream).unwrap_or_default();
    report.pivots = pivots.len();
    let xlsx = write::package(
        &book,
        &sheets,
        &defined,
        &art.media,
        pivots::twin_xml(&pivots),
    )
    .map_err(|e| XlsError::Corrupt(e.to_string()))?;
    Ok(Converted { xlsx, report })
}

/// The records of all sheets are together at most this many times as large as the stream. Those
/// of a sound file share none, so they are smaller than it; in a damaged one some do.
const MAX_SHARED: usize = 4;

/// Whether the sheets read the same records again and again.
fn check_shared(stream: &[u8], sheets: &[globals::SheetMeta]) -> Result<(), XlsError> {
    let mut left = MAX_SHARED * stream.len();
    for s in sheets {
        let (mut at, mut depth) = (s.offset, 0usize);
        while let Some(h) = at.checked_add(4).and_then(|end| stream.get(at..end)) {
            let len = 4 + usize::from(u16::from_le_bytes([h[2], h[3]]));
            left = left
                .checked_sub(len)
                .ok_or_else(|| XlsError::Corrupt("the sheets share their records".into()))?;
            at += len;
            match u16::from_le_bytes([h[0], h[1]]) {
                0x0809 => depth += 1,
                0x000A if depth <= 1 => break,
                0x000A => depth -= 1,
                _ if depth == 0 => break,
                _ => {}
            }
        }
    }
    Ok(())
}

/// A chart sheet as a worksheet holding its chart over the first cells (X2P-F4c); `None`
/// when it holds no chart.
fn chart_sheet(
    stream: &[u8],
    meta: &globals::SheetMeta,
    book: &globals::Book,
    names: &[String],
) -> Option<sheet::Sheet> {
    let chart = chart::chart_sheet(stream, meta.offset, book, names);
    if chart.groups.is_empty() {
        return None;
    }
    let mut s = sheet::Sheet::default();
    s.pictures.push(pictures::Picture {
        spid: 0,
        from: ((0, 0), (0, 0)),
        to: ((CHART_SHEET_SIZE.0, 0), (CHART_SHEET_SIZE.1, 0)),
        name: chart.title_text().unwrap_or(&meta.name).to_string(),
        descr: String::new(),
        shown: pictures::Shown::Chart(0),
    });
    s.objects.charts.push(chart);
    Some(s)
}

/// Columns and rows a chart sheet's chart spans in the twin.
const CHART_SHEET_SIZE: (u16, u16) = (12, 30);

/// The `Workbook` stream and whether the container holds a VBA project.
fn workbook_stream(bytes: &[u8]) -> Result<(Vec<u8>, bool), XlsError> {
    if bytes.len() >= 4
        && matches!(
            u16::from_le_bytes([bytes[0], bytes[1]]),
            0x0009 | 0x0209 | 0x0409 | 0x0809
        )
    {
        return Err(XlsError::TooOld);
    }
    let file =
        crate::cfb::Compound::open(bytes, &crate::cfb::Limits::default()).map_err(|e| match e {
            crate::cfb::CfbError::NotCfb => XlsError::NotXls,
            other => XlsError::Corrupt(other.to_string()),
        })?;
    let has_vba = file.contains("_VBA_PROJECT_CUR");
    match file.stream("Workbook") {
        Ok(stream) => Ok((stream, has_vba)),
        Err(_) if file.stream("Book").is_ok() => Err(XlsError::TooOld),
        Err(_) => Err(XlsError::NotXls),
    }
}

/// `A1` text of a zero-based cell.
pub(crate) fn a1(row: u32, col: u32) -> String {
    format!("{}{}", col_name(col), row + 1)
}

pub(crate) fn col_name(col: u32) -> String {
    let mut n = col + 1;
    let mut s = Vec::new();
    while n > 0 {
        let r = (n - 1) % 26;
        s.push(b'A' + r as u8);
        n = (n - 1) / 26;
    }
    s.reverse();
    String::from_utf8(s).unwrap_or_default()
}
