//! CSV and TSV files as one sheet. They are read by [`amba_office::delimited`], whose parts are here
//! too, for an app that shows such a file another way: so both number rows alike.
//!
//! A session keeps the spaces around a field ([`ViewOptions::keep_spaces`]), which [`Records`] and
//! [`CsvView::from_text`] trim unless asked. How it reads a file can be chosen with
//! [`Session::read_text_as`](crate::Session::read_text_as).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use amba_office::delimited::TextEncoding;
pub use amba_office::delimited::{
    decode_text, delimiter_for, general_align, DelimitedView as CsvView, Records, ViewOptions,
    AUTO_WIDTH_ROWS, INDEX_STRIDE, SHEET_NAME as CSV_SHEET_NAME,
};

use crate::error::read_error;
use crate::{ReadTextAs, SessionError};

/// How the delimited files of a session are read.
#[derive(Default)]
pub(crate) struct Choices(Mutex<Chosen>);

#[derive(Default)]
struct Chosen {
    /// Of a file that is not UTF-8 and has no encoding of its own below.
    legacy: Option<TextEncoding>,
    files: HashMap<PathBuf, Choice>,
}

#[derive(Default, Clone, Copy)]
struct Choice {
    read_as: ReadTextAs,
    legacy: Option<TextEncoding>,
}

impl Choices {
    fn chosen(&self) -> std::sync::MutexGuard<'_, Chosen> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub(crate) fn set_legacy(&self, encoding: Option<TextEncoding>) {
        self.chosen().legacy = encoding;
    }

    pub(crate) fn read_as(&self, path: &Path) -> ReadTextAs {
        let chosen = self.chosen();
        chosen
            .files
            .get(path)
            .map(|c| c.read_as)
            .unwrap_or_default()
    }

    pub(crate) fn set(&self, path: &Path, read_as: ReadTextAs) {
        let choice = Choice {
            read_as,
            legacy: None,
        };
        self.chosen().files.insert(path.to_path_buf(), choice);
    }

    /// The file is about to be in an encoding that is found without a choice: the choice stands for
    /// what an undo brings back.
    pub(crate) fn written_as_found(&self, path: &Path) {
        if let Some(c) = self.chosen().files.get_mut(path) {
            c.legacy = c.read_as.encoding.take().or(c.legacy);
        }
    }

    pub(crate) fn forget(&self, path: &Path) {
        self.chosen().files.remove(path);
    }

    pub(crate) fn options(&self, path: &Path) -> ViewOptions {
        let chosen = self.chosen();
        let choice = chosen.files.get(path).copied().unwrap_or_default();
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
        let mut o = ViewOptions::named(&format!(".{ext}")).with_keep_spaces(true);
        o.delimiter = choice.read_as.delimiter;
        o.encoding = choice.read_as.encoding;
        o.legacy_encoding = choice.legacy.or(chosen.legacy);
        o
    }
}

/// Reads `path`; a file over `max_bytes` is refused.
pub(crate) fn open(path: &Path, max_bytes: u64, o: &ViewOptions) -> Result<CsvView, SessionError> {
    check_size(path, max_bytes)?;
    let bytes = crate::seen::read(path).map_err(read_error)?;
    Ok(CsvView::open(bytes, o))
}

pub(crate) fn check_size(path: &Path, max_bytes: u64) -> Result<(), SessionError> {
    let size = std::fs::metadata(path).map_err(read_error)?.len();
    if size > max_bytes {
        return Err(SessionError::over(
            "too_large",
            format!("File too large to view: {size} bytes"),
            max_bytes,
            Some(size),
        ));
    }
    Ok(())
}

#[cfg(test)]
#[path = "csv_view_tests.rs"]
mod tests;
