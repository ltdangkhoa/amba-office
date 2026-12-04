//! Hit testing a canvas grid: from a point of the grid's view to the cell or header under it.
//!
//! [`SheetGrid`] lays out a [`SheetLayout`] in CSS pixels exactly as a canvas grid draws it,
//! so a host can map a pointer position to a cell without re-implementing the geometry:
//!
//! * Column widths follow [`super::col_width_px`] (ECMA-376 §18.3.1.13, 7 px digit); the
//!   default column is [`SheetLayout::default_col_width_px`], computed by the reader.
//! * Row heights are points at 96 dpi, rounded (`px = round(pt × 96 / 72)`); rows without a
//!   run are 0 px when [`SheetLayout::rows_hidden_by_default`] is set.
//! * Hidden rows and columns are 0 px wide and never hit: a point on their edge hits the next
//!   visible one.
//! * The grid shows the content plus blank padding (30 rows, 8 columns; at least 100 rows and
//!   26 columns, at most Excel's 1,048,576 × 16,384).
//! * Headers: column letters in a 20 px band on top, row numbers in a band on the left
//!   `max(36, 7 × digits(row count) + 16)` px wide.
//! * Frozen rows and columns stay in place; the rest move by the scroll offset.
//! * A point inside a merged range hits the merge's top-left cell.
//!
//! View coordinates are CSS pixels from the top-left of the grid box, headers included.

#![warn(missing_docs)]

use super::layout::SheetLayout;
use super::sheet::{col_width_px, CellRange};

/// Height of the column-letter header band, CSS pixels.
pub const HEADER_HEIGHT: f64 = 20.0;
const PAD_ROWS: u32 = 30;
const PAD_COLS: u32 = 8;
const MIN_ROWS: u32 = 100;
const MIN_COLS: u32 = 26;
const MAX_ROWS: u32 = 1_048_576;
const MAX_COLS: u32 = 16_384;

/// What is under a point of the grid's view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SheetHit {
    /// A cell, 0-based (the top-left cell of a merge).
    Cell {
        /// Row, 0-based.
        row: u32,
        /// Column, 0-based.
        col: u32,
    },
    /// The row-number header of a row.
    RowHeader {
        /// Row, 0-based.
        row: u32,
    },
    /// The column-letter header of a column.
    ColHeader {
        /// Column, 0-based.
        col: u32,
    },
    /// The corner where both header bands meet.
    Corner,
}

/// A row's height in CSS pixels from its height in points.
pub fn row_height_px(pt: f64) -> f64 {
    ((pt * 96.0) / 72.0).round().max(0.0)
}

/// One axis in CSS pixels: a default size plus sparse runs, with prefix sums.
#[derive(Clone, Debug)]
struct PxAxis {
    count: u32,
    default: f64,
    /// `(first, last, size)`, ascending, clipped to `count`.
    runs: Vec<(u32, u32, f64)>,
    /// Extra pixels (vs the default) of all runs before run `k`.
    before: Vec<f64>,
}

impl PxAxis {
    fn new(count: u32, default: f64, mut runs: Vec<(u32, u32, f64)>) -> PxAxis {
        runs.retain(|r| r.1 >= r.0 && r.0 < count);
        for r in &mut runs {
            r.1 = r.1.min(count.saturating_sub(1));
        }
        runs.sort_by_key(|r| r.0);
        let mut before = vec![0.0; runs.len() + 1];
        for (k, r) in runs.iter().enumerate() {
            before[k + 1] = before[k] + f64::from(r.1 - r.0 + 1) * (r.2 - default);
        }
        PxAxis {
            count,
            default,
            runs,
            before,
        }
    }

    /// Index of the last run starting at or before `i`.
    fn run_before(&self, i: i64) -> Option<usize> {
        let n = self.runs.partition_point(|r| i64::from(r.0) <= i);
        n.checked_sub(1)
    }

    fn size(&self, i: u32) -> f64 {
        if i >= self.count {
            return 0.0;
        }
        match self.run_before(i64::from(i)) {
            Some(k) if self.runs[k].1 >= i => self.runs[k].2,
            _ => self.default,
        }
    }

