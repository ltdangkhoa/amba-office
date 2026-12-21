//! Excel's Table Style Options ▸ Header Row ([`super::ops::Op::SetTableOptions`]
//! `header_row`; the owner's grid).
//!
//! - Off: the header row's contents are cleared (its formats stay), the table starts at its
//!   first data row with `headerRowCount="0"` and loses its filter buttons (`autoFilter`).
//!   The column names stay in the table part, so `Table[Col]` keeps reading the data rows.
//! - On: the column names are written back in the row above the data. That row is taken
//!   when it is empty in the table's columns; otherwise (or on row 1) the table's cells move
//!   down one row (Insert Cells, shift down) to make room, as Excel does. The filter buttons
//!   come back over the header and data rows.

use crate::opc::insert_ordered;
use crate::verifier::xml::El;

use super::cells::CellValue;
use super::scope::EditScope;
use super::shift_cells::CellShift;
use super::table_rows::has_content;
use super::{cell_name, EResult, Workbook};

impl Workbook {
    /// Turns the header row of table `name` off (see the module docs).
    pub(super) fn hide_header_row(&mut self, name: &str, scope: &mut EditScope) -> EResult<()> {
        let t = self.table_at(name)?;
        let row = t.first_row;
        let items: Vec<(u32, u32, CellValue, Option<u32>)> = {
            let d = self.doc(&t.part)?;
            (t.first_col..=t.last_col)
                .filter(|&c| has_content(&d.root, row, c))
                .map(|c| (row, c, CellValue::Blank, None))
                .collect()
        };
        if !items.is_empty() {
            self.write_cells(&t.part, &items)?;
        }
        let (_, tpart) = self.find_table(name)?;
        let d = self.doc(&tpart)?;
        d.root.set("headerRowCount", "0");
        d.root.set(
            "ref",
            &format!(
                "{}:{}",
                cell_name(row + 1, t.first_col),
                cell_name(t.last_row, t.last_col)
            ),
        );
        d.root.children.retain(
            |n| !matches!(n, crate::verifier::xml::Node::El(e) if e.local() == "autoFilter"),
        );
        self.touch(&tpart);
        for c in t.first_col..=t.last_col {
            scope.cell(&t.sheet, row, c);
        }
        scope.pivot_caches = true;
        Ok(())
    }

    /// Turns the header row of table `name` back on (see the module docs).
    pub(super) fn show_header_row(&mut self, name: &str, scope: &mut EditScope) -> EResult<()> {
        let t = self.table_at(name)?;
        let top = t.first_row;
        let free_above = top > 0 && {
            let d = self.doc(&t.part)?;
            !(t.first_col..=t.last_col).any(|c| has_content(&d.root, top - 1, c))
        };
        // Header row and last row after the change.
        let (head, last) = if free_above {
            (top - 1, t.last_row)
        } else {
            let band = format!(
                "{}:{}",
                cell_name(top, t.first_col),
                cell_name(top, t.last_col)
            );
            self.shift_cells_op(&t.sheet, &band, CellShift::Down, false, false, scope)?;
            (top, t.last_row + 1)
        };
        let (_, tpart) = self.find_table(name)?;
        let d = self.doc(&tpart)?;
        d.root.remove("headerRowCount");
        let r = format!(
            "{}:{}",
            cell_name(head, t.first_col),
            cell_name(last, t.last_col)
        );
        d.root.set("ref", &r);
        let filter_end = cell_name(last - t.totals_rows, t.last_col);
        let af = format!("{}:{filter_end}", cell_name(head, t.first_col));
        match d.root.child_mut("autoFilter") {
            Some(e) => e.set("ref", &af),
            None => insert_ordered(
                &mut d.root,
                El::new("autoFilter").with_attr("ref", &af),
                &["sortState", "tableColumns", "tableStyleInfo", "extLst"],
            ),
        }
        let names: Vec<String> = d
            .root
            .child("tableColumns")
            .map(|c| {
                c.els()
                    .filter(|e| e.local() == "tableColumn")
                    .map(|e| e.get("name").unwrap_or_default().to_string())
                    .collect()
            })
            .unwrap_or_default();
        self.touch(&tpart);
        let items: Vec<(u32, u32, CellValue, Option<u32>)> = names
            .into_iter()
            .enumerate()
            .map(|(i, n)| (head, t.first_col + i as u32, CellValue::Text(n), None))
            .collect();
        self.write_cells(&t.part, &items)?;
        for c in t.first_col..=t.last_col {
            scope.cell(&t.sheet, head, c);
        }
        scope.pivot_caches = true;
        Ok(())
    }
}

#[cfg(test)]
#[path = "table_header_tests.rs"]
mod tests;
