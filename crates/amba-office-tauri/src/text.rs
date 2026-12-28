//! Delimited text files (`.csv`, `.tsv`): what the commands of a sheet write in them, and how they are
//! read. They have cells, rows and columns. No formats, formulas, notes or tables.

use std::path::Path;

use amba_office::delimited::TextEncoding;
use amba_office_session::plan_paste::CutSource;
use amba_office_session::plan_structure::{StructureAction, StructureAxis};
use amba_office_session::{
    Actor, CellArea, CellEdit, ReadTextAs, SessionError, TextEdit, TextEditOutcome, TextFormat,
    Version, WriteMeta,
};
use serde::Serialize;

use crate::changes::{Block, Lines, Saved};
use crate::edits::{revision, version_text, writing, TOOL};
use crate::error::OfficeError;
use crate::files::format_of;
use crate::{blocking, App, Office, Result};

/// Whether the file at `path` is one of these.
pub(crate) fn is_text(path: &Path) -> bool {
    matches!(format_of(path).as_str(), "csv" | "tsv")
}

/// Whether the open file `id` is one of these.
pub(crate) fn is(s: &Office, id: &str) -> Result<bool> {
    Ok(is_text(&s.files.target(id)?.path))
}

/// Writes `edits` into the file `id`, which the page read as `base`.
pub(crate) fn edit(
    s: &Office,
    id: &str,
    edits: &[TextEdit],
    base: &str,
) -> Result<TextEditOutcome> {
    let t = s.files.writable_any(id)?;
    let base = Version::from(base);
    writing(s, &t, &base, || {
        let meta = WriteMeta::new(&Actor::Owner, TOOL);
        s.session.edit_text(&t, edits, &base, &meta)
    })
}

/// [`edit`], for a command that answers no more than that it is saved.
pub(crate) fn save(s: &Office, id: &str, edits: &[TextEdit], base: &str) -> Result<Saved> {
    Ok(Saved::from(&edit(s, id, edits, base)?.write))
}

/// What a paste writes: the texts as they are. A formula is a text here, so none moves.
pub(crate) fn pasted(b: &Block) -> Vec<TextEdit> {
    let from = |c: &CutSource| CellArea {
        first_row: c.first_row,
        first_col: c.first_col,
        last_row: c.last_row,
        last_col: c.last_col,
    };
    let cut = b.cut.as_ref().map(|c| TextEdit::Clear {
        areas: vec![from(c)],
    });
    let cells = b.cells.iter();
    let cells = cells.map(|c| CellEdit::new(c.row, c.col, c.value.clone()));
    let set = TextEdit::Set {
        cells: cells.collect(),
    };
    cut.into_iter().chain([set]).collect()
}

pub(crate) fn lines(l: Lines) -> TextEdit {
    let (at, count) = (l.at, l.count);
    match (l.axis, l.action) {
        (StructureAxis::Rows, StructureAction::Insert) => TextEdit::InsertRows { at, count },
        (StructureAxis::Rows, StructureAction::Delete) => TextEdit::DeleteRows { at, count },
        (StructureAxis::Cols, StructureAction::Insert) => TextEdit::InsertCols { at, count },
        (StructureAxis::Cols, StructureAction::Delete) => TextEdit::DeleteCols { at, count },
    }
}

fn encoding_of(name: &str) -> Result<TextEncoding> {
    TextEncoding::from_name(name).ok_or_else(|| {
        OfficeError::invalid("unknown_encoding", format!("no encoding is named {name}"))
    })
}

/// The encoding that files without a mark have where people speak `language` ("ja", "pt-BR"), when
/// they are not UTF-8: that of Windows there. `None` for the languages of the encodings not read here.
fn usual_encoding(language: &str) -> Option<TextEncoding> {
    let l = language.to_ascii_lowercase();
    let first = l.split(['-', '_']).next().unwrap_or_default();
    Some(match first {
        "vi" => TextEncoding::Windows1258,
        "ja" => TextEncoding::ShiftJis,
        "ko" => TextEncoding::EucKr,
        "zh" if !["tw", "hk", "mo", "hant"].iter().any(|t| l.contains(t)) => TextEncoding::Gb18030,
        "en" | "fr" | "de" | "es" | "pt" | "it" | "nl" | "sv" | "da" | "nb" | "no" | "fi"
        | "id" | "ms" => TextEncoding::Windows1252,
        _ => return None,
    })
}

/// From now on files are read for a person who uses `language`, unless the app chose an encoding.
pub(crate) fn for_language(s: &Office, language: Option<&str>) {
    if let Some(usual) = language.filter(|_| !s.legacy_text).and_then(usual_encoding) {
        s.session.set_legacy_text_encoding(Some(usual));
    }
}

pub fn format(s: &Office, id: &str) -> Result<TextFormat> {
    Ok(s.session.text_format(&s.files.target(id)?)?)
}

pub fn read_as(
    s: &Office,
    id: &str,
    encoding: Option<&str>,
    delimiter: Option<char>,
) -> Result<TextFormat> {
    let encoding = encoding.map(encoding_of).transpose()?;
    let t = s.files.target(id)?;
    s.session
        .read_text_as(&t, ReadTextAs::new(encoding, delimiter))?;
    Ok(s.session.text_format(&t)?)
}

/// A file saved in another encoding.
#[derive(Debug, Clone, Serialize)]
pub struct Converted {
    #[serde(flatten)]
    pub saved: Saved,
    #[serde(flatten)]
    pub format: TextFormat,
}

pub fn convert(s: &Office, id: &str, encoding: &str, base: &str) -> Result<Converted> {
    let encoding = encoding_of(encoding)?;
    let t = s.files.writable_any(id)?;
    let base = Version::from(base);
    let out = writing(s, &t, &base, || -> std::result::Result<_, SessionError> {
        let meta = WriteMeta::new(&Actor::Owner, TOOL);
        s.session.convert_text(&t, encoding, &base, &meta)
    })?;
    Ok(Converted {
        saved: Saved {
            file_version: version_text(&out),
            revision_id: revision(&out),
            recalculated: 0,
        },
        format: s.session.text_format(&t)?,
    })
}

/// How a delimited file is read: its encoding and its delimiter.
#[tauri::command(async, rename = "text_format")]
pub async fn text_format_command(app: App<'_>, id: String) -> Result<TextFormat> {
    blocking(app, move |s| format(s, &id)).await
}

/// Reads a delimited file another way until it is closed. The file does not change.
#[tauri::command(async, rename = "read_text_as")]
pub async fn read_text_as_command(
    app: App<'_>,
    id: String,
    encoding: Option<String>,
    delimiter: Option<char>,
) -> Result<TextFormat> {
    blocking(app, move |s| {
        read_as(s, &id, encoding.as_deref(), delimiter)
    })
    .await
}

/// Saves a delimited file in another encoding.
#[tauri::command(async, rename = "convert_text")]
pub async fn convert_text_command(
    app: App<'_>,
    id: String,
    encoding: String,
    base: String,
) -> Result<Converted> {
    blocking(app, move |s| convert(s, &id, &encoding, &base)).await
}

#[cfg(test)]
#[path = "text_tests.rs"]
mod tests;
