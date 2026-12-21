//! Excel's Table Design ▸ Resize Table ([`super::ops::Op::ResizeTable`]).
//!
//! The new range keeps the table's first row (its header row) and must overlap the old one;
//! it may not overlap another table, merged cells or a pivot table, and keeps at least one
//! data row. Rows only: [`Workbook::resize_table`]. Columns may also change, as in Excel:
//! a new column takes its header cell's text (made unique) or the first free `ColumnN`,
//! written into the header cell; a dropped column's structured references become `#REF!`,
//! and the filter's criteria and sort state over moved columns are cleared.

use crate::verifier::xml::{El, Node};

use super::cells::{find_cell, CellValue};
use super::scope::{EditScope, Obj};
use super::structured::{kill_dead_columns, DeadColumns};
use super::{cell_name, parse_range, refs, EResult, Workbook, WORKBOOK};

impl Workbook {
    /// The `resize_table` op (see the module docs).
    pub(super) fn resize_table_op(
        &mut self,
        name: &str,
        range: &str,
        scope: &mut EditScope,
    ) -> EResult<String> {
        let t = self.table_at(name)?;
        let (na, nb) = parse_range(&range.to_ascii_uppercase().replace('$', ""))?;
        let old = format!(
            "{}:{}",
            cell_name(t.first_row, t.first_col),
            cell_name(t.last_row, t.last_col)
        );
        if na.row != t.first_row {
            return Err(format!(
                "table '{name}' is {old}: the resized table must keep its header row on row {}",
                t.first_row + 1
            ));
        }
        if nb.row < na.row + t.header_rows + t.totals_rows {
            return Err(format!("table '{name}' needs at least one data row"));
        }
        if nb.col < t.first_col || na.col > t.last_col {
            return Err(format!(
                "table '{name}' is {old}: the new range must overlap it"
            ));
        }
        let area = (na.row, na.col, nb.row, nb.col);
        let (_, tpart) = self.find_table(name)?;
        for (n, _, p, r) in self.all_tables()? {
            if p != t.part || n.eq_ignore_ascii_case(name) {
                continue;
            }
            if let Ok((x, y)) = parse_range(&r) {
                if x.row <= nb.row && na.row <= y.row && x.col <= nb.col && na.col <= y.col {
                    return Err(format!(
                        "table '{name}' cannot be resized to {range}: it would overlap table '{n}' ({r})"
                    ));
                }
            }
        }
        if let Some(why) = self.table_area_refusal(&t.part, area)? {
            return Err(format!(
                "table '{name}' cannot be resized to {range}: {why}"
            ));
        }
        if na.col != t.first_col || nb.col != t.last_col {
            self.resize_table_columns(name, &tpart, na.col, nb.col, scope)?;
        }
        let new = format!(
            "{}:{}",
            cell_name(na.row, na.col),
            cell_name(nb.row, nb.col)
        );
        if new != old {
            self.resize_table(name, &new)?;
        }
        scope.object(&t.sheet, Obj::Tables);
        scope.pivot_caches = true;
        Ok(format!("table {name}: {old} → {new}"))
    }

