//! What a status bar shows of a selection: sum, average, count, numeric count, smallest and
//! largest.
//!
//! A page only holds the cells on screen, so exact figures of a large selection are worked out
//! here, from the cells that exist. As in Excel, hidden rows and columns are left out, a cell in
//! two areas counts twice, and the numbers have the format of the first one. Dates count as their
//! serial numbers. When all numbers share one date format, the average, the smallest and the
//! largest are shown as dates and the sum as a plain number.

use std::collections::HashMap;

use amba_office::numfmt::{Locale, NumFormat, Value};
use amba_office::xlsx::style_table::StyleTable;
use amba_office::xlsx::view::{CellValue, ViewSheet, ViewWorkbook};
use serde::Serialize;

use crate::sheet::unreadable;
use crate::{CellArea, SessionError};

/// Areas one selection holds at most.
pub const MAX_STAT_AREAS: usize = 64;
/// Cells looked at. After that the figures cover the cells before it and say so
/// ([`partial`](SelectionStats::partial)).
pub const MAX_STAT_CELLS: u64 = 5_000_000;

/// The figures of a selection.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct SelectionStats {
    /// Cells that are not empty: numbers, text, booleans and errors.
    pub count: u64,
    /// Cells with a number or a date.
    pub numeric_count: u64,
    /// The sum of the numbers.
    pub sum: f64,
    /// Their average; `None` when there are none.
    pub average: Option<f64>,
    /// The smallest one.
    pub min: Option<f64>,
    /// The largest one.
    pub max: Option<f64>,
    /// The figures as the sheet would show them.
    pub texts: StatTexts,
    /// All numbers share one date format.
    pub date: bool,
    /// The selection has more than [`MAX_STAT_CELLS`] cells.
    pub partial: bool,
}

/// The figures as the sheet would show them; empty when the selection has no number.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct StatTexts {
    /// The sum.
    pub sum: String,
    /// The average.
    pub average: String,
    /// The smallest number.
    pub min: String,
    /// The largest number.
    pub max: String,
}

fn stats_of(sheet: &ViewSheet, table: &StyleTable, areas: &[CellArea]) -> SelectionStats {
    let mut st = SelectionStats::default();
    let mut first_xf: Option<u32> = None;
    // Whether a style index has the first numeric cell's format code.
    let mut same: HashMap<u32, bool> = HashMap::new();
    let mut shared = true;
    let mut visited = 0u64;
    'areas: for a in areas {
        for c in sheet.cells_in(
            a.first_row..a.last_row.saturating_add(1),
            a.first_col..a.last_col.saturating_add(1),
        ) {
            visited += 1;
            if visited > MAX_STAT_CELLS {
                st.partial = true;
                break 'areas;
            }
            if sheet.row_hidden(c.row) || sheet.col_hidden(c.col) {
                continue;
            }
            match c.value {
                CellValue::Empty => continue,
                CellValue::Number(n) if n.is_finite() => {
                    st.numeric_count += 1;
                    st.sum += n;
                    st.min = Some(st.min.map_or(n, |m| m.min(n)));
                    st.max = Some(st.max.map_or(n, |m| m.max(n)));
                    let first = *first_xf.get_or_insert(c.style);
                    if shared && c.style != first {
                        let code = &table.style(first).num_fmt.code;
                        shared = *same
                            .entry(c.style)
                            .or_insert_with(|| table.style(c.style).num_fmt.code == *code);
                    }
                }
                _ => {}
            }
            st.count += 1;
        }
    }
    let Some(first) = first_xf else { return st };
    st.average = Some(st.sum / st.numeric_count as f64);
    let opts = table.format_options();
    let general = NumFormat::parse("General");
    let own = table.num_format(first);
    st.date = shared && own.is_date_time();
    // A date format on only some of the numbers would show sums as nonsense dates.
    let fmt: &NumFormat = if own.is_date_time() && !st.date {
        &general
    } else {
        &own
    };
    let text = |f: &NumFormat, n: f64| f.format(Value::Number(n), &opts).text;
    st.texts = StatTexts {
        sum: text(if st.date { &general } else { fmt }, st.sum),
        average: text(fmt, st.average.unwrap_or_default()),
        min: text(fmt, st.min.unwrap_or_default()),
        max: text(fmt, st.max.unwrap_or_default()),
    };
    st
}

/// Whether `areas` are a selection. [`selection_stats`] checks this too; this needs no file.
pub fn check_stats(areas: &[CellArea]) -> Result<(), SessionError> {
    if areas.is_empty() || areas.len() > MAX_STAT_AREAS {
        let code = if areas.is_empty() {
            "no_cells"
        } else {
            "too_many_cells"
        };
        return Err(SessionError::invalid(
            code,
            format!("select 1–{MAX_STAT_AREAS} areas"),
        ));
    }
    if areas
        .iter()
        .any(|a| a.first_row > a.last_row || a.first_col > a.last_col)
    {
        return Err(SessionError::invalid(
            "outside_sheet",
            "an area's first cell is after its last",
        ));
    }
    Ok(())
}

/// The figures of the cells of `areas` on `sheet`, with the texts in the way of `locale`.
pub fn selection_stats(
    wb: &ViewWorkbook,
    sheet: &str,
    areas: &[CellArea],
    locale: Locale,
) -> Result<SelectionStats, SessionError> {
    check_stats(areas)?;
    let index = wb
        .sheet_index(sheet)
        .ok_or_else(|| SessionError::invalid("no_sheet", format!("no sheet named {sheet}")))?;
    let s = wb.sheet_at(index).map_err(unreadable)?;
    let table = wb.style_table(locale).map_err(unreadable)?;
    Ok(stats_of(&s, &table, areas))
}

#[cfg(test)]
#[path = "stats_tests.rs"]
mod tests;
