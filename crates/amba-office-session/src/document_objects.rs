//! What stands in a document beside its text: pictures, tables, page breaks and notes.
//!
//! Each call is one write of one document. Paragraphs are named as in
//! [`document_text`](crate::document_text). Tables count from 0 in document order.

use amba_office::docx::owner_image;
use amba_office::docx::owner_note::insert_note;
use amba_office::docx::owner_note_delete::delete_note_refs;
use amba_office::docx::owner_table::{self, empty_table, MAX_COLS, MAX_ROWS};
use amba_office::docx::owner_table_fill::fill_cells;
use amba_office::docx::table_edit;
use serde::{Deserialize, Serialize};

pub use amba_office::docx::owner_table::PastedTable;
pub use amba_office::docx::table_edit::TableEdit;

use crate::document_text::TextPlace;
use crate::{
    DocumentEdit, DocumentEditError, DocumentOptions, Precondition, Session, SessionError, Target,
    WriteMeta,
};

/// A picture in the text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PicturePlace<'a> {
    /// Its paragraph.
    pub paragraph: u32,
    /// The text of the paragraph as the caller read it.
    pub expected: &'a str,
    /// Its place among the pictures of the paragraph, from 0.
    pub index: u32,
}

/// The end of a selection that starts at a [`TextPlace`].
#[derive(Debug, Clone, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SelectionEnd {
    /// The paragraph: the one of the start, or a later one.
    pub para: u32,
    /// The offset in it.
    pub offset: usize,
    /// Its text as the caller read it.
    pub expected: String,
}

/// A picture, inserted.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct PictureInserted {
    /// Its place among the pictures of its paragraph.
    pub index: u32,
    /// Its paragraph.
    pub paragraph: u32,
    /// The paragraph after it, for the caret.
    pub caret_paragraph: u32,
}

/// A table or a page break, inserted.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct CaretMoved {
    /// The paragraph the caret goes to: the one in the first cell, or after the break.
    pub caret_paragraph: u32,
}

/// A table, edited.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct TableEdited {
    /// Its rows now.
    pub rows: usize,
    /// Its columns now.
    pub cols: usize,
}

/// Cells pasted into a table.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct TableFilled {
    /// The rows of the table now.
    pub rows: usize,
    /// The columns of the table now.
    pub cols: usize,
    /// Rows added at the bottom.
    pub added_rows: usize,
    /// Pasted columns that did not fit and are left out.
    pub clipped_cols: usize,
    /// Pasted rows over the largest size of a table, left out.
    pub clipped_rows: usize,
}

/// A footnote or endnote, inserted.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct NoteInserted {
    /// The name of the part with the notes, such as `word/footnotes.xml`.
    pub part: String,
    /// The id of the note.
    pub note: String,
}

/// References deleted together with their notes.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct NoteRefsDeleted {
    /// The offset the caret goes to.
    pub caret: usize,
}

/// The table to insert: the `pasted` cells, else an empty one of `rows` and `cols`.
pub fn new_table(
    pasted: Option<PastedTable>,
    rows: Option<usize>,
    cols: Option<usize>,
) -> Result<PastedTable, SessionError> {
    match (pasted, rows, cols) {
        (Some(t), _, _) => Ok(t),
        (None, Some(r), Some(c)) if (1..=MAX_ROWS).contains(&r) && (1..=MAX_COLS).contains(&c) => {
            Ok(empty_table(r, c))
        }
        _ => Err(SessionError::invalid(
            "table_size",
            "give a pasted range or a size within 500 rows and 63 columns",
        )),
    }
}

impl Session {
    /// Inserts the picture file `image` (PNG, JPEG or GIF) at `at`, in a paragraph of its own.
    pub fn insert_document_picture(
        &self,
        t: &Target,
        at: &TextPlace<'_>,
        image: &[u8],
        base: &Precondition,
        m: &WriteMeta<'_>,
    ) -> Result<DocumentEdit<PictureInserted>, DocumentEditError> {
        let options = DocumentOptions::default();
        self.write_document_edit(t, base, options, m, |package| {
            let (paragraph, expected) = (at.paragraph, at.expected);
            let e = owner_image::insert_image(package, paragraph, expected, at.offset, image)?;
            let done = PictureInserted {
                index: e.index,
                paragraph: e.paragraph,
                caret_paragraph: e.caret_paragraph,
            };
            Ok((e.edited, done))
        })
    }

    /// Makes a picture `width_pt` points wide. It keeps its proportions.
    pub fn resize_document_picture(
        &self,
        t: &Target,
        at: &PicturePlace<'_>,
        width_pt: f64,
        base: &Precondition,
        m: &WriteMeta<'_>,
    ) -> Result<DocumentEdit<()>, DocumentEditError> {
        let options = DocumentOptions::default();
        self.write_document_edit(t, base, options, m, |package| {
            let (paragraph, expected) = (at.paragraph, at.expected);
            let e = owner_image::resize_image(package, paragraph, expected, at.index, width_pt)?;
            Ok((e.edited, ()))
        })
    }

