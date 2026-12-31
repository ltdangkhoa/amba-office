//! The open view after a filter splice ([`crate::xlsx::filter_patch`]): the sheet's filter
//! and the hidden flags of the rows the splice changed are patched into a copy of the parsed
//! sheet instead of parsing it again from the new file
//! ([`ViewWorkbook::with_sheet_filter_patched`]).

use std::path::Path;
use std::sync::Arc;

use super::{EResult, SheetKind, SheetRefresh, ViewSheet, ViewWorkbook};
use crate::numfmt::Locale;
use crate::xlsx::filter_patch::FilterPatch;
use crate::xlsx::style_table::StyleTable;

impl ViewWorkbook {
    /// The view after a filter splice ([`crate::xlsx::filter_patch::edit_filter_fast`],
    /// checked by [`crate::gate_filter::verify_filter_patch`]) written to the file at
    /// `path`: as [`ViewWorkbook::with_sheet_cells_at`], except that the filtered sheet is a
    /// copy of the held one with the new filter and the rows' new hidden flags (their heights
    /// fitted again), which reads as a parse of the new file does. A sheet of hundreds of
    /// megabytes of XML is ready at once instead of after a full parse.
    ///
    /// `held` is the sheet as read from the file the splice started from (`None`: the one
    /// this view keeps). The sheet is parsed from the file again instead
    /// ([`SheetRefresh::Reread`], with the reason) when the sheet list or the cell styles
    /// changed, the view keeps only part of each sheet, no parsed sheet is held, or the held
    /// sheet's rows do not have the flags the splice found.
    pub fn with_sheet_filter_patched(
        &self,
        path: impl AsRef<Path>,
        patch: &FilterPatch,
        held: Option<&Arc<ViewSheet>>,
    ) -> EResult<(Self, SheetRefresh)> {
        let (fresh, kept) = self.reopened(path.as_ref(), &[patch.index])?;
        if !kept {
            return Ok((fresh, SheetRefresh::Reread("the sheet list changed")));
        }
        match self.filter_patched_sheet(&fresh, patch, held) {
            Ok(sheet) => {
                if let Some(mut slot) = fresh.loaded.slot(patch.index) {
                    *slot = Some(Arc::new(sheet));
                }
                fresh.loaded.filled(patch.index);
                Ok((fresh, SheetRefresh::Patched))
            }
            Err(why) => Ok((fresh, SheetRefresh::Reread(why))),
        }
    }

    fn filter_patched_sheet(
        &self,
        fresh: &ViewWorkbook,
        patch: &FilterPatch,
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
        if fresh.xf_num_fmt_ids != self.xf_num_fmt_ids || fresh.num_fmt_codes != self.num_fmt_codes
        {
            return Err("the cell styles changed");
        }
        // The rows the splice hid were shown in the file it read, those it showed hidden.
        let held_matches = patch.hidden.iter().all(|&r| !held.row_hidden(r))
            && patch.shown.iter().all(|&r| held.row_hidden(r));
        if !held_matches {
            return Err("the held sheet is not the edited file's");
        }
        let table = fresh
            .font_table()
            .unwrap_or_else(|_| Arc::new(StyleTable::default_for(Locale::default())));
        Ok(held.with_filter_patch(patch.filter.clone(), &patch.hidden, &patch.shown, &table))
    }
}
