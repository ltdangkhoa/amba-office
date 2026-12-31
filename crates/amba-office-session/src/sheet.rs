//! The geometry and the cells of a sheet, from the open files.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use amba_office::numfmt::Locale;
use amba_office::xlsx::tile_codec::encode_tile;
use amba_office::xlsx::view::{sheet_layout, LayoutTable, SheetLayout, ViewSheet, ViewWorkbook};

use crate::csv_view::{CsvView, CSV_SHEET_NAME};
use crate::reads::Reading;
use crate::view_cache::ViewCache;
use crate::{SessionError, Stage, Version};

/// Which sheet of a workbook.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum SheetRef<'a> {
    /// The first sheet.
    First,
    /// The sheet with this name. Delimited files have one sheet and do not check it.
    Name(&'a str),
}

/// The named sheet, or the first.
impl<'a> From<Option<&'a str>> for SheetRef<'a> {
    fn from(name: Option<&'a str>) -> SheetRef<'a> {
        name.map_or(SheetRef::First, SheetRef::Name)
    }
}

impl SheetRef<'_> {
    pub(crate) fn index_in(self, wb: &ViewWorkbook) -> Result<usize, SessionError> {
        match self {
            SheetRef::First => Ok(0),
            SheetRef::Name(name) => wb.sheet_index(name).ok_or_else(|| {
                SessionError::invalid("no_sheet", format!("Could not open sheet: {name}"))
            }),
        }
    }
}

/// A window of a sheet: its first row and column, from 0, and its size.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TileArea {
    /// The first row, from 0.
    pub row: u32,
    /// The first column, from 0.
    pub col: u32,
    /// How many rows.
    pub rows: u32,
    /// How many columns.
    pub cols: u32,
}

/// The geometry of a sheet and what a grid needs to know about its file. Serializes to the JSON
/// that `amba-office-render` reads.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct SheetInfo {
    /// The names of all sheets, in tab order.
    pub sheet_names: Vec<String>,
    /// The place of this sheet among them, from 0.
    pub sheet_index: u32,
    /// The workbook counts dates from 1904.
    pub date1904: bool,
    /// The [`Version`] of the file that was read, as text. Edits send it back.
    pub file_version: String,
    /// The sheet's tables; none for delimited files.
    pub tables: Vec<LayoutTable>,
    /// The whole sheet is read. False: `layout` covers the first `rows_read` rows, its last row
    /// is a lower bound, and [`SheetReady`](crate::SessionEvent::SheetReady) brings the rest.
    pub complete: bool,
    /// Rows read (exclusive end) when not complete.
    pub rows_read: Option<u32>,
    /// The workbook is calculated by hand and was changed since: formulas may show an old value.
    pub values_wait: bool,
    /// Row heights, column widths, extent, frozen panes and merges.
    #[serde(flatten)]
    pub layout: SheetLayout,
}

impl SheetInfo {
    pub(crate) fn of_csv(view: &CsvView, version: &Version) -> SheetInfo {
        SheetInfo {
            sheet_names: vec![CSV_SHEET_NAME.to_string()],
            sheet_index: 0,
            date1904: false,
            file_version: version.to_string(),
            tables: Vec::new(),
            complete: true,
            rows_read: None,
            values_wait: false,
            layout: view.layout(),
        }
    }

    /// The sheet `index` of `wb` as far as `sheet` was read.
    fn of_sheet(
        wb: &ViewWorkbook,
        index: usize,
        version: &Version,
        sheet: &ViewSheet,
        rows_read: Option<u32>,
    ) -> SheetInfo {
        SheetInfo {
            sheet_names: wb.sheet_names(),
            sheet_index: index as u32,
            date1904: wb.date1904(),
            file_version: version.to_string(),
            tables: sheet.tables().to_vec(),
            complete: rows_read.is_none(),
            rows_read,
            values_wait: wb.values_wait(),
            layout: sheet_layout(sheet),
        }
    }
}

