//! What the page reads of a file: tabs, layout, cells, charts and find.

use std::io::{Read, Seek};
use std::path::Path;
use std::sync::Arc;

use amba_office::numfmt::Locale;
use amba_office::xlsx::sort::current_region;
use amba_office::xlsx::tile_codec::mark_other_version;
use amba_office::xlsx::view::{SheetKind, SheetState, SpillRange, ValidationList, ViewWorkbook};
use amba_office::xlsx::Workbook;
use amba_office_session::plan_validation::CellRule;
use amba_office_session::stats::{check_stats, selection_stats, SelectionStats};
use amba_office_session::{
    legacy_sheet, unlock, CellArea, FindAsk, FindMatches, SessionError, SheetCharts, SheetInfo,
    SheetRef, Target, TileArea, Version,
};
use serde::{Deserialize, Serialize};

use crate::error::OfficeError;
use crate::files::format_of;
use crate::text::is_text;
use crate::{blocking, App, Office};

/// Bytes read from the start of a sheet to find its tab colour.
const HEAD_BYTES: u64 = 4096;

/// The file at `path` as a package, and the version it was read at. An `.xls` or `.xlsb` is
/// converted in memory, and one with a password is decrypted there.
pub(crate) fn package(path: &Path) -> crate::Result<(Version, Workbook)> {
    let failed = |e: String| OfficeError::failed("read", e);
    let unreadable = |e: std::io::Error| failed(e.to_string());
    // The version first: of a file that changes in between, it is the older one.
    let version = Version::of_file(path).map_err(unreadable)?;
    let read = std::fs::read(path).map_err(unreadable)?;
    let mut bytes = unlock::plain(&read)
        .map_err(SessionError::Open)?
        .into_owned();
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
    let file = std::fs::File::open(path).ok();
    match file.and_then(|f| zip::ZipArchive::new(f).ok()) {
        Some(zip) => colors_in(zip, parts),
        None => protected_colors(path, parts).unwrap_or_else(|| vec![None; parts.len()]),
    }
}

