//! The system's open and save dialogs. Only the Rust side can open one.

use std::path::{Path, PathBuf};

use tauri::WebviewWindow;
use tauri_plugin_dialog::{DialogExt, FilePath};

use crate::error::StudioError;
use crate::files::{format_of, DECKS, DOCUMENTS, TYPES};

fn local(path: FilePath) -> Option<PathBuf> {
    path.into_path().ok()
}

/// The files the person chose; empty when they cancelled. Not on the main thread.
pub fn open(window: &WebviewWindow) -> Result<Vec<PathBuf>, StudioError> {
    #[cfg(all(debug_assertions, feature = "qa"))]
    if let Some(answer) = crate::qa::dialog() {
        return answer;
    }
    let dialog = window.dialog().file().set_parent(window);
    // The first one is chosen when the dialog opens.
    let picked = dialog
        .add_filter(
            "Spreadsheets, documents and slide decks",
            &[&TYPES[..], &DOCUMENTS, &DECKS].concat(),
        )
        .add_filter("Spreadsheets", &TYPES)
        .add_filter("Word documents", &DOCUMENTS)
        .add_filter("Slide decks", &DECKS)
        .blocking_pick_files();
    let picked = picked.unwrap_or_default().into_iter();
    Ok(picked.filter_map(local).collect())
}

/// Where to save a copy of `source`; `None` when the person cancelled. Not on the main thread.
pub fn save_copy(window: &WebviewWindow, source: &Path) -> Result<Option<PathBuf>, StudioError> {
    let format = format_of(source);
    save(window, source, &format, " (2)")
}

/// Where to save what is made of `source` as a file of the type `format`; `None` when the person
/// cancelled. Not on the main thread.
pub fn save_as(
    window: &WebviewWindow,
    source: &Path,
    format: &str,
) -> Result<Option<PathBuf>, StudioError> {
    save(window, source, format, "")
}

/// Offers the name of `source` with `mark` after it, in its folder.
pub fn save(
    window: &WebviewWindow,
    source: &Path,
    format: &str,
    mark: &str,
) -> Result<Option<PathBuf>, StudioError> {
    let stem = source.file_stem().unwrap_or_default().to_string_lossy();
    ask(window, source.parent(), &format!("{stem}{mark}"), format)
}

/// Where to save a new file; `None` when the person cancelled. Offers the name `name` in the
/// folder the system chooses. Not on the main thread.
pub fn save_new(
    window: &WebviewWindow,
    name: &str,
    format: &str,
) -> Result<Option<PathBuf>, StudioError> {
    ask(window, None, name, format)
}

fn ask(
    window: &WebviewWindow,
    folder: Option<&Path>,
    name: &str,
    format: &str,
) -> Result<Option<PathBuf>, StudioError> {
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
