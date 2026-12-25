//! Excel tables that grow as the user types (the owner's grid; not in the agents' op table).
//!
//! - [`super::ops::Op::AddTableRow`]: Tab on the last cell of a table (Excel's
//!   `ListRows.Add` with `AlwaysInsert:=False`). The table gains one data row at its end:
//!   when there is no totals row and the row just below the table is empty in the table's
//!   columns, the table takes that row; otherwise the cells from that row (the totals row
//!   when there is one) down, in the table's columns, move down one row (Insert Cells, shift
//!   down) so nothing is overwritten and the totals row is pushed down.
//!
//! - [`super::ops::Op::ExpandTable`]: a value typed just below a table or just right of it
//!   (Excel's AutoCorrect option "Include new rows and columns in table"). A cell in the row
//!   below the table, in its columns, adds that row (not for a table with a totals row, as in
//!   Excel); a cell in the column right of it, in its rows, adds that column: its header is the
//!   typed header text (made unique with a number, as Excel does) or, typed lower down, the
//!   first free `ColumnN`, written into the header cell.
//!   A pasted block (`cell` an A1 range) starting there adds all its rows or columns.
//!
//! A new row takes the formats of the row above and the formulas of the table's calculated
//! columns (`calculatedColumnFormula`); a new column the formats of the column to its left.
//! Cells that already hold something keep it.

use crate::verifier::xml::El;

use super::cells::{find_cell, has_array_form, CellValue};
use super::scope::{EditScope, Obj};
use super::shift_cells::CellShift;
use super::{cell_name, parse_range, EResult, Workbook};

const MAX_ROW: u32 = 1_048_575;
const MAX_COL: u32 = 16_383;

/// One table as these edits read it.
pub(super) struct TableAt {
    pub sheet: String,
    pub part: String,
    pub first_row: u32,
    pub first_col: u32,
    pub last_row: u32,
    pub last_col: u32,
    pub header_rows: u32,
    pub totals_rows: u32,
    /// Each column's `calculatedColumnFormula`, left to right.
    pub calculated: Vec<Option<String>>,
    /// Whether that is an array formula (`array="1"`), left to right.
    pub arrays: Vec<bool>,
}

impl TableAt {
    /// The last data row (the row above the totals row), 0-based.
    pub fn last_data_row(&self) -> u32 {
        self.last_row - self.totals_rows
    }
}

/// Whether a cell holds a value or a formula.
pub(super) fn has_content(root: &El, row: u32, col: u32) -> bool {
    find_cell(root, row, col)
        .is_some_and(|c| c.els().any(|e| matches!(e.local(), "v" | "f" | "is")))
}

impl Workbook {
    /// The table named `name` (any sheet).
    pub(super) fn table_at(&mut self, name: &str) -> EResult<TableAt> {
        let (part, tpart) = self.find_table(name)?;
        let d = self.doc(&tpart)?;
        let t = &d.root;
        let (a, b) = parse_range(t.get("ref").unwrap_or(""))?;
        let count = |k: &str, def: u32| t.get(k).and_then(|v| v.parse().ok()).unwrap_or(def);
        let header_rows = count("headerRowCount", 1).min(1);
        let totals_rows = count("totalsRowCount", 0).min(1);
        let arrays = t.child("tableColumns").map_or_else(Vec::new, |c| {
            c.els()
                .filter(|e| e.local() == "tableColumn")
                .map(|e| {
                    let f = e.child("calculatedColumnFormula");
                    f.is_some_and(|f| matches!(f.get("array"), Some("1" | "true")))
                })
                .collect()
        });
        let calculated = t
            .child("tableColumns")
            .map(|c| {
                c.els()
                    .filter(|e| e.local() == "tableColumn")
                    .map(|e| {
                        e.child("calculatedColumnFormula")
                            .map(|f| f.text())
                            .filter(|f| !f.trim().is_empty())
                    })
                    .collect()
            })
            .unwrap_or_default();
        let sheet = self
            .sheets()?
            .into_iter()
            .find(|s| s.part == part)
            .map(|s| s.name)
            .unwrap_or_default();
        Ok(TableAt {
            sheet,
            part,
            first_row: a.row,
            first_col: a.col,
            last_row: b.row,
            last_col: b.col,
            header_rows,
            totals_rows,
            calculated,
            arrays,
        })
    }

