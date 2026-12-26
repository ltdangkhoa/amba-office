//! Calculated columns of Excel tables ([`super::ops::Op::FillTableColumn`]): a formula typed
//! into one data cell of a table column whose other data cells are empty fills the whole
//! column with it, its relative references moved row by row, and the column becomes a
//! calculated column (`calculatedColumnFormula` in the table part, the formula as the first
//! data row reads it), as Excel does. New rows of the table then take that formula (see
//! [`super::table_rows`]).
//!
//! When the other cells hold values, Excel does not fill on its own: its AutoCorrect button
//! offers "Overwrite all cells in this column with this formula", which is `overwrite: true`.
//! A cell of a calculated column later edited to another formula is an exception: the column
//! keeps its formula and only that cell differs (a plain `set_cells`, nothing to do here).

use crate::evaluator::is_other_as_array;
use crate::verifier::refs::{self, RefEdit};
use crate::verifier::xml::{El, Node};

use super::cells::{find_cell, has_array_form, CellValue};
use super::names::Names;
use super::scope::{EditScope, Obj};
use super::structured_eval::resolve;
use super::table_rows::{has_content, TableAt};
use super::{cell_name, parse_range, EResult, Workbook};

/// `f` (a cell's formula at `from_row`) as a cell `to_row` reads it: relative row references
/// move by the offset, `$` parts and structured references stay.
pub(super) fn formula_at_row(f: &str, from_row: u32, to_row: u32) -> String {
    if from_row == to_row {
        return f.to_string();
    }
    refs::edit_formula(
        f,
        &RefEdit::Translate {
            drow: i64::from(to_row) - i64::from(from_row),
            dcol: 0,
        },
        None,
    )
}

impl TableAt {
    /// The first data row (below the header row), 0-based.
    pub fn first_data_row(&self) -> u32 {
        self.first_row + self.header_rows
    }
}

impl Workbook {
    /// Sets (or, with `None`, removes) the `calculatedColumnFormula` of the `index`-th column
    /// (0-based) of table `name`; `array`: its cells hold array formulas.
    pub(super) fn set_calculated_formula(
        &mut self,
        name: &str,
        index: usize,
        formula: Option<&str>,
        array: bool,
    ) -> EResult<()> {
        let (_, tpart) = self.find_table(name)?;
        let d = self.doc(&tpart)?;
        let col = d
            .root
            .child_mut("tableColumns")
            .and_then(|c| {
                c.els_mut()
                    .filter(|e| e.local() == "tableColumn")
                    .nth(index)
            })
            .ok_or_else(|| format!("table '{name}' has no column {}", index + 1))?;
        col.children
            .retain(|n| !matches!(n, Node::El(e) if e.local() == "calculatedColumnFormula"));
        if let Some(f) = formula {
            let mut e = El::new("calculatedColumnFormula");
            if array {
                e.set("array", "1");
            }
            e.children.push(Node::Text(f.to_string()));
            // First child, as the schema orders it (before totalsRowFormula, xmlColumnPr).
            col.children.insert(0, Node::El(e));
        }
        self.touch(&tpart);
        Ok(())
    }

    /// The `fill_table_column` op (see the module docs): `cell` (A1) is a data cell of table
    /// `name` that holds the typed formula.
    pub(super) fn fill_table_column_op(
        &mut self,
        name: &str,
        cell: &str,
        overwrite: bool,
        scope: &mut EditScope,
    ) -> EResult<String> {
        let t = self.table_at(name)?;
        let (at, _) = parse_range(cell)?;
        let (row, col) = (at.row, at.col);
        if !(t.first_col..=t.last_col).contains(&col)
            || row < t.first_data_row()
            || row > t.last_data_row()
        {
            return Err(format!("{cell} is not a data cell of table '{name}'"));
        }
        let (typed, others, form, array) = {
            let d = self.doc(&t.part)?;
            let cell = find_cell(&d.root, row, col);
            let form = cell.is_some_and(has_array_form);
            let array = cell
                .and_then(|c| c.child("f"))
                .is_some_and(|f| f.get("t") == Some("array"));
            let typed = find_cell(&d.root, row, col)
                .and_then(|c| c.child("f"))
                .map(|f| f.text().trim().trim_start_matches('=').to_string())
                .filter(|f| !f.is_empty());
            let others = (t.first_data_row()..=t.last_data_row())
                .filter(|&r| r != row && has_content(&d.root, r, col))
                .count();
            (typed, others, form, array)
        };
        let Some(typed) = typed else {
            return Err(format!(
                "{cell} holds no formula to fill its table column with"
            ));
        };
        if others > 0 && !overwrite {
            return Err(format!(
                "{others} other cell(s) of the column hold values: overwriting them takes \
                 `overwrite: true` (Excel's \"Overwrite all cells in this column\")"
            ));
        }
        // Typed in this batch, it is stored as an array if it needs one.
        let array = array
            || form && {
                let sheets = self.sheets()?;
                let tables = super::recalc::table_refs(self, &sheets)?;
                let names =
                    Names::of_workbook_with(&self.doc(super::WORKBOOK)?.root, &tables, false);
                let cells = resolve(&typed, &t.sheet, row, col, &tables);
                is_other_as_array(&names.resolve(&cells, &t.sheet))
            };
        let index = (col - t.first_col) as usize;
        let base = formula_at_row(&typed, row, t.first_data_row());
        let cells: Vec<(u32, u32, CellValue, Option<u32>)> = (t.first_data_row()
            ..=t.last_data_row())
            .filter(|&r| r != row)
            .map(|r| {
                let f = formula_at_row(&typed, row, r);
                (r, col, CellValue::Formula(f), None)
            })
            .collect();
        if !cells.is_empty() {
            self.write_cells(&t.part, &cells)?;
            if !form {
                let copies: Vec<_> = cells.iter().map(|(r, c, ..)| (*r, *c)).collect();
                self.keep_plain(&t.part, &copies)?;
            }
        }
        self.set_calculated_formula(name, index, Some(&base), array)?;
        for r in t.first_data_row()..=t.last_data_row() {
            scope.cell(&t.sheet, r, col);
        }
        scope.object(&t.sheet, Obj::Tables);
        Ok(format!(
            "{}: table {name} column {} calculated as ={base} ({}:{})",
            t.sheet,
            index + 1,
            cell_name(t.first_data_row(), col),
            cell_name(t.last_data_row(), col)
        ))
    }
}

#[cfg(test)]
#[path = "table_calc_tests.rs"]
mod tests;
