//! A rectangle of cells, as the planners take and give it.

use amba_office::xlsx::cell_name;
use amba_office::xlsx::fill_series::Rect;
use amba_office::xlsx::view::CellRange;
use serde::{Deserialize, Serialize};

/// Rows of a sheet.
pub const MAX_ROWS: u32 = 1_048_576;
/// Columns of a sheet.
pub const MAX_COLS: u32 = 16_384;

/// A rectangle of cells. Rows and columns count from 0, the last ones belong to it.
#[derive(Debug, Clone, Copy, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CellArea {
    /// The top row.
    pub first_row: u32,
    /// The left column.
    pub first_col: u32,
    /// The bottom row.
    pub last_row: u32,
    /// The right column.
    pub last_col: u32,
}

impl CellArea {
    pub(crate) fn a1(&self) -> String {
        format!(
            "{}:{}",
            cell_name(self.first_row, self.first_col),
            cell_name(self.last_row, self.last_col)
        )
    }
    pub(crate) fn inside(&self, o: &CellArea) -> bool {
        self.first_row >= o.first_row
            && self.last_row <= o.last_row
            && self.first_col >= o.first_col
            && self.last_col <= o.last_col
    }
    pub(crate) fn contains(&self, row: u32, col: u32) -> bool {
        (self.first_row..=self.last_row).contains(&row)
            && (self.first_col..=self.last_col).contains(&col)
    }
    pub(crate) fn meets(&self, o: &CellArea) -> bool {
        self.first_row <= o.last_row
            && o.first_row <= self.last_row
            && self.first_col <= o.last_col
            && o.first_col <= self.last_col
    }
    pub(crate) fn range(&self) -> CellRange {
        CellRange {
            first_row: self.first_row,
            first_col: self.first_col,
            last_row: self.last_row,
            last_col: self.last_col,
        }
    }
    pub(crate) fn rect(&self) -> Rect {
        Rect {
            first_row: self.first_row,
            last_row: self.last_row,
            first_col: self.first_col,
            last_col: self.last_col,
        }
    }
}