    /// Removes a picture.
    pub fn remove_document_picture(
        &self,
        t: &Target,
        at: &PicturePlace<'_>,
        base: &Precondition,
        m: &WriteMeta<'_>,
    ) -> Result<DocumentEdit<()>, DocumentEditError> {
        let options = DocumentOptions::default();
        self.write_document_edit(t, base, options, m, |package| {
            let e = owner_image::remove_image(package, at.paragraph, at.expected, at.index)?;
            Ok((e.edited, ()))
        })
    }

    /// Inserts `table` at `at` ([`new_table`]). With `to`, it replaces the text up to there.
    pub fn insert_document_table(
        &self,
        t: &Target,
        at: &TextPlace<'_>,
        to: Option<&SelectionEnd>,
        table: &PastedTable,
        base: &Precondition,
        m: &WriteMeta<'_>,
    ) -> Result<DocumentEdit<CaretMoved>, DocumentEditError> {
        let TextPlace {
            paragraph,
            expected,
            offset,
        } = *at;
        let options = DocumentOptions::default();
        self.write_document_edit(t, base, options, m, |package| {
            let e = match to {
                Some(to) => owner_table::replace_range_with_table(
                    package,
                    paragraph,
                    expected,
                    offset,
                    to.para,
                    &to.expected,
                    to.offset,
                    table,
                )?,
                None => owner_table::insert_table(package, paragraph, expected, offset, table)?,
            };
            let caret_paragraph = e.caret_paragraph;
            Ok((e.edited, CaretMoved { caret_paragraph }))
        })
    }

    /// Pastes cells into table `table` from the cell `(row, col)` on. Missing rows are added.
    pub fn fill_document_table(
        &self,
        t: &Target,
        table: usize,
        (row, col): (usize, usize),
        pasted: &PastedTable,
        base: &Precondition,
        m: &WriteMeta<'_>,
    ) -> Result<DocumentEdit<TableFilled>, DocumentEditError> {
        let options = DocumentOptions::default();
        self.write_document_edit(t, base, options, m, |package| {
            let e = fill_cells(package, table, row, col, pasted)?;
            let done = TableFilled {
                rows: e.rows,
                cols: e.cols,
                added_rows: e.added_rows,
                clipped_cols: e.clipped_cols,
                clipped_rows: e.clipped_rows,
            };
            Ok((e.edited, done))
        })
    }

    /// Changes the rows, columns, cells or look of a table.
    pub fn edit_document_table(
        &self,
        t: &Target,
        edit: &TableEdit,
        base: &Precondition,
        m: &WriteMeta<'_>,
    ) -> Result<DocumentEdit<TableEdited>, DocumentEditError> {
        let options = DocumentOptions::default();
        self.write_document_edit(t, base, options, m, |package| {
            let e = table_edit::edit_table(package, edit)?;
            let done = TableEdited {
                rows: e.rows,
                cols: e.cols,
            };
            Ok((e.edited, done))
        })
    }

    /// Splits a paragraph of the body at `at` and puts a page break between the halves.
    pub fn insert_page_break(
        &self,
        t: &Target,
        at: &TextPlace<'_>,
        base: &Precondition,
        m: &WriteMeta<'_>,
    ) -> Result<DocumentEdit<CaretMoved>, DocumentEditError> {
        let options = DocumentOptions::default();
        self.write_document_edit(t, base, options, m, |package| {
            let (paragraph, expected) = (at.paragraph, at.expected);
            let e = table_edit::insert_page_break_at(package, paragraph, expected, at.offset)?;
            let caret_paragraph = e.caret_paragraph;
            Ok((e.edited, CaretMoved { caret_paragraph }))
        })
    }

    /// Inserts a `footnote` or `endnote` (`kind`) at `at`, with an empty text.
    pub fn insert_document_note(
        &self,
        t: &Target,
        at: &TextPlace<'_>,
        kind: &str,
        base: &Precondition,
        m: &WriteMeta<'_>,
    ) -> Result<DocumentEdit<NoteInserted>, DocumentEditError> {
        let options = DocumentOptions::default();
        self.write_document_edit(t, base, options, m, |package| {
            let e = insert_note(package, at.paragraph, at.expected, at.offset, kind)?;
            let done = NoteInserted {
                part: e.part,
                note: e.id,
            };
            Ok((e.edited, done))
        })
    }

    /// Deletes text with references to notes from paragraph `paragraph`, which was read as
    /// `expected` and then reads `text`. Notes that nothing refers to any more go too.
    pub fn delete_document_note_refs(
        &self,
        t: &Target,
        paragraph: u32,
        (expected, text): (&str, &str),
        base: &Precondition,
        m: &WriteMeta<'_>,
    ) -> Result<DocumentEdit<NoteRefsDeleted>, DocumentEditError> {
        let options = DocumentOptions::default();
        self.write_document_edit(t, base, options, m, |package| {
            let e = delete_note_refs(package, paragraph, expected, text)?;
            Ok((e.edited, NoteRefsDeleted { caret: e.caret }))
        })
    }
}
