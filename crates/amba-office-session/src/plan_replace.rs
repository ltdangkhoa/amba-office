//! Find and replace: the cells a search matches, and the operations that write the new text.
//!
//! [`replace_matches`] is what a page marks and walks through; [`plan_replace`] is the write.
//! Both visit the same cells. The new text of a cell is read as if a person had typed it: a
//! number that still parses stays a number. A formula is replaced in its own text; one that
//! would not parse is left alone and counted.

use std::path::Path;

use amba_office::numfmt::Locale;
use amba_office::preview::{FindOptions, Limits, ViewFinder};
use amba_office::xlsx::cell_name;
use amba_office::xlsx::cells::MAX_CELLS_PER_OP;
use amba_office::xlsx::kept_runs::KeptRuns;
use amba_office::xlsx::ops::{parse_ops, Op};
use amba_office::xlsx::replace::{matches_in, scan, Options, Outcome, Within};
use amba_office::xlsx::view::ViewWorkbook;
use serde::Serialize;
use serde_json::{json, Value};

use crate::cell_input::with_runs;
use crate::edit::refused;
use crate::sheet::unreadable;
use crate::{cell_spec, SessionError};

/// The most cells one replace writes: a safety bound, so that one call cannot build gigabytes
/// of operations. [`ReplacePlan::capped`] tells when it was reached.
pub const MAX_REPLACE_CELLS: usize = 1_000_000;
/// The most matches on the shown sheet that one search lists.
pub const MAX_LISTED: usize = 20_000;

/// The matches of a search.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ReplaceMatches {
    /// `[row, col, row, col, …]` of the shown sheet, row by row, from 0.
    pub cells: Vec<u32>,
    /// Matching cells in the whole scope: the shown sheet, or the workbook.
    pub total: usize,
    /// More cells matched than were listed.
    pub truncated: bool,
}

/// What to replace, and where.
#[derive(Debug, Clone, Copy)]
#[non_exhaustive]
pub struct ReplaceAsk<'a> {
    /// The shown sheet.
    pub sheet: &'a str,
    /// The text to find.
    pub find: &'a str,
    /// The text to put in its place.
    pub with: &'a str,
    /// Case, whole cells, where to look, and whether the other sheets count.
    pub options: &'a Options,
    /// Only this cell of the shown sheet (row and column, from 0), or every match.
    pub cell: Option<(u32, u32)>,
}

impl<'a> ReplaceAsk<'a> {
    /// Every match of `find`, with `with` in its place.
    pub fn new(sheet: &'a str, find: &'a str, with: &'a str, options: &'a Options) -> Self {
        Self {
            sheet,
            find,
            with,
            options,
            cell: None,
        }
    }

    /// Only this cell of the shown sheet (row and column, from 0); `None` for every match.
    pub fn with_cell(mut self, cell: Option<(u32, u32)>) -> Self {
        self.cell = cell;
        self
    }
}

/// The operations of a replace and what they do.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct ReplacePlan {
    /// The operations, for one write. Empty when no cell changes: write nothing then.
    pub ops: Vec<Op>,
    /// Cells written.
    pub replaced: usize,
    /// Formula cells left alone because their new text would not parse.
    pub skipped: usize,
    /// More cells match than are replaced.
    pub capped: bool,
}

/// Whether the file at `path` is of a type that is replaced in: `.xlsx` or `.xlsm`.
pub fn check_replaceable(path: &Path) -> Result<(), SessionError> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if !matches!(ext.as_str(), "xlsx" | "xlsm") {
        return Err(SessionError::invalid(
            "file_type",
            format!("only .xlsx and .xlsm files can be searched and replaced here, not .{ext}"),
        ));
    }
    Ok(())
}

fn index_of(wb: &ViewWorkbook, sheet: &str) -> Result<usize, SessionError> {
    wb.sheet_index(sheet)
        .ok_or_else(|| SessionError::invalid("no_sheet", format!("no sheet named {sheet}")))
}

/// The cells of `sheet` that `find` matches, and the count over the scope: exactly the cells a
/// replace with the same options visits, formulas it would leave alone included. The workbook
/// scope counts every sheet, hidden ones too.
pub fn replace_matches(
    wb: &ViewWorkbook,
    sheet: &str,
    find: &str,
    o: &Options,
    locale: Locale,
) -> Result<ReplaceMatches, SessionError> {
    if let Some(m) = fast_matches(wb, sheet, find, o, locale)? {
        return Ok(m);
    }
    // The engine's find refuses the workbook: the full scan answers.
    let table = wb.style_table(locale).map_err(unreadable)?;
    let s = scan(wb, &table, sheet, find, "", o, None, MAX_LISTED).map_err(unreadable)?;
    let shown = s.hits.iter().filter(|h| h.sheet == sheet);
    Ok(ReplaceMatches {
        cells: shown.flat_map(|h| [h.row, h.col]).collect(),
        total: s.hits.len(),
        truncated: s.capped,
    })
}

