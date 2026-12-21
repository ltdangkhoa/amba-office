//! Which rows a sheet's AutoFilter lets through, worked out on the parsed sheet: the cell a
//! criterion sees ([`filter_cell`]), the filter prepared over the sheet's data rows
//! ([`sheet_evaluator`]), and the engine op of a change of the sheet's own filter with the
//! rows to hide and show ([`plan_sheet_filter`]).
//!
//! Both write paths of a filter change take their op from here: the engine's
//! ([`crate::xlsx::ops::Op::SetAutoFilter`] through the whole-part edit) and the splice of a
//! large sheet ([`crate::xlsx::filter_patch`]). The criteria are those of
//! [`crate::xlsx::filter_criteria`].

use serde::Deserialize;

use super::{CellValue, ViewSheet};
use crate::xlsx::auto_filter::{AutoFilter, FilterColumn};
use crate::xlsx::filter_criteria::{
    CustomFilters, DynamicFilter, EvalContext, FilterCell, FilterEval, Top10,
};
use crate::xlsx::ops::Op;
use crate::xlsx::paint::paint_cell;
use crate::xlsx::sort::Rect;
use crate::xlsx::style_table::StyleTable;
use crate::xlsx::EResult;

/// A change of a sheet's own AutoFilter.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum SheetFilterChange {
    /// Turn the filter on over `range` (its first row is the header row).
    On {
        /// The filter range, header row first.
        range: Rect,
    },
    /// Turn it off: every hidden row of the filter is shown again.
    Off,
    /// Rows of column `col` pass when they show one of `values` (or are empty, `blank`).
    Set {
        /// The column, 0-based on the sheet.
        col: u32,
        /// The shown values that pass.
        values: Vec<String>,
        /// Empty cells pass.
        blank: bool,
    },
    /// Column `col` no longer filters.
    Clear {
        /// The column, 0-based on the sheet.
        col: u32,
    },
    /// Rows of column `col` pass a rule: one or two comparisons, top/bottom N, or a date
    /// bucket or the average; the first one given is written.
    Rule {
        /// The column, 0-based on the sheet.
        col: u32,
        /// One or two comparisons.
        #[serde(default)]
        custom: Option<CustomFilters>,
        /// Top or bottom N or percent.
        #[serde(default)]
        top10: Option<Top10>,
        /// A date bucket or the column average.
        #[serde(default)]
        dynamic: Option<DynamicFilter>,
    },
}

/// Cell (`row`, `col`) of `sheet` as a criterion sees it: its shown text and its number.
pub fn filter_cell(styles: &StyleTable, sheet: &ViewSheet, row: u32, col: u32) -> FilterCell {
    let Some(c) = sheet.cell(row, col) else {
        return FilterCell::default();
    };
    let number = match c.value {
        CellValue::Number(n) => Some(n),
        _ => None,
    };
    let text = paint_cell(styles, sheet, &c)
        .formatted
        .map(|f| f.text)
        .unwrap_or_default();
    FilterCell { text, number }
}

/// `f` prepared over the data rows of `sheet` (the numbers top-N and average criteria
/// need are read from them).
pub fn sheet_evaluator(f: &AutoFilter, sheet: &ViewSheet, ctx: EvalContext) -> FilterEval {
    let rows = (f.range.first_row + 1)..f.range.last_row.saturating_add(1);
    f.evaluator(ctx, |col| {
        sheet
            .cells_in(rows.clone(), col..col + 1)
            .filter_map(|c| match c.value {
                CellValue::Number(n) => Some(n),
                _ => None,
            })
            .collect()
    })
}

/// The 1-based data rows of `range` that `sheet` shows hidden.
pub fn hidden_rows(sheet: &ViewSheet, range: &Rect) -> Vec<u32> {
    ((range.first_row + 1)..=range.last_row)
        .filter(|r| sheet.row_hidden(*r))
        .map(|r| r + 1)
        .collect()
}

