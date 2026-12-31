//! "Save a copy as .xlsx" of an `.xls`, `.xlsb`, `.ods` or delimited file, "Save a copy as .ods" of a
//! delimited one, and what a save repaired.

use std::path::{Path, PathBuf};

use amba_office::numfmt::Locale;
use amba_office_session::{
    repaired, unlock, Actor, CopyOptions, SessionError, Target, Version, WriteMeta,
};
use serde::Serialize;
use tauri::{Runtime, WebviewWindow};

use crate::edits::TOOL;
use crate::error::OfficeError;
use crate::files::{format_of, name_of, target_of, FileInfo};
use crate::pages::Page;
use crate::{blocking, dialogs, App, Office, Result};

/// A copy that is on the disk and open.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct XlsxCopied {
    pub file: FileInfo,
    /// The original has macros. The copy has none.
    pub macros_dropped: bool,
}

/// Refuses the copy of a file with a password until the person agreed that the copy has none.
pub(crate) fn agreed(path: &Path, unprotected: bool) -> Result<()> {
    if unprotected {
        return Ok(());
    }
    let bytes = std::fs::read(path).map_err(|e| OfficeError::failed("read", e.to_string()))?;
    if unlock::has_chosen_password(&bytes) {
        return Err(OfficeError::invalid(
            "crypto_copy_unprotected",
            "the copy will have no password",
        ));
    }
    Ok(())
}

/// The file `to` that the person chose for a copy. Its name gets the ending `format` when it was
/// typed without it.
pub(crate) fn place(to: &Path, format: &str) -> Result<Target> {
    let folder = to.parent().and_then(|p| p.canonicalize().ok());
    let (Some(folder), Some(_)) = (folder, to.file_name()) else {
        return Err(OfficeError::failed("write", "the folder does not exist"));
    };
    let mut name = name_of(Some(to));
    if format_of(to) != format {
        name = format!("{name}.{format}");
    }
    Ok(target_of(folder.join(name)))
}

/// The error for `e`, which came from writing a new file.
pub(crate) fn not_made(e: SessionError) -> OfficeError {
    match e {
        SessionError::Conflict { .. } => OfficeError::invalid(
            "exists",
            "a file with this name exists, nothing was overwritten",
        ),
        e => e.into(),
    }
}

/// Refuses a copy of the file at `path`, read since it had the version `before`, when it changed
/// meanwhile. Another program that writes it in place could have been read half way.
pub(crate) fn unchanged_since(path: &Path, before: Option<Version>) -> Result<()> {
    if before.is_none() || Version::of_file(path).ok() != before {
        return Err(OfficeError::failed(
            "copy_changed",
            "the file changed while it was copied",
        ));
    }
    Ok(())
}

/// Saves the file `id` as the `.xlsx` file `to` and opens it. A file that exists is never
/// written over, whatever the person answered in the system's dialog.
/// `locale`: whose signs the numbers and dates of a delimited file are read by.
pub fn copy_as_xlsx(
    s: &Office,
    id: &str,
    to: &Path,
    unprotected: bool,
    locale: Locale,
) -> Result<XlsxCopied> {
    let from = s.files.target(id)?;
    let to = place(to, "xlsx")?;
    let _running = s.writes.begin();
    let before = Version::of_file(&from.path).ok();
    let meta = WriteMeta::new(&Actor::Owner, TOOL);
    let options = CopyOptions::default()
        .with_unprotected(unprotected)
        .with_numbers(Some(locale.numbers()));
    let done = s.session.copy_as_xlsx(&from, &to, options, &meta);
    let done = done.map_err(not_made)?;
    unchanged_since(&from.path, before)?;
    Ok(XlsxCopied {
        file: s.files.add(&to.path)?,
        macros_dropped: done.macros_dropped,
    })
}

/// Saves the delimited file `id` as the `.ods` file `to` and opens it; the rest as [`copy_as_xlsx`].
pub fn copy_as_ods(s: &Office, id: &str, to: &Path, locale: Locale) -> Result<FileInfo> {
    let from = s.files.target(id)?;
    let to = place(to, "ods")?;
    let _running = s.writes.begin();
    let before = Version::of_file(&from.path).ok();
    let meta = WriteMeta::new(&Actor::Owner, TOOL);
    let options = CopyOptions::default().with_numbers(Some(locale.numbers()));
    let done = s.session.copy_as_ods(&from, &to, options, &meta);
    done.map_err(not_made)?;
    unchanged_since(&from.path, before)?;
    s.files.add(&to.path)
}

/// `None` when the person cancelled.
#[tauri::command(async, rename = "copy_as_ods")]
pub async fn copy_as_ods_command<R: Runtime>(
    app: App<'_>,
    window: WebviewWindow<R>,
    page: Page,
    id: String,
    locale: Option<Locale>,
) -> Result<Option<FileInfo>> {
    blocking(app, move |s| {
        let source = s.files.target(&id)?;
        let to = dialogs::save_as(&window, &source.path, "ods")?;
        let copy = |to: PathBuf| s.hold(&page, copy_as_ods(s, &id, &to, s.locale(locale))?);
        to.map(copy).transpose()
    })
    .await
}

/// `None` when the person cancelled. `unprotected`: they agreed to a copy without the password.
#[tauri::command(async, rename = "copy_as_xlsx")]
pub async fn copy_as_xlsx_command<R: Runtime>(
    app: App<'_>,
    window: WebviewWindow<R>,
    page: Page,
    id: String,
    unprotected: bool,
    locale: Option<Locale>,
) -> Result<Option<XlsxCopied>> {
    blocking(app, move |s| {
        let source = s.files.target(&id)?;
        // Before the dialog: the person decides about the password first.
        agreed(&source.path, unprotected)?;
        let to = dialogs::save_as(&window, &source.path, "xlsx")?;
        let copy = |to: PathBuf| {
            let mut done = copy_as_xlsx(s, &id, &to, unprotected, s.locale(locale))?;
            done.file = s.hold(&page, done.file)?;
            Ok(done)
        };
        to.map(copy).transpose()
    })
    .await
}

/// True once after a save of the file made a damaged one whole.
#[tauri::command(async, rename = "repaired")]
pub async fn repaired_command(app: App<'_>, id: String) -> Result<bool> {
    blocking(app, move |s| Ok(repaired::take(&s.files.target(&id)?.path))).await
}
