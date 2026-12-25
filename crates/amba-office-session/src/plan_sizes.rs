//! Column widths and row heights as operations.
//!
//! As in Excel, a size of 0 hides the column or row and any other size shows it again. A row
//! height of `None` lets the row take the height of its content.

use std::collections::BTreeMap;

use amba_office::verifier::refs::col_to_letters;
use amba_office::xlsx::ops::Op;
use amba_office::xlsx::view::{ViewSheet, ViewWorkbook};
use serde::{Deserialize, Serialize};

use crate::cell_area::{MAX_COLS, MAX_ROWS};
use crate::sheet::unreadable;
use crate::SessionError;

/// Columns and rows together that one resize takes at most.
pub const MAX_RESIZE: usize = 20_000;
/// The largest column width, characters.
pub const MAX_WIDTH: f64 = 255.0;
/// The largest row height, points.
pub const MAX_HEIGHT: f64 = 409.0;

/// A column and its new width.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize, Serialize)]
pub struct ColSize {
    /// The column, from 0.
    pub col: u32,
    /// The width as it is stored: characters, with the padding. 0 hides the column.
    pub width: f64,
}

/// A row and its new height.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize, Serialize)]
pub struct RowSize {
    /// The row, from 0.
    pub row: u32,
    /// The height in points. 0 hides the row, `None` fits it to its content.
    #[serde(default)]
    pub height: Option<f64>,
}

/// A resize, worked out.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct SizesPlan {
    /// The operations to apply.
    pub ops: Vec<Op>,
    /// The width of each column before, 0 for a hidden one. Written back, it undoes the resize.
    pub previous_cols: Vec<f64>,
    /// The height each row was given before: 0 for a hidden one, `None` for one that fits its
    /// content.
    pub previous_rows: Vec<Option<f64>>,
}

/// Whether `cols` and `rows` are sizes a sheet can have. [`plan_sizes`] checks this too; this
/// needs no file.
pub fn check_sizes(cols: &[ColSize], rows: &[RowSize]) -> Result<(), SessionError> {
    if cols.is_empty() && rows.is_empty() {
        return Err(SessionError::invalid(
            "no_lines",
            "no column or row to resize",
        ));
    }
    if cols.len() + rows.len() > MAX_RESIZE {
        return Err(SessionError::invalid(
            "too_many_lines",
            format!("at most {MAX_RESIZE} columns and rows per resize"),
        ));
    }
    for c in cols {
        if c.col >= MAX_COLS || !c.width.is_finite() || !(0.0..=MAX_WIDTH).contains(&c.width) {
            return Err(SessionError::invalid(
                "bad_size",
                format!(
                    "column {} width {} out of range 0–{MAX_WIDTH}",
                    c.col, c.width
                ),
            ));
        }
    }
    for r in rows {
        let bad = r
            .height
            .is_some_and(|h| !h.is_finite() || !(0.0..=MAX_HEIGHT).contains(&h));
        if r.row >= MAX_ROWS || bad {
            return Err(SessionError::invalid(
                "bad_size",
                format!(
                    "row {} height {:?} out of range 0–{MAX_HEIGHT}",
                    r.row, r.height
                ),
            ));
        }
    }
    Ok(())
}

fn index_of(wb: &ViewWorkbook, sheet: &str) -> Result<usize, SessionError> {
    wb.sheet_index(sheet)
        .ok_or_else(|| SessionError::invalid("no_sheet", format!("no sheet named {sheet}")))
}

fn col_before(s: &ViewSheet, col: u32) -> f64 {
    if s.col_hidden(col) {
        0.0
    } else {
        s.col_width(col)
    }
}

fn row_before(s: &ViewSheet, row: u32) -> Option<f64> {
    let metas = s.row_metas();
    let meta = metas
        .binary_search_by_key(&row, |m| m.0)
        .ok()
        .map(|i| &metas[i].1);
    match meta {
        Some(m) if m.hidden || m.height == Some(0.0) => Some(0.0),
        Some(m) if m.custom_height => m.height,
        _ => None,
    }
}

/// Resizes `cols` and `rows` of `sheet`.
pub fn plan_sizes(
    wb: &ViewWorkbook,
    sheet: &str,
    cols: &[ColSize],
    rows: &[RowSize],
) -> Result<SizesPlan, SessionError> {
    check_sizes(cols, rows)?;
    let s = wb.sheet_at(index_of(wb, sheet)?).map_err(unreadable)?;
    let mut ops = Vec::new();
    if !cols.is_empty() {
        let widths: BTreeMap<String, f64> = cols
            .iter()
            .map(|c| (col_to_letters(c.col), c.width))
            .collect();
        ops.push(Op::SetColWidth {
            sheet: sheet.to_string(),
            cols: widths,
        });
    }
    if !rows.is_empty() {
        let heights: BTreeMap<u32, Option<f64>> =
            rows.iter().map(|r| (r.row + 1, r.height)).collect();
        ops.push(Op::SetRowHeight {
            sheet: sheet.to_string(),
            rows: heights,
        });
    }
    Ok(SizesPlan {
        ops,
        previous_cols: cols.iter().map(|c| col_before(&s, c.col)).collect(),
        previous_rows: rows.iter().map(|r| row_before(&s, r.row)).collect(),
    })
}

/// The height each of `rows` is shown with, in points; 0 for a hidden one. Asked after a resize
/// this tells the heights that fit the content.
pub fn shown_heights(
    wb: &ViewWorkbook,
    sheet: &str,
    rows: &[RowSize],
) -> Result<Vec<f64>, SessionError> {
    let s = wb.sheet_at(index_of(wb, sheet)?).map_err(unreadable)?;
    let shown = |r: &RowSize| {
        if s.row_hidden(r.row) {
            0.0
        } else {
            s.row_height(r.row)
        }
    };
    Ok(rows.iter().map(shown).collect())
}

/// Sets the row height (points) or the column width (characters) that the rows or columns of
/// `sheet` have by default. Those with a size of their own take it too; hidden ones stay hidden.
/// [`plan_default_size`] also checks the sheet; this needs no file.
pub fn default_size_op(
    sheet: &str,
    row_height: Option<f64>,
    col_width: Option<f64>,
) -> Result<Op, SessionError> {
    if row_height.is_none() && col_width.is_none() {
        return Err(SessionError::invalid(
            "no_lines",
            "no default row height or column width to set",
        ));
    }
    let bad =
        |size: Option<f64>, max: f64| size.is_some_and(|s| !s.is_finite() || s <= 0.0 || s > max);
    if bad(row_height, MAX_HEIGHT) {
        return Err(SessionError::invalid(
            "bad_size",
            format!("default row height {row_height:?} out of range (0, {MAX_HEIGHT}]"),
        ));
    }
    if bad(col_width, MAX_WIDTH) {
        return Err(SessionError::invalid(
            "bad_size",
            format!("default column width {col_width:?} out of range (0, {MAX_WIDTH}]"),
        ));
    }
    Ok(Op::SetDefaultSize {
        sheet: sheet.to_string(),
        row_height,
        col_width,
    })
}

/// [`default_size_op`] for a sheet that is there. Older formats (`.xls`, `.xlsb`) refuse it when
/// it is applied.
pub fn plan_default_size(
    wb: &ViewWorkbook,
    sheet: &str,
    row_height: Option<f64>,
    col_width: Option<f64>,
) -> Result<Vec<Op>, SessionError> {
    let op = default_size_op(sheet, row_height, col_width)?;
    index_of(wb, sheet)?;
    Ok(vec![op])
}

#[cfg(test)]
#[path = "plan_sizes_tests.rs"]
mod tests;
