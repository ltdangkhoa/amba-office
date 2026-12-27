//! The open files. The page knows a file by an id; no path goes to it.

use std::collections::HashMap;
use std::fs::OpenOptions;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use amba_office::edit_pptx::check_ext;
use amba_office_session::{left_out, Hash, Target, DOCUMENT_EXTENSIONS};
use serde::Serialize;

use crate::error::OfficeError;

/// The spreadsheets a person can open.
pub const TYPES: [&str; 7] = ["xlsx", "xlsm", "xls", "xlsb", "ods", "csv", "tsv"];

/// The [`TYPES`] this build reads, for the dialogs. Another one that is opened all the same is refused
/// when it is read, with the reason.
pub fn readable_types() -> Vec<&'static str> {
    let older = |t: &str| matches!(t, "xls" | "xlsb");
    let without = left_out().contains(&"legacy");
    let types = TYPES.into_iter();
    types.filter(|t| !(without && older(t))).collect()
}

/// The text documents a person can open.
pub const DOCUMENTS: [&str; 1] = ["docx"];

/// The slide decks a person can open.
pub const DECKS: [&str; 1] = ["pptx"];

/// Why a file opens read-only.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ReadOnly {
    /// Delimited files and `.ods` are shown, not written.
    Format,
    /// The disk does not let this person write the file.
    Disk,
}

/// An open file as the page sees it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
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
}

/// The open files by id.
#[derive(Default)]
pub struct Files {
    open: Mutex<HashMap<String, Entry>>,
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
    if matches!(format, "csv" | "tsv" | "ods") {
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

    /// Adds the file at `path`, which the person chose: a spreadsheet, a `.docx` or a `.pptx`. A
    /// file that is open already keeps its id.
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

    /// [`add`](Files::add) of any type this side can edit. The page has no view of the other decks
    /// and text documents yet, so a person does not get to one.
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
        let mut open = self.open();
        if let Some(e) = open.values_mut().find(|e| e.target.path == path) {
            e.info.read_only = read_only;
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
        };
        open.insert(info.id.clone(), entry);
        Ok(info)
    }

    /// The file `id` for reading.
    pub fn target(&self, id: &str) -> Result<Target, OfficeError> {
        let open = self.open();
        let entry = open.get(id);
        entry
            .map(|e| e.target.clone())
            .ok_or_else(|| OfficeError::invalid("closed", "the file is not open"))
    }

    /// The file `id` for writing, unless it is read-only now.
    pub fn writable(&self, id: &str) -> Result<Target, OfficeError> {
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

    pub fn id_of(&self, path: &Path) -> Option<String> {
        let open = self.open();
        let entry = open.values().find(|e| e.target.path == path);
        entry.map(|e| e.info.id.clone())
    }

    /// Whether the file with this store key is open.
    pub fn has_key(&self, key: &str) -> bool {
        let open = self.open();
        let mut keys = open.values().filter_map(|e| e.target.store_key.as_deref());
        keys.any(|k| k == key)
    }

    /// Where the open files are.
    pub fn paths(&self) -> Vec<PathBuf> {
        let open = self.open();
        open.values().map(|e| e.target.path.clone()).collect()
    }

    pub fn remove(&self, id: &str) -> Option<Target> {
        self.open().remove(id).map(|e| e.target)
    }
}
