//! The system's open and save dialogs. Only the Rust side can open one.

use std::path::{Path, PathBuf};

use tauri::{Runtime, WebviewWindow};
use tauri_plugin_dialog::{DialogExt, FilePath};

use crate::error::OfficeError;
use crate::files::{format_of, readable, DECKS, DOCUMENTS, TYPES};
use crate::pictures::PICTURES;

fn local(path: FilePath) -> Option<PathBuf> {
    path.into_path().ok()
}

/// The files the person chose; empty when they cancelled. Not on the main thread.
pub fn open<R: Runtime>(window: &WebviewWindow<R>) -> Result<Vec<PathBuf>, OfficeError> {
    #[cfg(all(debug_assertions, feature = "qa"))]
    if let Some(answer) = crate::qa::dialog() {
        return answer;
    }
    let dialog = window.dialog().file().set_parent(window);
    let sheets = readable(&TYPES);
    let documents = readable(&DOCUMENTS);
    let decks = readable(&DECKS);
    // The first one is chosen when the dialog opens.
    let picked = dialog
        .add_filter(
            "Spreadsheets, documents and slide decks",
            &[&sheets[..], &documents, &decks].concat(),
        )
        .add_filter("Spreadsheets", &sheets)
        .add_filter("Word documents", &documents)
        .add_filter("Slide decks", &decks)
        .blocking_pick_files();
    let picked = picked.unwrap_or_default().into_iter();
    Ok(picked.filter_map(local).collect())
}

/// The picture the person chose; `None` when they cancelled. Not on the main thread.
pub fn picture<R: Runtime>(window: &WebviewWindow<R>) -> Result<Option<PathBuf>, OfficeError> {
    #[cfg(all(debug_assertions, feature = "qa"))]
    if let Some(answer) = crate::qa::dialog() {
        return answer.map(|paths| paths.into_iter().next());
    }
    let dialog = window.dialog().file().set_parent(window);
    let picked = dialog
        .add_filter("Pictures", &PICTURES)
        .blocking_pick_file();
    Ok(picked.and_then(local))
}

/// Where to save a copy of `source`; `None` when the person cancelled. Not on the main thread.
pub fn save_copy<R: Runtime>(
    window: &WebviewWindow<R>,
    source: &Path,
) -> Result<Option<PathBuf>, OfficeError> {
    let format = format_of(source);
    save(window, source, &format, " (2)")
}

/// Where to save what is made of `source` as a file of the type `format`; `None` when the person
/// cancelled. Not on the main thread.
pub fn save_as<R: Runtime>(
    window: &WebviewWindow<R>,
    source: &Path,
    format: &str,
) -> Result<Option<PathBuf>, OfficeError> {
    save(window, source, format, "")
}

/// Offers the name of `source` with `mark` after it, in its folder.
pub fn save<R: Runtime>(
    window: &WebviewWindow<R>,
    source: &Path,
    format: &str,
    mark: &str,
) -> Result<Option<PathBuf>, OfficeError> {
    let stem = source.file_stem().unwrap_or_default().to_string_lossy();
    ask(window, source.parent(), &format!("{stem}{mark}"), format)
}

/// Where to save a new file; `None` when the person cancelled. Offers the name `name` in the
/// folder the system chooses. Not on the main thread.
pub fn save_new<R: Runtime>(
    window: &WebviewWindow<R>,
    name: &str,
    format: &str,
) -> Result<Option<PathBuf>, OfficeError> {
    ask(window, None, name, format)
}

fn ask<R: Runtime>(
    window: &WebviewWindow<R>,
    folder: Option<&Path>,
    name: &str,
    format: &str,
) -> Result<Option<PathBuf>, OfficeError> {
    #[cfg(all(debug_assertions, feature = "qa"))]
    if let Some(answer) = crate::qa::dialog() {
        return answer.map(|paths| paths.into_iter().next());
    }
    let mut dialog = window
        .dialog()
        .file()
        .set_parent(window)
        .add_filter(format!(".{format}"), &[format])
        .set_file_name(format!("{name}.{format}"));
    if let Some(folder) = folder {
        dialog = dialog.set_directory(folder);
    }
    Ok(dialog.blocking_save_file().and_then(local))
}