    /// Formats and calculated-column formulas for the new data row `row` of `t` (after the
    /// growth): every table cell of the row that holds nothing takes the format of the cell
    /// above, and the formula of a calculated column. Declares the cells it writes.
    pub(super) fn fill_new_table_row(
        &mut self,
        t: &TableAt,
        row: u32,
        scope: &mut EditScope,
    ) -> EResult<()> {
        if row == 0 {
            return Ok(());
        }
        self.fill_table_row_from(t, row, row - 1, scope)
    }

    /// [`Self::fill_new_table_row`] with the formats of row `like` (the row below, for a row
    /// inserted above the first data row, which must not take the header's format).
    pub(super) fn fill_table_row_from(
        &mut self,
        t: &TableAt,
        row: u32,
        like: u32,
        scope: &mut EditScope,
    ) -> EResult<()> {
        let d = self.doc(&t.part)?;
        let empty: Vec<u32> = (t.first_col..=t.last_col)
            .filter(|&c| !has_content(&d.root, row, c))
            .collect();
        let mut styles = vec![];
        for &c in &empty {
            styles.push((row, c, self.style_index(&t.part, like, c)?));
        }
        if !styles.is_empty() {
            self.set_styles(&t.part, &styles)?;
        }
        // The calculated formula reads as the first data row's; each row gets it moved.
        let first = t.first_row + t.header_rows;
        let formulas: Vec<(u32, u32, CellValue, Option<u32>)> = empty
            .iter()
            .filter_map(|&c| {
                let f = t.calculated.get((c - t.first_col) as usize)?.as_ref()?;
                let f = super::table_calc::formula_at_row(f, first, row);
                Some((row, c, CellValue::Formula(f), None))
            })
            .collect();
        if !formulas.is_empty() {
            // A row has the form of the column: an array where the table says so, or the cell beside is one.
            let root = &self.doc(&t.part)?.root;
            let plain: Vec<(u32, u32)> = formulas
                .iter()
                .map(|(r, c, ..)| (*r, *c))
                .filter(|(_, c)| {
                    let array = t.arrays.get((c - t.first_col) as usize) == Some(&true);
                    !array && !find_cell(root, like, *c).is_some_and(has_array_form)
                })
                .collect();
            self.write_cells(&t.part, &formulas)?;
            self.keep_plain(&t.part, &plain)?;
        }
        for c in empty {
            scope.cell(&t.sheet, row, c);
        }
        Ok(())
    }

    /// Sets the `autoFilter` of table `name` (if it has one) to its header and data rows.
    pub(super) fn fit_table_filter(&mut self, name: &str) -> EResult<()> {
        let t = self.table_at(name)?;
        let (_, tpart) = self.find_table(name)?;
        let d = self.doc(&tpart)?;
        if let Some(af) = d.root.child_mut("autoFilter") {
            af.set(
                "ref",
                &format!(
                    "{}:{}",
                    cell_name(t.first_row, t.first_col),
                    cell_name(t.last_data_row(), t.last_col)
                ),
            );
            self.touch(&tpart);
        }
        Ok(())
    }