    fn offset(&self, i: u32) -> f64 {
        let n = i.min(self.count);
        match self.run_before(i64::from(n) - 1) {
            None => f64::from(n) * self.default,
            Some(k) => {
                let r = self.runs[k];
                let inside = (n.min(r.1 + 1) - r.0) as f64;
                f64::from(n) * self.default + self.before[k] + inside * (r.2 - self.default)
            }
        }
    }

    fn total(&self) -> f64 {
        self.offset(self.count)
    }

    fn next_visible(&self, i: u32) -> u32 {
        (i..self.count)
            .find(|&j| self.size(j) > 0.0)
            .unwrap_or_else(|| self.prev_visible(i.min(self.count.saturating_sub(1))))
    }

    fn prev_visible(&self, i: u32) -> u32 {
        (0..=i.min(self.count.saturating_sub(1)))
            .rev()
            .find(|&j| self.size(j) > 0.0)
            .unwrap_or(0)
    }

    /// The visible index whose span holds `px`, clamped to the axis.
    fn index_at(&self, px: f64) -> u32 {
        if self.count == 0 {
            return 0;
        }
        if px <= 0.0 {
            return self.next_visible(0);
        }
        if px >= self.total() {
            return self.prev_visible(self.count - 1);
        }
        let (mut lo, mut hi) = (0u32, self.count - 1);
        while lo < hi {
            let mid = lo + (hi - lo).div_ceil(2);
            if self.offset(mid) <= px {
                lo = mid;
            } else {
                hi = mid - 1;
            }
        }
        self.next_visible(lo)
    }
}

/// A [`SheetLayout`] laid out in CSS pixels the way a canvas grid draws it; build one with
/// [`SheetLayout::grid`] and reuse it for many hits.
///
/// * Column widths follow [`super::col_width_px`] (ECMA-376 §18.3.1.13, 7 px digit); the
///   default column is [`SheetLayout::default_col_width_px`]. Row heights are points at 96 dpi, rounded ([`row_height_px`]); rows
///   without a run are 0 px when [`SheetLayout::rows_hidden_by_default`] is set.
/// * Hidden rows and columns are 0 px and never hit: a point on their edge hits the next
///   visible one.
/// * The grid shows the content plus blank padding (30 rows, 8 columns; at least 100 rows and
///   26 columns, at most 1,048,576 × 16,384).
/// * Column letters sit in a [`HEADER_HEIGHT`] band on top, row numbers in a band on the left
///   `max(36, 7 × digits(row count) + 16)` px wide ([`SheetGrid::header_width`]).
/// * Frozen rows and columns stay in place; the rest move by the scroll offset.
/// * A point inside a merged range hits the merge's top-left cell.
///
/// View coordinates are CSS pixels from the top-left of the grid box, headers included.
///
/// ```
/// use amba_office::xlsx::view::{SheetHit, SheetLayout};
///
/// let layout = SheetLayout {
///     last_row: Some(9), last_col: Some(4), default_row_height: 15.0,
///     default_col_width: 9.140625, default_col_width_px: 64, max_digit_width: 7.0, rows_hidden_by_default: false, rows: vec![], cols: vec![], frozen: None,
///     show_grid_lines: true, zoom: None, merges: vec![],
/// };
/// // Row header 37 px, column header 20 px, columns 64 px, rows 20 px.
/// assert_eq!(layout.cell_at(37.0 + 64.0 + 5.0, 20.0 + 45.0), Some((2, 1)));
/// assert_eq!(layout.grid().hit(5.0, 30.0, 0.0, 0.0), SheetHit::RowHeader { row: 0 });
/// ```
#[derive(Clone, Debug)]
pub struct SheetGrid {
    rows: PxAxis,
    cols: PxAxis,
    frozen_rows: u32,
    frozen_cols: u32,
    header_w: f64,
    merges: Vec<CellRange>,
}

impl SheetGrid {
    /// Rows the grid shows (content plus padding).
    pub fn row_count(&self) -> u32 {
        self.rows.count
    }

    /// Columns the grid shows (content plus padding).
    pub fn col_count(&self) -> u32 {
        self.cols.count
    }

    /// Width of the row-number header band, CSS pixels.
    pub fn header_width(&self) -> f64 {
        self.header_w
    }