/// [`replace_matches`] by the engine's fast find. `None`: it cannot search this workbook.
#[doc(hidden)]
pub fn fast_matches(
    wb: &ViewWorkbook,
    sheet: &str,
    find: &str,
    o: &Options,
    locale: Locale,
) -> Result<Option<ReplaceMatches>, SessionError> {
    let index = index_of(wb, sheet)?;
    let table = wb.style_table(locale).map_err(unreadable)?;
    let opts = FindOptions::default()
        .with_case_sensitive(o.match_case)
        .with_whole_cell(o.entire_cell)
        .with_look_in(o.look_in)
        .with_for_replace(true);
    let mut finder = ViewFinder::new();
    let limits = Limits::default();
    let (shown, total): (Vec<(u32, u32)>, usize) = match o.within {
        Within::Workbook => {
            let tabs: Vec<usize> = (0..wb.sheets().len()).collect();
            let from = (0, 0, 0);
            let Ok(all) =
                finder.workbook_find_page(wb, &table, &tabs, find, opts, from, usize::MAX, &limits)
            else {
                return Ok(None);
            };
            let total = all.cells.len();
            let here = all.cells.into_iter().filter(|&(tab, _, _)| tab == index);
            (here.map(|(_, r, c)| (r, c)).collect(), total)
        }
        Within::Sheet => {
            let Ok(s) = wb.sheet_at(index) else {
                return Ok(None);
            };
            let Ok(page) =
                finder.sheet_find_page(&s, &table, find, opts, (0, 0), usize::MAX, &limits)
            else {
                return Ok(None);
            };
            let total = page.cells.len();
            (page.cells, total)
        }
    };
    Ok(Some(ReplaceMatches {
        truncated: shown.len() > MAX_LISTED,
        cells: shown
            .into_iter()
            .take(MAX_LISTED)
            .flat_map(|(r, c)| [r, c])
            .collect(),
        total,
    }))
}

/// The operations that replace in one cell or in every match, at most [`MAX_REPLACE_CELLS`]
/// cells. Plan on the version of the file that is written:
/// [`Session::plan_and_apply`](crate::Session::plan_and_apply) does both under one lock.
pub fn plan_replace(
    wb: &ViewWorkbook,
    ask: &ReplaceAsk<'_>,
    locale: Locale,
) -> Result<ReplacePlan, SessionError> {
    plan_replace_within(wb, ask, locale, MAX_REPLACE_CELLS, MAX_CELLS_PER_OP)
}

/// [`plan_replace`] of at most `cap` cells, with at most `per_op` cells in one operation.
#[doc(hidden)]
pub fn plan_replace_within(
    wb: &ViewWorkbook,
    ask: &ReplaceAsk<'_>,
    locale: Locale,
    cap: usize,
    per_op: usize,
) -> Result<ReplacePlan, SessionError> {
    if ask.find.is_empty() {
        return Err(SessionError::invalid("empty_query", "nothing to find"));
    }
    index_of(wb, ask.sheet)?;
    let table = wb.style_table(locale).map_err(unreadable)?;
    let limit = if ask.cell.is_some() { 1 } else { cap };
    let (sheet, o) = (ask.sheet, ask.options);
    let s = scan(wb, &table, sheet, ask.find, ask.with, o, ask.cell, limit).map_err(unreadable)?;
    let mut plan = ReplacePlan {
        ops: Vec::new(),
        replaced: s.replaced(),
        skipped: s.skipped(),
        capped: s.capped,
    };
    if plan.replaced == 0 {
        return Ok(plan);
    }
    // One operation for each sheet and number format that a `General` cell takes for its text.
    let opts = table.format_options();
    let mut groups: Vec<CellGroup> = Vec::new();
    for h in &s.hits {
        let Outcome::Replace(input) = &h.outcome else {
            continue;
        };
        let s = wb.sheet(&h.sheet).map_err(unreadable)?;
        let xf = s.cell(h.row, h.col).map_or(0, |c| c.style);
        let class = table.num_format(xf).input_class();
        let (spec, format) = cell_spec(&cell_name(h.row, h.col), input, &opts, class);
        let spec = with_runs(spec, s.rich_text(h.row, h.col), |string, old, _| {
            let found = matches_in(old, ask.find, o).into_iter();
            let edits = found.map(|(a, b)| (a, b, ask.with.to_string())).collect();
            Some(KeptRuns { string, edits })
        });
        match groups
            .iter_mut()
            .find(|(s, f, _)| *s == h.sheet && *f == format)
        {
            Some((_, _, cells)) => cells.push(spec),
            None => groups.push((h.sheet.clone(), format, vec![spec])),
        }
    }
    let ops = set_cells_ops(groups, per_op.min(MAX_CELLS_PER_OP));
    plan.ops = parse_ops(&Value::Array(ops)).map_err(refused)?;
    Ok(plan)
}

/// Cells of one sheet that take one number format.
type CellGroup = (String, Option<String>, Vec<Value>);

/// `set_cells` operations for `groups`, each of at most `per_op` cells.
#[doc(hidden)]
pub fn set_cells_ops(groups: Vec<CellGroup>, per_op: usize) -> Vec<Value> {
    let mut ops = Vec::new();
    for (sheet, format, cells) in groups {
        for chunk in cells.chunks(per_op.max(1)) {
            let mut op = json!({ "op": "set_cells", "sheet": sheet, "cells": chunk });
            if let Some(f) = &format {
                op["style"] = json!({ "num_format": f });
            }
            ops.push(op);
        }
    }
    ops
}

#[cfg(test)]
#[path = "plan_replace_tests.rs"]
mod tests;
