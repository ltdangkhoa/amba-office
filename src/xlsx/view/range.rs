//! Cell rectangles of the view reader (merges, used ranges, windows).

use std::ops::Range;

use super::xml::parse_cell_ref;

/// An inclusive rectangle of cells, 0-based.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CellRange {
    /// Top row, 0-based (A1 row 1 is 0).
    pub first_row: u32,
    /// Left column, 0-based (`A` is 0).
    pub first_col: u32,
    /// Bottom row, 0-based inclusive.
    pub last_row: u32,
    /// Right column, 0-based inclusive.
    pub last_col: u32,
}

impl CellRange {
    /// Parses `A1:C3` or a single cell `B2`.
    pub fn parse(s: &str) -> Option<Self> {
        let (a, b) = s.split_once(':').unwrap_or((s, s));
        let (r1, c1) = parse_cell_ref(a.trim().as_bytes())?;
        let (r2, c2) = parse_cell_ref(b.trim().as_bytes())?;
        Some(Self {
            first_row: r1.min(r2),
            first_col: c1.min(c2),
            last_row: r1.max(r2),
            last_col: c1.max(c2),
        })
    }

    /// `A1:C3` (`B2` for one cell).
    pub fn to_a1(&self) -> String {
        let a = format!(
            "{}{}",
            crate::a1::col_idx_to_letters(self.first_col as usize + 1),
            self.first_row + 1
        );
        if self.first_row == self.last_row && self.first_col == self.last_col {
            return a;
        }
        format!(
            "{a}:{}{}",
            crate::a1::col_idx_to_letters(self.last_col as usize + 1),
            self.last_row + 1
        )
    }

    /// True when the 0-based cell (`row`, `col`) lies inside the rectangle.
    pub fn contains(&self, row: u32, col: u32) -> bool {
        (self.first_row..=self.last_row).contains(&row)
            && (self.first_col..=self.last_col).contains(&col)
    }

    /// The range touches the half-open window `rows` × `cols`.
    pub fn intersects(&self, rows: &Range<u32>, cols: &Range<u32>) -> bool {
        self.first_row < rows.end
            && self.last_row >= rows.start
            && self.first_col < cols.end
            && self.last_col >= cols.start
    }

    pub(super) fn grow(r: &mut Option<Self>, row: u32, col: u32) {
        match r {
            None => {
                *r = Some(Self {
                    first_row: row,
                    first_col: col,
                    last_row: row,
                    last_col: col,
                })
            }
            Some(x) => {
                x.first_row = x.first_row.min(row);
                x.last_row = x.last_row.max(row);
                x.first_col = x.first_col.min(col);
                x.last_col = x.last_col.max(col);
            }
        }
    }
}
