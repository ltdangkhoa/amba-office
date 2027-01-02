//! The open view after a fast cell edit: the edited sheet patched in memory instead of
//! parsed again from the new file ([`ViewWorkbook::with_sheet_cells_patched`]).

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::io::Cursor;
use std::path::Path;
use std::sync::Arc;

use super::{EResult, SharedStrings, SheetKind, ViewSheet, ViewWorkbook};
use crate::numfmt::Locale;
use crate::xlsx::cell_patch::{CellPatch, PatchedCell};
use crate::xlsx::size_patch::find_tag;
use crate::xlsx::style_table::StyleTable;

/// What [`ViewWorkbook::with_sheet_cells_patched`] did with the edited sheet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SheetRefresh {
    /// The parsed sheet was patched in memory: the new view holds it, ready to show.
    Patched,
    /// The sheet was not patched, for the reason given: the new view parses it from the
    /// file on first use, as [`ViewWorkbook::with_sheet_cells_at`] leaves it.
    Reread(&'static str),
}

impl ViewWorkbook {
    /// The view after a fast cell edit ([`crate::xlsx::cell_patch::edit_cells_fast`],
    /// checked by [`crate::gate_cells::verify_cell_patch`]) written to the file at `path`:
    /// as [`ViewWorkbook::with_sheet_cells_at`], except that the edited sheet is patched in
    /// memory from `patch` instead of being parsed from the new file again. Values, the
    /// cached results the edit recalculated, styles, runs of empty cells, the used, value and
    /// shown ranges, the dimension and the automatic heights of the edited rows read exactly
    /// as a parse of the new file gives them.
    ///
    /// `held` is the sheet to patch: the one the host holds from this view (pass it when the
    /// view may have dropped the sheet from its cache), else `None` for the one this view
    /// keeps. It must be the sheet as read from the file the edit started from.
    ///
    /// The sheet is parsed from the file again instead ([`SheetRefresh::Reread`], with the
    /// reason) when the patch cannot be sure to match that parse:
    /// - the sheet list changed (the whole view is read again);
    /// - the view keeps only part of each sheet (a preview's cap);
    /// - no parsed sheet is held, or it is not a worksheet, or not the part the patch edited;
    /// - the shared strings are not the held ones with new strings appended, or the cell
    ///   styles and number formats are not the held ones with new ones appended;
    /// - the held sheet's head (dimension, columns, panes, view) is not the head of the file
    ///   the edit started from;
    /// - the patched cells do not parse, or a shared formula master in them is not the
    ///   sheet's.
    pub fn with_sheet_cells_patched(
        &self,
        path: impl AsRef<Path>,
        patch: &CellPatch,
        held: Option<&Arc<ViewSheet>>,
    ) -> EResult<(Self, SheetRefresh)> {
        let mut edited = vec![patch.index];
        edited.extend(patch.others.iter().map(|p| p.index));
        let (fresh, kept) = self.reopened(path.as_ref(), &edited)?;
        if !kept {
            return Ok((fresh, SheetRefresh::Reread("the sheet list changed")));
        }
        // One that is not open, or cannot be patched, is read on its next use.
        for p in &patch.others {
            if let Ok(sheet) = self.patched_sheet(&fresh, p, None) {
                if let Some(mut slot) = fresh.loaded.slot(p.index) {
                    *slot = Some(Arc::new(sheet));
                }
                fresh.loaded.filled(p.index);
            }
        }
        let done = match self.patched_sheet(&fresh, patch, held) {
            Ok(sheet) => {
                if let Some(mut slot) = fresh.loaded.slot(patch.index) {
                    *slot = Some(Arc::new(sheet));
                }
                fresh.loaded.filled(patch.index);
                SheetRefresh::Patched
            }
            Err(why) => SheetRefresh::Reread(why),
        };
        fresh.forget_outside(self, &edited);
        Ok((fresh, done))
    }

