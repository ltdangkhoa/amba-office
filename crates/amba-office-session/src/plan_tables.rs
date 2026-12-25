//! Excel tables as operations: a row added with Tab, growing by a value typed beside it, the
//! table menu (rows and columns), the calculated column, and Table Design (style options, a new
//! table, back to a plain range, another size).
//!
//! The functions ending in `_op` need no file; [`plan_table`] also checks the sheet. What the
//! engine refuses (an unknown table, two tables that would overlap, merged cells or a pivot table
//! in the way, older formats) is refused when the operation is applied.

use amba_office::verifier::refs::col_to_letters;
use amba_office::xlsx::ops::Op;
use amba_office::xlsx::view::ViewWorkbook;
use serde::Deserialize;
use serde_json::{json, Map, Value};

use crate::cell_area::{MAX_COLS, MAX_ROWS};
use crate::plan_structure::MAX_INSERT;
use crate::{CellArea, SessionError, Stage};

/// The Table Style Options a write changes; an option left out keeps its state.
#[derive(Debug, Clone, Copy, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct TableOptions {
    /// The header row is shown.
    #[serde(default)]
    pub header_row: Option<bool>,
    /// The totals row is shown.
    #[serde(default)]
    pub totals_row: Option<bool>,
    /// Every other row is shaded.
    #[serde(default)]
    pub banded_rows: Option<bool>,
    /// Every other column is shaded.
    #[serde(default)]
    pub banded_columns: Option<bool>,
    /// The first column stands out.
    #[serde(default)]
    pub first_column: Option<bool>,
    /// The last column stands out.
    #[serde(default)]
    pub last_column: Option<bool>,
}

/// One Table Design edit.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub enum TableDesignEdit {
    /// Table Style Options on the named table.
    Options(TableOptions),
    /// A new table over `range`.
    Create {
        /// The cells of the table.
        range: CellArea,
        /// The first row holds the headers.
        has_headers: bool,
    },
    /// The named table becomes a plain range; its cells stay.
    ConvertToRange,
    /// The named table becomes `range`.
    Resize {
        /// The cells of the table, with the same header row.
        range: CellArea,
    },
}

/// One edit of the table menu or the calculated column. Rows and columns count from 0.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub enum TableMenuEdit {
    /// A formula typed at (`row`, `col`) fills its table column.
    FillColumn {
        /// The row of the formula.
        row: u32,
        /// The column of the formula.
        col: u32,
        /// Values already in the column may go.
        overwrite: bool,
    },
    /// Rows above or below the row of (`row`, `col`).
    InsertRows {
        /// The row of a cell of the table.
        row: u32,
        /// Its column.
        col: u32,
        /// How many rows.
        count: u32,
        /// Below the row, not above it.
        below: bool,
    },
    /// The data rows of `range` go.
    DeleteRows {
        /// Cells of the rows.
        range: CellArea,
    },
    /// Columns to the left or right of the column of (`row`, `col`).
    InsertColumns {
        /// The row of a cell of the table.
        row: u32,
        /// Its column.
        col: u32,
        /// How many columns.
        count: u32,
        /// To the right of the column, not to the left.
        right: bool,
    },
    /// The table columns of `range` go.
    DeleteColumns {
        /// Cells of the columns.
        range: CellArea,
        /// Formulas that name the columns may become `#REF!`.
        allow_ref_errors: bool,
    },
    /// A block pasted at `range`, just below or right of the table, grows it.
    ExpandRange {
        /// The pasted cells.
        range: CellArea,
    },
}

/// The operation of a table edit, built from its JSON as the engine reads it.
fn table_op(json: Value) -> Result<Op, SessionError> {
    serde_json::from_value::<Op>(json).map_err(|e| SessionError::failed(Stage::Read, e.to_string()))
}

fn named(table: &str) -> Result<&str, SessionError> {
    if table.trim().is_empty() {
        return Err(SessionError::invalid("no_table", "no table named"));
    }
    Ok(table)
}

/// The A1 name of (`row`, `col`), refused outside the sheet.
fn a1(row: u32, col: u32) -> Result<String, SessionError> {
    if row >= MAX_ROWS || col >= MAX_COLS {
        return Err(SessionError::invalid(
            "outside_sheet",
            "the cell is outside the sheet",
        ));
    }
    Ok(format!("{}{}", col_to_letters(col), row + 1))
}

/// The A1 range of `r`, refused when empty or outside the sheet.
fn a1_range(r: CellArea) -> Result<String, SessionError> {
    if r.first_row > r.last_row || r.first_col > r.last_col {
        return Err(SessionError::invalid("no_cells", "the range is empty"));
    }
    Ok(format!(
        "{}:{}",
        a1(r.first_row, r.first_col)?,
        a1(r.last_row, r.last_col)?
    ))
}

