//! The notes and hyperlinks of a sheet for a grid ([`Document::sheet_notes`]).

use serde::Serialize;

use super::grid_read::{tab_of, Need};
use super::render::package_error;
use super::{Document, Error};

/// One reply of a note (render-ts `SpreadsheetNoteReply`).
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ReplyJson {
    author: String,
    text: String,
    at: Option<String>,
    by_agent: bool,
}

/// A cell's note with its replies (render-ts `SpreadsheetCellComment`).
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct CommentJson {
    place: String,
    author: String,
    text: String,
    at: Option<String>,
    by_agent: bool,
    done: bool,
    replies: Vec<ReplyJson>,
    row: u32,
    col: u32,
}

/// A hyperlink over a range (render-ts `SpreadsheetCellLink`).
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct LinkJson<'a> {
    row: u32,
    col: u32,
    last_row: u32,
    last_col: u32,
    url: Option<&'a str>,
    location: Option<&'a str>,
    tooltip: Option<&'a str>,
}

/// render-ts `SpreadsheetSheetNotes`.
#[derive(Serialize)]
struct NotesJson<'a> {
    comments: Vec<CommentJson>,
    links: Vec<LinkJson<'a>>,
}

/// `Sheet!B2`, the sheet name quoted unless it is letters, digits and `_` only.
fn place(sheet: &str, row: u32, col: u32) -> String {
    let cell = crate::xlsx::cell_name(row, col);
    if !sheet.is_empty() && sheet.chars().all(|c| c.is_alphanumeric() || c == '_') {
        format!("{sheet}!{cell}")
    } else {
        format!("'{}'!{cell}", sheet.replace('\'', "''"))
    }
}

impl Document {
    /// The notes and hyperlinks of visible worksheet `sheet` as JSON in the shape of
    /// render-ts `SpreadsheetSheetNotes`: `{"comments": [...], "links": [...]}`, 0-based.
    ///
    /// - A comment is a cell note (`place` `Sheet!B2`, `author`, `text`, `row`, `col`) with the
    ///   threaded comments on the same cell: `at` (the thread's first time stamp), `done`
    ///   (resolved) and `replies` (`author`, `text`, `at`). A note standing for a thread reads
    ///   as the thread's first comment; a thread without a note is listed too, after the
    ///   notes. `byAgent` is always false: a host that signs its agents' notes sets it.
    /// - A link covers `row..=lastRow` × `col..=lastCol`, with `url` (an external address),
    ///   `location` (a place in the workbook) and `tooltip`, each null when absent.
    ///
    /// Hyperlinks are written after the cells, so the whole sheet is read first (as
    /// [`Document::sheet_complete`] does; it is kept). Works on `.xlsx`/`.xlsm` and on what
    /// the converted package of a binary workbook carries. Honours the limits, the deadline
    /// and the [`super::Cancel`] token. [`Error::OutOfRange`] past the last visible sheet,
    /// [`Error::Unsupported`] for a file that is not a workbook.
    pub fn sheet_notes(&mut self, sheet: usize) -> Result<String, Error> {
        self.with_sheet(sheet, Need::Whole, |book, view, _, _| {
            let index = tab_of(book, sheet)?;
            let name = book
                .sheets()
                .get(index)
                .map(|s| s.name.as_str())
                .unwrap_or("");
            let comments = book
                .sheet_notes(index)
                .map_err(package_error)?
                .into_iter()
                .map(|n| CommentJson {
                    place: place(name, n.row, n.col),
                    author: n.first.author,
                    text: n.first.text,
                    at: n.first.at,
                    by_agent: false,
                    done: n.done,
                    replies: n
                        .replies
                        .into_iter()
                        .map(|r| ReplyJson {
                            author: r.author,
                            text: r.text,
                            at: r.at,
                            by_agent: false,
                        })
                        .collect(),
                    row: n.row,
                    col: n.col,
                })
                .collect();
            let links = view
                .hyperlinks()
                .iter()
                .map(|h| LinkJson {
                    row: h.range.first_row,
                    col: h.range.first_col,
                    last_row: h.range.last_row,
                    last_col: h.range.last_col,
                    url: h.url.as_deref(),
                    location: h.location.as_deref(),
                    tooltip: h.tooltip.as_deref(),
                })
                .collect();
            serde_json::to_string(&NotesJson { comments, links })
                .map_err(|e| Error::Corrupt(e.to_string()))
        })
    }
}
