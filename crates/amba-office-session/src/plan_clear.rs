//! Emptying cells as operations: their values and formulas go; formats, notes, links and rules
//! stay.

use amba_office::xlsx::ops::Op;
use amba_office::xlsx::view::{SpillRange, ViewWorkbook};

use crate::cell_area::{MAX_COLS, MAX_ROWS};
use crate::sheet::unreadable;
use crate::{CellArea, SessionError};

/// Areas one clear holds at most.
pub const MAX_CLEAR_AREAS: usize = 64;
/// Cells one clear covers at most, over all its areas.
pub const MAX_CLEAR_CELLS: u64 = 5_000_000;

/// Whether `areas` hold results of a dynamic array, but not its first cell, the one with the
/// formula.
fn holds_part_of_spill(spills: &[SpillRange], areas: &[CellArea]) -> bool {
    spills.iter().any(|s| {
        let whole = CellArea {
            first_row: s.first_row,
            first_col: s.first_col,
            last_row: s.last_row,
            last_col: s.last_col,
        };
        areas.iter().any(|a| a.meets(&whole))
            && !areas.iter().any(|a| a.contains(s.first_row, s.first_col))
    })
}

/// The operations that empty the cells of `areas` on `sheet`. [`plan_clear`] also checks the sheet
/// and its spilled ranges; this needs no file.
pub fn clear_ops(sheet: &str, areas: &[CellArea]) -> Result<Vec<Op>, SessionError> {
    if areas.is_empty() || areas.len() > MAX_CLEAR_AREAS {
        let code = if areas.is_empty() {
            "no_cells"
        } else {
            "too_many_cells"
        };
        return Err(SessionError::invalid(
            code,
            format!("select 1–{MAX_CLEAR_AREAS} areas to clear"),
        ));
    }
    let mut cells = 0u64;
    for a in areas {
        if a.first_row > a.last_row
            || a.first_col > a.last_col
            || a.last_row >= MAX_ROWS
            || a.last_col >= MAX_COLS
        {
            return Err(SessionError::invalid(
                "outside_sheet",
                "the selection is outside the sheet",
            ));
        }
        cells += u64::from(a.last_row - a.first_row + 1) * u64::from(a.last_col - a.first_col + 1);
    }
    if cells > MAX_CLEAR_CELLS {
        return Err(SessionError::invalid(
            "too_many_cells",
            format!(
                "the selection has {cells} cells; at most {MAX_CLEAR_CELLS} can be cleared at once"
            ),
        ));
    }
    let clear = |a: &CellArea| Op::ClearCells {
        sheet: sheet.to_string(),
        range: a.a1(),
    };
    Ok(areas.iter().map(clear).collect())
}

/// Empties the cells of `areas` on `sheet`. A part of a spilled range is refused (`spill_part`),
/// also when other cells are cleared with it; its first cell clears the whole range.
pub fn plan_clear(
    wb: &ViewWorkbook,
    sheet: &str,
    areas: &[CellArea],
) -> Result<Vec<Op>, SessionError> {
    let ops = clear_ops(sheet, areas)?;
    if wb.sheet_index(sheet).is_none() {
        return Err(SessionError::invalid(
            "no_sheet",
            format!("no sheet named {sheet}"),
        ));
    }
    let spills = wb.spill_ranges(sheet).map_err(unreadable)?;
    if holds_part_of_spill(&spills, areas) {
        return Err(SessionError::invalid(
            "spill_part",
            "you can't change part of a spilled range; select its first cell, the one with the \
             formula, to clear it",
        ));
    }
    Ok(ops)
}

#[cfg(test)]
#[path = "plan_clear_tests.rs"]
mod tests;
