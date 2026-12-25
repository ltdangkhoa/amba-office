//! The fill handle as operations: a selection dragged by its corner fills the cells it extends
//! over the way Excel's AutoFill does (the series rules are the engine's,
//! [`amba_office::xlsx::fill_series`]). Each filled cell takes its source cell's format.

use std::sync::Arc;

use amba_office::numfmt::{InputClass, Locale};
use amba_office::xlsx::cell_name;
use amba_office::xlsx::fill_series::{self, FillOut, FillSource, FillValue};
use amba_office::xlsx::ops::{parse_ops, Op};
use amba_office::xlsx::view::{CellValue, ViewSheet, ViewWorkbook, NOT_COMPUTED};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::edit::refused;
use crate::sheet::unreadable;
use crate::{CellArea, SessionError};

/// Cells one [`plan_put`] writes at most: more than a fill writes.
pub const MAX_PUT_CELLS: usize = 60_000;

/// A cell exactly as stored: its value (`null`, number, text or bool) or formula (without
/// `=`), and its `cellXfs` index.
///
/// Start from [`RawCell::new`] and set the other fields where they are needed: more may come.
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct RawCell {
    /// The row, from 0.
    pub row: u32,
    /// The column, from 0.
    pub col: u32,
    /// `null`, a number, a text or a bool. Beside a plain formula it is the saved value: it stays,
    /// marked, where the formula has no certain value here. That of another formula is not written.
    #[serde(default)]
    pub value: Value,
    /// The formula, without `=`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub formula: Option<String>,
    /// The index of its format in the workbook.
    #[serde(default)]
    pub style: u32,
    /// `formula` is stored plain, and is written so again. Without it a formula that needs an array
    /// is stored as one, as when it is typed.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub plain: bool,
    /// `value` is an error such as `#N/A`, not a text that reads like one.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub error: bool,
}

impl RawCell {
    /// The cell (`row`, `col`) with `value`, in the default format.
    pub fn new(row: u32, col: u32, value: Value) -> Self {
        Self {
            row,
            col,
            value,
            formula: None,
            style: 0,
            plain: false,
            error: false,
        }
    }
}

/// The operations of a fill, and what undoes them.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct FillPlan {
    /// What to give [`Session::plan_and_apply`](crate::Session::plan_and_apply).
    pub ops: Vec<Op>,
    /// The written cells before the fill ([`plan_put`] writes them back).
    pub before: Vec<RawCell>,
    /// The written cells after the fill.
    pub after: Vec<RawCell>,
}

/// The cell as stored (an absent cell: empty, style 0).
fn raw_of(s: &ViewSheet, row: u32, col: u32) -> RawCell {
    let Some(c) = s.cell(row, col) else {
        return RawCell::new(row, col, Value::Null);
    };
    let value = match c.value {
        // `NOT_COMPUTED` is what a formula without a value shows, and never one to write.
        CellValue::Empty | CellValue::Error(NOT_COMPUTED) => Value::Null,
        CellValue::Number(n) => json!(n),
        CellValue::Text(t) | CellValue::Error(t) => json!(t),
        CellValue::Bool(b) => json!(b),
    };
    RawCell {
        error: matches!(c.value, CellValue::Error(e) if e != NOT_COMPUTED),
        plain: c.formula.is_some() && !s.holds_array(row, col),
        formula: c.formula.map(|f| f.into_owned()),
        style: c.style,
        ..RawCell::new(row, col, value)
    }
}

/// The `set_cells` cell that writes `c` back, format included.
fn spec_of(c: &RawCell) -> Value {
    let at = cell_name(c.row, c.col);
    let style = format!("#{}", c.style);
    let mut spec = json!({ "ref": at, "value": c.value, "error": c.error, "style_from": style });
    if let Some(f) = &c.formula {
        spec["formula"] = json!(f);
        spec["plain"] = json!(c.plain);
    }
    spec
}

fn value_json(v: &FillValue) -> Value {
    match v {
        FillValue::Empty => Value::Null,
        FillValue::Number(n) => json!(n),
        FillValue::Text(t) | FillValue::Error(t) => json!(t),
        FillValue::Bool(b) => json!(b),
    }
}

