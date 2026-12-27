//! The PDF of a workbook: its pages to look at, the file, and the page setup saved in the workbook.

use std::path::{Path, PathBuf};

use amba_office::display::pdf::collect_missing_scripts;
use amba_office::numfmt::Locale;
use amba_office_session::print::{
    check_page_setup, plan_page_setup, print_options, PrintLayout, PrintOverrides, PrintSheets,
};
use amba_office_session::{atomic_write, sync_folder, Target};
use serde::{Deserialize, Serialize};
use tauri::ipc::Response;
use tauri::{Runtime, WebviewWindow};

use crate::changes::{change, Saved};
use crate::error::OfficeError;
use crate::files::{format_of, name_of};
use crate::{blocking, dialogs, App, Office, Result};

/// What to print, as the dialog asks for it.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct Job {
    pub sheets: PrintSheets,
    /// `None` prints by the page setup of the file.
    pub overrides: Option<PrintOverrides>,
    /// How the person reads numbers and dates; `None`: as in the other calls that do not say it.
    #[serde(default)]
    pub locale: Option<Locale>,
}

/// A PDF that is on the disk.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Pdf {
    pub name: String,
    /// Scripts no font of the app covers: their letters are empty boxes.
    pub missing_scripts: Vec<String>,
}

fn options(s: &Office, t: &Target, job: &Job) -> amba_office::xlsx::print::PrintOptions {
    print_options(
        job.overrides.as_ref(),
        s.locale(job.locale),
        &name_of(Some(&t.path)),
    )
}

pub fn layout(s: &Office, id: &str, job: &Job) -> Result<PrintLayout> {
    let t = s.files.target(id)?;
    Ok(s.session
        .print_layout(&t, &job.sheets, &options(s, &t, job))?)
}

/// The page `page`, from 0, as an encoded drawing.
pub fn page(s: &Office, id: &str, job: &Job, page: usize) -> Result<Vec<u8>> {
    let t = s.files.target(id)?;
    let options = options(s, &t, job);
    Ok(s.session.print_page(&t, &job.sheets, &options, page)?)
}

/// Where the PDF goes when the person chose `to`. A name typed without `.pdf` gets it; the
/// system's dialog did not ask about that name, so a file that has it stays.
fn pdf_path(to: &Path) -> Result<PathBuf> {
    if format_of(to) == "pdf" {
        return Ok(to.to_path_buf());
    }
    let to = to.with_file_name(format!("{}.pdf", name_of(Some(to))));
    if to.symlink_metadata().is_ok() {
        return Err(OfficeError::invalid(
            "exists",
            "a file with this name exists, nothing was overwritten",
        ));
    }
    Ok(to)
}

/// The PDF, and the scripts no font of the app covers.
pub fn bytes(s: &Office, id: &str, job: &Job) -> Result<(Vec<u8>, Vec<String>)> {
    let t = s.files.target(id)?;
    let (pdf, missing) = collect_missing_scripts(|| {
        s.session
            .print_pdf(&t, &job.sheets, &options(s, &t, job))
            .map_err(OfficeError::from)
    });
    Ok((pdf?, missing))
}

/// Writes the PDF of the file `id` to `to`, which the person chose.
pub fn export(s: &Office, id: &str, job: &Job, to: &Path) -> Result<Pdf> {
    save_pdf(s, to, || bytes(s, id, job))
}

/// Writes the PDF that `make` answers, with the scripts no font of the app covers, to `to`. It is
/// there whole or, after an error, not at all: a file that was there stays then.
pub(crate) fn save_pdf(
    s: &Office,
    to: &Path,
    make: impl FnOnce() -> Result<(Vec<u8>, Vec<String>)>,
) -> Result<Pdf> {
    let to = pdf_path(to)?;
    let _running = s.writes.begin();
    let (bytes, missing_scripts) = make()?;
    let failed = |e: std::io::Error| OfficeError::failed("write", e.to_string());
    if !to.parent().is_some_and(Path::is_dir) {
        return Err(OfficeError::failed("write", "the folder does not exist"));
    }
    atomic_write(&to, &bytes).map_err(failed)?;
    to.parent().into_iter().for_each(sync_folder);
    Ok(Pdf {
        name: name_of(Some(&to)),
        missing_scripts,
    })
}

/// Saves the choices of the dialog as the page setup of `sheets`.
pub fn page_setup(
    s: &Office,
    id: &str,
    sheets: &[String],
    overrides: &PrintOverrides,
    base: &str,
) -> Result<Saved> {
    check_page_setup(sheets, overrides)?;
    let done = change(s, id, base, |wb| {
        Ok((plan_page_setup(wb, sheets, overrides)?, ()))
    })?;
    Ok(done.0)
}

#[tauri::command(async, rename = "print_layout")]
pub async fn print_layout_command(app: App<'_>, id: String, job: Job) -> Result<PrintLayout> {
    blocking(app, move |s| layout(s, &id, &job)).await
}

/// The drawing as bytes, not JSON.
#[tauri::command(async, rename = "print_page")]
pub async fn print_page_command(
    app: App<'_>,
    id: String,
    job: Job,
    page: usize,
) -> Result<Response> {
    let bytes = blocking(app, move |s| self::page(s, &id, &job, page)).await;
    bytes.map(Response::new)
}

/// `None` when the person cancelled the save dialog.
#[tauri::command(async, rename = "export_pdf")]
pub async fn export_pdf_command<R: Runtime>(
    app: App<'_>,
    window: WebviewWindow<R>,
    id: String,
    job: Job,
) -> Result<Option<Pdf>> {
    blocking(app, move |s| {
        let source = s.files.target(&id)?;
        let to = dialogs::save_as(&window, &source.path, "pdf")?;
        to.map(|to| export(s, &id, &job, &to)).transpose()
    })
    .await
}

#[tauri::command(async, rename = "page_setup")]
pub async fn page_setup_command(
    app: App<'_>,
    id: String,
    sheets: Vec<String>,
    overrides: PrintOverrides,
    base: String,
) -> Result<Saved> {
    blocking(app, move |s| page_setup(s, &id, &sheets, &overrides, &base)).await
}
