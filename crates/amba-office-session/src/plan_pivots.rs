//! Pivot tables as operations: a new one, a change of its fields, and a refresh.
//!
//! What the engine refuses is refused when the operation is applied. The error then holds
//! `pivot_<write>_refused[…]: …`, and [`PivotRefusal::read`] gets the code and the values for a
//! message of one's own back from it.

use std::path::Path;

use amba_office::xlsx::ops::Op;
use amba_office::xlsx::pivot::{
    AxisSpec, PivotEdit, PivotOp, PivotRefusal, PivotSpec, PivotWrite, ValueSpec,
};
use serde::Deserialize;

use crate::SessionError;

/// A value of a new pivot: a source header and its function.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PivotValueInput {
    /// The header of the source column.
    pub field: String,
    /// `sum` (default), `count`, `average`, `min` or `max`.
    #[serde(default)]
    pub agg: Option<String>,
}

/// A new pivot. Row and column names may carry a date grouping (`Date:months`).
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PivotCreateInput {
    /// `Sheet!A1:D20`, header row first.
    pub source: String,
    /// Row fields, outermost first.
    pub rows: Vec<String>,
    /// Column fields.
    #[serde(default)]
    pub cols: Vec<String>,
    /// Value fields.
    pub values: Vec<PivotValueInput>,
    /// Filter fields.
    #[serde(default)]
    pub filters: Vec<String>,
    /// Top-left cell `Sheet!H2`; `None` for a new sheet.
    #[serde(default)]
    pub at: Option<String>,
}

/// A value of a changed pivot: a column, its function and a number format.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PanelValueInput {
    /// The header of the source column.
    pub field: String,
    /// `sum` (default), `count`, `average`, `min` or `max`.
    #[serde(default)]
    pub agg: Option<String>,
    /// The number format; the saved one stays without it.
    #[serde(default)]
    pub format: Option<String>,
}

/// Everything a field panel shows of a pivot, as it is to be. A row or column is a name
/// (`Date:quarters` carries a grouping) or `{field, group: null}` to remove a grouping.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PivotEditInput {
    /// The sheet of the pivot.
    pub sheet: String,
    /// The pivot's name.
    pub name: String,
    /// Row fields, outermost first.
    pub rows: Vec<AxisSpec>,
    /// Column fields.
    #[serde(default)]
    pub cols: Vec<AxisSpec>,
    /// Value fields.
    pub values: Vec<PanelValueInput>,
    /// Filter fields.
    #[serde(default)]
    pub filters: Vec<String>,
    /// `compact`, `outline` or `tabular`.
    #[serde(default)]
    pub layout: Option<String>,
    /// Grand totals on rows and columns.
    #[serde(default)]
    pub totals: Option<bool>,
}

/// Whether the pivots of a file like `path` are read and written.
pub fn pivots_supported(path: &Path) -> bool {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
    matches!(ext.to_ascii_lowercase().as_str(), "xlsx" | "xlsm")
}

/// Refuses `write` for a file like `path` when its pivots are not written.
pub fn check_format(path: &Path, write: PivotWrite) -> Result<(), SessionError> {
    if pivots_supported(path) {
        return Ok(());
    }
    let r = PivotRefusal::Format;
    Err(SessionError::invalid(r.code(), r.message(write)))
}

/// The operation that makes the pivot `input` in the workbook `path`. The file is not read.
pub fn create_pivot_op(path: &Path, input: &PivotCreateInput) -> Result<Op, SessionError> {
    check_format(path, PivotWrite::Create)?;
    let axis = |names: &[String]| names.iter().cloned().map(AxisSpec::Name).collect();
    let value = |v: &PivotValueInput| ValueSpec::Full {
        field: v.field.clone(),
        agg: v.agg.clone(),
        format: None,
    };
    Ok(Op::CreatePivot(PivotOp::Create(PivotSpec {
        source: input.source.clone(),
        rows: axis(&input.rows),
        cols: axis(&input.cols),
        values: input.values.iter().map(value).collect(),
        filters: input.filters.clone(),
        at: input.at.clone().filter(|a| !a.trim().is_empty()),
        layout: None,
        totals: None,
    })))
}

/// The operation that makes a pivot of the workbook `path` what `input` says. The file is not
/// read.
pub fn edit_pivot_op(path: &Path, input: &PivotEditInput) -> Result<Op, SessionError> {
    check_format(path, PivotWrite::Edit)?;
    let value = |v: &PanelValueInput| ValueSpec::Full {
        field: v.field.clone(),
        agg: v.agg.clone(),
        format: v.format.clone().filter(|f| !f.trim().is_empty()),
    };
    Ok(Op::CreatePivot(PivotOp::Edit(PivotEdit {
        sheet: Some(input.sheet.clone()),
        name: Some(input.name.clone()),
        rows: Some(input.rows.clone()),
        cols: Some(input.cols.clone()),
        values: Some(input.values.iter().map(value).collect()),
        filters: Some(input.filters.clone()),
        layout: input.layout.clone(),
        totals: input.totals,
    })))
}

/// The operation that computes pivots of the workbook `path` again: the one named `name`, else
/// all of `sheet`, else (an empty `sheet`) all of the workbook. The file is not read.
pub fn refresh_pivot_op(path: &Path, sheet: &str, name: Option<&str>) -> Result<Op, SessionError> {
    check_format(path, PivotWrite::Refresh)?;
    Ok(Op::RefreshPivot {
        sheet: (!sheet.is_empty()).then(|| sheet.to_string()),
        name: name.map(str::to_string),
    })
}

/// The sheet and the name of the new pivot, from what the engine says it applied.
pub fn created_pivot(applied: &[String]) -> Option<(String, String)> {
    applied.iter().find_map(|a| {
        let (sheet, rest) = a.split_once(": created pivot ")?;
        let name = rest.split_once(" at ").map_or(rest, |(n, _)| n);
        Some((sheet.to_string(), name.to_string()))
    })
}

#[cfg(test)]
#[path = "plan_pivots_tests.rs"]
mod tests;