    /// The table columns for the new first and last column `c0..=c1` (see the module docs);
    /// sets the ref's columns so [`Workbook::resize_table`] then sees the same columns.
    fn resize_table_columns(
        &mut self,
        name: &str,
        tpart: &str,
        c0: u32,
        c1: u32,
        scope: &mut EditScope,
    ) -> EResult<()> {
        let t = self.table_at(name)?;
        let sst = self.shared_texts()?;
        let headers: Vec<String> = {
            let d = self.doc(&t.part)?;
            (c0..=c1)
                .map(|c| {
                    if t.header_rows == 0 {
                        return String::new();
                    }
                    find_cell(&d.root, t.first_row, c)
                        .map(|x| match super::inspect::cell_value(x, &sst) {
                            serde_json::Value::String(s) => s,
                            serde_json::Value::Null => String::new(),
                            other => other.to_string(),
                        })
                        .unwrap_or_default()
                        .trim()
                        .to_string()
                })
                .collect()
        };
        let d = self.doc(tpart)?;
        let names: Vec<String> = ["displayName", "name"]
            .iter()
            .filter_map(|k| d.root.get(k).map(String::from))
            .collect();
        let cols_el = d
            .root
            .child_mut("tableColumns")
            .ok_or_else(|| format!("table '{name}' has no columns"))?;
        let old: Vec<El> = cols_el
            .els()
            .filter(|e| e.local() == "tableColumn")
            .cloned()
            .collect();
        let mut next_id = old
            .iter()
            .filter_map(|e| e.get("id").and_then(|v| v.parse::<u32>().ok()))
            .max()
            .unwrap_or(0)
            + 1;
        let kept = |c: u32| (t.first_col..=t.last_col).contains(&c);
        let mut taken: Vec<String> = (c0..=c1)
            .filter(|&c| kept(c))
            .map(|c| {
                old[(c - t.first_col) as usize]
                    .get("name")
                    .unwrap_or("")
                    .to_string()
            })
            .collect();
        let mut list = vec![];
        let mut heads = vec![];
        for (i, c) in (c0..=c1).enumerate() {
            if kept(c) {
                list.push(old[(c - t.first_col) as usize].clone());
                continue;
            }
            let text = &headers[i];
            let n = if text.is_empty() {
                super::table_cols::new_names(&taken, 1).remove(0)
            } else {
                let mut n = text.clone();
                let mut k = 2;
                while taken.iter().any(|x| x.eq_ignore_ascii_case(&n)) {
                    n = format!("{text}{k}");
                    k += 1;
                }
                n
            };
            if t.header_rows > 0 && n != *text {
                heads.push((t.first_row, c, CellValue::Text(n.clone()), None));
            }
            taken.push(n.clone());
            list.push(
                El::new("tableColumn")
                    .with_attr("id", &next_id.to_string())
                    .with_attr("name", &n),
            );
            next_id += 1;
        }
        let dead: Vec<String> = (t.first_col..=t.last_col)
            .filter(|&c| c < c0 || c > c1)
            .map(|c| {
                old[(c - t.first_col) as usize]
                    .get("name")
                    .unwrap_or("")
                    .to_lowercase()
            })
            .collect();
        cols_el
            .children
            .retain(|n| !matches!(n, Node::El(e) if e.local() == "tableColumn"));
        let n = list.len();
        for e in list {
            cols_el.children.push(Node::El(e));
        }
        cols_el.set("count", &n.to_string());
        // Filter criteria and sort state name columns by position: clear those that moved.
        let shift = c0 != t.first_col;
        if let Some(af) = d.root.child_mut("autoFilter") {
            af.children.retain(|x| match x {
                Node::El(e) if e.local() == "filterColumn" => {
                    !shift
                        && e.get("colId")
                            .and_then(|v| v.parse::<usize>().ok())
                            .is_some_and(|k| k < n)
                }
                Node::El(e) if e.local() == "sortState" => false,
                _ => true,
            });
        }
        d.root
            .children
            .retain(|x| !matches!(x, Node::El(e) if e.local() == "sortState"));
        // The ref takes the new columns now; the rows follow in `resize_table`.
        let r = format!(
            "{}:{}",
            cell_name(t.first_row, c0),
            cell_name(t.last_row, c1)
        );
        d.root.set("ref", &r);
        if let Some(af) = d.root.child_mut("autoFilter") {
            af.set(
                "ref",
                &format!(
                    "{}:{}",
                    cell_name(t.first_row, c0),
                    cell_name(t.last_data_row(), c1)
                ),
            );
        }
        self.touch(tpart);
        if !heads.is_empty() {
            for (r, c, _, _) in &heads {
                scope.cell(&t.sheet, *r, *c);
            }
            self.write_cells(&t.part, &heads)?;
        }
        if !dead.is_empty() {
            self.kill_resized_columns(&names, &dead, &t.sheet, scope)?;
        }
        Ok(())
    }

    /// Structured references to the columns a resize dropped become `#REF!` (cell formulas
    /// on every sheet and defined names), as in Excel.
    fn kill_resized_columns(
        &mut self,
        table: &[String],
        dead: &[String],
        sheet: &str,
        scope: &mut EditScope,
    ) -> EResult<()> {
        let d = DeadColumns {
            table,
            columns: dead,
            whole: false,
        };
        let range = self
            .table_at(&table[0])
            .map(|t| (t.first_row, t.first_col, t.last_row, t.last_col))?;
        for s in self.sheets()? {
            if s.part.is_empty() || !self.has_part(&s.part) {
                continue;
            }
            let on = s.name == sheet;
            let doc = self.doc(&s.part)?;
            let mut hits = vec![];
            if let Some(sd) = doc.root.child_mut("sheetData") {
                for row in sd.els_mut() {
                    for c in row.els_mut() {
                        let Some(p) = c.get("r").and_then(refs::parse_cell) else {
                            continue;
                        };
                        let Some(f) = c.child_mut("f") else { continue };
                        let inside = on
                            && (range.0..=range.2).contains(&p.row)
                            && (range.1..=range.3).contains(&p.col);
                        let text = f.text();
                        let nt = kill_dead_columns(&text, &d, inside);
                        if nt != text {
                            f.set_text(&nt);
                            hits.push((p.row, p.col));
                        }
                    }
                }
            }
            if !hits.is_empty() {
                self.formulas_changed = true;
                self.touch(&s.part);
            }
            for (r, c) in hits {
                scope.rewritten_cell(&s.name, r, c);
            }
        }
        let sheets = self.sheets()?;
        let wb = self.doc(WORKBOOK)?;
        let mut names = vec![];
        if let Some(dn) = wb.root.child_mut("definedNames") {
            for e in dn.els_mut() {
                let text = e.text();
                let nt = kill_dead_columns(&text, &d, false);
                if nt != text {
                    e.set_text(&nt);
                    names.push((
                        e.get("name").unwrap_or("").to_string(),
                        e.get("localSheetId").and_then(|v| v.parse::<usize>().ok()),
                    ));
                }
            }
        }
        if !names.is_empty() {
            self.touch(WORKBOOK);
        }
        for (n, local) in names {
            scope.names.insert(match local.and_then(|i| sheets.get(i)) {
                Some(s) => format!("{}!{n}", s.name),
                None => n,
            });
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "table_resize_tests.rs"]
mod tests;