/// [`colors`] of a package with a password, which is decrypted in memory.
fn protected_colors(path: &Path, parts: &[Option<String>]) -> Option<Vec<Option<String>>> {
    if !matches!(format_of(path).as_str(), "xlsx" | "xlsm") {
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    let plain = std::io::Cursor::new(unlock::plain(&bytes).ok()?);
    Some(colors_in(zip::ZipArchive::new(plain).ok()?, parts))
}

fn colors_in<R: Read + Seek>(
    mut zip: zip::ZipArchive<R>,
    parts: &[Option<String>],
) -> Vec<Option<String>> {
    let color = |part: &Option<String>| {
        let file = zip.by_name(part.as_deref()?).ok()?;
        let mut head = Vec::new();
        file.take(HEAD_BYTES).read_to_end(&mut head).ok()?;
        color_in(&String::from_utf8_lossy(&head))
    };
    parts.iter().map(color).collect()
}

pub fn tabs(s: &Office, id: &str) -> Result<SheetTabs, OfficeError> {
    tabs_in(s, id, |t| s.session.workbook(t))
}

/// [`tabs`] after a write, whose answer they are: nothing ends this read.
pub fn written_tabs(s: &Office, id: &str) -> Result<SheetTabs, OfficeError> {
    tabs_in(s, id, |t| s.session.views().get(&t.path))
}

fn tabs_in(
    s: &Office,
    id: &str,
    read: impl FnOnce(&Target) -> Result<Arc<ViewWorkbook>, SessionError>,
) -> Result<SheetTabs, OfficeError> {
    let t = s.files.target(id)?;
    if is_text(&t.path) {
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
    let gone = |e: std::io::Error| OfficeError::failed("not_found", e.to_string());
    let version = Version::of_file(&t.path).map_err(gone)?;
    let wb = read(&t)?;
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

pub fn layout(s: &Office, id: &str, sheet: Option<&str>) -> Result<SheetInfo, OfficeError> {
    let t = s.files.target(id)?;
    let info = s.session.layout(&t, sheet.into())?;
    shown(s, id, &t, &info.file_version);
    Ok(info)
}

/// From here on the page has `version` of the file `id`.
pub(crate) fn shown(s: &Office, id: &str, t: &Target, version: &str) {
    s.watch.start(&t.path, Version::from(version).file());
    if s.files.target(id).is_err() {
        // Closed meanwhile.
        s.forget_closed(t);
    }
}

/// The cells of a block. With the `version` of the layout they belong to, those of a file that
/// changed since are marked.
pub fn tile(
    s: &Office,
    id: &str,
    sheet: Option<&str>,
    a: Area,
    locale: Locale,
    version: Option<&Version>,
) -> Result<Vec<u8>, OfficeError> {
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
    crate::qa::tile(a.row, a.col, started.elapsed(), bytes.len());
    Ok(bytes)
}

pub fn charts(
    s: &Office,
    id: &str,
    sheet: Option<&str>,
    locale: Locale,
) -> Result<Arc<SheetCharts>, OfficeError> {
    let t = s.files.target(id)?;
    Ok(s.session.charts(&t, sheet.into(), locale)?)
}

pub fn find(
    s: &Office,
    id: &str,
    sheet: Option<&str>,
    query: &str,
    locale: Locale,
    page: &FindPage,
) -> Result<FindMatches, OfficeError> {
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
    s: &Office,
    id: &str,
    sheet: &str,
    at: Cell,
    locale: Locale,
) -> Result<Option<ValidationList>, OfficeError> {
    let t = s.files.target(id)?;
    let list = s.session.validation_list(&t, sheet, at.row, at.col, locale);
    Ok(list?)
}

/// Whether the list rule of a cell allows `value`, checked against its whole source.
pub fn validation_accepts(
    s: &Office,
    id: &str,
    sheet: &str,
    at: Cell,
    value: &str,
    locale: Locale,
) -> Result<Option<bool>, OfficeError> {
    let t = s.files.target(id)?;
    let accepts = s
        .session
        .validation_accepts(&t, sheet, at.row, at.col, value, locale);
    Ok(accepts?)
}

/// The rule of data validation of a cell, of any kind, as it is typed.
pub fn cell_rule(
    s: &Office,
    id: &str,
    sheet: &str,
    at: Cell,
    locale: Locale,
) -> Result<Option<CellRule>, OfficeError> {
    let t = s.files.target(id)?;
    Ok(s.session.cell_rule(&t, sheet, at.row, at.col, locale)?)
}

/// Whether the rule of a cell allows what is typed; `None` when it cannot be told.
pub fn cell_allows(
    s: &Office,
    id: &str,
    sheet: &str,
    at: Cell,
    value: &str,
    locale: Locale,
) -> Result<Option<bool>, OfficeError> {
    let t = s.files.target(id)?;
    let allows = (s.session).cell_allows(&t, sheet, at.row, at.col, value, locale);
    Ok(allows?)
}

/// The ranges a formula of the sheet fills with its results.
pub fn spills(s: &Office, id: &str, sheet: &str) -> Result<Vec<SpillRange>, OfficeError> {
    let t = s.files.target(id)?;
    Ok(s.session.spill_ranges(&t, sheet)?)
}

/// The filled cells around a cell, up to the first empty row and column: what "select all"
/// takes first. A cell with nothing around it is its own region.
pub fn region(s: &Office, id: &str, sheet: &str, at: Cell) -> Result<CellArea, OfficeError> {
    let t = s.files.target(id)?;
    s.session.with_workbook(&t, |wb| {
        let gone = |e: String| OfficeError::invalid("no_sheet", e);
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
    })
}

#[tauri::command(async, rename = "region")]
pub async fn region_command(
    app: App<'_>,
    id: String,
    sheet: String,
    at: Cell,
) -> Result<CellArea, OfficeError> {
    blocking(app, move |s| region(s, &id, &sheet, at)).await
}

/// Sum, average, count, smallest and largest of `areas`, over the whole sheet.
pub fn stats(
    s: &Office,
    id: &str,
    sheet: &str,
    areas: &[CellArea],
    locale: Locale,
) -> Result<SelectionStats, OfficeError> {
    check_stats(areas)?;
    let t = s.files.target(id)?;
    s.session
        .with_workbook(&t, |wb| Ok(selection_stats(wb, sheet, areas, locale)?))
}

#[tauri::command(async, rename = "stats")]
pub async fn stats_command(
    app: App<'_>,
    id: String,
    sheet: String,
    areas: Vec<CellArea>,
    locale: Option<Locale>,
) -> Result<SelectionStats, OfficeError> {
    blocking(app, move |s| {
        stats(s, &id, &sheet, &areas, s.locale(locale))
    })
    .await
}
