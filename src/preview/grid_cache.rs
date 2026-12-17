//! What a [`Document`](super::Document) keeps per sheet so that switching tabs is a cache hit:
//! whole reads of sheets (the workbook keeps only a few parsed sheets, so a sheet read before
//! would otherwise be parsed again on the next switch), the exact layout of each sheet with
//! its JSON, its fonts, and its printed page count.
//!
//! Only results of a whole read are kept: a layout or font list of a sheet's head
//! ([`super::GridLayout::complete`] false) is computed again on each call until the sheet is
//! read in full, then kept. Only the drawings depend on [`super::Document::locale`] (their
//! number formats and labels); a locale change drops them and keeps every other entry.

use std::collections::HashMap;
use std::sync::Arc;

use super::drawings::KeptDrawings;
use super::render::Planned;
use super::{Error, FontUse, GridLayout};
use crate::numfmt::Locale;
use crate::xlsx::view::ViewSheet;

/// Cells of whole sheets a document keeps for its grid, all sheets together; past it the
/// least recently used sheets are dropped (and read again when shown again). The sheet in
/// use is always kept, whatever its size.
pub(super) const MAX_KEPT_CELLS: usize = 8_000_000;

/// A sheet's exact layout and its JSON ([`super::Document::sheet_layout_json`]).
pub(super) struct KeptLayout {
    pub grid: GridLayout,
    pub json: String,
}

/// The per-sheet caches of one document. Whole sheets are keyed by tab index (the workbook's
/// own numbering), layouts, fonts and page counts by visible sheet index (the API's).
#[derive(Default)]
pub(super) struct GridCache {
    /// Whole sheets by tab index, least recently used first.
    sheets: Vec<(usize, Arc<ViewSheet>)>,
    layouts: HashMap<usize, Arc<KeptLayout>>,
    fonts: HashMap<usize, Arc<Vec<FontUse>>>,
    /// Print plans by visible sheet; a sheet that cannot be planned keeps its error.
    plans: HashMap<usize, Result<Planned, Error>>,
    /// Drawings by visible sheet, each in the locale it was drawn in.
    drawings: HashMap<usize, Arc<KeptDrawings>>,
}

impl GridCache {
    /// The whole read of tab `tab`, if kept; marks it as just used.
    pub fn sheet(&mut self, tab: usize) -> Option<Arc<ViewSheet>> {
        let i = self.sheets.iter().position(|(t, _)| *t == tab)?;
        let entry = self.sheets.remove(i);
        let sheet = entry.1.clone();
        self.sheets.push(entry);
        Some(sheet)
    }

    /// Keeps the whole read of tab `tab` as the most recently used, then drops the least
    /// recently used others while the cells kept are over [`MAX_KEPT_CELLS`].
    pub fn keep_sheet(&mut self, tab: usize, sheet: Arc<ViewSheet>) {
        self.sheets.retain(|(t, _)| *t != tab);
        self.sheets.push((tab, sheet));
        let mut cells: usize = self.sheets.iter().map(|(_, s)| s.cell_count()).sum();
        while cells > MAX_KEPT_CELLS && self.sheets.len() > 1 {
            let (_, dropped) = self.sheets.remove(0);
            cells -= dropped.cell_count();
        }
    }

    /// Keeps the whole read of tab `tab` as the least recently used, unless it is kept
    /// already or would take the cells kept over [`MAX_KEPT_CELLS`] (a prefetched sheet
    /// never drops one in use).
    pub fn offer_sheet(&mut self, tab: usize, sheet: Arc<ViewSheet>) {
        if self.sheets.iter().any(|(t, _)| *t == tab) {
            return;
        }
        let cells: usize = self.sheets.iter().map(|(_, s)| s.cell_count()).sum();
        if cells.saturating_add(sheet.cell_count()) <= MAX_KEPT_CELLS {
            self.sheets.insert(0, (tab, sheet));
        }
    }

    /// Whether the whole read of tab `tab` is kept (does not mark it as used).
    pub fn has_sheet(&self, tab: usize) -> bool {
        self.sheets.iter().any(|(t, _)| *t == tab)
    }

    /// Tab indexes of the whole sheets kept, least recently used first (tests).
    #[cfg(test)]
    pub fn kept_tabs(&self) -> Vec<usize> {
        self.sheets.iter().map(|(t, _)| *t).collect()
    }

    pub fn layout(&self, sheet: usize) -> Option<Arc<KeptLayout>> {
        self.layouts.get(&sheet).cloned()
    }

    pub fn keep_layout(&mut self, sheet: usize, layout: KeptLayout) -> Arc<KeptLayout> {
        let kept = Arc::new(layout);
        self.layouts.insert(sheet, kept.clone());
        kept
    }

    pub fn fonts(&self, sheet: usize) -> Option<Arc<Vec<FontUse>>> {
        self.fonts.get(&sheet).cloned()
    }

    pub fn keep_fonts(&mut self, sheet: usize, fonts: Vec<FontUse>) -> Arc<Vec<FontUse>> {
        let kept = Arc::new(fonts);
        self.fonts.insert(sheet, kept.clone());
        kept
    }

    /// The drawings of visible sheet `sheet` drawn in `locale`, if kept.
    pub fn drawings(&self, sheet: usize, locale: Locale) -> Option<Arc<KeptDrawings>> {
        self.drawings
            .get(&sheet)
            .filter(|d| d.locale == locale)
            .cloned()
    }

    pub fn keep_drawings(&mut self, sheet: usize, drawings: KeptDrawings) -> Arc<KeptDrawings> {
        let kept = Arc::new(drawings);
        self.drawings.insert(sheet, kept.clone());
        kept
    }

    /// Drops every sheet's drawings (a locale change).
    pub fn forget_drawings(&mut self) {
        self.drawings.clear();
    }

    pub fn plan(&self, sheet: usize) -> Option<Result<Planned, Error>> {
        self.plans.get(&sheet).cloned()
    }

    /// Keeps a print plan, or the error of a sheet that cannot be planned (`Corrupt`, a
    /// limit); a stopped call (deadline, cancel, depth cap) or a sheet past the last is not.
    pub fn keep_plan(&mut self, sheet: usize, plan: &Result<Planned, Error>) {
        let stopped = matches!(
            plan,
            Err(Error::Timeout
                | Error::Cancelled
                | Error::OutOfRange
                | Error::TooLarge(super::Limit::XmlDepth))
        );
        if !stopped {
            self.plans.insert(sheet, plan.clone());
        }
    }
}

/// [`Error::Cancelled`] or [`Error::Timeout`] when the limits already say stop: a cache hit
/// answers a stopped call the way a computed one would.
pub(super) fn stopped(limits: &super::Limits) -> Result<(), Error> {
    if limits
        .cancel
        .as_ref()
        .is_some_and(super::Cancel::is_cancelled)
    {
        return Err(Error::Cancelled);
    }
    if limits
        .deadline
        .is_some_and(|d| std::time::Instant::now() >= d)
    {
        return Err(Error::Timeout);
    }
    Ok(())
}
