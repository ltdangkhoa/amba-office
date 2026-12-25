//! Packages with a password, for any other kind of fixture:
//! - `locked-<kind>`: the fixture `<kind>`, encrypted the way today's programs do it (agile);
//! - `locked-standard-<kind>`: encrypted the older way;
//! - `locked-default-<kind>`: a workbook under the password that programs try by themselves;
//! - `locked-slow-<kind>`: takes the most rounds a file may ask for, some seconds for each password,
//!   and no password opens it.
//!
//! The first two open with [`QA_PASSWORD`].

use std::path::Path;

use amba_office::encrypted::{self, test_writer, Limits, DEFAULT_WORKBOOK_PASSWORD};
use serde::Serialize;

pub use super::compound::QA_PASSWORD;

pub fn write(kind: &str, path: &Path) -> Option<Result<(), String>> {
    let kind = kind.strip_prefix("locked-")?;
    let (kind, password, agile, slow) = if let Some(kind) = kind.strip_prefix("standard-") {
        (kind, QA_PASSWORD, false, false)
    } else if let Some(kind) = kind.strip_prefix("default-") {
        (kind, DEFAULT_WORKBOOK_PASSWORD, true, false)
    } else if let Some(kind) = kind.strip_prefix("slow-") {
        (kind, QA_PASSWORD, true, true)
    } else {
        (kind, QA_PASSWORD, true, false)
    };
    let lock = |()| {
        let plain = std::fs::read(path).map_err(|e| e.to_string())?;
        let mut file =
            test_writer::lock_new(&plain, password, agile).map_err(|e| e.to_string())?;
        if slow {
            let rounds = Limits::default().max_spin_count;
            file = test_writer::with_rounds(&file, rounds).map_err(|e| e.to_string())?;
        }
        std::fs::write(path, file).map_err(|e| e.to_string())
    };
    Some(super::write(kind, path)?.and_then(lock))
}

/// What a file on the disk is to somebody with a password.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Opened {
    /// The file is an encrypted package.
    pub encrypted: bool,
    /// The code of the refusal; `None` when the password opens it.
    pub refused: Option<&'static str>,
    /// The part asked for, as text. Read in memory: no decrypted copy is written.
    pub part: Option<String>,
}

/// Opens the file at `path` with `password` and reads `part` of the package.
pub fn open(path: &Path, password: &str, part: &str) -> Result<Opened, String> {
    use std::io::Read;
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let encrypted = encrypted::is_encrypted(&bytes);
    let plain = match encrypted::unlock(&bytes, password, &Limits::default()) {
        Ok(open) => open.package,
        Err(e) => {
            return Ok(Opened {
                encrypted,
                refused: Some(e.code()),
                part: None,
            })
        }
    };
    let zip = zip::ZipArchive::new(std::io::Cursor::new(plain));
    let mut zip = zip.map_err(|e| e.to_string())?;
    let mut text = String::new();
    let found = match zip.by_name(part) {
        Ok(mut file) => file.read_to_string(&mut text).map(|_| true),
        Err(_) => Ok(false),
    };
    let found = found.map_err(|e| e.to_string())?;
    Ok(Opened {
        encrypted,
        refused: None,
        part: found.then_some(text),
    })
}
