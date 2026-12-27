//! Opens a file by a path that comes from the page: only where the app allows it.
//!
//! The app is asked about the place a path leads to, without links and `..`, and that very place is
//! opened. A path it does not allow is refused in the same words whether a file is there or not.

use std::io::ErrorKind::NotFound;
use std::path::{Path, PathBuf};

use crate::error::OfficeError;
use crate::files::FileInfo;
use crate::office::{blocking, App, Office, Result};

/// The app's answer for a path.
pub(crate) type Allow = Box<dyn Fn(&Path) -> bool + Send + Sync>;

fn refused() -> OfficeError {
    OfficeError::invalid("not_allowed", "the app does not open this path")
}

/// Where `path` leads, and whether something is there. `None` when that is not known: the path is
/// relative, or goes through a link that leads nowhere or a folder that cannot be read.
fn resolved(path: &Path) -> Option<(PathBuf, bool)> {
    if !path.is_absolute() {
        return None;
    }
    if let Ok(real) = path.canonicalize() {
        return Some((real, true));
    }
    // The deepest folder that is there, and the names below it.
    let (mut at, mut names) = (path, Vec::new());
    loop {
        // To say "not found" for a link would tell whether there is a file where it leads.
        if !at.symlink_metadata().is_err_and(|e| e.kind() == NotFound) {
            return None;
        }
        // None for `..`, which nothing can stand before.
        names.push(at.file_name()?);
        at = at.parent()?;
        if let Ok(mut real) = at.canonicalize() {
            real.extend(names.iter().rev());
            return Some((real, false));
        }
    }
}

pub fn open(s: &Office, path: &Path) -> Result<FileInfo> {
    let allow = s.allow.as_ref().ok_or_else(refused)?;
    let (path, there) = resolved(path).ok_or_else(refused)?;
    if !allow(&path) {
        return Err(refused());
    }
    if !there {
        return Err(OfficeError::failed("not_found", "the file does not exist"));
    }
    s.files.add_resolved(path)
}

#[tauri::command(async, rename = "open_path")]
pub async fn open_path_command(app: App<'_>, path: PathBuf) -> Result<FileInfo> {
    blocking(app, move |s| open(s, &path)).await
}
