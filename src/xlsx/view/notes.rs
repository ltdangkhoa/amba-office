//! The notes of a worksheet for a viewer: legacy notes (`commentsN.xml`) with the threaded
//! comments on the same cells (`threadedCommentN.xml`, authors from the persons part), read
//! from the sheet's relationships without the edit model. The edit side reads and writes them
//! in [`crate::xlsx::notes`] and `crate::xlsx::threads`; this reader keeps its rules (a note
//! standing for a thread reads as the thread's first comment).

use crate::verifier::xml::{self, El};
use crate::xlsx::notes::rich_text;
use crate::xlsx::threads::THREAD_AUTHOR_PREFIX;

use super::{
    office_document_part, read_part, read_rels, rels_part_of, CellRange, SheetKind, ViewWorkbook,
};
use crate::xlsx::EResult;

/// One comment of a thread, or a note's own text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct NoteEntry {
    pub author: String,
    pub text: String,
    /// Time stamp as written (`dT`), if any.
    pub at: Option<String>,
}

/// A note on a cell, 0-based, with its thread's replies.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct CellNote {
    pub row: u32,
    pub col: u32,
    /// The note, or the thread's first comment.
    pub first: NoteEntry,
    /// The thread is resolved.
    pub done: bool,
    pub replies: Vec<NoteEntry>,
}

/// The top-left cell of `ref`, 0-based.
fn cell_of(reff: &str) -> Option<(u32, u32)> {
    CellRange::parse(reff.trim()).map(|r| (r.first_row, r.first_col))
}

impl ViewWorkbook {
    /// The notes of the sheet at tab `index`, in the order the file lists them, then the
    /// threads without a note. Empty for a sheet without notes, or another kind of sheet.
    pub(crate) fn sheet_notes(&self, index: usize) -> EResult<Vec<CellNote>> {
        let entry = self
            .sheets
            .get(index)
            .ok_or_else(|| format!("no sheet at index {index}"))?;
        let (Some(part), SheetKind::Worksheet) = (&entry.part, entry.kind) else {
            return Ok(Vec::new());
        };
        let mut archive = self.archive.clone();
        let rels = read_rels(&mut archive, &rels_part_of(part)).unwrap_or_default();
        let target = |suffix: &str| {
            rels.iter()
                .find(|r| r.ty.ends_with(suffix))
                .map(|r| r.target.clone())
        };
        let parse = |archive: &mut _, part: Option<String>| -> EResult<Option<El>> {
            let Some(part) = part else { return Ok(None) };
            match read_part(archive, &part)? {
                Some(bytes) => Ok(Some(
                    xml::parse(&bytes).map_err(|e| format!("{part}: {e}"))?.root,
                )),
                None => Ok(None),
            }
        };
        let comments = parse(&mut archive, target("/comments"))?;
        let threads = parse(&mut archive, target("/threadedComment"))?;

        // Threads: (id, note) in the order of their first comments.
        let mut thread_notes: Vec<(String, CellNote)> = Vec::new();
        if let Some(t) = &threads {
            let persons = office_document_part(&mut archive)
                .and_then(|wb| {
                    read_rels(&mut archive, &rels_part_of(&wb))
                        .ok()?
                        .into_iter()
                        .find(|r| r.ty.ends_with("/person"))
                })
                .map(|r| r.target);
            let persons = parse(&mut archive, persons)?;
            let name = |id: &str| {
                persons
                    .as_ref()
                    .and_then(|p| {
                        p.els()
                            .find(|x| x.local() == "person" && x.get("id") == Some(id))
                    })
                    .and_then(|x| x.get("displayName"))
                    .unwrap_or("")
                    .to_string()
            };
            for e in t.els().filter(|e| e.local() == "threadedComment") {
                let Some((row, col)) = e.get("ref").and_then(cell_of) else {
                    continue;
                };
                let entry = NoteEntry {
                    author: name(e.get("personId").unwrap_or("")),
                    text: e.child("text").map(El::text).unwrap_or_default(),
                    at: e.get("dT").map(String::from),
                };
                match e.get("parentId") {
                    None => thread_notes.push((
                        e.get("id").unwrap_or("").to_string(),
                        CellNote {
                            row,
                            col,
                            first: entry,
                            done: e.get("done") == Some("1"),
                            replies: Vec::new(),
                        },
                    )),
                    Some(parent) => {
                        if let Some((_, n)) = thread_notes.iter_mut().find(|(id, _)| id == parent) {
                            n.replies.push(entry);
                        }
                    }
                }
            }
        }

        let mut out = Vec::new();
        if let Some(c) = &comments {
            let authors: Vec<String> = c
                .child("authors")
                .map(|a| a.els().map(El::text).collect())
                .unwrap_or_default();
            for n in c
                .child("commentList")
                .into_iter()
                .flat_map(|l| l.els())
                .filter(|n| n.local() == "comment")
            {
                let Some((row, col)) = n.get("ref").and_then(cell_of) else {
                    continue;
                };
                let author = n
                    .get("authorId")
                    .and_then(|i| i.parse::<usize>().ok())
                    .and_then(|i| authors.get(i).cloned())
                    .unwrap_or_default();
                let text = n.child("text").map(rich_text).unwrap_or_default();
                let thread = thread_notes
                    .iter()
                    .position(|(_, t)| (t.row, t.col) == (row, col))
                    .map(|i| thread_notes.remove(i).1);
                out.push(match thread {
                    Some(mut t) => {
                        // A note standing for a thread reads as its first comment; a note
                        // of its own keeps its text, with the thread's state and replies.
                        if !author.starts_with(THREAD_AUTHOR_PREFIX) {
                            t.first.author = author;
                            t.first.text = text;
                        }
                        t
                    }
                    None => CellNote {
                        row,
                        col,
                        first: NoteEntry {
                            author,
                            text,
                            at: None,
                        },
                        done: false,
                        replies: Vec::new(),
                    },
                });
            }
        }
        out.extend(thread_notes.into_iter().map(|(_, t)| t));
        Ok(out)
    }
}
