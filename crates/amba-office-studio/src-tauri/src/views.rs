//! What the page reads of a file: tabs, layout, cells, charts and find.

use std::io::Read;
use std::path::Path;
use std::sync::Arc;

use amba_office::numfmt::Locale;
use amba_office::xlsx::sort::current_region;
use amba_office::xlsx::tile_codec::mark_other_version;
use amba_office::xlsx::view::{SheetKind, SheetState, SpillRange, ValidationList};
use amba_office::xlsx::Workbook;
use amba_office_session::legacy_sheet;
use amba_office_session::stats::{check_stats, selection_stats, SelectionStats};
use amba_office_session::{
    CellArea, FindAsk, FindMatches, SessionError, SheetCharts, SheetInfo, SheetRef, Target,
    TileArea, Version,
};
use serde::{Deserialize, Serialize};

use crate::error::StudioError;
use crate::files::format_of;
use crate::{blocking, App, Studio};

/// Bytes read from the start of a sheet to find its tab colour.
const HEAD_BYTES: u64 = 4096;
/// The start of a compound file, which a package with a password is.
const CFB_MAGIC: [u8; 8] = [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];

/// The file at `path` as a package, and the version it was read at. An `.xls` or `.xlsb` is
/// converted in memory.
pub(crate) fn package(path: &Path) -> crate::Result<(Version, Workbook)> {
    let failed = |e: String| StudioError::failed("read", e);
    let unreadable = |e: std::io::Error| failed(e.to_string());
    // The version first: of a file that changes in between, it is the older one.
    let version = Version::of_file(path).map_err(unreadable)?;
    let mut bytes = std::fs::read(path).map_err(unreadable)?;
    let format = format_of(path);
    if legacy_sheet::is_legacy(&format) {
        bytes = legacy_sheet::to_xlsx(&format, &bytes).map_err(SessionError::Open)?;
    }
    Ok((version, Workbook::open(bytes).map_err(failed)?))
}

/// A sheet tab.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SheetTab {
    pub name: String,
    pub state: SheetState,
    /// `RRGGBB`.
    pub tab_color: Option<String>,
    /// A chart sheet or another sheet without cells.
    pub chart: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SheetTabs {
    pub file_version: String,
    pub sheets: Vec<SheetTab>,
    /// The tab that was selected when the file was saved.
    pub active_tab: usize,
}

/// A window of a sheet, from 0.
#[derive(Debug, Clone, Copy, Deserialize)]
pub struct Area {
    pub row: u32,
    pub col: u32,
    pub rows: u32,
    pub cols: u32,
}

/// A cell, from 0.
#[derive(Debug, Clone, Copy, Deserialize)]
pub struct Cell {
    pub row: u32,
    pub col: u32,
}

/// One page of a search.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FindPage {
    pub from: Option<(u32, u32)>,
    pub limit: Option<usize>,
    pub search_id: Option<String>,
}

/// The error for `e`, which came from reading `t`. The readers do not know that an `.xlsx` can
/// have a password; no password opens one here.
pub(crate) fn unread(t: &Target, e: SessionError) -> StudioError {
    let opaque = matches!(e, SessionError::Failed { .. } | SessionError::Open(_));
    if opaque && has_password(&t.path) {
        return StudioError::invalid(
            "password_unsupported",
            "files of this type do not open with a password",
        );
    }
    e.into()
}

fn has_password(path: &Path) -> bool {
    let mut magic = [0; 8];
    let head = std::fs::File::open(path).and_then(|mut f| f.read_exact(&mut magic));
    if head.is_err() || magic != CFB_MAGIC {
        return false;
    }
    let name: Vec<u8> = "EncryptedPackage"
        .encode_utf16()
        .flat_map(u16::to_le_bytes)
        .collect();
    std::fs::read(path).is_ok_and(|b| b.windows(name.len()).any(|w| w == name))
}

/// The colour in the start of a sheet's XML.
fn color_in(head: &str) -> Option<String> {
    let head = head.split("sheetData").next()?;
    let tag = head.split("tabColor ").nth(1)?.split('>').next()?;
    let rgb = tag.split("rgb=\"").nth(1)?.split('"').next()?;
    let hex = rgb.len() == 8 && rgb.bytes().all(|b| b.is_ascii_hexdigit());
    hex.then(|| rgb[2..].to_ascii_uppercase())
}

