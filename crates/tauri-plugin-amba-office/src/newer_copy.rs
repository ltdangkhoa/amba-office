//! "Save a copy as .docx" of a `.doc` file, and as `.pptx` of a `.ppt` file.

use std::path::Path;

use amba_office_session::{Actor, CopyOptions, Version, WriteMeta};
use tauri::{Runtime, WebviewWindow};

use crate::edits::TOOL;
use crate::error::OfficeError;
use crate::files::{format_of, FileInfo};
use crate::pages::Page;
use crate::xlsx_copy::{agreed, not_made, place, unchanged_since};
use crate::{blocking, dialogs, App, Office, Result};

/// The type of the newer copy of the file at `path`.
fn newer(path: &Path) -> Result<&'static str> {
    match format_of(path).as_str() {
        "doc" => Ok("docx"),
        "ppt" => Ok("pptx"),
        other => Err(OfficeError::invalid(
            "unsupported_type",
            format!("a .{other} file has no such copy"),
        )),
    }
}

/// Saves the older file `id` in the newer type as `to` and opens it. The original stays, and a
/// file that exists is never written over. `unprotected`: the person agreed that the copy of a
/// file with a password has none.
pub fn copy_as_newer(s: &Office, id: &str, to: &Path, unprotected: bool) -> Result<FileInfo> {
    let from = s.files.target(id)?;
    let format = newer(&from.path)?;
    let to = place(to, format)?;
    let _running = s.writes.begin();
    let before = Version::of_file(&from.path).ok();
    let meta = WriteMeta::new(&Actor::Owner, TOOL);
    let options = CopyOptions::default().with_unprotected(unprotected);
    let done = match format {
        "docx" => s.session.copy_as_docx(&from, &to, options, &meta),
        _ => s.session.copy_as_pptx(&from, &to, options, &meta),
    };
    done.map_err(not_made)?;
    unchanged_since(&from.path, before)?;
    s.files.add_any(&to.path)
}

/// `None` when the person cancelled. `unprotected`: they agreed to a copy without the password.
#[tauri::command(async, rename = "copy_as_newer")]
pub async fn copy_as_newer_command<R: Runtime>(
    app: App<'_>,
    window: WebviewWindow<R>,
    page: Page,
    id: String,
    unprotected: bool,
) -> Result<Option<FileInfo>> {
    blocking(app, move |s| {
        let source = s.files.target(&id)?.path;
        // Before the dialog: the person decides about the password first.
        agreed(&source, unprotected)?;
        let to = dialogs::save_as(&window, &source, newer(&source)?)?;
        to.map(|to| s.hold(&page, copy_as_newer(s, &id, &to, unprotected)?))
            .transpose()
    })
    .await
}