/// Tab on a table's last cell: one data row added at the end of `table`. The empty row below
/// joins it, else the cells below move down in its columns.
pub fn add_table_row_op(table: &str) -> Result<Op, SessionError> {
    table_op(json!({ "op": "add_table_row", "table": named(table)? }))
}

/// A value typed at (`row`, `col`), from 0, just below or right of `table`: the table grows by it.
pub fn expand_table_op(table: &str, row: u32, col: u32) -> Result<Op, SessionError> {
    table_op(json!({ "op": "expand_table", "table": named(table)?, "cell": a1(row, col)? }))
}

/// The operation of `edit` on `table`.
pub fn table_menu_op(table: &str, edit: &TableMenuEdit) -> Result<Op, SessionError> {
    let table = named(table)?;
    let count = |n: u32| {
        if n == 0 || n > MAX_INSERT {
            Err(SessionError::invalid(
                "too_many_lines",
                format!("1 to {MAX_INSERT} rows or columns per insert"),
            ))
        } else {
            Ok(n)
        }
    };
    table_op(match *edit {
        TableMenuEdit::FillColumn {
            row,
            col,
            overwrite,
        } => {
            json!({ "op": "fill_table_column", "table": table, "cell": a1(row, col)?, "overwrite": overwrite })
        }
        TableMenuEdit::InsertRows {
            row,
            col,
            count: n,
            below,
        } => {
            json!({ "op": "insert_table_rows", "table": table, "at": a1(row, col)?, "count": count(n)?, "below": below })
        }
        TableMenuEdit::DeleteRows { range } => {
            json!({ "op": "delete_table_rows", "table": table, "range": a1_range(range)? })
        }
        TableMenuEdit::InsertColumns {
            row,
            col,
            count: n,
            right,
        } => {
            json!({ "op": "insert_table_columns", "table": table, "at": a1(row, col)?, "count": count(n)?, "right": right })
        }
        TableMenuEdit::DeleteColumns {
            range,
            allow_ref_errors,
        } => {
            json!({ "op": "delete_table_columns", "table": table, "range": a1_range(range)?, "allow_ref_errors": allow_ref_errors })
        }
        TableMenuEdit::ExpandRange { range } => {
            json!({ "op": "expand_table", "table": table, "cell": a1_range(range)? })
        }
    })
}

/// The operation of `edit` on `sheet` and `table`; a new table does not use `table`.
pub fn table_design_op(
    sheet: &str,
    table: &str,
    edit: &TableDesignEdit,
) -> Result<Op, SessionError> {
    table_op(match edit {
        TableDesignEdit::Options(o) => {
            let mut m = Map::new();
            m.insert("op".into(), json!("set_table_options"));
            m.insert("table".into(), json!(named(table)?));
            let keys = [
                ("header_row", o.header_row),
                ("totals_row", o.totals_row),
                ("banded_rows", o.banded_rows),
                ("banded_columns", o.banded_columns),
                ("first_column", o.first_column),
                ("last_column", o.last_column),
            ];
            for (k, v) in keys {
                if let Some(on) = v {
                    m.insert(k.into(), json!(on));
                }
            }
            if m.len() == 2 {
                return Err(SessionError::invalid(
                    "no_option",
                    "no table option to change",
                ));
            }
            Value::Object(m)
        }
        TableDesignEdit::Create { range, has_headers } => {
            if sheet.trim().is_empty() {
                return Err(SessionError::invalid("no_sheet", "no sheet named"));
            }
            json!({ "op": "create_table", "sheet": sheet, "range": a1_range(*range)?, "has_headers": has_headers })
        }
        TableDesignEdit::ConvertToRange => {
            json!({ "op": "convert_table_to_range", "table": named(table)? })
        }
        TableDesignEdit::Resize { range } => {
            json!({ "op": "resize_table", "table": named(table)?, "ref": a1_range(*range)? })
        }
    })
}

/// The table operation `op` for a table shown on `sheet`, once the sheet is known to be there.
pub fn plan_table(wb: &ViewWorkbook, sheet: &str, op: Op) -> Result<Vec<Op>, SessionError> {
    if wb.sheet_index(sheet).is_none() {
        return Err(SessionError::invalid(
            "no_sheet",
            format!("no sheet named {sheet}"),
        ));
    }
    Ok(vec![op])
}

#[cfg(test)]
#[path = "plan_tables_tests.rs"]
mod tests;
