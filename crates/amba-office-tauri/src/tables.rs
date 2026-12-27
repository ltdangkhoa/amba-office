//! Tables: they grow as the person types, take rows and columns, and are made and given up.

use amba_office::xlsx::ops::Op;
use amba_office_session::plan_tables::{
    add_table_row_op, expand_table_op, plan_table, table_design_op, table_menu_op, TableDesignEdit,
    TableMenuEdit, TableOptions,
};
use amba_office_session::{CellArea, SessionError};
use serde::Deserialize;

use crate::changes::{change, Saved};
use crate::{blocking, App, Office, Result};

/// One change of a table. Rows and columns count from 0 on the sheet.
#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum TableChange {
    /// Tab on the last cell: one more row at the end.
    AddRow,
    /// A value typed just below or right of the table.
    Expand {
        row: u32,
        col: u32,
    },
    /// Cells pasted just below or right of the table.
    ExpandRange {
        range: CellArea,
    },
    /// A formula typed at (`row`, `col`) fills its column; `overwrite`: values in it may go.
    FillColumn {
        row: u32,
        col: u32,
        overwrite: bool,
    },
    /// Rows above the row of (`row`, `col`), or `below` it.
    InsertRows {
        row: u32,
        col: u32,
        count: u32,
        below: bool,
    },
    DeleteRows {
        range: CellArea,
    },
    /// Columns to the left of the column of (`row`, `col`), or to its `right`.
    InsertColumns {
        row: u32,
        col: u32,
        count: u32,
        right: bool,
    },
    /// Formulas that name the columns become `#REF!` only with `allow_ref_errors`.
    DeleteColumns {
        range: CellArea,
        allow_ref_errors: bool,
    },
    /// The header and totals rows, the bands, the first and last column.
    Options {
        options: TableOptions,
    },
    /// A new table over `range`, which has no name yet.
    Create {
        range: CellArea,
        has_headers: bool,
    },
    /// The table goes, its cells stay.
    ConvertToRange,
    /// Another range with the same header row.
    Resize {
        range: CellArea,
    },
}

impl TableChange {
    fn op(self, sheet: &str, table: &str) -> std::result::Result<Op, SessionError> {
        use TableChange as T;
        use TableDesignEdit as Design;
        use TableMenuEdit as Menu;
        let menu = |edit| table_menu_op(table, &edit);
        let design = |edit| table_design_op(sheet, table, &edit);
        match self {
            T::AddRow => add_table_row_op(table),
            T::Expand { row, col } => expand_table_op(table, row, col),
            T::ExpandRange { range } => menu(Menu::ExpandRange { range }),
            T::FillColumn {
                row,
                col,
                overwrite,
            } => menu(Menu::FillColumn {
                row,
                col,
                overwrite,
            }),
            T::InsertRows {
                row,
                col,
                count,
                below,
            } => menu(Menu::InsertRows {
                row,
                col,
                count,
                below,
            }),
            T::DeleteRows { range } => menu(Menu::DeleteRows { range }),
            T::InsertColumns {
                row,
                col,
                count,
                right,
            } => menu(Menu::InsertColumns {
                row,
                col,
                count,
                right,
            }),
            T::DeleteColumns {
                range,
                allow_ref_errors,
            } => menu(Menu::DeleteColumns {
                range,
                allow_ref_errors,
            }),
            T::Options { options } => design(Design::Options(options)),
            T::Create { range, has_headers } => design(Design::Create { range, has_headers }),
            T::ConvertToRange => design(Design::ConvertToRange),
            T::Resize { range } => design(Design::Resize { range }),
        }
    }
}

/// Changes `table`, which is shown on `sheet`. A new table does not use the name.
pub fn change_table(
    s: &Office,
    id: &str,
    sheet: &str,
    table: &str,
    c: TableChange,
    base: &str,
) -> Result<Saved> {
    let done = change(s, id, base, |wb| {
        Ok((plan_table(wb, sheet, c.op(sheet, table)?)?, ()))
    })?;
    Ok(done.0)
}

#[tauri::command(async, rename = "change_table")]
pub async fn change_table_command(
    app: App<'_>,
    id: String,
    sheet: String,
    table: String,
    change: TableChange,
    base: String,
) -> Result<Saved> {
    blocking(app, move |s| {
        change_table(s, &id, &sheet, &table, change, &base)
    })
    .await
}
