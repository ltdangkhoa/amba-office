//! Inserting and deleting rows, columns and cells as operations.
//!
//! - Formulas on every sheet that point at the edited sheet move with the cells; references into
//!   deleted rows, columns or cells become `#REF!`, as in Excel (accepted, not refused).
//! - Merged cells, rules, links, names, charts, tables, comments and drawings shift; heights and
//!   widths move with their rows and columns.
//! - Inserted rows take the format of the row above, columns that of the column to the left.
//! - What the engine cannot shift safely (a table's header row, a pivot table, part of an array
//!   formula) is refused when the operations are applied.

use amba_office::verifier::refs::col_to_letters;
use amba_office::xlsx::ops::Op;
use amba_office::xlsx::shift_cells::CellShift;
use amba_office::xlsx::view::ViewWorkbook;
use serde::{Deserialize, Serialize};

use crate::cell_area::{MAX_COLS, MAX_ROWS};
use crate::{CellArea, SessionError};

/// Rows or columns one insert adds at most (the engine's limit).
pub const MAX_INSERT: u32 = 10_000;

/// Rows or columns.
#[derive(Debug, Clone, Copy, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum StructureAxis {
    /// Whole rows.
    Rows,
    /// Whole columns.
    Cols,
}

/// What happens to them.
#[derive(Debug, Clone, Copy, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum StructureAction {
    /// New ones go before the given one.
    Insert,
    /// They go away with their cells.
    Delete,
}

/// The operation that inserts or deletes `count` whole rows or columns from `at` (from 0) of
/// `sheet`. [`plan_structure`] also checks the sheet; this needs no file.
pub fn structure_op(
    sheet: &str,
    axis: StructureAxis,
    action: StructureAction,
    at: u32,
    count: u32,
) -> Result<Op, SessionError> {
    let max = if axis == StructureAxis::Rows {
        MAX_ROWS
    } else {
        MAX_COLS
    };
    if count == 0 || at >= max || at.saturating_add(count) > max {
        return Err(SessionError::invalid(
            "outside_sheet",
            format!(
                "{count} {} from index {at} is outside the sheet",
                if axis == StructureAxis::Rows {
                    "rows"
                } else {
                    "columns"
                }
            ),
        ));
    }
    if action == StructureAction::Insert && count > MAX_INSERT {
        return Err(SessionError::invalid(
            "too_many_lines",
            format!("at most {MAX_INSERT} rows or columns per insert"),
        ));
    }
    let sheet = sheet.to_string();
    let col = || col_to_letters(at);
    Ok(match (axis, action) {
        (StructureAxis::Rows, StructureAction::Insert) => Op::InsertRows {
            sheet,
            before: at + 1,
            count,
        },
        (StructureAxis::Cols, StructureAction::Insert) => Op::InsertCols {
            sheet,
            before: col(),
            count,
        },
        (StructureAxis::Rows, StructureAction::Delete) => Op::DeleteRows {
            sheet,
            from: at + 1,
            count,
            allow_ref_errors: true,
        },
        (StructureAxis::Cols, StructureAction::Delete) => Op::DeleteCols {
            sheet,
            from: col(),
            count,
            allow_ref_errors: true,
        },
    })
}

fn check_sheet(wb: &ViewWorkbook, sheet: &str) -> Result<(), SessionError> {
    let index = wb.sheet_index(sheet);
    index
        .map(|_| ())
        .ok_or_else(|| SessionError::invalid("no_sheet", format!("no sheet named {sheet}")))
}

/// Inserts or deletes `count` whole rows or columns from `at` (from 0) of `sheet`.
pub fn plan_structure(
    wb: &ViewWorkbook,
    sheet: &str,
    axis: StructureAxis,
    action: StructureAction,
    at: u32,
    count: u32,
) -> Result<Vec<Op>, SessionError> {
    let op = structure_op(sheet, axis, action, at, count)?;
    check_sheet(wb, sheet)?;
    Ok(vec![op])
}

/// The operation of Excel's Insert Cells (`shift` right, down) or Delete Cells (left, up) on `r`.
/// [`plan_shift`] also checks the sheet; this needs no file.
pub fn shift_op(sheet: &str, r: CellArea, shift: CellShift) -> Result<Op, SessionError> {
    if r.first_row > r.last_row
        || r.first_col > r.last_col
        || r.last_row >= MAX_ROWS
        || r.last_col >= MAX_COLS
    {
        return Err(SessionError::invalid(
            "outside_sheet",
            "the range is outside the sheet",
        ));
    }
    let col = col_to_letters;
    let range = format!(
        "{}{}:{}{}",
        col(r.first_col),
        r.first_row + 1,
        col(r.last_col),
        r.last_row + 1
    );
    let sheet = sheet.to_string();
    Ok(match shift {
        CellShift::Right | CellShift::Down => Op::InsertCells {
            sheet,
            range,
            shift,
        },
        // References into deleted cells become #REF!, as in Excel and as whole-row deletes.
        CellShift::Left | CellShift::Up => Op::DeleteCells {
            sheet,
            range,
            shift,
            allow_ref_errors: true,
        },
    })
}

/// Inserts cells at `area` of `sheet` (`shift` right or down) or deletes those of it (left or up).
pub fn plan_shift(
    wb: &ViewWorkbook,
    sheet: &str,
    area: CellArea,
    shift: CellShift,
) -> Result<Vec<Op>, SessionError> {
    let op = shift_op(sheet, area, shift)?;
    check_sheet(wb, sheet)?;
    Ok(vec![op])
}

#[cfg(test)]
#[path = "plan_structure_tests.rs"]
mod tests;