    /// The `add_table_row` op (see the module docs).
    pub(super) fn add_table_row_op(
        &mut self,
        name: &str,
        scope: &mut EditScope,
    ) -> EResult<String> {
        let t = self.table_at(name)?;
        let below = t.last_row + 1;
        if below > MAX_ROW {
            return Err(format!(
                "table '{name}' already reaches the sheet's last row"
            ));
        }
        let free_below = t.totals_rows == 0 && {
            let d = self.doc(&t.part)?;
            (t.first_col..=t.last_col).all(|c| !has_content(&d.root, below, c))
        };
        let new_row = t.last_data_row() + 1;
        if !free_below {
            // Insert Cells (shift down) in the table's columns: the totals row (inside the
            // table, which grows with it) or the cells below the table move down one row.
            let band = format!(
                "{}:{}",
                cell_name(new_row, t.first_col),
                cell_name(new_row, t.last_col)
            );
            self.shift_cells_op(&t.sheet, &band, CellShift::Down, false, false, scope)?;
        }
        let grown = self.table_at(name)?;
        if grown.last_row > t.last_row {
            // The shift grew the table through its totals row; its filter, which ends at the
            // last data row, stopped above the shift: it takes the new data row too.
            self.fit_table_filter(name)?;
        } else {
            let range = format!(
                "{}:{}",
                cell_name(t.first_row, t.first_col),
                cell_name(t.last_row + 1, t.last_col)
            );
            self.resize_table(name, &range)?;
        }
        let grown = self.table_at(name)?;
        self.fill_new_table_row(&grown, new_row, scope)?;
        scope.object(&grown.sheet, Obj::Tables);
        scope.pivot_caches = true;
        Ok(format!(
            "{}: table {name} gained row {}",
            grown.sheet,
            new_row + 1
        ))
    }
    /// The `expand_table` op (see the module docs): `cell` (A1) holds a value typed just below
    /// or just right of table `name`.
    pub(super) fn expand_table_op(
        &mut self,
        name: &str,
        cell: &str,
        scope: &mut EditScope,
    ) -> EResult<String> {
        let t = self.table_at(name)?;
        let (at, end) = parse_range(cell)?;
        if (at.row, at.col) != (end.row, end.col) {
            return self.expand_table_by_block(
                &t,
                name,
                cell,
                (at.row, at.col),
                (end.row, end.col),
                scope,
            );
        }
        let (row, col) = (at.row, at.col);
        let filled = {
            let d = self.doc(&t.part)?;
            has_content(&d.root, row, col)
        };
        if !filled {
            return Err(format!(
                "{cell} is empty: a table grows only by a value typed next to it"
            ));
        }
        let rows = t.first_row..=t.last_row;
        if row == t.last_row + 1 && (t.first_col..=t.last_col).contains(&col) {
            if t.totals_rows > 0 {
                return Err(format!(
                    "table '{name}' has a totals row: it does not grow by a value typed below it"
                ));
            }
            let range = format!(
                "{}:{}",
                cell_name(t.first_row, t.first_col),
                cell_name(row, t.last_col)
            );
            self.resize_table(name, &range)?;
            let grown = self.table_at(name)?;
            self.fill_new_table_row(&grown, row, scope)?;
            scope.object(&grown.sheet, Obj::Tables);
            scope.pivot_caches = true;
            return Ok(format!("{}: table {name} now {range}", grown.sheet));
        }
        if col == t.last_col + 1 && rows.contains(&row) && col <= MAX_COL {
            let added = self.add_table_column(&t, name, scope)?;
            return Ok(format!("{}: table {name} gained column {added}", t.sheet));
        }
        Err(format!(
            "{cell} is not just below or just right of table '{name}'"
        ))
    }

    /// `expand_table` with a pasted block (`from`..=`to`, 0-based): a block starting in the row
    /// just below the table, in its columns, adds all its rows; one starting in the column just
    /// right of it, in its rows, adds all its columns (Excel's auto-expansion on paste). Some
    /// cell of the block must hold a value.
    fn expand_table_by_block(
        &mut self,
        t: &TableAt,
        name: &str,
        block: &str,
        from: (u32, u32),
        to: (u32, u32),
        scope: &mut EditScope,
    ) -> EResult<String> {
        let filled = {
            let d = self.doc(&t.part)?;
            (from.0..=to.0).any(|r| (from.1..=to.1).any(|c| has_content(&d.root, r, c)))
        };
        if !filled {
            return Err(format!(
                "{block} is empty: a table grows only by values pasted next to it"
            ));
        }
        if from.0 == t.last_row + 1 && (t.first_col..=t.last_col).contains(&from.1) {
            if t.totals_rows > 0 {
                return Err(format!(
                    "table '{name}' has a totals row: it does not grow by values pasted below it"
                ));
            }
            let range = format!(
                "{}:{}",
                cell_name(t.first_row, t.first_col),
                cell_name(to.0, t.last_col)
            );
            self.resize_table(name, &range)?;
            let grown = self.table_at(name)?;
            for r in from.0..=to.0 {
                self.fill_new_table_row(&grown, r, scope)?;
            }
            scope.object(&grown.sheet, Obj::Tables);
            scope.pivot_caches = true;
            return Ok(format!("{}: table {name} now {range}", grown.sheet));
        }
        if from.1 == t.last_col + 1
            && (t.first_row..=t.last_row).contains(&from.0)
            && to.1 <= MAX_COL
        {
            let mut added = vec![];
            for _ in from.1..=to.1 {
                let now = self.table_at(name)?;
                added.push(self.add_table_column(&now, name, scope)?);
            }
            return Ok(format!(
                "{}: table {name} gained columns {}",
                t.sheet,
                added.join(", ")
            ));
        }
        Err(format!(
            "{block} does not start just below or just right of table '{name}'"
        ))
    }

