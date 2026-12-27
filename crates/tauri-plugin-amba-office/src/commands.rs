//! The commands for any file, and those that read a sheet. The others stand beside what they do.

use std::sync::Arc;

use amba_office::numfmt::Locale;
use amba_office::xlsx::view::{SpillRange, ValidationList};
use amba_office_session::{FindMatches, SheetCharts, SheetInfo};
use tauri::ipc::Response;
use tauri::{Runtime, WebviewWindow};

use crate::dialogs;
use crate::edits::{self, CellInput, Edited, Undone};
use crate::files::FileInfo;
use crate::fonts::{self, Face, Licence};
use crate::office::{blocking, App, OpenedFiles, Result};
use crate::views::{self, Area, Cell, FindPage, SheetTabs};

#[tauri::command(async, rename = "open_dialog")]
pub async fn open_dialog_command<R: Runtime>(
    app: App<'_>,
    window: WebviewWindow<R>,
) -> Result<OpenedFiles> {
    blocking(app, move |s| Ok(s.open(&dialogs::open(&window)?))).await
}

/// `None` when the person cancelled.
#[tauri::command(async, rename = "save_copy")]
pub async fn save_copy_command<R: Runtime>(
    app: App<'_>,
    window: WebviewWindow<R>,
    id: String,
) -> Result<Option<FileInfo>> {
    blocking(app, move |s| {
        let source = s.files.target(&id)?;
        let to = dialogs::save_copy(&window, &source.path)?;
        to.map(|to| edits::save_copy(s, &id, &to)).transpose()
    })
    .await
}

#[tauri::command(async, rename = "close")]
pub async fn close_command(app: App<'_>, id: String) -> Result<()> {
    blocking(app, move |s| {
        s.close(&id);
        Ok(())
    })
    .await
}

#[tauri::command(async, rename = "tabs")]
pub async fn tabs_command(app: App<'_>, id: String) -> Result<SheetTabs> {
    blocking(app, move |s| views::tabs(s, &id)).await
}

#[tauri::command(async, rename = "layout")]
pub async fn layout_command(app: App<'_>, id: String, sheet: Option<String>) -> Result<SheetInfo> {
    blocking(app, move |s| views::layout(s, &id, sheet.as_deref())).await
}

/// The cells as bytes, not JSON.
#[tauri::command(async, rename = "tile")]
pub async fn tile_command(
    app: App<'_>,
    id: String,
    sheet: Option<String>,
    area: Area,
    locale: Locale,
    version: Option<String>,
) -> Result<Response> {
    let version = version.map(amba_office_session::Version::from);
    let bytes = blocking(app, move |s| {
        views::tile(s, &id, sheet.as_deref(), area, locale, version.as_ref())
    });
    bytes.await.map(Response::new)
}

#[tauri::command(async, rename = "charts")]
pub async fn charts_command(
    app: App<'_>,
    id: String,
    sheet: Option<String>,
    locale: Locale,
) -> Result<Arc<SheetCharts>> {
    blocking(app, move |s| {
        views::charts(s, &id, sheet.as_deref(), locale)
    })
    .await
}

#[tauri::command(async, rename = "find")]
pub async fn find_command(
    app: App<'_>,
    id: String,
    sheet: Option<String>,
    query: String,
    locale: Locale,
    page: FindPage,
) -> Result<FindMatches> {
    blocking(app, move |s| {
        views::find(s, &id, sheet.as_deref(), &query, locale, &page)
    })
    .await
}

#[tauri::command(async, rename = "find_cancel")]
pub async fn find_cancel_command(app: App<'_>, search_id: String, release: bool) -> Result<()> {
    blocking(app, move |s| {
        s.session.cancel_find(&search_id, release);
        Ok(())
    })
    .await
}

#[tauri::command(async, rename = "validation_list")]
pub async fn validation_list_command(
    app: App<'_>,
    id: String,
    sheet: String,
    at: Cell,
    locale: Locale,
) -> Result<Option<ValidationList>> {
    blocking(app, move |s| {
        views::validation_list(s, &id, &sheet, at, locale)
    })
    .await
}

#[tauri::command(async, rename = "validation_list_accepts")]
pub async fn validation_list_accepts_command(
    app: App<'_>,
    id: String,
    sheet: String,
    at: Cell,
    value: String,
    locale: Locale,
) -> Result<Option<bool>> {
    blocking(app, move |s| {
        views::validation_accepts(s, &id, &sheet, at, &value, locale)
    })
    .await
}

#[tauri::command(async, rename = "spills")]
pub async fn spills_command(app: App<'_>, id: String, sheet: String) -> Result<Vec<SpillRange>> {
    blocking(app, move |s| views::spills(s, &id, &sheet)).await
}

#[tauri::command(async, rename = "edit_cells")]
pub async fn edit_cells_command(
    app: App<'_>,
    id: String,
    sheet: String,
    cells: Vec<CellInput>,
    base: String,
    locale: Locale,
) -> Result<Edited> {
    blocking(app, move |s| {
        edits::edit_cells(s, &id, &sheet, cells, &base, locale)
    })
    .await
}

#[tauri::command(async, rename = "undo")]
pub async fn undo_command(
    app: App<'_>,
    id: String,
    revision: String,
    base: String,
) -> Result<Undone> {
    blocking(app, move |s| edits::undo(s, &id, &revision, &base)).await
}

#[tauri::command(async, rename = "font_faces")]
pub fn font_faces_command() -> Vec<Face> {
    fonts::faces()
}

#[tauri::command(async, rename = "font")]
pub fn font_command(face: usize) -> Result<Response> {
    fonts::bytes(face).map(|b| Response::new(b.to_vec()))
}

#[tauri::command(async, rename = "licences")]
pub fn licences_command() -> Vec<Licence> {
    fonts::licences()
}
