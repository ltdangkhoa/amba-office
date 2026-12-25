//! The actions of a format bar as operations: styles, borders, number formats, cell styles,
//! merging, clearing and the format painter; and the format of one cell for the bar to show.
//!
//! - Whole columns, whole rows and the whole sheet are stored as column and row styles, so they
//!   count by their columns, not by their cells.
//! - Merging keeps the value of the top left cell only, as in Excel. A merge that overlaps an
//!   existing one in part is refused; merged ranges inside the area become part of the new one.

use amba_office::numfmt::Locale;
use amba_office::xlsx::format::{
    border_ops, builtin_style, cell_format, number_code, preview_number_format, step_decimals,
    with_thousands, BorderPreset, CellFormat, NumberPreset, NumberPreview, BUILTIN_STYLES,
};
use amba_office::xlsx::ops::{Op, StyleSpec, MAX_OPS};
use amba_office::xlsx::view::{CellRange, ViewSheet, ViewWorkbook};
use serde::Deserialize;
use serde_json::Value;

use crate::cell_area::{MAX_COLS, MAX_ROWS};
use crate::sheet::unreadable;
use crate::{CellArea, SessionError};

/// Areas one format action holds at most.
pub const MAX_FORMAT_AREAS: usize = 64;
/// Cells one format action covers at most, over all its areas.
pub const MAX_FORMAT_CELLS: u64 = 200_000;

/// One action of the format bar, applied to every area.
#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
#[non_exhaustive]
pub enum FormatAction {
    /// A format change.
    Style {
        /// The engine's `style` object (snake_case keys: `bold`, `font_color`, …).
        style: Value,
    },
    /// A border button.
    Border {
        /// Which borders.
        preset: BorderPreset,
        /// Their colour, `RRGGBB`.
        #[serde(default)]
        color: Option<String>,
    },
    /// A number format preset.
    Number {
        /// Which one.
        preset: NumberPreset,
    },
    /// One decimal more or fewer, starting from the format of the first area's top left cell.
    Decimals {
        /// More when positive, else fewer.
        delta: i32,
    },
    /// The thousands separator on the format of the first area's top left cell.
    Thousands,
    /// A cell style: the workbook's, else Excel's built-in one.
    CellStyle {
        /// Its name.
        name: String,
    },
    /// Merge and centre.
    Merge,
    /// Split every merged range that touches the areas.
    Unmerge,
    /// Back to the default format.
    Clear,
    /// The format painter: the formats of `from`, repeated over each area.
    CopyFormat {
        /// Cells of the same sheet.
        from: CellArea,
    },
}

/// A format action, worked out.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct FormatPlan {
    /// The operations to apply.
    pub ops: Vec<Op>,
    /// How many values a merge drops: all but the top left one of each area.
    pub cleared: usize,
}

/// What `a` counts against [`MAX_FORMAT_CELLS`]. The engine has a limit of its own for whole rows,
/// and for merging and splitting, which work cell by cell also in whole columns.
fn cost(a: &CellArea) -> u64 {
    let whole_cols = a.first_row == 0 && a.last_row == MAX_ROWS - 1;
    let whole_rows = a.first_col == 0 && a.last_col == MAX_COLS - 1;
    let cols = u64::from(a.last_col - a.first_col + 1);
    match (whole_cols, whole_rows) {
        (_, true) => 1,
        (true, false) => cols,
        (false, false) => u64::from(a.last_row - a.first_row + 1) * cols,
    }
}

/// Whether `areas` can be formatted in one action. [`plan_format`] checks this too; this needs no
/// file.
pub fn check_format(areas: &[CellArea]) -> Result<(), SessionError> {
    if areas.is_empty() || areas.len() > MAX_FORMAT_AREAS {
        let code = if areas.is_empty() {
            "no_cells"
        } else {
            "too_many_cells"
        };
        return Err(SessionError::invalid(
            code,
            format!("select 1–{MAX_FORMAT_AREAS} areas to format"),
        ));
    }
    let mut total = 0u64;
    for a in areas {
        if a.first_row > a.last_row
            || a.first_col > a.last_col
            || a.last_row >= MAX_ROWS
            || a.last_col >= MAX_COLS
        {
            return Err(SessionError::invalid(
                "outside_sheet",
                format!("{} is outside the sheet", a.range().to_a1()),
            ));
        }
        total += cost(a);
    }
    if total > MAX_FORMAT_CELLS {
        return Err(SessionError::invalid(
            "too_many_cells",
            format!(
                "the selection has {total} cells; at most {MAX_FORMAT_CELLS} can be formatted at \
                 once"
            ),
        ));
    }
    Ok(())
}