    /// Adds the column right of `t`; returns its name.
    pub(super) fn add_table_column(
        &mut self,
        t: &TableAt,
        name: &str,
        scope: &mut EditScope,
    ) -> EResult<String> {
        let col = t.last_col + 1;
        let (_, tpart) = self.find_table(name)?;
        let taken: Vec<String> = {
            let d = self.doc(&tpart)?;
            d.root
                .child("tableColumns")
                .map(|c| {
                    c.els()
                        .filter(|e| e.local() == "tableColumn")
                        .map(|e| e.get("name").unwrap_or_default().to_string())
                        .collect()
                })
                .unwrap_or_default()
        };
        // The header: the typed header text, else the header cell's, else `ColumnN`; a taken
        // name gets the lowest free number (`Qty2`), as Excel does.
        let text = if t.header_rows > 0 {
            let sst = self.shared_texts()?;
            let d = self.doc(&t.part)?;
            find_cell(&d.root, t.first_row, col)
                .map(|c| match super::inspect::cell_value(c, &sst) {
                    serde_json::Value::String(s) => s,
                    serde_json::Value::Null => String::new(),
                    serde_json::Value::Number(n) => {
                        n.as_f64().map(super::fmt_num).unwrap_or_default()
                    }
                    other => other.to_string(),
                })
                .unwrap_or_default()
                .trim()
                .to_string()
        } else {
            String::new()
        };
        let free = |base: &str| {
            let used = |n: &str| taken.iter().any(|x| x.eq_ignore_ascii_case(n));
            if !used(base) {
                return base.to_string();
            }
            (2..)
                .map(|k| format!("{base}{k}"))
                .find(|n| !used(n))
                .unwrap_or_default()
        };
        let header = if text.is_empty() {
            super::table_cols::new_names(&taken, 1).remove(0)
        } else {
            free(&text)
        };
        // The table part: its range, filter and columns.
        let d = self.doc(&tpart)?;
        let new_ref = format!(
            "{}:{}",
            cell_name(t.first_row, t.first_col),
            cell_name(t.last_row, col)
        );
        d.root.set("ref", &new_ref);
        if let Some(af) = d.root.child_mut("autoFilter") {
            af.set(
                "ref",
                &format!(
                    "{}:{}",
                    cell_name(t.first_row, t.first_col),
                    cell_name(t.last_data_row(), col)
                ),
            );
        }
        if let Some(cols) = d.root.child_mut("tableColumns") {
            let id = cols
                .els()
                .filter_map(|e| e.get("id")?.parse::<u32>().ok())
                .max()
                .unwrap_or(0)
                + 1;
            let mut c = El::new("tableColumn");
            c.set("id", &id.to_string());
            c.set("name", &header);
            cols.children.push(crate::verifier::xml::Node::El(c));
            let n = cols.els().filter(|e| e.local() == "tableColumn").count();
            cols.set("count", &n.to_string());
        }
        self.touch(&tpart);
        // Formats of the column to the left, then the header text.
        let mut styles = vec![];
        for r in t.first_row..=t.last_row {
            if self.style_index(&t.part, r, col)? == 0 {
                styles.push((r, col, self.style_index(&t.part, r, t.last_col)?));
            }
            scope.cell(&t.sheet, r, col);
        }
        if !styles.is_empty() {
            self.set_styles(&t.part, &styles)?;
        }
        // Written even when typed: a header is text (a typed 2024 becomes "2024").
        if t.header_rows > 0 {
            self.write_cells(
                &t.part,
                &[(t.first_row, col, CellValue::Text(header.clone()), None)],
            )?;
        }
        scope.object(&t.sheet, Obj::Tables);
        scope.pivot_caches = true;
        Ok(header)
    }
}

#[cfg(test)]
#[path = "table_rows_tests.rs"]
mod tests;
