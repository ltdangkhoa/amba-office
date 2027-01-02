//! Sorting a block of cells: which block a sort works on, and the operation that sorts it.
//!
//! [`sort_plan`] is what a page asks before it shows the sort: the block around the active cell,
//! whether its first row looks like headers, and what they show. [`sort_op`] is the write; what
//! the engine cannot sort (merged cells, part of an array formula) is refused when the operation
//! is applied.

use std::path::Path;
use std::sync::Arc;

use amba_office::color::Rgba;
use amba_office::numfmt::Locale;
use amba_office::verifier::refs::col_to_letters;
use amba_office::xlsx::filter_criteria::NO_COLOR;
use amba_office::xlsx::ops::{Op, SortThen};
use amba_office::xlsx::paint::paint_cell;
use amba_office::xlsx::sort::{
    current_region, looks_like_header, Rect, SortKey, SortValue, MAX_SORT_KEYS,
};
use amba_office::xlsx::style_table::StyleTable;
use amba_office::xlsx::view::filter_plan::filter_cell;
use amba_office::xlsx::view::{ViewSheet, ViewWorkbook};
use serde::Serialize;

use crate::plan_filter::Colors;
use crate::sheet::unreadable;
use crate::SessionError;

/// The block a sort works on.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct SortPlan {
    /// The block, its header row included.
    pub range: Rect,
    /// The first row looks like headers (text above numbers): the default of the flag.
    pub header: bool,
    /// What each column's first-row cell shows, left to right.
    pub headers: Vec<String>,
}

/// Whether the file at `path` is of a type that is sorted and filtered: `.xlsx` or `.xlsm`.
pub fn check_sortable(path: &Path) -> Result<(), SessionError> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if !matches!(ext.as_str(), "xlsx" | "xlsm") {
        return Err(SessionError::invalid(
            "file_type",
            format!("only .xlsx and .xlsm files can be sorted or filtered, not .{ext}"),
        ));
    }
    Ok(())
}

pub(crate) fn sheet_of(wb: &ViewWorkbook, sheet: &str) -> Result<Arc<ViewSheet>, SessionError> {
    wb.sheet(sheet).map_err(|e| {
        let code = match wb.sheet_index(sheet) {
            None => "no_sheet",
            Some(_) => "bad_sheet",
        };
        SessionError::invalid(code, e)
    })
}

fn value_at(sheet: &ViewSheet, row: u32, col: u32) -> SortValue {
    sheet
        .cell(row, col)
        .map_or(SortValue::Blank, |c| SortValue::from_view(&c.value))
}

/// What cell (row, col) shows, `""` for none.
fn shown(table: &StyleTable, sheet: &ViewSheet, row: u32, col: u32) -> String {
    sheet
        .cell(row, col)
        .and_then(|c| paint_cell(table, sheet, &c).formatted.map(|f| f.text))
        .unwrap_or_default()
}

/// The block for a selection: itself when it is more than one cell (clipped to the cells
/// that hold values), else the current region; `None` for a lone empty cell or no values.
pub(crate) fn block_of(sheet: &ViewSheet, sel: Rect, row: u32, col: u32) -> Option<Rect> {
    let vr = sheet.value_range()?;
    if sel.first_row != sel.last_row || sel.first_col != sel.last_col {
        let r = Rect {
            first_row: sel.first_row,
            last_row: sel.last_row.min(vr.last_row),
            first_col: sel.first_col,
            last_col: sel.last_col.min(vr.last_col),
        };
        return (r.first_row <= r.last_row && r.first_col <= r.last_col).then_some(r);
    }
    let filled = |r: u32, c: u32| {
        sheet
            .cell(r, c)
            .is_some_and(|x| !x.value.is_empty() || x.formula.is_some())
    };
    let r = current_region(filled, row, col, vr.last_row.max(row), vr.last_col.max(col));
    (r.first_row != r.last_row || r.first_col != r.last_col || filled(row, col)).then_some(r)
}