fn sheet_of(wb: &ViewWorkbook, sheet: &str) -> Result<Arc<ViewSheet>, SessionError> {
    let index = wb
        .sheet_index(sheet)
        .ok_or_else(|| SessionError::invalid("no_sheet", format!("no sheet named {sheet}")))?;
    wb.sheet_at(index).map_err(unreadable)
}

/// The operation that writes `cells` exactly.
fn put(sheet: &str, cells: &[RawCell]) -> Result<Vec<Op>, SessionError> {
    let cells: Vec<Value> = cells.iter().map(spec_of).collect();
    parse_ops(&json!([{ "op": "set_cells", "sheet": sheet, "cells": cells }])).map_err(refused)
}

/// The cells a fill writes, as they are and as they will be (each with its source's format).
#[allow(clippy::type_complexity)]
fn plan_cells(
    wb: &ViewWorkbook,
    sheet: &str,
    source: CellArea,
    target: CellArea,
    toggle: bool,
) -> Result<(Vec<RawCell>, Vec<RawCell>), SessionError> {
    let s = sheet_of(wb, sheet)?;
    let table = wb.style_table(Locale::EnUs).map_err(unreadable)?;
    let read = |row: u32, col: u32| -> FillSource {
        let raw = raw_of(&s, row, col);
        let value = match s.cell(row, col).map(|c| c.value) {
            Some(CellValue::Number(n)) => FillValue::Number(n),
            Some(CellValue::Text(t)) => FillValue::Text(t.to_string()),
            Some(CellValue::Bool(b)) => FillValue::Bool(b),
            Some(CellValue::Error(e)) => FillValue::Error(e.to_string()),
            _ => FillValue::Empty,
        };
        let date = table.num_format(raw.style).input_class() == InputClass::DateTime;
        FillSource {
            value,
            formula: raw.formula,
            date,
        }
    };
    let plan = fill_series::plan_fill(source.rect(), target.rect(), read, toggle, wb.date1904())
        .map_err(|e| SessionError::invalid("fill_range", e))?;
    let mut before = Vec::with_capacity(plan.len());
    let mut after = Vec::with_capacity(plan.len());
    for c in &plan {
        before.push(raw_of(&s, c.row, c.col));
        let style = s.cell(c.src_row, c.src_col).map_or(0, |x| x.style);
        after.push(match &c.out {
            FillOut::Formula(f) => RawCell {
                formula: Some(f.clone()),
                style,
                plain: !s.holds_array(c.src_row, c.src_col),
                ..RawCell::new(c.row, c.col, Value::Null)
            },
            FillOut::Value(v) => RawCell {
                style,
                error: matches!(v, FillValue::Error(_)),
                ..RawCell::new(c.row, c.col, value_json(v))
            },
        });
    }
    Ok((before, after))
}

/// Fills `target` from `source` on `sheet`. `target` holds `source` and extends it in one
/// direction. `toggle`: Excel's Ctrl (⌥) held during the drag (a single number counts up, a series
/// is copied).
pub fn plan_fill(
    wb: &ViewWorkbook,
    sheet: &str,
    source: CellArea,
    target: CellArea,
    toggle: bool,
) -> Result<FillPlan, SessionError> {
    let (before, after) = plan_cells(wb, sheet, source, target, toggle)?;
    Ok(FillPlan {
        ops: put(sheet, &after)?,
        before,
        after,
    })
}

/// Refuses an empty list, one of more than [`MAX_PUT_CELLS`] cells and a value that is not one of
/// a cell. [`plan_put`] does too; this needs no file.
pub fn check_put(cells: &[RawCell]) -> Result<(), SessionError> {
    if cells.is_empty() {
        return Err(SessionError::invalid("no_cells", "no cell to write"));
    }
    if cells.len() > MAX_PUT_CELLS {
        return Err(SessionError::invalid(
            "too_many_cells",
            format!("at most {MAX_PUT_CELLS} cells per write"),
        ));
    }
    if cells.iter().any(|c| {
        !(c.value.is_null() || c.value.is_number() || c.value.is_string() || c.value.is_boolean())
    }) {
        return Err(SessionError::invalid(
            "cell_value",
            "a cell value is null, a number, a text or a bool",
        ));
    }
    Ok(())
}

