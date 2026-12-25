//! The note and the link of a cell: what a viewer shows of them ([`sheet_notes`]) and their
//! changes as operations ([`note_ops`]).

use std::ops::Deref;
use std::path::Path;

use amba_office::xlsx::cell_name;
use amba_office::xlsx::notes::CellLink;
use amba_office::xlsx::ops::{Op, StyleSpec};
use amba_office::xlsx::threads::{ReplyComment, ResolveComment};
use amba_office::xlsx::Workbook;
use serde::{Deserialize, Serialize};

use crate::cell_area::{MAX_COLS, MAX_ROWS};
use crate::SessionError;

/// The font colour a link gets.
const LINK_COLOR: &str = "0563C1";

/// One change to the note or the link of a cell.
#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
#[non_exhaustive]
pub enum NoteEdit {
    /// Writes or replaces the note.
    SetComment {
        /// The note.
        text: String,
    },
    /// Removes the note with its replies.
    DeleteComment,
    /// Adds a reply to the note's thread.
    Reply {
        /// The reply.
        text: String,
    },
    /// Resolves the note or reopens it. Not for a `.xls`.
    Resolve {
        /// Resolved, not open.
        done: bool,
    },
    /// Sets the link: an external `url` or a `location` in the workbook.
    SetLink {
        /// The web or mail address.
        #[serde(default)]
        url: Option<String>,
        /// The place in the workbook.
        #[serde(default)]
        location: Option<String>,
        /// The text shown when the pointer is over it.
        #[serde(default)]
        tooltip: Option<String>,
    },
    /// Removes the link.
    RemoveLink,
}

/// The extension of `file_path` when its notes have no resolved state (`xls`).
pub fn no_resolve_ext(file_path: &str) -> Option<String> {
    let ext = Path::new(file_path)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    (ext == "xls").then_some(ext)
}

/// Why a note in a `.{ext}` workbook cannot be resolved.
pub fn resolve_refusal(ext: &str) -> String {
    format!(
        "notes in a .{ext} file have no resolved state, so a note there cannot be resolved or \
         reopened; save the file as .xlsx to resolve notes, or reply or delete instead"
    )
}

fn trimmed(s: &Option<String>) -> Option<String> {
    let s = s.as_ref()?.trim();
    (!s.is_empty()).then(|| s.to_string())
}

/// The operations of `edit` on cell (`row`, `col`), counted from 0, of `sheet` in the workbook
/// `file_path`. `author` signs a note or a reply. A link also gets the look of one. The file is
/// not read.
pub fn note_ops(
    file_path: &str,
    sheet: &str,
    (row, col): (u32, u32),
    edit: &NoteEdit,
    author: &str,
) -> Result<Vec<Op>, SessionError> {
    if row >= MAX_ROWS || col >= MAX_COLS {
        return Err(SessionError::invalid(
            "outside_sheet",
            "the cell is outside the sheet",
        ));
    }
    let cell = cell_name(row, col);
    let sheet = sheet.to_string();
    let author = Some(author.to_string());
    Ok(match edit {
        NoteEdit::SetComment { text } => vec![Op::SetComment {
            sheet,
            cell,
            text: text.clone(),
            author,
        }],
        NoteEdit::Reply { text } => vec![Op::ReplyComment(ReplyComment {
            sheet,
            cell,
            text: text.clone(),
            author,
            at: None,
        })],
        NoteEdit::Resolve { done } => {
            if let Some(ext) = no_resolve_ext(file_path) {
                let why = resolve_refusal(&ext);
                return Err(SessionError::invalid("no_resolved_state", why));
            }
            vec![Op::ResolveComment(ResolveComment {
                sheet,
                cell,
                done: *done,
            })]
        }
        NoteEdit::DeleteComment => vec![Op::DeleteComment { sheet, cell }],
        NoteEdit::SetLink {
            url,
            location,
            tooltip,
        } => {
            let (url, location) = (trimmed(url), trimmed(location));
            if url.is_none() && location.is_none() {
                return Err(SessionError::invalid(
                    "no_link_target",
                    "give a web address or a place in this file",
                ));
            }
            if let Some(u) = &url {
                // Only addresses that open in the browser or the mail app.
                let low = u.to_ascii_lowercase();
                if !["http://", "https://", "mailto:"]
                    .iter()
                    .any(|p| low.starts_with(p))
                {
                    return Err(SessionError::invalid(
                        "link_address",
                        "a link address starts with https://, http:// or mailto:",
                    ));
                }
            }
            let look = Op::SetFormat {
                sheet: sheet.clone(),
                range: cell.clone(),
                style: Some(StyleSpec {
                    font_color: Some(LINK_COLOR.into()),
                    underline: Some(true),
                    ..Default::default()
                }),
                style_from: None,
            };
            let link = Op::SetHyperlink {
                sheet,
                cell,
                url,
                location,
                tooltip: tooltip.clone(),
            };
            vec![link, look]
        }
        NoteEdit::RemoveLink => vec![Op::DeleteHyperlink { sheet, cell }],
    })
}

