//! Edits of delimited text files (`.csv`, `.tsv`): cells, rows and columns, and how the file is read.
//!
//! What is typed is written as it is typed: `00123`, `1/2` and `=A1` stay the texts they are. The
//! records that are not touched keep their bytes.

use amba_office::delimited::{DelimitedDoc, EditError, SaveOptions, TextEncoding, MAX_COLS};
use serde::{Deserialize, Serialize};

use crate::csv_view::{self, CsvView};
use crate::edit::refused;
use crate::sheet::{kind_of, Kind};
use crate::write::Made;
use crate::{
    CellEdit, EditReport, EditedCell, Precondition, Session, SessionError, Target, Version,
    WriteMeta, WriteOutcome,
};

/// Rows of a sheet. A file may have more; none are added past them.
const MAX_ROWS: u32 = 1 << 20;

/// One change of a delimited file. Rows and columns count from 0.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(tag = "op", rename_all = "camelCase")]
#[non_exhaustive]
pub enum TextEdit {
    /// Writes cells; only their place and value count. A cell below or right of the others adds what
    /// is missing.
    Set {
        /// The cells.
        cells: Vec<CellEdit>,
    },
    /// Adds empty rows before row `at`.
    InsertRows {
        /// The row that comes after them.
        at: u32,
        /// How many.
        count: u32,
    },
    /// Takes rows out.
    DeleteRows {
        /// The first one.
        at: u32,
        /// How many.
        count: u32,
    },
    /// Adds empty columns before column `at`.
    InsertCols {
        /// The column that comes after them.
        at: u32,
        /// How many.
        count: u32,
    },
    /// Takes columns out.
    DeleteCols {
        /// The first one.
        at: u32,
        /// How many.
        count: u32,
    },
}

/// How a delimited file is to be read, for [`Session::read_text_as`]. `None`: as it seems to be.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct ReadTextAs {
    /// The encoding.
    pub encoding: Option<TextEncoding>,
    /// The delimiter: an ASCII character that is no letter, digit, quote or line end.
    pub delimiter: Option<char>,
}

impl ReadTextAs {
    /// In `encoding`, split at `delimiter`.
    pub fn new(encoding: Option<TextEncoding>, delimiter: Option<char>) -> ReadTextAs {
        ReadTextAs {
            encoding,
            delimiter,
        }
    }
}

/// How a delimited file is read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct TextFormat {
    /// The name of its encoding ([`TextEncoding::name`]).
    pub encoding: &'static str,
    /// It starts with a byte order mark.
    pub bom: bool,
    /// What separates its fields.
    pub delimiter: char,
    /// The encoding was chosen, not found.
    pub encoding_chosen: bool,
    /// The delimiter was chosen, not found.
    pub delimiter_chosen: bool,
    /// A record has more fields than a sheet has columns. They are not shown, and stay in the file.
    pub cuts_columns: bool,
}

/// A change of a delimited file, saved.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct TextEditOutcome {
    /// The write.
    pub write: WriteOutcome,
    /// The cells that were set, with what was in them before.
    pub cells: Vec<EditedCell>,
}

fn invalid(e: EditError) -> SessionError {
    SessionError::invalid(e.code(), e.to_string())
}

fn only_text(t: &Target, what: &str) -> Result<(), SessionError> {
    match kind_of(&t.path, what)? {
        Kind::Csv => Ok(()),
        Kind::Workbook => Err(SessionError::invalid(
            "unsupported_type",
            format!("{what} only available for delimited text files"),
        )),
    }
}

/// Applies `edits`; the cells set, and one line per edit for the file's history.
fn apply(
    doc: &mut DelimitedDoc,
    edits: &[TextEdit],
) -> Result<(Vec<EditedCell>, Vec<String>), SessionError> {
    let (mut cells, mut lines) = (Vec::new(), Vec::new());
    let outside = || invalid(EditError::OutOfRange);
    let plural = |n: usize| if n == 1 { "" } else { "s" };
    for e in edits {
        let mut say = |did: &str, n: u32, what: &str| {
            lines.push(format!("{did} {n} {what}{}", plural(n as usize)));
        };
        match e {
            TextEdit::Set { cells: set } => {
                for c in set {
                    if c.row >= MAX_ROWS || c.col >= MAX_COLS {
                        return Err(outside());
                    }
                    let previous = doc.cell(c.row, c.col).unwrap_or_default();
                    // Nothing cleared where nothing is adds no rows.
                    if previous != c.value {
                        doc.set_cell(c.row, c.col, &c.value).map_err(invalid)?;
                    }
                    cells.push(EditedCell {
                        row: c.row,
                        col: c.col,
                        previous,
                        value: c.value.clone(),
                        previous_format: None,
                        previous_plain: false,
                    });
                }
                say("set", set.len() as u32, "cell");
            }
            TextEdit::InsertRows { at, count } => {
                let rows = doc.row_count();
                if at.saturating_add(*count) > MAX_ROWS || rows.saturating_add(*count) > MAX_ROWS {
                    return Err(outside());
                }
                // Below the last row there is nothing to move.
                if *at < rows {
                    doc.insert_rows(*at, *count).map_err(invalid)?;
                }
                say("added", *count, "row");
            }
            TextEdit::DeleteRows { at, count } => {
                if *at < doc.row_count() {
                    doc.delete_rows(*at, *count).map_err(invalid)?;
                }
                say("deleted", *count, "row");
            }
            TextEdit::InsertCols { at, count } => {
                if at.saturating_add(*count) > MAX_COLS {
                    return Err(outside());
                }
                doc.insert_cols(*at, *count).map_err(invalid)?;
                say("added", *count, "column");
            }
            TextEdit::DeleteCols { at, count } => {
                doc.delete_cols(*at, *count).map_err(invalid)?;
                say("deleted", *count, "column");
            }
        }
    }
    Ok((cells, lines))
}

