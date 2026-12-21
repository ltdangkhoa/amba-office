//! Excel's table Insert and Delete menu (`ListRows.Add` / `ListColumns.Add` / `Delete`):
//! rows and columns added or removed in a table only, never across the sheet.
//!
//! - [`super::ops::Op::InsertTableRows`]: rows above or below a data row. The cells of the
//!   table's columns from there down move down (Insert Cells, shift down): the totals row and
//!   whatever lies below the table in its columns move with them, the rest of the sheet stays.
//!   The new rows take the formats of the row above (of the row below for rows above the
//!   first data row: never the header's) and the calculated columns' formulas.
//! - [`super::ops::Op::DeleteTableRows`]: the data rows a range covers, the cells below in the
//!   table's columns moving up. Deleting every data row keeps one empty row, as Excel does.
//! - [`super::ops::Op::InsertTableColumns`]: columns left or right of a column. The cells of
//!   the table's rows move right; the new columns are named `ColumnN` in the header.
//! - [`super::ops::Op::DeleteTableColumns`]: the table columns a range covers, the cells right
//!   of them in the table's rows moving left; structured references to them become `#REF!`
//!   (refused unless `allow_ref_errors`), and a table keeps at least one column.
//!
//! The table's `ref`, autoFilter, sort and structured references follow through the shift of
//! cells (see [`super::shift_cells`] and [`super::table_cols`]).

use super::cells::CellValue;
use super::scope::{EditScope, Obj};
use super::shift_cells::CellShift;
use super::table_rows::TableAt;
use super::{cell_name, parse_range, EResult, Workbook};

const MAX_ROW: u32 = 1_048_575;
const MAX_COL: u32 = 16_383;
/// The most rows or columns one table insert adds.
const MAX_COUNT: u32 = 10_000;

fn count_of(count: Option<u32>) -> EResult<u32> {
    match count.unwrap_or(1) {
        0 => Err("count must be at least 1".into()),
        n if n > MAX_COUNT => Err(format!("count must be at most {MAX_COUNT}")),
        n => Ok(n),
    }
}

fn band(r0: u32, c0: u32, r1: u32, c1: u32) -> String {
    format!("{}:{}", cell_name(r0, c0), cell_name(r1, c1))
}

impl Workbook {
    /// The `insert_table_rows` op (see the module docs): `count` rows above (or, with
    /// `below`, under) the row of `at`, a cell of table `name`.
    pub(super) fn insert_table_rows_op(
        &mut self,
        name: &str,
        at: &str,
        count: Option<u32>,
        below: bool,
        scope: &mut EditScope,
    ) -> EResult<String> {
        let n = count_of(count)?;
        let t = self.table_at(name)?;
        let (a, _) = parse_range(at)?;
        let last = if below { t.last_data_row() } else { t.last_row };
        if a.row < t.first_data_row() || a.row > last {
            return Err(format!(
                "{at} is not a row of table '{name}' that takes rows {}",
                if below { "below" } else { "above" }
            ));
        }
        let ins = if below { a.row + 1 } else { a.row };
        if t.last_row + n > MAX_ROW {
            return Err(format!("table '{name}' would pass the sheet's last row"));
        }
        let rows = band(ins, t.first_col, ins + n - 1, t.last_col);
        self.shift_cells_op(&t.sheet, &rows, CellShift::Down, false, false, scope)?;
        let grown = self.table_at(name)?;
        if grown.last_row < t.last_row + n {
            // Rows added under the last row of a table without totals: the shift moved what lay
            // below; the table takes the new rows.
            let range = band(t.first_row, t.first_col, t.last_row + n, t.last_col);
            self.resize_table(name, &range)?;
        }
        self.fit_table_filter(name)?;
        let grown = self.table_at(name)?;
        for r in ins..ins + n {
            let like = if ins == grown.first_data_row() {
                ins + n
            } else {
                ins - 1
            };
            self.fill_table_row_from(&grown, r, like, scope)?;
        }
        scope.object(&grown.sheet, Obj::Tables);
        scope.pivot_caches = true;
        Ok(format!(
            "{}: table {name} gained {n} row(s) at row {}",
            grown.sheet,
            ins + 1
        ))
    }

