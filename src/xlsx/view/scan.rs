//! A light walk over a [`ViewSheet`]'s values for find and range stats (epic X5, P3): what a
//! tile cell holds without its formula text (no shared-formula translation per cell), and
//! the shared-string index of text that comes from the shared strings table, so a search can
//! decide such a cell from one match per string.

use std::borrow::Cow;
use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;

use super::{Cell, CellRange, Filled, Raw, ViewSheet, NO_FORMULA, SHARED_BIT};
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

/// One cell of [`ViewSheet::formula_cells`].
pub(in crate::xlsx::view) struct FormulaCell<'a> {
    pub row: u32,
    pub col: u32,
    /// The formula as stored: that of the master for a shared one.
    pub text: &'a str,
    /// The shared formula it belongs to and the master's row and column.
    pub shared: Option<(u32, u32, u32)>,
    /// It has `ca="1"`: to be calculated the next time.
    pub asked: bool,
    /// The formula of this cell itself when brackets are in it: tables, or another file.
    pub with_tables: Option<Cow<'a, str>>,
}

impl ViewSheet {
    /// The array formulas and data tables, by the cell that has them.
    pub(in crate::xlsx::view) fn arrays(&self) -> &HashMap<(u32, u32), Filled> {
        &self.arrays
    }

    /// Whether the formula of cell (`row`, `col`) is an array formula (one that spills, one entered as
    /// an array) or a data table. False for a plain formula, for a cell without one and for the other
    /// cells an array fills.
    pub fn holds_array(&self, row: u32, col: u32) -> bool {
        self.arrays.contains_key(&(row, col))
    }

    /// The cells [`ViewSheet::holds_array`] is true for, each with all the cells it fills, itself
    /// included; in no order.
    pub fn array_formulas(&self) -> impl Iterator<Item = ((u32, u32), CellRange)> + '_ {
        self.arrays.iter().map(|(at, filled)| (*at, filled.range))
    }

    /// The stored cells of `range`.
    pub(in crate::xlsx::view) fn stored_in(
        &self,
        range: CellRange,
    ) -> impl Iterator<Item = (u32, u32)> + '_ {
        let rows = range.first_row..range.last_row.saturating_add(1);
        let cols = range.first_col..range.last_col.saturating_add(1);
        self.cells.stored_window(rows, cols).map(|c| (c.row, c.col))
    }

    /// Every cell with a formula, row-major, without translating shared formulas.
    pub(in crate::xlsx::view) fn formula_cells(
        &self,
    ) -> impl Iterator<Item = FormulaCell<'_>> + '_ {
        let cells = self.cells.stored().filter(|c| c.formula != NO_FORMULA);
        cells.filter_map(move |c| {
            let (text, shared) = if c.formula & SHARED_BIT == 0 {
                (self.formulas[c.formula as usize], None)
            } else {
                let si = c.formula & !SHARED_BIT;
                let &(row, col, text) = self.shared.get(&si)?;
                (text, Some((si, row, col)))
            };
            let text = self.pool.get(text);
            Some(FormulaCell {
                row: c.row,
                col: c.col,
                text,
                shared,
                asked: self.asked.contains(&(c.row, c.col)),
                with_tables: if text.contains('[') {
                    self.formula_of(&c)
                } else {
                    None
                },
            })
        })
    }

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

    /// The entry of the shared strings table that cell (`row`, `col`) shows, and its text, when the
    /// entry has formats inside its text or phonetic marks. `None` for any other content, a text
    /// stored in the cell itself too.
    pub fn rich_text(&self, row: u32, col: u32) -> Option<(u32, &str)> {
        let c = self.cells.get(row, col)?;
        match c.value {
            Raw::Shared(i) if c.formula == NO_FORMULA && self.sst.is_rich(i) => {
                Some((i, self.sst.get(i as usize)?))
            }
            _ => None,
        }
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
