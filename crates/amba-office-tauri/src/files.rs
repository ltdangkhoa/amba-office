//! The open files. The page knows a file by an id; no path goes to it.

use std::collections::{HashMap, HashSet};
use std::fs::OpenOptions;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use amba_office::edit_pptx::check_ext;
use amba_office_session::{left_out, Hash, Target, DOCUMENT_EXTENSIONS};
use serde::Serialize;

use crate::error::OfficeError;
use crate::text::is_text;

/// The spreadsheets a person can open.
pub const TYPES: [&str; 7] = ["xlsx", "xlsm", "xls", "xlsb", "ods", "csv", "tsv"];

/// Those of `types` this build reads, for the dialogs. Another one that is opened all the same is refused
/// when it is read, with the reason.
pub fn readable(types: &[&'static str]) -> Vec<&'static str> {
    let older = |t: &str| matches!(t, "xls" | "xlsb" | "doc" | "ppt");
    let without = left_out().contains(&"legacy");
    let types = types.iter().copied();
    types.filter(|t| !(without && older(t))).collect()
}

/// The text documents a person can open.
pub const DOCUMENTS: [&str; 2] = ["docx", "doc"];

/// The slide decks a person can open.
pub const DECKS: [&str; 2] = ["pptx", "ppt"];

/// Why a file opens read-only.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub enum ReadOnly {
    /// An `.ods` file is shown, not written.
    Format,
    /// The disk does not let this person write the file.
    Disk,
}

/// An open file as the page sees it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct FileInfo {
    pub id: String,
    pub name: String,
    /// The name of its folder, not the path.
    pub folder: String,
    /// The extension in lower case, without the dot.
    pub format: String,
    pub read_only: Option<ReadOnly>,
    /// The features among `pdf`, `legacy` and `encryption` that this build is without.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub left_out: Vec<&'static str>,
}

struct Entry {
    info: FileInfo,
    target: Target,
    /// The pages that have it open, by the label of their webview. A page counts its own editors and
    /// closes the file once.
    pages: HashSet<String>,
    /// Openings that have no page yet. The file stays for them.
    opening: usize,
    /// The app opened it by itself, for whichever page has the id.
    by_app: bool,
    /// No page used it since the app opened it.
    waiting: bool,
    /// Pages that closed a file of the app. A late call does not open it again.
    left: HashSet<String>,
}

/// The open files by id.
#[derive(Default)]
pub struct Files {
    open: Mutex<HashMap<String, Entry>>,
    /// Held while a file comes or goes with all that is kept of it, always before any other lock: one that
    /// is opened again meanwhile then loses nothing to the one that goes.
    changing: Mutex<()>,
}

pub fn closed() -> OfficeError {
    OfficeError::invalid("closed", "the file is not open")
}

/// The extension of `path` in lower case.
pub fn format_of(path: &Path) -> String {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
    ext.to_ascii_lowercase()
}

/// The last part of `path`; empty for none.
pub fn name_of(path: Option<&Path>) -> String {
    let name = path.and_then(Path::file_name).unwrap_or_default();
    name.to_string_lossy().into_owned()
}

/// The file at `path` for the session. `path` is absolute; its old versions are kept under the
/// hash of it. The only place that makes a target.
pub fn target_of(path: PathBuf) -> Target {
    let key = Hash::of(path.as_os_str().as_encoded_bytes()).to_string();
    Target::new(path, key)
}

/// Asked of the disk each time: a file is replaced through its folder, which would also replace
/// one that is itself protected.
fn read_only(path: &Path, format: &str) -> Option<ReadOnly> {
    if format == "ods" {
        return Some(ReadOnly::Format);
    }
    let refused = |e: std::io::Error| {
        use std::io::ErrorKind::{PermissionDenied, ReadOnlyFilesystem};
        matches!(e.kind(), PermissionDenied | ReadOnlyFilesystem)
    };
    // Opened for writing and closed again. This changes neither the content nor the time.
    let open = OpenOptions::new().write(true).open(path);
    open.is_err_and(refused).then_some(ReadOnly::Disk)
}