/// The tab colours of `parts`; none for the older formats, which are not packages.
fn colors(path: &Path, parts: &[Option<String>]) -> Vec<Option<String>> {
    let zip = std::fs::File::open(path).ok();
    let mut zip = zip.and_then(|f| zip::ZipArchive::new(f).ok());
    let mut color = |part: &Option<String>| {
        let file = zip.as_mut()?.by_name(part.as_deref()?).ok()?;
        let mut head = Vec::new();
        file.take(HEAD_BYTES).read_to_end(&mut head).ok()?;
        color_in(&String::from_utf8_lossy(&head))
    };
    parts.iter().map(&mut color).collect()
}

pub fn tabs(s: &Studio, id: &str) -> Result<SheetTabs, StudioError> {
    let t = s.files.target(id)?;
    if matches!(format_of(&t.path).as_str(), "csv" | "tsv") {
        let info = s.session.layout(&t, SheetRef::First)?;
        let sheets = info.sheet_names.into_iter().map(|name| SheetTab {
            name,
            state: SheetState::Visible,
            tab_color: None,
            chart: false,
        });
        return Ok(SheetTabs {
            file_version: info.file_version,
            sheets: sheets.collect(),
            active_tab: 0,
        });
    }
    // Before the sheets are read: a file that changes in between is asked for again.
    let gone = |e: std::io::Error| StudioError::failed("not_found", e.to_string());
    let version = Version::of_file(&t.path).map_err(gone)?;
    let wb = s.session.workbook(&t).map_err(|e| unread(&t, e))?;
    let parts: Vec<_> = wb.sheets().iter().map(|s| s.part.clone()).collect();
    let sheets = wb.sheets().iter().zip(colors(&t.path, &parts));
    Ok(SheetTabs {
        file_version: version.to_string(),
        sheets: sheets
            .map(|(s, tab_color)| SheetTab {
                name: s.name.clone(),
                state: s.state,
                tab_color,
                chart: s.kind != SheetKind::Worksheet,
            })
            .collect(),
        active_tab: wb.active_tab(),
    })
}

pub fn layout(s: &Studio, id: &str, sheet: Option<&str>) -> Result<SheetInfo, StudioError> {
    let t = s.files.target(id)?;
    let info = s
        .session
        .layout(&t, sheet.into())
        .map_err(|e| unread(&t, e))?;
    shown(s, id, &t, &info.file_version);
    Ok(info)
}

/// From here on the page has `version` of the file `id`.
pub(crate) fn shown(s: &Studio, id: &str, t: &Target, version: &str) {
    s.watch.start(&t.path, Version::from(version));
    if s.files.target(id).is_err() {
        // Closed meanwhile.
        s.forget(t);
    }
}

/// The cells of a block. With the `version` of the layout they belong to, those of a file that
/// changed since are marked.
pub fn tile(
    s: &Studio,
    id: &str,
    sheet: Option<&str>,
    a: Area,
    locale: Locale,
    version: Option<&Version>,
) -> Result<Vec<u8>, StudioError> {
    let t = s.files.target(id)?;
    let area = TileArea {
        row: a.row,
        col: a.col,
        rows: a.rows,
        cols: a.cols,
    };
    #[cfg(all(debug_assertions, feature = "qa"))]
    let started = std::time::Instant::now();
    let read = |v| s.session.tile(&t, sheet.into(), area, locale, v);
    let bytes = match read(version) {
        Err(SessionError::Conflict { .. }) => {
            let mut bytes = read(None)?;
            mark_other_version(&mut bytes);
            bytes
        }
        read => read?,
    };
    #[cfg(all(debug_assertions, feature = "qa"))]
    amba_office_qa::perf::record_tile(a.row, a.col, started.elapsed(), bytes.len());
    Ok(bytes)
}