    /// Left edge of a column and top edge of a row in content pixels (headers excluded,
    /// no scrolling); `(col_x(c), row_y(r))` is the top-left corner of cell (r, c).
    pub fn col_x(&self, col: u32) -> f64 {
        self.cols.offset(col)
    }

    /// See [`SheetGrid::col_x`].
    pub fn row_y(&self, row: u32) -> f64 {
        self.rows.offset(row)
    }

    /// What is under the view point `(x, y)` when the grid is scrolled by
    /// `(scroll_left, scroll_top)` pixels.
    pub fn hit(&self, x: f64, y: f64, scroll_left: f64, scroll_top: f64) -> SheetHit {
        let in_header_col = x < self.header_w;
        let in_header_row = y < HEADER_HEIGHT;
        if in_header_col && in_header_row {
            return SheetHit::Corner;
        }
        let cx = x - self.header_w;
        let cy = y - HEADER_HEIGHT;
        let frozen_w = self.cols.offset(self.frozen_cols);
        let frozen_h = self.rows.offset(self.frozen_rows);
        let col = self
            .cols
            .index_at(if cx < frozen_w { cx } else { cx + scroll_left });
        let row = self
            .rows
            .index_at(if cy < frozen_h { cy } else { cy + scroll_top });
        if in_header_col {
            return SheetHit::RowHeader { row };
        }
        if in_header_row {
            return SheetHit::ColHeader { col };
        }
        match self.merge_at(row, col) {
            Some(m) => SheetHit::Cell {
                row: m.first_row,
                col: m.first_col,
            },
            None => SheetHit::Cell { row, col },
        }
    }

    /// The merge holding (row, col), ignoring single-cell merges.
    pub fn merge_at(&self, row: u32, col: u32) -> Option<&CellRange> {
        self.merges.iter().find(|m| {
            (m.first_row != m.last_row || m.first_col != m.last_col) && m.contains(row, col)
        })
    }
}

impl SheetLayout {
    /// This layout in CSS pixels as a canvas grid draws it (see [`SheetGrid`]).
    pub fn grid(&self) -> SheetGrid {
        let last_row = self.last_row.map_or(0, |r| r + 1);
        let last_col = self.last_col.map_or(0, |c| c + 1);
        let row_count = MAX_ROWS.min(MIN_ROWS.max(last_row + PAD_ROWS));
        let col_count = MAX_COLS.min(MIN_COLS.max(last_col + PAD_COLS));
        let rows = self
            .rows
            .iter()
            .map(|r| {
                (
                    r.first,
                    r.last,
                    if r.hidden { 0.0 } else { row_height_px(r.size) },
                )
            })
            .collect();
        let cols = self
            .cols
            .iter()
            .map(|c| {
                (
                    c.first,
                    c.last,
                    if c.hidden {
                        0.0
                    } else {
                        f64::from(col_width_px(c.size, self.max_digit_width))
                    },
                )
            })
            .collect();
        let default_row = if self.rows_hidden_by_default {
            0.0
        } else {
            row_height_px(self.default_row_height)
        };
        let rows = PxAxis::new(row_count, default_row, rows);
        let cols = PxAxis::new(col_count, f64::from(self.default_col_width_px), cols);
        let (fr, fc) = self.frozen.as_ref().map_or((0, 0), |f| (f.rows, f.cols));
        SheetGrid {
            frozen_rows: fr.min(rows.count),
            frozen_cols: fc.min(cols.count),
            header_w: f64::max(36.0, row_count.to_string().len() as f64 * 7.0 + 16.0),
            rows,
            cols,
            merges: self.merges.clone(),
        }
    }

    /// What is under the view point `(x, y)` of a canvas grid scrolled by
    /// `(scroll_left, scroll_top)`; builds a [`SheetGrid`] each call.
    pub fn hit(&self, x: f64, y: f64, scroll_left: f64, scroll_top: f64) -> SheetHit {
        self.grid().hit(x, y, scroll_left, scroll_top)
    }

    /// The cell (row, col), 0-based, under the view point `(x, y)` of an unscrolled canvas
    /// grid; `None` on a header. A merge answers its top-left cell.
    pub fn cell_at(&self, x: f64, y: f64) -> Option<(u32, u32)> {
        match self.hit(x, y, 0.0, 0.0) {
            SheetHit::Cell { row, col } => Some((row, col)),
            _ => None,
        }
    }
}