/// A sheet answered with its head, or without some marks of old values: the rest is still to run.
#[derive(Clone)]
pub struct PendingSheet {
    pub(crate) path: PathBuf,
    pub(crate) wb: Arc<ViewWorkbook>,
    pub(crate) index: usize,
    pub(crate) version: Version,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Workbook,
    Csv,
}

/// The kind of spreadsheet at `path`, by its extension. `what` starts the refusal of others.
pub(crate) fn kind_of(path: &Path, what: &str) -> Result<Kind, SessionError> {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
    let ext = ext.to_lowercase();
    match ext.as_str() {
        "xlsx" | "xlsm" | "xltx" | "xltm" | "xls" | "xlsb" | "ods" => Ok(Kind::Workbook),
        "csv" | "tsv" => Ok(Kind::Csv),
        _ => Err(SessionError::invalid(
            "unsupported_format",
            format!("{what} only available for spreadsheet files, not .{ext}"),
        )),
    }
}

/// A part of an open workbook that could not be read.
pub(crate) fn unreadable(message: String) -> SessionError {
    SessionError::failed(Stage::Read, message)
}

/// The layout of the sheet; for a large sheet not read yet, the layout of its head and the
/// whole read to start (`Some` only for the first request of that head). `Some` too for a whole
/// sheet that may lack marks of old values.
pub(crate) fn layout_head(
    views: &ViewCache,
    path: &Path,
    sheet: SheetRef<'_>,
    version: Version,
    head_rows: u32,
    reading: &Reading,
) -> Result<(SheetInfo, Option<PendingSheet>), SessionError> {
    let wb = reading.run(|| views.get(path))?;
    wb.marks_later();
    let index = sheet.index_in(&wb)?;
    let (head, fresh) = match views.head(&wb, index) {
        Some(kept) => (kept, false),
        None => {
            let read = || wb.sheet_head(index, head_rows).map_err(unreadable);
            let head = reading.run(read)?;
            if head.complete() {
                (head, false)
            } else {
                views.put_head(&wb, index, head)
            }
        }
    };
    let info = SheetInfo::of_sheet(&wb, index, &version, &head.sheet, head.rows_read);
    let rest = fresh || head.complete() && wb.marks_open(index);
    let pending = rest.then(|| PendingSheet {
        path: path.to_path_buf(),
        wb,
        index,
        version,
    });
    Ok((info, pending))
}

/// Reads the whole sheet of `p` (the workbook keeps it; another reader of the sheet waits for
/// this read), drops its head and returns the exact layout.
pub(crate) fn complete(
    views: &ViewCache,
    p: &PendingSheet,
    reading: &Reading,
) -> Result<SheetInfo, SessionError> {
    let read = reading.run(|| p.wb.sheet_at(p.index).map_err(unreadable));
    views.drop_head(&p.wb, p.index);
    let sheet = read?;
    Ok(SheetInfo::of_sheet(
        &p.wb, p.index, &p.version, &sheet, None,
    ))
}

/// The encoded cells of `area`. Rows inside a kept head come from it; others wait for the whole
/// sheet.
pub(crate) fn tile(
    views: &ViewCache,
    path: &Path,
    kind: Kind,
    sheet: SheetRef<'_>,
    area: TileArea,
    locale: Locale,
    reading: &Reading,
) -> Result<Vec<u8>, SessionError> {
    let rows = area.row..area.row.saturating_add(area.rows);
    let cols = area.col..area.col.saturating_add(area.cols);
    if kind == Kind::Csv {
        let view = reading.run(|| views.get_csv(path))?;
        return Ok(view.tile(rows, cols));
    }
    let wb = reading.run(|| views.get(path))?;
    let index = sheet.index_in(&wb)?;
    let head = views
        .head(&wb, index)
        .filter(|h| h.rows_read.is_none_or(|read| rows.end <= read));
    let sheet = match head {
        Some(h) => h.sheet,
        None => reading.run(|| wb.sheet_at(index).map_err(unreadable))?,
    };
    let table = wb.style_table(locale).map_err(unreadable)?;
    Ok(encode_tile(&sheet, &table, index as u32, rows, cols))
}