pub fn charts(
    s: &Studio,
    id: &str,
    sheet: Option<&str>,
    locale: Locale,
) -> Result<Arc<SheetCharts>, StudioError> {
    let t = s.files.target(id)?;
    Ok(s.session.charts(&t, sheet.into(), locale)?)
}

pub fn find(
    s: &Studio,
    id: &str,
    sheet: Option<&str>,
    query: &str,
    locale: Locale,
    page: &FindPage,
) -> Result<FindMatches, StudioError> {
    let t = s.files.target(id)?;
    let mut ask = FindAsk::new(query, locale);
    if let Some(limit) = page.limit {
        ask = ask.page(page.from.unwrap_or_default(), limit);
    }
    if let Some(id) = &page.search_id {
        ask = ask.in_search(id);
    }
    Ok(s.session.find(&t, sheet.into(), &ask)?)
}

/// The list rule of a cell with the values it offers; `None` for a cell without one.
pub fn validation_list(
    s: &Studio,
    id: &str,
    sheet: &str,
    at: Cell,
    locale: Locale,
) -> Result<Option<ValidationList>, StudioError> {
    let t = s.files.target(id)?;
    let list = s.session.validation_list(&t, sheet, at.row, at.col, locale);
    Ok(list?)
}

/// Whether the list rule of a cell allows `value`, checked against its whole source.
pub fn validation_accepts(
    s: &Studio,
    id: &str,
    sheet: &str,
    at: Cell,
    value: &str,
    locale: Locale,
) -> Result<Option<bool>, StudioError> {
    let t = s.files.target(id)?;
    let accepts = s
        .session
        .validation_accepts(&t, sheet, at.row, at.col, value, locale);
    Ok(accepts?)
}

/// The ranges a formula of the sheet fills with its results.
pub fn spills(s: &Studio, id: &str, sheet: &str) -> Result<Vec<SpillRange>, StudioError> {
    let t = s.files.target(id)?;
    Ok(s.session.spill_ranges(&t, sheet)?)
}

/// The filled cells around a cell, up to the first empty row and column: what "select all"
/// takes first. A cell with nothing around it is its own region.
pub fn region(s: &Studio, id: &str, sheet: &str, at: Cell) -> Result<CellArea, StudioError> {
    let t = s.files.target(id)?;
    let wb = s.session.workbook(&t)?;
    let gone = |e: String| StudioError::invalid("no_sheet", e);
    let shown = wb.sheet(sheet).map_err(gone)?;
    let Some(used) = shown.value_range() else {
        return Ok(CellArea {
            first_row: at.row,
            first_col: at.col,
            last_row: at.row,
            last_col: at.col,
        });
    };
    let filled = |row: u32, col: u32| {
        let cell = shown.cell(row, col);
        cell.is_some_and(|c| !c.value.is_empty() || c.formula.is_some())
    };
    let (last_row, last_col) = (used.last_row.max(at.row), used.last_col.max(at.col));
    let r = current_region(filled, at.row, at.col, last_row, last_col);
    Ok(CellArea {
        first_row: r.first_row,
        first_col: r.first_col,
        last_row: r.last_row,
        last_col: r.last_col,
    })
}

#[tauri::command(async)]
pub async fn studio_region(
    app: App<'_>,
    id: String,
    sheet: String,
    at: Cell,
) -> Result<CellArea, StudioError> {
    blocking(app, move |s| region(s, &id, &sheet, at)).await
}

/// Sum, average, count, smallest and largest of `areas`, over the whole sheet.
pub fn stats(
    s: &Studio,
    id: &str,
    sheet: &str,
    areas: &[CellArea],
    locale: Locale,
) -> Result<SelectionStats, StudioError> {
    check_stats(areas)?;
    let t = s.files.target(id)?;
    let wb = s.session.workbook(&t)?;
    Ok(selection_stats(&wb, sheet, areas, locale)?)
}

#[tauri::command(async)]
pub async fn studio_stats(
    app: App<'_>,
    id: String,
    sheet: String,
    areas: Vec<CellArea>,
    locale: String,
) -> Result<SelectionStats, StudioError> {
    let locale = Locale::from_tag(&locale);
    blocking(app, move |s| stats(s, &id, &sheet, &areas, locale)).await
}