    /// The `delete_table_rows` op (see the module docs): the data rows of table `name` that
    /// `range` covers.
    pub(super) fn delete_table_rows_op(
        &mut self,
        name: &str,
        range: &str,
        scope: &mut EditScope,
    ) -> EResult<String> {
        let t = self.table_at(name)?;
        let (a, b) = parse_range(range)?;
        let lo = a.row.max(t.first_data_row());
        let hi = b.row.min(t.last_data_row());
        if lo > hi || t.first_data_row() > t.last_data_row() {
            return Err(format!("{range} covers no data row of table '{name}'"));
        }
        let every = lo == t.first_data_row() && hi == t.last_data_row();
        // Every data row: one stays, emptied (Excel keeps a table's one data row).
        let (dlo, dhi) = if every { (lo + 1, hi) } else { (lo, hi) };
        if dlo <= dhi {
            let rows = band(dlo, t.first_col, dhi, t.last_col);
            self.shift_cells_op(&t.sheet, &rows, CellShift::Up, true, false, scope)?;
        }
        if every {
            let blank: Vec<(u32, u32, CellValue, Option<u32>)> = (t.first_col..=t.last_col)
                .map(|c| (lo, c, CellValue::Blank, None))
                .collect();
            self.write_cells(&t.part, &blank)?;
            let kept = self.table_at(name)?;
            // Its calculated columns keep their formula.
            self.fill_table_row_from(&kept, lo, lo, scope)?;
            for c in t.first_col..=t.last_col {
                scope.cell(&t.sheet, lo, c);
            }
        }
        self.fit_table_filter(name)?;
        scope.object(&t.sheet, Obj::Tables);
        scope.pivot_caches = true;
        Ok(format!(
            "{}: table {name} lost {} row(s)",
            t.sheet,
            hi - lo + 1 - u32::from(every)
        ))
    }

    /// The `insert_table_columns` op (see the module docs): `count` columns left (or, with
    /// `right`, right) of the column of `at`, a cell of table `name`.
    pub(super) fn insert_table_columns_op(
        &mut self,
        name: &str,
        at: &str,
        count: Option<u32>,
        right: bool,
        scope: &mut EditScope,
    ) -> EResult<String> {
        let n = count_of(count)?;
        let t = self.table_at(name)?;
        let (a, _) = parse_range(at)?;
        if !(t.first_col..=t.last_col).contains(&a.col) {
            return Err(format!("{at} is not in a column of table '{name}'"));
        }
        if t.last_col + n > MAX_COL {
            return Err(format!("table '{name}' would pass the sheet's last column"));
        }
        let ins = if right { a.col + 1 } else { a.col };
        let cols = band(t.first_row, ins, t.last_row, ins + n - 1);
        self.shift_cells_op(&t.sheet, &cols, CellShift::Right, false, false, scope)?;
        if ins > t.last_col {
            // Columns right of the last one: the shift made room; the table takes them.
            for _ in 0..n {
                let now = self.table_at(name)?;
                self.add_table_column(&now, name, scope)?;
            }
        }
        let grown = self.table_at(name)?;
        scope.object(&grown.sheet, Obj::Tables);
        scope.pivot_caches = true;
        Ok(format!(
            "{}: table {name} gained {n} column(s) at {}",
            grown.sheet,
            cell_name(t.first_row, ins)
        ))
    }

    /// The `delete_table_columns` op (see the module docs): the columns of table `name` that
    /// `range` covers.
    pub(super) fn delete_table_columns_op(
        &mut self,
        name: &str,
        range: &str,
        allow_ref_errors: bool,
        scope: &mut EditScope,
    ) -> EResult<String> {
        let t: TableAt = self.table_at(name)?;
        let (a, b) = parse_range(range)?;
        let lo = a.col.max(t.first_col);
        let hi = b.col.min(t.last_col);
        if lo > hi {
            return Err(format!("{range} covers no column of table '{name}'"));
        }
        if lo == t.first_col && hi == t.last_col {
            return Err(format!(
                "a table keeps at least one column: delete table '{name}' instead"
            ));
        }
        let cols = band(t.first_row, lo, t.last_row, hi);
        self.shift_cells_op(
            &t.sheet,
            &cols,
            CellShift::Left,
            true,
            allow_ref_errors,
            scope,
        )?;
        scope.object(&t.sheet, Obj::Tables);
        scope.pivot_caches = true;
        Ok(format!(
            "{}: table {name} lost {} column(s)",
            t.sheet,
            hi - lo + 1
        ))
    }
}

#[cfg(test)]
#[path = "table_band_tests.rs"]
mod tests;