fn resolve(path: &Path) -> Result<PathBuf, OfficeError> {
    let gone = |e: std::io::Error| OfficeError::failed("not_found", e.to_string());
    path.canonicalize().map_err(gone)
}

impl Files {
    fn open(&self) -> MutexGuard<'_, HashMap<String, Entry>> {
        self.open.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// See `changing`.
    pub fn changing(&self) -> MutexGuard<'_, ()> {
        self.changing.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Adds the file at `path`, which the person chose: a spreadsheet, a document or a deck. A
    /// file that is open already keeps its id. It stays until [`hold`](Files::hold),
    /// [`give`](Files::give) or [`drop_opening`](Files::drop_opening) says whose it is.
    pub fn add(&self, path: &Path) -> Result<FileInfo, OfficeError> {
        self.add_resolved(resolve(path)?)
    }

    /// [`add`](Files::add) of a `path` that went through [`std::fs::canonicalize`]: this very file, whatever
    /// became of the links on the way to it.
    pub fn add_resolved(&self, path: PathBuf) -> Result<FileInfo, OfficeError> {
        let shown = |p: &Path| {
            let format = format_of(p);
            let format = format.as_str();
            TYPES.contains(&format) || DOCUMENTS.contains(&format) || DECKS.contains(&format)
        };
        self.add_of(
            path,
            shown,
            "a spreadsheet, a document or a deck this app opens",
        )
    }

    /// [`add`](Files::add) of any type this side can edit. The page has no view of templates and of
    /// documents and decks with macros yet, so a person does not get to one.
    pub fn add_any(&self, path: &Path) -> Result<FileInfo, OfficeError> {
        let known = |p: &Path| {
            let format = format_of(p);
            let format = format.as_str();
            TYPES.contains(&format) || DOCUMENT_EXTENSIONS.contains(&format) || check_ext(p).is_ok()
        };
        self.add_of(resolve(path)?, known, "a file this app edits")
    }

    fn add_of(
        &self,
        path: PathBuf,
        known: impl FnOnce(&Path) -> bool,
        what: &str,
    ) -> Result<FileInfo, OfficeError> {
        let format = format_of(&path);
        if !path.is_file() || !known(&path) {
            return Err(OfficeError::invalid(
                "unsupported_format",
                format!("{} is not {what}", name_of(Some(&path))),
            ));
        }
        let read_only = read_only(&path, &format);
        let _one = self.changing();
        let mut open = self.open();
        if let Some(e) = open.values_mut().find(|e| e.target.path == path) {
            e.info.read_only = read_only;
            e.opening += 1;
            return Ok(e.info.clone());
        }
        let info = FileInfo {
            id: uuid::Uuid::new_v4().simple().to_string(),
            name: name_of(Some(&path)),
            folder: name_of(path.parent()),
            format,
            read_only,
            left_out: left_out(),
        };
        let entry = Entry {
            info: info.clone(),
            target: target_of(path),
            pages: HashSet::new(),
            opening: 1,
            by_app: false,
            waiting: false,
            left: HashSet::new(),
        };
        open.insert(info.id.clone(), entry);
        Ok(info)
    }

    /// The file `id` for reading.
    pub fn target(&self, id: &str) -> Result<Target, OfficeError> {
        let open = self.open();
        let entry = open.get(id);
        entry.map(|e| e.target.clone()).ok_or_else(closed)
    }

    /// [`writable_any`](Files::writable_any), but no delimited file: for a change that such a file cannot hold.
    pub fn writable(&self, id: &str) -> Result<Target, OfficeError> {
        let target = self.writable_any(id)?;
        if is_text(&target.path) {
            return Err(OfficeError::invalid(
                "not_in_text",
                "a text file holds values only",
            ));
        }
        Ok(target)
    }

    /// The file `id` for writing, unless it is read-only now.
    pub fn writable_any(&self, id: &str) -> Result<Target, OfficeError> {
        let target = self.target(id)?;
        match read_only(&target.path, &format_of(&target.path)) {
            None => Ok(target),
            Some(ReadOnly::Format) => Err(OfficeError::invalid(
                "read_only_format",
                "files of this type are read-only",
            )),
            Some(ReadOnly::Disk) => Err(OfficeError::invalid("read_only", "the file is read-only")),
        }
    }

