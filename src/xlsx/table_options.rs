//! Excel's Table Design ▸ Table Style Options ([`super::ops::Op::SetTableOptions`]; the
//! owner's grid, not in the agents' op table).
//!
//! - Banded rows / banded columns / first column / last column are the flags of the table's
//!   `<tableStyleInfo>` (`showRowStripes`, `showColumnStripes`, `showFirstColumn`,
//!   `showLastColumn`).
//! - Turning the totals row on adds a row under the last data row (the row below is taken
//!   when empty in the table's columns, otherwise the cells from there down move down one
//!   row) and sets `totalsRowCount`. Columns keep the totals they had when the row was last
//!   shown; a table that never had one gets "Total" in its first column and, in its last
//!   column, `SUBTOTAL(109,…)` (sum) for numbers or `SUBTOTAL(103,…)` (count) otherwise.
//! - Turning it off clears the row's contents (its formats stay) and leaves it out of the
//!   table; the columns keep their totals for the next time (Excel).
//! - The header row on or off: the `table_header` module.

use crate::opc::insert_ordered;
use crate::verifier::xml::El;

use super::cells::{find_cell, CellValue};
use super::scope::{EditScope, Obj};
use super::shift_cells::CellShift;
use super::table_rows::has_content;
use super::{cell_name, EResult, Workbook};

/// The options a `set_table_options` op changes (`None` keeps one as it is).
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct TableOptions {
    pub header_row: Option<bool>,
    pub totals_row: Option<bool>,
    pub banded_rows: Option<bool>,
    pub banded_columns: Option<bool>,
    pub first_column: Option<bool>,
    pub last_column: Option<bool>,
}

/// `SUBTOTAL`'s function number of a `totalsRowFunction` (the visible-rows forms).
fn subtotal_code(f: &str) -> Option<u32> {
    Some(match f {
        "average" => 101,
        "countNums" => 102,
        "count" => 103,
        "max" => 104,
        "min" => 105,
        "stdDev" => 107,
        "sum" => 109,
        "var" => 110,
        _ => return None,
    })
}

/// A column name as a structured reference writes it (`'` before `[ ] # '`).
fn escape_column(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    for ch in name.chars() {
        if matches!(ch, '[' | ']' | '#' | '\'') {
            out.push('\'');
        }
        out.push(ch);
    }
    out
}

impl Workbook {
    /// The `set_table_options` op (see the module docs).
    pub(super) fn set_table_options_op(
        &mut self,
        name: &str,
        o: &TableOptions,
        scope: &mut EditScope,
    ) -> EResult<String> {
        let (_, tpart) = self.find_table(name)?;
        let flags = [
            ("showRowStripes", o.banded_rows),
            ("showColumnStripes", o.banded_columns),
            ("showFirstColumn", o.first_column),
            ("showLastColumn", o.last_column),
        ];
        let mut done = vec![];
        if flags.iter().any(|(_, v)| v.is_some()) {
            let d = self.doc(&tpart)?;
            if d.root.child("tableStyleInfo").is_none() {
                insert_ordered(&mut d.root, El::new("tableStyleInfo"), &["extLst"]);
            }
            let si = d.root.child_mut("tableStyleInfo").expect("tableStyleInfo");
            for (k, v) in flags {
                if let Some(v) = v {
                    si.set(k, if v { "1" } else { "0" });
                    done.push(format!("{k}={}", u8::from(v)));
                }
            }
            self.touch(&tpart);
        }
        if let Some(on) = o.header_row {
            let shown = self.table_at(name)?.header_rows > 0;
            if on && !shown {
                self.show_header_row(name, scope)?;
                done.push("header row on".into());
            } else if !on && shown {
                self.hide_header_row(name, scope)?;
                done.push("header row off".into());
            }
        }
        if let Some(on) = o.totals_row {
            let shown = self.table_at(name)?.totals_rows > 0;
            if on && !shown {
                self.show_totals_row(name, scope)?;
                done.push("totals row on".into());
            } else if !on && shown {
                self.hide_totals_row(name, scope)?;
                done.push("totals row off".into());
            }
        }
        let t = self.table_at(name)?;
        scope.object(&t.sheet, Obj::Tables);
        Ok(if done.is_empty() {
            format!("{}: table {name} unchanged", t.sheet)
        } else {
            format!("{}: table {name}: {}", t.sheet, done.join(", "))
        })
    }