/// Writes `cells` exactly (value or formula, and format) on `sheet`: undo and redo of a fill for
/// an app that keeps the cells of its [`FillPlan`]. [`Session::undo`](crate::Session::undo) puts
/// the whole file back and needs no plan.
pub fn plan_put(
    wb: &ViewWorkbook,
    sheet: &str,
    cells: &[RawCell],
) -> Result<Vec<Op>, SessionError> {
    check_put(cells)?;
    sheet_of(wb, sheet)?;
    put(sheet, cells)
}

/// The drag tooltip of a fill: what its far end would show and, when Ctrl (⌥) would change
/// that, the mode the fill takes now.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct FillPreview {
    /// The text, `None` for an empty cell.
    pub text: Option<String>,
    /// The mode, `None` when Ctrl changes nothing.
    pub mode: Option<FillMode>,
}

/// Whether a fill goes on with the series of its source or repeats it.
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
#[non_exhaustive]
pub enum FillMode {
    /// The series goes on.
    Series,
    /// The source is repeated.
    Copy,
}

/// What the far end of a fill would show, as the editor writes it in `locale` (a date as a
/// date, a formula as `=…`), and its mode when toggling changes it.
pub fn preview_fill(
    wb: &ViewWorkbook,
    sheet: &str,
    source: CellArea,
    target: CellArea,
    toggle: bool,
    locale: Locale,
) -> Result<FillPreview, SessionError> {
    let vertical = source.first_col == target.first_col && source.last_col == target.last_col;
    let (line, far) = if vertical {
        (
            source.first_col,
            if target.last_row > source.last_row {
                target.last_row
            } else {
                target.first_row
            },
        )
    } else {
        (
            source.first_row,
            if target.last_col > source.last_col {
                target.last_col
            } else {
                target.first_col
            },
        )
    };
    let far_cell = |toggle: bool| -> Result<Option<RawCell>, SessionError> {
        let (_, after) = plan_cells(wb, sheet, source, target, toggle)?;
        Ok(after.into_iter().find(|c| {
            if vertical {
                c.col == line && c.row == far
            } else {
                c.row == line && c.col == far
            }
        }))
    };
    let Some(c) = far_cell(toggle)? else {
        return Ok(FillPreview {
            text: None,
            mode: None,
        });
    };
    let mode = match far_cell(!toggle)? {
        Some(other) if other != c && c.formula.is_none() => {
            // Copy repeats the source cell the far end maps to.
            let (first, len) = if vertical {
                (source.first_row, source.last_row - source.first_row + 1)
            } else {
                (source.first_col, source.last_col - source.first_col + 1)
            };
            let i = (far as i64 - first as i64).rem_euclid(len as i64) as u32;
            let (row, col) = if vertical {
                (first + i, line)
            } else {
                (line, first + i)
            };
            let s = sheet_of(wb, sheet)?;
            let src = raw_of(&s, row, col);
            Some(if src.formula.is_none() && src.value == c.value {
                FillMode::Copy
            } else {
                FillMode::Series
            })
        }
        _ => None,
    };
    if let Some(f) = &c.formula {
        return Ok(FillPreview {
            text: Some(format!("={f}")),
            mode,
        });
    }
    let table = wb.style_table(locale).map_err(unreadable)?;
    let text = match &c.value {
        Value::Null => None,
        Value::Number(n) => n.as_f64().map(|n| table.find_text(c.style, n)),
        Value::Bool(b) => Some(if *b { "TRUE" } else { "FALSE" }.into()),
        Value::String(t) => Some(t.clone()),
        _ => None,
    };
    Ok(FillPreview { text, mode })
}

#[cfg(test)]
#[path = "plan_fill_tests.rs"]
mod tests;
