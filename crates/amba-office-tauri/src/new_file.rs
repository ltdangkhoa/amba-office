//! New files: the person says where, and the empty file is made there and opened.

use std::path::Path;

use amba_office::new_file;
use amba_office_session::{Actor, Precondition, WriteMeta};
use tauri::{Runtime, WebviewWindow};

use crate::edits::TOOL;
use crate::error::OfficeError;
use crate::files::{name_of, FileInfo};
use crate::pages::Page;
use crate::xlsx_copy::{not_made, place};
use crate::{blocking, dialogs, App, Office, Result};

/// The name of the first sheet, as in a new workbook of Excel.
const SHEET: &str = "Sheet1";

/// The types a new file can have.
fn known(format: &str) -> Result<()> {
    if matches!(format, "xlsx" | "docx" | "pptx") {
        return Ok(());
    }
    Err(OfficeError::invalid(
        "unsupported_type",
        "a new file is an .xlsx, .docx or .pptx file",
    ))
}

/// Makes the empty file `to` of the type `format` and opens it. A file that exists is never written
/// over.
pub fn new_file(s: &Office, to: &Path, format: &str) -> Result<FileInfo> {
    known(format)?;
    let to = place(to, format)?;
    let made = match format {
        "docx" => new_file::document(),
        "pptx" => new_file::deck(),
        _ => new_file::workbook(SHEET),
    };
    let made = made.map_err(|m| OfficeError::failed("internal", m))?;
    let _running = s.writes.begin();
    let meta = WriteMeta::new(&Actor::Owner, TOOL);
    let new = Precondition::MustNotExist;
    let done = s.session.replace(&to, made, &new, &meta);
    done.map_err(not_made)?;
    s.files.add_any(&to.path)
}

/// `None` when the person cancelled the save dialog. `format`: `xlsx`, `docx` or `pptx`. `name`: what
/// the dialog offers, without an ending.
#[tauri::command(async, rename = "new_file")]
pub async fn new_file_command<R: Runtime>(
    app: App<'_>,
    window: WebviewWindow<R>,
    page: Page,
    format: String,
    name: String,
) -> Result<Option<FileInfo>> {
    blocking(app, move |s| {
        known(&format)?;
        // A name, whatever the page sends: never a folder.
        let name = name_of(Some(Path::new(&name)));
        let to = dialogs::save_new(&window, &name, &format)?;
        to.map(|to| s.hold(&page, new_file(s, &to, &format)?))
            .transpose()
    })
    .await
}

#[cfg(test)]
#[path = "new_file_tests.rs"]
mod tests;