/// The rows to hide and to show (1-based) so that the data rows of `f` that pass it are
/// shown and the others hidden, and the evaluator it used.
pub fn rows_to_change(
    f: &AutoFilter,
    sheet: &ViewSheet,
    styles: &StyleTable,
    ctx: EvalContext,
) -> (Vec<u32>, Vec<u32>, FilterEval) {
    let eval = sheet_evaluator(f, sheet, ctx);
    let (mut hide, mut show) = (vec![], vec![]);
    for r in (f.range.first_row + 1)..=f.range.last_row {
        let pass = eval.passes(|c| filter_cell(styles, sheet, r, c));
        match (pass, sheet.row_hidden(r)) {
            (false, false) => hide.push(r + 1),
            (true, true) => show.push(r + 1),
            _ => {}
        }
    }
    (hide, show, eval)
}

/// The op of `change` on the own AutoFilter of `sheet` (named `name`), worked out from the
/// parsed sheet: the criteria to write (a top-N threshold or date bounds filled in) and the
/// rows to hide and show. Errors as the viewer reports them (no filter, a column outside it,
/// an empty rule, a filter already on).
pub fn plan_sheet_filter(
    name: &str,
    sheet: &ViewSheet,
    styles: &StyleTable,
    ctx: EvalContext,
    change: &SheetFilterChange,
) -> EResult<Op> {
    let op = |range: Option<Rect>,
              set: Vec<FilterColumn>,
              clear: Vec<u32>,
              hide: Vec<u32>,
              show: Vec<u32>| Op::SetAutoFilter {
        sheet: name.to_string(),
        table: None,
        range: range.map(|r| r.to_a1()),
        set,
        clear,
        hide,
        show,
    };
    let current = sheet.auto_filter();
    let col = match change {
        SheetFilterChange::On { range } => {
            if current.is_some() {
                return Err("the sheet already has a filter".into());
            }
            if range.first_row >= range.last_row {
                return Err("filter refused [empty]: select a cell in a block of data".into());
            }
            return Ok(op(Some(*range), vec![], vec![], vec![], vec![]));
        }
        SheetFilterChange::Off => {
            let f = current.ok_or("the sheet has no filter")?;
            return Ok(op(
                None,
                vec![],
                vec![],
                vec![],
                hidden_rows(sheet, &f.range),
            ));
        }
        SheetFilterChange::Set { col, .. }
        | SheetFilterChange::Clear { col }
        | SheetFilterChange::Rule { col, .. } => *col,
    };
    let f = current.ok_or("the sheet has no filter")?;
    if !(f.range.first_col..=f.range.last_col).contains(&col) {
        return Err("the column is outside the filter".into());
    }
    let new_col = match change {
        SheetFilterChange::Set { values, blank, .. } => Some(FilterColumn {
            col,
            values: values.clone(),
            blank: *blank,
            ..Default::default()
        }),
        SheetFilterChange::Rule {
            custom,
            top10,
            dynamic,
            ..
        } => {
            let c = FilterColumn {
                col,
                custom: custom.clone().filter(|c| (1..=2).contains(&c.conds.len())),
                top10: top10.clone().filter(|t| t.val > 0.0),
                dynamic: dynamic.clone(),
                ..Default::default()
            };
            if c.custom.is_none() && c.top10.is_none() && c.dynamic.is_none() {
                return Err("the filter rule is empty".into());
            }
            Some(c)
        }
        _ => None,
    };
    let mut next = f.clone();
    next.columns.retain(|c| c.col != col);
    next.columns.extend(new_col.iter().cloned());
    let (hide, show, eval) = rows_to_change(&next, sheet, styles, ctx);
    let set: Vec<FilterColumn> = new_col
        .and_then(|c| eval.written(c.col))
        .into_iter()
        .collect();
    let clear = if set.is_empty() { vec![col] } else { vec![] };
    Ok(op(Some(f.range), set, clear, hide, show))
}