fn no_sheet(sheet: &str) -> SessionError {
    SessionError::invalid("no_sheet", format!("no sheet named {sheet}"))
}

fn set_format(sheet: &str, area: CellRange, style: StyleSpec) -> Op {
    Op::SetFormat {
        sheet: sheet.into(),
        range: area.to_a1(),
        style: Some(style),
        style_from: None,
    }
}

fn number_format(code: String) -> StyleSpec {
    StyleSpec {
        num_format: Some(code),
        ..Default::default()
    }
}

/// The name of the cell style `name` as it is written in the workbook, or in Excel for a built-in
/// one: the engine adds that to the workbook on first use, as Excel does.
fn style_name(wb: &ViewWorkbook, name: &str) -> Result<String, SessionError> {
    let want = name.trim();
    let table = wb.style_table(Locale::EnUs).map_err(unreadable)?;
    if let Some(n) = table
        .named
        .iter()
        .find(|n| n.name.eq_ignore_ascii_case(want))
    {
        return Ok(n.name.clone());
    }
    BUILTIN_STYLES
        .iter()
        .find(|(n, _)| n.eq_ignore_ascii_case(want) && builtin_style(n).is_some())
        .map(|(n, _)| (*n).to_string())
        .ok_or_else(|| {
            SessionError::invalid("no_cell_style", format!("no cell style named {name}"))
        })
}

fn touches(m: &CellRange, a: &CellRange) -> bool {
    m.first_row <= a.last_row
        && m.last_row >= a.first_row
        && m.first_col <= a.last_col
        && m.last_col >= a.first_col
}

fn within(m: &CellRange, a: &CellRange) -> bool {
    m.first_row >= a.first_row
        && m.last_row <= a.last_row
        && m.first_col >= a.first_col
        && m.last_col <= a.last_col
}

fn merge(view: &ViewSheet, sheet: &str, areas: &[CellArea]) -> Result<FormatPlan, SessionError> {
    let mut ops = vec![];
    let mut cleared = 0;
    for a in areas.iter().map(CellArea::range) {
        if a.first_row == a.last_row && a.first_col == a.last_col {
            continue;
        }
        for m in view.merges().iter().filter(|m| touches(m, &a)) {
            if !within(m, &a) {
                return Err(SessionError::invalid(
                    "merged_part",
                    format!("{} overlaps the merged range {}", a.to_a1(), m.to_a1()),
                ));
            }
            ops.push(Op::UnmergeCells {
                sheet: sheet.into(),
                range: m.to_a1(),
            });
        }
        let others = view
            .cells_in(a.first_row..a.last_row + 1, a.first_col..a.last_col + 1)
            .filter(|c| {
                (c.row, c.col) != (a.first_row, a.first_col)
                    && (!c.value.is_empty() || c.formula.is_some())
            })
            .count();
        if others > 0 {
            cleared += others;
            if a.last_col > a.first_col {
                let first_row = CellRange {
                    last_row: a.first_row,
                    first_col: a.first_col + 1,
                    ..a
                };
                ops.push(Op::ClearCells {
                    sheet: sheet.into(),
                    range: first_row.to_a1(),
                });
            }
            if a.last_row > a.first_row {
                let below = CellRange {
                    first_row: a.first_row + 1,
                    ..a
                };
                ops.push(Op::ClearCells {
                    sheet: sheet.into(),
                    range: below.to_a1(),
                });
            }
        }
        ops.push(Op::MergeCells {
            sheet: sheet.into(),
            range: a.to_a1(),
        });
        let centre = StyleSpec {
            align: Some("center".into()),
            ..Default::default()
        };
        ops.push(set_format(sheet, a, centre));
    }
    if ops.is_empty() {
        return Err(SessionError::invalid(
            "nothing_to_merge",
            "select at least two cells to merge",
        ));
    }
    Ok(FormatPlan { ops, cleared })
}