impl Session {
    /// The encoding of delimited files that are not UTF-8 and have no byte order mark: usually the
    /// one Windows has for the person's language. `None` is Windows-1258. Files that are open are
    /// read again when they are asked for.
    pub fn set_legacy_text_encoding(&self, encoding: Option<TextEncoding>) {
        self.views().choices.set_legacy(encoding);
        self.views().drop_text();
    }

    /// From now on the delimited file `t` is read this way, until it is closed. The file itself does
    /// not change; ask for its layout and tiles again.
    pub fn read_text_as(&self, t: &Target, how: ReadTextAs) -> Result<(), SessionError> {
        only_text(t, "Encodings and delimiters are")?;
        let fits =
            |d: char| matches!(d, '\t' | ' '..='~') && !d.is_ascii_alphanumeric() && d != '"';
        if how.delimiter.is_some_and(|d| !fits(d)) {
            return Err(SessionError::invalid(
                "bad_delimiter",
                "a delimiter is a tab or a punctuation mark other than a quote",
            ));
        }
        self.views().choices.set(&t.path, how);
        self.views().invalidate(&t.path);
        Ok(())
    }

    /// How the delimited file `t` is read now.
    pub fn text_format(&self, t: &Target) -> Result<TextFormat, SessionError> {
        only_text(t, "Encodings and delimiters are")?;
        let view: std::sync::Arc<CsvView> = self
            .reading(&t.path)
            .run(|| self.views().get_csv(&t.path))?;
        let chosen = self.views().choices.read_as(&t.path);
        Ok(TextFormat {
            encoding: view.encoding().name(),
            bom: view.bom(),
            delimiter: view.delimiter(),
            encoding_chosen: chosen.encoding.is_some(),
            delimiter_chosen: chosen.delimiter.is_some(),
            cuts_columns: view.cuts_columns(),
        })
    }

    /// Changes a delimited file and saves it, in one write. `base` is the version the person was
    /// looking at. The file keeps its encoding, delimiter and line ends.
    ///
    /// A character that the encoding lacks is refused with the code `delimited_unencodable`, and
    /// nothing is written: [`convert_text`](Session::convert_text) to UTF-8 first.
    pub fn edit_text(
        &self,
        t: &Target,
        edits: &[TextEdit],
        base: &Version,
        m: &WriteMeta<'_>,
    ) -> Result<TextEditOutcome, SessionError> {
        only_text(t, "This edit is")?;
        self.write_text(t, base, m, |doc| {
            let (cells, lines) = apply(doc, edits)?;
            Ok((doc.save().map_err(invalid)?, cells, lines))
        })
    }

    /// Saves the delimited file `t` in another encoding, UTF-8 and UTF-16 with a byte order mark:
    /// spreadsheets know them by it. A character that the encoding lacks is refused.
    pub fn convert_text(
        &self,
        t: &Target,
        encoding: TextEncoding,
        base: &Version,
        m: &WriteMeta<'_>,
    ) -> Result<WriteOutcome, SessionError> {
        only_text(t, "Encodings and delimiters are")?;
        let marked = matches!(
            encoding,
            TextEncoding::Utf8 | TextEncoding::Utf16Le | TextEncoding::Utf16Be
        );
        let out = self.write_text(t, base, m, |doc| {
            let o = SaveOptions::default()
                .with_encoding(encoding)
                .with_bom(marked);
            let bytes = doc.save_with(&o).map_err(invalid)?;
            Ok((
                bytes,
                Vec::new(),
                vec![format!("saved as {}", encoding.name())],
            ))
        })?;
        let choices = &self.views().choices;
        if marked {
            choices.written_as_found(&t.path);
        } else {
            let delimiter = choices.read_as(&t.path).delimiter;
            choices.set(&t.path, ReadTextAs::new(Some(encoding), delimiter));
        }
        self.views().invalidate(&t.path);
        Ok(out.write)
    }

    fn write_text(
        &self,
        t: &Target,
        base: &Version,
        m: &WriteMeta<'_>,
        change: impl FnOnce(
            &mut DelimitedDoc,
        ) -> Result<(Vec<u8>, Vec<EditedCell>, Vec<String>), SessionError>,
    ) -> Result<TextEditOutcome, SessionError> {
        let max = self.limits().csv_bytes;
        csv_view::check_size(&t.path, max)?;
        let o = self.views().choices.options(&t.path);
        let mut w = self.begin(t, &Precondition::Version(base.clone()), m)?;
        w.intent_whole();
        let (now, _) = w.now.as_ref().ok_or(SessionError::NotFound)?;
        let mut doc = DelimitedDoc::open(now.clone(), &o);
        let (bytes, cells, lines) = change(&mut doc)?;
        if bytes.len() as u64 > max {
            return Err(refused(format!(
                "the file would be larger than {max} bytes"
            )));
        }
        let report = EditReport {
            applied: lines,
            ..EditReport::default()
        };
        let write = if bytes == *now {
            w.finish_unchanged(report)?
        } else {
            let mut made = Made::whole(&t.path, bytes, report.applied.join("; "));
            made.report = report;
            w.finish(made, |_, _, _, _| {})?
        };
        Ok(TextEditOutcome { write, cells })
    }
}

#[cfg(test)]
#[path = "text_edit_tests.rs"]
mod tests;
