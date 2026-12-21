//! A light walk over a [`ViewSheet`]'s values for find and range stats (epic X5, P3): what a
//! tile cell holds without its formula text (no shared-formula translation per cell), and
//! the shared-string index of text that comes from the shared strings table, so a search can
//! decide such a cell from one match per string.

use std::borrow::Cow;
use std::ops::Range;
use std::sync::Arc;

use super::{Cell, Raw, ViewSheet, NO_FORMULA};
use crate::xlsx::view::{CellValue, SharedStrings};

/// One cell of [`ViewSheet::scan_values`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ScanCell<'a> {
    pub row: u32,
    pub col: u32,
    pub style: u32,
    /// The value a tile shows: the cached value, or the computed one of a formula the file
    /// left without a cached value.
    pub value: CellValue<'a>,
    /// Index into the shared strings table when `value` is text read from it.
    pub sst: Option<u32>,
    /// The cell's formula, as the store keeps it ([`ViewSheet::scan_formula`] reads its text).
    formula: u32,
}

impl ScanCell<'_> {
    /// The cell holds a formula.
    pub(crate) fn has_formula(&self) -> bool {
        self.formula != NO_FORMULA
    }
}

impl ViewSheet {
    /// The cells of rows `rows` and columns `cols`, row-major, with the value
    /// [`ViewSheet::cells_in`] gives them (computed values included) but no formula. Runs of
    /// empty cells (no value, no formula, one style) are left out: nothing to find or count.
    pub(crate) fn scan_values(
        &self,
        rows: Range<u32>,
        cols: Range<u32>,
    ) -> impl Iterator<Item = ScanCell<'_>> + '_ {
        self.cells.stored_window(rows, cols).map(move |c| {
            let (value, sst) = match self.computed_of(&c) {
                Some(k) => (k.value(), None),
                None => match c.value {
                    Raw::Shared(i) => (self.value_of(c.value), Some(i)),
                    v => (self.value_of(v), None),
                },
            };
            ScanCell {
                row: c.row,
                col: c.col,
                style: c.style,
                value,
                sst,
                formula: c.formula,
            }
        })
    }

    /// The formula of a cell [`ViewSheet::scan_values`] gave, as [`TileCell::formula`] reads
    /// it (shared formulas translated, `_xlfn.` prefixes removed); `None` without one.
    ///
    /// [`TileCell::formula`]: super::TileCell::formula
    pub(crate) fn scan_formula(&self, c: &ScanCell<'_>) -> Option<Cow<'_, str>> {
        if !c.has_formula() {
            return None;
        }
        self.formula_of(&Cell {
            row: c.row,
            col: c.col,
            style: c.style,
            formula: c.formula,
            value: Raw::Empty,
        })
    }

    /// The rows of the first and the last cell stored, if any.
    pub(crate) fn cell_rows(&self) -> Option<(u32, u32)> {
        self.cells.row_span()
    }

    /// The workbook's shared strings table, as this sheet reads it.
    pub(crate) fn shared_strings(&self) -> &Arc<SharedStrings> {
        &self.sst
    }
}