/// The block a sort of `sel` (active cell `row`, `col`) works on, with the texts in the way of
/// `locale`, or `None` when there is nothing to sort.
pub fn sort_plan(
    wb: &ViewWorkbook,
    sheet: &str,
    sel: Rect,
    row: u32,
    col: u32,
    locale: Locale,
) -> Result<Option<SortPlan>, SessionError> {
    let s = sheet_of(wb, sheet)?;
    // In an Excel table one cell sorts the table: its header and data rows, never the
    // totals row, with the header row kept.
    let one_cell = sel.first_row == sel.last_row && sel.first_col == sel.last_col;
    let table = if one_cell {
        wb.table_at(sheet, row, col).map_err(unreadable)?
    } else {
        None
    };
    // Inside the sheet's AutoFilter one cell sorts the filter range, its header row kept, as
    // Excel does: helper columns beside the filter stay in place. A multi-cell selection keeps
    // its own meaning (Excel sorts just the selection).
    let filter = match (&table, one_cell) {
        (None, true) => wb
            .auto_filter(sheet)
            .map_err(unreadable)?
            .map(|f| f.range)
            .filter(|r| r.contains(row, col) && r.first_row < r.last_row),
        _ => None,
    };
    let (range, header) = match (table, filter) {
        (Some(t), _) => (t.filter_range(), t.header_rows > 0),
        (None, Some(r)) => (r, true),
        (None, None) => {
            let Some(range) = block_of(&s, sel, row, col) else {
                return Ok(None);
            };
            let cols = range.first_col..=range.last_col;
            let first: Vec<SortValue> = cols
                .clone()
                .map(|c| value_at(&s, range.first_row, c))
                .collect();
            let second: Vec<SortValue> =
                cols.map(|c| value_at(&s, range.first_row + 1, c)).collect();
            let header = range.first_row < range.last_row && looks_like_header(&first, &second);
            (range, header)
        }
    };
    let cols = range.first_col..=range.last_col;
    let table = wb.style_table(locale).map_err(unreadable)?;
    let headers = cols
        .map(|c| shown(&table, &s, range.first_row, c))
        .collect();
    Ok(Some(SortPlan {
        range,
        header,
        headers,
    }))
}

/// Excel's current region around (`row`, `col`), as Select All takes it, read from the stored
/// cells: a page would have to load every tile of a large block for it. A cell with a value or a
/// formula is filled; a lone cell is its own region.
pub fn region_at(wb: &ViewWorkbook, sheet: &str, row: u32, col: u32) -> Result<Rect, SessionError> {
    let s = sheet_of(wb, sheet)?;
    let Some(vr) = s.value_range() else {
        return Ok(Rect::cell(row, col));
    };
    let filled = |r: u32, c: u32| {
        s.cell(r, c)
            .is_some_and(|x| !x.value.is_empty() || x.formula.is_some())
    };
    Ok(current_region(
        filled,
        row,
        col,
        vr.last_row.max(row),
        vr.last_col.max(col),
    ))
}

/// The colours a sort can go by.
#[derive(Debug, Clone, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct SortColors {
    /// The colours of the fills, as `FFEB9C`, and `none` for cells without one; empty when all are the same.
    pub fills: Vec<String>,
    /// The colours of the texts likewise; `none` is the automatic colour.
    pub inks: Vec<String>,
}

/// The colours the cells of column `col` (from 0 on the sheet) show in the rows a sort of `range`
/// moves. `header`: its first row stays and does not count.
pub fn sort_colors(
    wb: &ViewWorkbook,
    sheet: &str,
    range: Rect,
    header: bool,
    col: u32,
) -> Result<SortColors, SessionError> {
    let s = sheet_of(wb, sheet)?;
    let table = wb.style_table(Locale::default()).map_err(unreadable)?;
    let (mut fills, mut inks) = (Colors::default(), Colors::default());
    for row in rows_of(&s, range, header) {
        let cell = filter_cell(&table, &s, row, col);
        fills.add(cell.fill);
        if !cell.text.trim().is_empty() {
            inks.add(cell.ink);
        }
    }
    Ok(SortColors {
        fills: fills.listed(false),
        inks: inks.listed(false),
    })
}