fn unmerge(view: &ViewSheet, sheet: &str, areas: &[CellArea]) -> Result<Vec<Op>, SessionError> {
    let ops: Vec<Op> = view
        .merges()
        .iter()
        .filter(|m| areas.iter().any(|a| touches(m, &a.range())))
        .map(|m| Op::UnmergeCells {
            sheet: sheet.into(),
            range: m.to_a1(),
        })
        .collect();
    if ops.is_empty() {
        return Err(SessionError::invalid(
            "no_merged_cells",
            "the selection has no merged cells",
        ));
    }
    Ok(ops)
}

/// Applies `action` to `areas` of `sheet`.
///
/// A merge over a part of a dynamic array is not refused here: check
/// [`ViewWorkbook::spill_ranges`] first.
pub fn plan_format(
    wb: &ViewWorkbook,
    sheet: &str,
    areas: &[CellArea],
    action: &FormatAction,
) -> Result<FormatPlan, SessionError> {
    check_format(areas)?;
    let view = wb.sheet(sheet).map_err(|_| no_sheet(sheet))?;
    let each = |style: StyleSpec| -> Vec<Op> {
        let set = |a: &CellArea| set_format(sheet, a.range(), style.clone());
        areas.iter().map(set).collect()
    };
    let anchor_code = || {
        let (row, col) = (areas[0].first_row, areas[0].first_col);
        cell_format(wb, sheet, row, col, Locale::EnUs)
            .map(|f| f.num_format)
            .map_err(unreadable)
    };
    let mut cleared = 0;
    let ops = match action {
        FormatAction::Style { style } => {
            if !style.as_object().is_some_and(|o| !o.is_empty()) {
                return Err(SessionError::invalid("bad_style", "nothing to format"));
            }
            each(
                serde_json::from_value(style.clone())
                    .map_err(|e| SessionError::invalid("bad_style", format!("bad style: {e}")))?,
            )
        }
        FormatAction::Border { preset, color } => areas
            .iter()
            .flat_map(|a| border_ops(sheet, a.range(), *preset, color.as_deref()))
            .collect(),
        FormatAction::Number { preset } => each(number_format(number_code(*preset).into())),
        FormatAction::Decimals { delta } => {
            each(number_format(step_decimals(&anchor_code()?, *delta)))
        }
        FormatAction::Thousands => each(number_format(with_thousands(&anchor_code()?))),
        FormatAction::CellStyle { name } => each(StyleSpec {
            cell_style: Some(style_name(wb, name)?),
            ..Default::default()
        }),
        FormatAction::Clear => each(StyleSpec {
            replace: true,
            ..Default::default()
        }),
        FormatAction::CopyFormat { from } => {
            check_format(&[*from])?;
            let copy = |a: &CellArea| Op::CopyFormat {
                sheet: sheet.into(),
                from: from.range().to_a1(),
                to: a.range().to_a1(),
            };
            areas.iter().map(copy).collect()
        }
        FormatAction::Merge => {
            let plan = merge(&view, sheet, areas)?;
            cleared = plan.cleared;
            plan.ops
        }
        FormatAction::Unmerge => unmerge(&view, sheet, areas)?,
    };
    if ops.len() > MAX_OPS {
        return Err(SessionError::invalid(
            "too_many_cells",
            format!("too many areas for one format action (at most {MAX_OPS} steps)"),
        ));
    }
    Ok(FormatPlan { ops, cleared })
}

/// The format of the cell at `row` and `col` (from 0) of `sheet`, for the format bar to show.
pub fn read_format(
    wb: &ViewWorkbook,
    sheet: &str,
    row: u32,
    col: u32,
    locale: Locale,
) -> Result<CellFormat, SessionError> {
    wb.sheet_index(sheet).ok_or_else(|| no_sheet(sheet))?;
    cell_format(wb, sheet, row, col, locale).map_err(unreadable)
}

/// The text of the cell at `row` and `col` (from 0) of `sheet` under the number format `code`.
pub fn preview_code(
    wb: &ViewWorkbook,
    sheet: &str,
    row: u32,
    col: u32,
    code: &str,
    locale: Locale,
) -> Result<NumberPreview, SessionError> {
    wb.sheet_index(sheet).ok_or_else(|| no_sheet(sheet))?;
    preview_number_format(wb, sheet, row, col, code, locale).map_err(unreadable)
}

#[cfg(test)]
#[path = "plan_format_tests.rs"]
mod tests;
