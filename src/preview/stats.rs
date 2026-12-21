//! Stats of a range of a worksheet for a status bar ([`Document::sheet_stats`]): the numbers
//! render-ts `tileStats` gives for the same cells, over the whole sheet instead of the tiles
//! loaded.

use serde::Serialize;

use super::grid_read::Need;
use super::{guard, Document, Error};
use crate::xlsx::view::{CellRange, CellValue};

/// The JSON of [`Document::sheet_stats`] (render-ts `SpreadsheetRangeStats`).
#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub(super) struct RangeStats {
    sum: f64,
    count: u64,
    numeric_count: u64,
    average: Option<f64>,
    min: Option<f64>,
    max: Option<f64>,
}

impl RangeStats {
    pub(super) fn add(&mut self, v: CellValue<'_>) {
        match v {
            CellValue::Empty => {}
            CellValue::Number(n) if n.is_finite() => {
                self.count += 1;
                self.numeric_count += 1;
                self.sum += n;
                // JavaScript's Math.min / Math.max: -0 is below +0.
                let below =
                    |a: f64, b: f64| a < b || (a == 0.0 && b == 0.0 && a.is_sign_negative());
                if self.min.is_none_or(|m| below(n, m)) {
                    self.min = Some(n);
                }
                if self.max.is_none_or(|m| below(m, n)) {
                    self.max = Some(n);
                }
            }
            _ => self.count += 1,
        }
    }
}

impl RangeStats {
    /// The JSON of the stats added so far.
    pub(super) fn json(mut self) -> Result<String, Error> {
        if self.numeric_count > 0 {
            self.average = Some(self.sum / self.numeric_count as f64);
        }
        serde_json::to_string(&self).map_err(|e| Error::Corrupt(e.to_string()))
    }
}

impl Document {
    /// Stats of `range` of visible worksheet `sheet` as JSON:
    /// `{"sum","count","numericCount","average","min","max"}` (render-ts
    /// `SpreadsheetRangeStats`). The rules are render-ts `tileStats`'s, over every cell of the
    /// sheet: hidden rows and columns (filtered rows too) are left out; `count` counts the
    /// cells with a value (text, numbers, booleans, errors); the numbers are the cells that
    /// hold a number (text that looks like a number is not one), summed row by row, left to
    /// right; `average`, `min` and `max` are `null` without a number. Values are the stored
    /// ones (cached formula results, or the value AMBA computed for a formula without one),
    /// not the formatted text.
    ///
    /// Reads the whole sheet first if only its head is read (as [`Document::sheet_find`]),
    /// then reads the kept sheet; honours the deadline and the [`super::Cancel`] token.
    /// [`Error::OutOfRange`] past the last visible sheet, [`Error::Unsupported`] for a file
    /// that is not a workbook.
    pub fn sheet_stats(&mut self, sheet: usize, range: CellRange) -> Result<String, Error> {
        self.with_sheet(sheet, Need::Whole, |_, view, _, _| {
            let mut stats = RangeStats::default();
            let rows = range.first_row..range.last_row.saturating_add(1);
            let cols = range.first_col..range.last_col.saturating_add(1);
            // Hidden state of the row being read, and of the columns seen so far.
            let mut row: Option<(u32, bool)> = None;
            let mut col_hidden: Vec<Option<bool>> = Vec::new();
            for (i, c) in view.scan_values(rows, cols.clone()).enumerate() {
                if guard::expired_every(i, 4096) {
                    return Err(Error::Timeout);
                }
                let hidden_row = match row {
                    Some((r, h)) if r == c.row => h,
                    _ => {
                        let h = view.row_hidden(c.row);
                        row = Some((c.row, h));
                        h
                    }
                };
                if hidden_row || c.value == CellValue::Empty {
                    continue;
                }
                let k = (c.col - cols.start) as usize;
                let hidden_col = match col_hidden.get(k).copied().flatten() {
                    Some(h) => h,
                    None => {
                        let h = view.col_hidden(c.col);
                        if k < 1 << 16 {
                            if col_hidden.len() <= k {
                                col_hidden.resize(k + 1, None);
                            }
                            col_hidden[k] = Some(h);
                        }
                        h
                    }
                };
                if !hidden_col {
                    stats.add(c.value);
                }
            }
            stats.json()
        })
    }
}
