//! The notes and the links of cells.

use amba_office_session::plan_notes::{note_ops, sheet_notes, CellNotes, NoteEdit};

use crate::changes::{apply, Saved};
use crate::error::OfficeError;
use crate::files::format_of;
use crate::views::{package, Cell};
use crate::{blocking, App, Office, Result};

/// The longest name a note is signed with, characters.
const MAX_AUTHOR: usize = 60;

/// The notes with their replies, and the links, of `sheet`. A text file has none.
pub fn read(s: &Office, id: &str, sheet: &str) -> Result<CellNotes> {
    let path = s.files.target(id)?.path;
    if matches!(format_of(&path).as_str(), "csv" | "tsv") {
        return Ok(CellNotes::default());
    }
    let (_, mut wb) = package(&path)?;
    let part = wb.sheet_part(sheet);
    let part = part.map_err(|e| OfficeError::invalid("no_sheet", e))?;
    let notes = sheet_notes(&mut wb, &part, sheet, |_| false);
    notes.map_err(|e| OfficeError::failed("read", e))
}

/// The name a new note or comment is signed with: what the person sees and sets in the window.
/// Nothing is taken from the system.
pub(crate) fn signature(author: &str) -> Result<String> {
    let author: String = author.trim().chars().take(MAX_AUTHOR).collect();
    if author.is_empty() {
        return Err(OfficeError::invalid("no_author", "a note needs a name"));
    }
    Ok(author)
}

/// Changes the note or the link of a cell. `author` signs a note and a reply
/// ([`signature`]).
pub fn change(
    s: &Office,
    id: &str,
    sheet: &str,
    at: Cell,
    edit: &NoteEdit,
    author: &str,
    base: &str,
) -> Result<Saved> {
    let author = match edit {
        NoteEdit::SetComment { .. } | NoteEdit::Reply { .. } => signature(author)?,
        _ => String::new(),
    };
    let name = s.files.target(id)?.path;
    let ops = note_ops(
        &name.to_string_lossy(),
        sheet,
        (at.row, at.col),
        edit,
        &author,
    )?;
    Ok(Saved::from(&apply(s, id, &ops, base)?))
}

#[tauri::command(async, rename = "notes")]
pub async fn notes_command(app: App<'_>, id: String, sheet: String) -> Result<CellNotes> {
    blocking(app, move |s| read(s, &id, &sheet)).await
}

#[tauri::command(async, rename = "edit_note")]
pub async fn edit_note_command(
    app: App<'_>,
    id: String,
    sheet: String,
    at: Cell,
    edit: NoteEdit,
    author: String,
    base: String,
) -> Result<Saved> {
    blocking(app, move |s| {
        change(s, &id, &sheet, at, &edit, &author, &base)
    })
    .await
}