    /// The held sheet with `patch` applied, for the reopened view `fresh`.
    fn patched_sheet(
        &self,
        fresh: &ViewWorkbook,
        patch: &CellPatch,
        held: Option<&Arc<ViewSheet>>,
    ) -> Result<ViewSheet, &'static str> {
        if self.max_cells.is_some() {
            return Err("the view keeps only part of each sheet");
        }
        let entry = self.sheets.get(patch.index).ok_or("no such sheet")?;
        if entry.kind != SheetKind::Worksheet || entry.part.as_deref() != Some(&patch.part) {
            return Err("the patch is for another part");
        }
        let held = match held {
            Some(h) => h.clone(),
            None => self
                .loaded
                .peek(patch.index)
                .ok_or("the sheet is not parsed")?,
        };
        if !strings_extend(&self.sst, &fresh.sst) {
            return Err("the shared strings changed");
        }
        let formats_kept = fresh.xf_num_fmt_ids.starts_with(&self.xf_num_fmt_ids)
            && self
                .num_fmt_codes
                .iter()
                .all(|(id, code)| fresh.num_fmt_codes.get(id) == Some(code));
        if !formats_kept {
            return Err("the cell styles changed");
        }
        let before = head_sheet(&patch.orig_xml, self.sst.clone())
            .ok_or("the edited file's sheet head cannot be read")?;
        if !held.same_head(&before) {
            return Err("the held sheet is not the edited file's");
        }
        let edit_xml = patch_xml(patch).ok_or("the patch cannot be read")?;
        let edit = ViewSheet::parse(Cursor::new(edit_xml), fresh.sst.clone())
            .map_err(|_| "the patch cannot be read")?;
        if edit.cell_count() != patch.cells.len() {
            return Err("the patch cannot be read");
        }
        // As the sheet is laid out when it loads (`head.rs`): a broken styles part costs
        // only the fonts.
        let table = fresh
            .font_table()
            .unwrap_or_else(|_| Arc::new(StyleTable::default_for(Locale::default())));
        let new_rows: BTreeSet<u32> = patch
            .new_rows
            .iter()
            .filter_map(|(r, _)| r.checked_sub(1))
            .collect();
        held.with_cell_patch(&edit, &new_rows, fresh.sst.clone(), &table)
    }
}

/// Whether `new` holds every string of `old` at the same index (strings only appended).
fn strings_extend(old: &SharedStrings, new: &SharedStrings) -> bool {
    new.len() >= old.len() && (0..old.len()).all(|i| old.get(i) == new.get(i))
}

/// Offset of the `<sheetData` tag of a worksheet part.
fn sheet_data_at(xml: &[u8]) -> Option<usize> {
    find_tag(xml, b"sheetData", 0)
}

/// The head of a worksheet part (everything before `<sheetData>`) parsed alone.
fn head_sheet(xml: &[u8], sst: Arc<SharedStrings>) -> Option<ViewSheet> {
    let at = sheet_data_at(xml)?;
    let mut x = xml[..at].to_vec();
    x.extend_from_slice(b"<sheetData/></worksheet>");
    ViewSheet::parse(Cursor::new(x), sst).ok()
}

/// The edited sheet's head and only the cells the patch wrote, as a worksheet part: the
/// rows the patch inserted as written, the other rows as a bare `<row r>` around the
/// patched cells, in order.
fn patch_xml(patch: &CellPatch) -> Option<Vec<u8>> {
    let at = sheet_data_at(&patch.xml)?;
    let inserted: HashMap<u32, &[u8]> = patch
        .new_rows
        .iter()
        .map(|(r, x)| (*r, x.as_slice()))
        .collect();
    let mut by_row: BTreeMap<u32, Vec<&PatchedCell>> = BTreeMap::new();
    for c in &patch.cells {
        by_row.entry(c.row + 1).or_default().push(c);
    }
    for r in inserted.keys() {
        by_row.entry(*r).or_default();
    }
    let mut out = patch.xml[..at].to_vec();
    out.extend_from_slice(b"<sheetData>");
    for (r, mut cells) in by_row {
        if let Some(row) = inserted.get(&r) {
            out.extend_from_slice(row);
            continue;
        }
        cells.sort_by_key(|c| c.col);
        out.extend_from_slice(format!("<row r=\"{r}\">").as_bytes());
        for c in cells {
            out.extend_from_slice(&c.xml);
        }
        out.extend_from_slice(b"</row>");
    }
    out.extend_from_slice(b"</sheetData></worksheet>");
    Some(out)
}