/// One reply of a note.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct NoteReply {
    /// Who wrote it.
    pub author: String,
    /// The reply.
    pub text: String,
    /// Time stamp as the file holds it, if any.
    pub at: Option<String>,
    /// An agent wrote it.
    pub by_agent: bool,
}

/// A note on a place (`Sheet!B2` for a cell) with its thread of replies.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct PlaceNote {
    /// Where it is.
    pub place: String,
    /// Who wrote it.
    pub author: String,
    /// The note.
    pub text: String,
    /// Time stamp as the file holds it, if any.
    pub at: Option<String>,
    /// An agent wrote it.
    pub by_agent: bool,
    /// The thread is resolved.
    pub done: bool,
    /// The replies, oldest first.
    pub replies: Vec<NoteReply>,
}

/// A cell's note: its position, counted from 0, and the [`PlaceNote`].
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct CellNote {
    /// The row of the cell.
    pub row: u32,
    /// The column of the cell.
    pub col: u32,
    /// The note.
    #[serde(flatten)]
    pub note: PlaceNote,
}

impl Deref for CellNote {
    type Target = PlaceNote;
    fn deref(&self) -> &PlaceNote {
        &self.note
    }
}

/// The notes and links of one sheet.
#[derive(Debug, Clone, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct CellNotes {
    /// The notes with their replies.
    pub comments: Vec<CellNote>,
    /// The links.
    pub links: Vec<CellLink>,
}

fn quoted_sheet(sheet: &str) -> String {
    if sheet.chars().all(|c| c.is_alphanumeric() || c == '_') {
        sheet.to_string()
    } else {
        format!("'{}'", sheet.replace('\'', "''"))
    }
}

/// The notes (with their threads) and links of worksheet `part` named `sheet`. `is_agent` tells
/// whether the author of a note is an agent.
pub fn sheet_notes(
    wb: &mut Workbook,
    part: &str,
    sheet: &str,
    is_agent: impl Fn(&str) -> bool,
) -> Result<CellNotes, String> {
    let notes = wb.read_notes(part)?;
    let threads = wb.read_threads(part)?;
    let mut comments = vec![];
    for c in notes.comments {
        let thread = threads.iter().find(|t| (t.row, t.col) == (c.row, c.col));
        let entries = thread.map_or(&[][..], |t| &t.entries[..]);
        let replies = entries.iter().skip(1).map(|e| NoteReply {
            by_agent: is_agent(&e.author),
            author: e.author.clone(),
            text: e.text.clone(),
            at: e.at.clone(),
        });
        let note = PlaceNote {
            place: format!("{}!{}", quoted_sheet(sheet), cell_name(c.row, c.col)),
            by_agent: is_agent(&c.author),
            at: entries.first().and_then(|e| e.at.clone()),
            done: thread.is_some_and(|t| t.done),
            author: c.author,
            text: c.text,
            replies: replies.collect(),
        };
        comments.push(CellNote {
            row: c.row,
            col: c.col,
            note,
        });
    }
    let links = notes.links;
    Ok(CellNotes { comments, links })
}

#[cfg(test)]
#[path = "plan_notes_tests.rs"]
mod tests;