/// The rows of `range` with something in them, without its header row.
fn rows_of(s: &ViewSheet, range: Rect, header: bool) -> std::ops::RangeInclusive<u32> {
    let last = s.value_range().map_or(0, |v| v.last_row);
    range.first_row + u32::from(header)..=range.last_row.min(last)
}

/// `keys` with the rows that show the colour of each key that goes by one.
fn with_rows(
    wb: &ViewWorkbook,
    sheet: &str,
    range: Rect,
    header: bool,
    keys: &[SortKey],
) -> Result<Vec<SortKey>, SessionError> {
    let mut keys = keys.to_vec();
    if keys.iter().all(|k| k.color.is_none()) {
        return Ok(keys);
    }
    let s = sheet_of(wb, sheet)?;
    let table = wb.style_table(Locale::default()).map_err(unreadable)?;
    for key in &mut keys {
        let Some(by) = &mut key.color else { continue };
        let wanted = if by.color == NO_COLOR {
            None
        } else {
            Some(Rgba::from_hex(&by.color).ok_or_else(|| {
                SessionError::invalid("sort_color", "the colour of a sort is not one")
            })?)
        };
        by.rows = rows_of(&s, range, header)
            .filter(|row| {
                let cell = filter_cell(&table, &s, *row, key.col);
                wanted == if by.cell { cell.fill } else { cell.ink }
            })
            .map(|row| row + 1)
            .collect();
    }
    Ok(keys)
}

/// The operation that sorts `range` of `sheet` by column `key_col` (from 0, on the sheet).
/// `header` keeps the first row where it is. The sheet is checked when the operation is applied.
pub fn sort_op(
    sheet: &str,
    range: Rect,
    key_col: u32,
    descending: bool,
    header: bool,
) -> Result<Op, SessionError> {
    let key = SortKey {
        col: key_col,
        descending,
        color: None,
    };
    op_of(sheet, range, &[key], header)
}

/// [`sort_op`] by several columns: rows equal in the first of `keys` go by the second, and so on. A
/// key with a colour goes by what the cells of `wb` show; its `rows` are found here.
pub fn sort_op_by(
    wb: &ViewWorkbook,
    sheet: &str,
    range: Rect,
    keys: &[SortKey],
    header: bool,
) -> Result<Op, SessionError> {
    op_of(
        sheet,
        range,
        &with_rows(wb, sheet, range, header, keys)?,
        header,
    )
}

fn op_of(sheet: &str, range: Rect, keys: &[SortKey], header: bool) -> Result<Op, SessionError> {
    let inside = |k: &SortKey| (range.first_col..=range.last_col).contains(&k.col);
    let (Some((first, then)), true) = (keys.split_first(), keys.len() <= MAX_SORT_KEYS) else {
        return Err(SessionError::invalid(
            "sort_column",
            format!("a sort goes by 1 to {MAX_SORT_KEYS} columns"),
        ));
    };
    if !keys.iter().all(inside) || range.first_row > range.last_row {
        return Err(SessionError::invalid(
            "sort_column",
            "the sort column is outside the range",
        ));
    }
    Ok(Op::SortRange {
        sheet: sheet.to_string(),
        range: range.to_a1(),
        key: col_to_letters(first.col),
        descending: first.descending,
        color: first.color.clone(),
        then: then
            .iter()
            .map(|k| SortThen {
                key: col_to_letters(k.col),
                descending: k.descending,
                color: k.color.clone(),
            })
            .collect(),
        header,
    })
}

#[cfg(test)]
#[path = "plan_sort_tests.rs"]
mod tests;
