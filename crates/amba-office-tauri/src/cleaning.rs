//! Cleaning a workbook: the empty cells and unused styles that make it heavy go, as one step to undo.

use amba_office_session::tidy::{TidyInfo, TidyPhase};
use amba_office_session::{Actor, Version, WriteMeta};
use serde::Serialize;
use tauri::{AppHandle, Runtime};

use crate::edits::{revision, version_text, writing, TOOL};
use crate::pages::Page;
use crate::{blocking, tell, App, Office, Result};

/// A cleaned file.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Cleaned {
    pub file_version: String,
    pub revision_id: Option<String>,
    pub removed_cells: u64,
    pub removed_styles: u64,
    pub bytes_before: u64,
    pub bytes_after: u64,
}

/// How far the cleaning of a file is.
#[derive(Clone, Serialize)]
struct Progress {
    id: String,
    phase: TidyPhase,
}

/// What a cleaning would remove. Reads only.
pub fn info(s: &Office, id: &str) -> Result<TidyInfo> {
    let t = s.files.target(id)?;
    Ok(s.session.tidy_info(&t.path)?)
}

/// `own`: the empty cells with a format of their own go too.
pub fn clean(
    s: &Office,
    id: &str,
    own: bool,
    base: &str,
    progress: &dyn Fn(TidyPhase),
) -> Result<Cleaned> {
    let t = s.files.writable(id)?;
    let base = Version::from(base);
    let out = writing(s, &t, &base, || {
        let meta = WriteMeta::new(&Actor::Owner, TOOL);
        s.session.tidy(&t, own, &base, &meta, progress)
    })?;
    Ok(Cleaned {
        file_version: version_text(&out.write),
        revision_id: revision(&out.write),
        removed_cells: out.removed_cells,
        removed_styles: out.removed_styles,
        bytes_before: out.bytes_before,
        bytes_after: out.write.bytes_written as u64,
    })
}

#[tauri::command(async, rename = "tidy_info")]
pub async fn tidy_info_command(app: App<'_>, id: String) -> Result<TidyInfo> {
    blocking(app, move |s| info(s, &id)).await
}

/// Tells the page each phase (`amba-office://tidy`).
#[tauri::command(async, rename = "tidy")]
pub async fn tidy_command<R: Runtime>(
    app: App<'_>,
    handle: AppHandle<R>,
    page: Page,
    id: String,
    own: bool,
    base: String,
) -> Result<Cleaned> {
    blocking(app, move |s| {
        let progress = |phase| {
            let id = id.clone();
            tell(
                &handle,
                std::slice::from_ref(&page.label),
                "amba-office://tidy",
                Progress { id, phase },
            );
        };
        clean(s, &id, own, &base, &progress)
    })
    .await
}