    fn show_totals_row(&mut self, name: &str, scope: &mut EditScope) -> EResult<()> {
        let t = self.table_at(name)?;
        let below = t.last_row + 1;
        let taken = {
            let d = self.doc(&t.part)?;
            (t.first_col..=t.last_col).any(|c| has_content(&d.root, below, c))
        };
        if taken {
            let band = format!(
                "{}:{}",
                cell_name(below, t.first_col),
                cell_name(below, t.last_col)
            );
            self.shift_cells_op(&t.sheet, &band, CellShift::Down, false, false, scope)?;
        }
        // The last column's data: numbers are summed, anything else counted.
        let numbers = {
            let d = self.doc(&t.part)?;
            let mut any = false;
            let mut all = true;
            for r in t.first_row + t.header_rows..=t.last_row {
                let Some(c) = find_cell(&d.root, r, t.last_col) else {
                    continue;
                };
                if c.child("v").is_none() {
                    continue;
                }
                any = true;
                all &= matches!(c.get("t"), None | Some("n"));
            }
            any && all
        };
        let (_, tpart) = self.find_table(name)?;
        let d = self.doc(&tpart)?;
        let display = d
            .root
            .get("displayName")
            .or(d.root.get("name"))
            .unwrap_or(name)
            .to_string();
        d.root.set("totalsRowCount", "1");
        d.root.remove("totalsRowShown");
        let mut cells: Vec<(u32, CellValue)> = vec![];
        let mut plain = vec![];
        if let Some(cols) = d.root.child_mut("tableColumns") {
            let mut list: Vec<&mut El> = cols
                .els_mut()
                .filter(|e| e.local() == "tableColumn")
                .collect();
            let fresh = list.iter().all(|e| {
                e.get("totalsRowLabel").is_none()
                    && e.get("totalsRowFunction").is_none_or(|f| f == "none")
            });
            let n = list.len();
            if fresh && n > 0 {
                if n > 1 {
                    list[0].set("totalsRowLabel", "Total");
                }
                list[n - 1].set("totalsRowFunction", if numbers { "sum" } else { "count" });
            }
            for (i, e) in list.into_iter().enumerate() {
                let col = t.first_col + i as u32;
                let cname = escape_column(e.get("name").unwrap_or(""));
                let v = match e.get("totalsRowFunction") {
                    Some("custom") => e.child("totalsRowFormula").map(|f| {
                        if !matches!(f.get("array"), Some("1" | "true")) {
                            plain.push(col);
                        }
                        CellValue::Formula(f.text())
                    }),
                    Some(f) => subtotal_code(f)
                        .map(|k| CellValue::Formula(format!("SUBTOTAL({k},{display}[{cname}])"))),
                    None => None,
                }
                .or_else(|| {
                    e.get("totalsRowLabel")
                        .map(|l| CellValue::Text(l.to_string()))
                });
                if let Some(v) = v {
                    cells.push((col, v));
                }
            }
        }
        self.touch(&tpart);
        self.resize_table(
            name,
            &format!(
                "{}:{}",
                cell_name(t.first_row, t.first_col),
                cell_name(below, t.last_col)
            ),
        )?;
        // A formula of the table's own, stored plain there, stays plain.
        let plain: Vec<(u32, u32)> = plain.into_iter().map(|c| (below, c)).collect();
        let mut items = vec![];
        for (col, v) in cells {
            let style = self.style_index(&t.part, t.last_row, col)?;
            items.push((below, col, v, Some(style)));
        }
        if !items.is_empty() {
            self.write_cells(&t.part, &items)?;
            self.keep_plain(&t.part, &plain)?;
        }
        for c in t.first_col..=t.last_col {
            scope.cell(&t.sheet, below, c);
        }
        scope.pivot_caches = true;
        Ok(())
    }

    fn hide_totals_row(&mut self, name: &str, scope: &mut EditScope) -> EResult<()> {
        let t = self.table_at(name)?;
        let row = t.last_row;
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
        d.root.remove("totalsRowCount");
        self.touch(&tpart);
        self.resize_table(
            name,
            &format!(
                "{}:{}",
                cell_name(t.first_row, t.first_col),
                cell_name(row - 1, t.last_col)
            ),
        )?;
        for c in t.first_col..=t.last_col {
            scope.cell(&t.sheet, row, c);
        }
        scope.pivot_caches = true;
        Ok(())
    }
}

#[cfg(test)]
#[path = "table_options_tests.rs"]
mod tests;
