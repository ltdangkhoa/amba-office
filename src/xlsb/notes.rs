//! Notes (legacy comments) and hyperlinks of `.xlsb` worksheets, carried into the xlsx twin
//! so the grid shows them (BIN17).
//!
//! - A note is a BrtBeginComment (author index, cell range) with its BrtCommentText in the
//!   sheet's comments part, the authors in BrtCommentAuthor records. The twin gets them as
//!   `xl/comments{n}.xml` with a fresh VML note shape; the original VML only places the box.
//! - A hyperlink is a BrtHLink on the worksheet: the cell range, a relationship id (an
//!   external target in the sheet's relationships), a location in the workbook, a tooltip.

use std::collections::HashMap;

use super::records::{Rd, Records};
use super::XlsbError;
use crate::xlsx::notes::LinkTarget;

pub(super) const BEGIN_COMMENT: u16 = 0x027B;
pub(super) const COMMENT_AUTHOR: u16 = 0x0278;
pub(super) const COMMENT_TEXT: u16 = 0x027D;

/// A note: (row, col, author, text), 0-based.
pub(super) type Note = (u32, u32, String, String);
/// A hyperlink: (row, col, target, tooltip), 0-based, on the first cell of its range.
pub(super) type Link = (u32, u32, LinkTarget, Option<String>);

/// The notes and hyperlinks of one worksheet.
#[derive(Default)]
pub(super) struct SheetNotes {
    pub notes: Vec<Note>,
    pub links: Vec<Link>,
}

impl SheetNotes {
    pub fn is_empty(&self) -> bool {
        self.notes.is_empty() && self.links.is_empty()
    }
}

/// The notes of a comments part, in part order.
pub(super) fn read_comments(data: &[u8]) -> Result<Vec<Note>, XlsbError> {
    let mut authors = Vec::new();
    let mut out = Vec::new();
    let mut open: Option<(u32, u32, usize)> = None;
    for rec in Records::new(data) {
        let rec = rec?;
        let mut c = Rd::new(data.get(rec.body.clone()).unwrap_or_default());
        match rec.rt {
            COMMENT_AUTHOR => authors.push(c.wide()),
            BEGIN_COMMENT => {
                let author = c.u32() as usize;
                let (row, _, col, _) = (c.u32(), c.u32(), c.u32(), c.u32());
                open = Some((row, col, author));
            }
            COMMENT_TEXT => {
                c.skip(1);
                let text = c.wide();
                if let Some((row, col, author)) = open.take() {
                    let author = authors.get(author).cloned().unwrap_or_default();
                    out.push((row, col, author, text));
                }
            }
            _ => {}
        }
        if c.short {
            return Err(XlsbError::Corrupt(format!(
                "comments: record 0x{:04X} is truncated",
                rec.rt
            )));
        }
    }
    Ok(out)
}

/// The addresses of a sheet's hyperlink relationships by id. The first of an id counts.
pub(super) type Targets<'a> = HashMap<&'a str, &'a str>;

/// The hyperlinks among the relationships (id, type, target) of a sheet.
pub(super) fn targets(rels: &[(String, String, String)]) -> Targets<'_> {
    let mut out = Targets::new();
    for (id, kind, target) in rels {
        if kind.ends_with("/hyperlink") {
            out.entry(id).or_insert(target);
        }
    }
    out
}

/// The target of a BrtHLink body, given the hyperlinks of the sheet's relationships;
/// `None` when it names a relationship that is not there and no location.
pub(super) fn link_of(body: &[u8], rels: &Targets<'_>) -> Option<Link> {
    let mut c = Rd::new(body);
    let (row, _, col, _) = (c.u32(), c.u32(), c.u32(), c.u32());
    let rel = c.nullable_wide().unwrap_or_default();
    let location = c.wide();
    let tooltip = c.wide();
    if c.short {
        return None;
    }
    let external = rels.get(rel.as_str()).map(|url| url.to_string());
    let target = match external {
        Some(url) if location.is_empty() => LinkTarget::Url(url),
        Some(url) => LinkTarget::Url(format!("{url}#{location}")),
        None if !location.is_empty() => LinkTarget::Location(location),
        None => return None,
    };
    Some((row, col, target, (!tooltip.is_empty()).then_some(tooltip)))
}

/// Writes `notes` (sheet name, its notes) into the twin `xlsx`.
pub(super) fn into_twin(
    xlsx: Vec<u8>,
    notes: &[(String, SheetNotes)],
) -> Result<Vec<u8>, XlsbError> {
    if notes.iter().all(|n| n.1.is_empty()) {
        return Ok(xlsx);
    }
    let bad = |e: String| XlsbError::Corrupt(format!("notes: {e}"));
    let mut wb = crate::xlsx::Workbook::open(xlsx).map_err(bad)?;
    for (name, sheet) in notes.iter().filter(|n| !n.1.is_empty()) {
        let part = wb.sheet_part(name).map_err(bad)?;
        let written: Vec<&Note> = sheet
            .notes
            .iter()
            .filter(|n| !n.3.trim().is_empty())
            .collect();
        wb.fill_notes(&part, &written).map_err(bad)?;
        wb.fill_links(&part, &sheet.links).map_err(bad)?;
    }
    wb.save().map_err(bad)
}