    /// The page `page` has the file `id` that was just added. False when the file is not open.
    pub fn hold(&self, id: &str, page: &str) -> bool {
        let mut open = self.open();
        let Some(e) = open.get_mut(id) else {
            return false;
        };
        e.opening = e.opening.saturating_sub(1);
        e.left.remove(page);
        e.pages.insert(page.into());
        true
    }

    /// The app has the file `id` that was just added, for the pages it tells the id.
    pub fn give(&self, id: &str) {
        if let Some(e) = self.open().get_mut(id) {
            e.opening = e.opening.saturating_sub(1);
            (e.by_app, e.waiting) = (true, true);
            e.left.clear();
        }
    }

    /// Nobody has the file `id` that was just added: its page is gone.
    pub fn drop_opening(&self, id: &str) {
        if let Some(e) = self.open().get_mut(id) {
            e.opening = e.opening.saturating_sub(1);
        }
    }

    /// Whether the page `page` has the file `id`. It gets one that the app opened by using it.
    pub fn may_use(&self, id: &str, page: &str) -> bool {
        let mut open = self.open();
        let Some(e) = open.get_mut(id) else {
            return false;
        };
        if e.by_app && !e.left.contains(page) {
            e.pages.insert(page.into());
        }
        let has = e.pages.contains(page);
        e.waiting &= !has;
        has
    }

    /// The page `page` closed the file `id`. Nothing happens when it does not have it.
    pub fn leave(&self, id: &str, page: &str) {
        if let Some(e) = self.open().get_mut(id) {
            e.pages.remove(page);
            if e.by_app {
                e.waiting = false;
                e.left.insert(page.into());
            }
        }
    }

    /// The page `page` is gone. When its webview `stays` and shows a new one, that one may still know the
    /// files of the app, by its address for example, and keeps them.
    pub fn leave_all(&self, page: &str, stays: bool) {
        for e in self.open().values_mut() {
            if !(stays && e.by_app) {
                e.pages.remove(page);
            }
            e.left.remove(page);
        }
    }

    /// Takes out the files that no page has. [`changing`](Files::changing) is held.
    pub fn take_unused(&self) -> Vec<(String, Target)> {
        let mut unused = Vec::new();
        self.open().retain(|id, e| {
            let used = !e.pages.is_empty() || e.opening > 0 || e.waiting;
            if !used {
                unused.push((id.clone(), e.target.clone()));
            }
            used
        });
        unused
    }

    /// The id of the open file at `path` and the pages that have it.
    pub fn readers(&self, path: &Path) -> Option<(String, Vec<String>)> {
        let open = self.open();
        let e = open.values().find(|e| e.target.path == path)?;
        Some((e.info.id.clone(), e.pages.iter().cloned().collect()))
    }

    /// Whether the file with this store key is open.
    pub fn has_key(&self, key: &str) -> bool {
        let open = self.open();
        let mut keys = open.values().filter_map(|e| e.target.store_key.as_deref());
        keys.any(|k| k == key)
    }

    /// The ids of the open files, and where they are.
    pub fn list(&self) -> Vec<(String, PathBuf)> {
        let open = self.open();
        let one = |(id, e): (&String, &Entry)| (id.clone(), e.target.path.clone());
        open.iter().map(one).collect()
    }

    #[cfg(test)]
    pub fn paths(&self) -> Vec<PathBuf> {
        self.list().into_iter().map(|(_, path)| path).collect()
    }

    #[cfg(test)]
    pub fn id_of(&self, path: &Path) -> Option<String> {
        self.readers(path).map(|(id, _)| id)
    }

    /// Takes the file `id` from every page.
    #[cfg(test)]
    pub fn drop_all(&self, id: &str) {
        if let Some(e) = self.open().get_mut(id) {
            e.pages.clear();
            (e.opening, e.waiting) = (0, false);
        }
    }
}
