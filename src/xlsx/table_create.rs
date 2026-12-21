//! Excel's Insert ▸ Table (Ctrl+T) over a selection ([`super::ops::Op::CreateTable`]; the
//! owner's grid, not in the agents' op table), on top of [`Workbook::add_table`].
//!
//! - "My table has headers" on: the first row holds the headers. An empty header cell gets
//!   the first free `ColumnN`, a repeated one a number (`Name2`), and a number or formula
//!   becomes its text, all written into the cells as Excel does. A one-row selection takes
//!   the empty row below as its first data row.
//! - Off: a header row `Column1…ColumnN` is inserted above the selection (the selection's
//!   cells move down one row, Insert Cells shift down).
//!
//! Refused, as in Excel, over another table, merged cells or a pivot table.

use super::cells::{find_cell, CellValue};
use super::scope::{EditScope, Obj};
use super::shift_cells::CellShift;
use super::table_rows::has_content;
use super::{cell_name, parse_range, EResult, Workbook};

impl Workbook {
    /// Why a new table cannot cover rows `r0..=r1`, columns `c0..=c1` of the sheet `part`:
    /// merged cells or a pivot table there (another table is checked by `add_table`).
    pub(super) fn table_area_refusal(
        &mut self,
        part: &str,
        (r0, c0, r1, c1): (u32, u32, u32, u32),
    ) -> EResult<Option<String>> {
        let hits = |x: &str| {
            parse_range(x)
                .ok()
                .or_else(|| parse_range(&format!("{x}:{x}")).ok())
                .is_some_and(|(a, b)| a.row <= r1 && r0 <= b.row && a.col <= c1 && c0 <= b.col)
        };
        let d = self.doc(part)?;
        if let Some(m) = d.root.child("mergeCells").and_then(|mc| {
            mc.els()
                .filter_map(|e| e.get("ref"))
                .find(|r| hits(r))
                .map(String::from)
        }) {
            return Ok(Some(format!(
                "a table cannot hold merged cells ({m}); unmerge them first"
            )));
        }
        for rel in self
            .rels_of(part)?
            .into_iter()
            .filter(|r| r.kind == "pivotTable")
        {
            if !self.has_part(&rel.target) {
                continue;
            }
            let d = self.doc(&rel.target)?;
            if let Some(r) = d.root.child("location").and_then(|l| l.get("ref")) {
                if hits(r) {
                    let n = d.root.get("name").unwrap_or("").to_string();
                    return Ok(Some(format!(
                        "a table cannot overlap the pivot table '{n}' ({r})"
                    )));
                }
            }
        }
        Ok(None)
    }

    /// The `create_table` op (see the module docs). Returns the table's name and range.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn create_table_op(
        &mut self,
        sheet: &str,
        range: &str,
        has_headers: bool,
        name: Option<&str>,
        style: Option<&str>,
        scope: &mut EditScope,
    ) -> EResult<String> {
        let sname = self.sheet(sheet)?.name;
        let part = self.sheet_part(&sname)?;
        let (a, b) = parse_range(&range.to_ascii_uppercase())
            .or_else(|_| parse_range(&format!("{0}:{0}", range.to_ascii_uppercase())))?;
        let (r0, c0, mut r1, c1) = (a.row, a.col, b.row, b.col);
        if let Some(why) = self.table_overlap(&part, (r0, c0, r1, c1))? {
            return Err(format!("{sname}!{range}: {why}"));
        }
        if let Some(why) = self.table_area_refusal(&part, (r0, c0, r1, c1))? {
            return Err(format!("{sname}!{range}: {why}"));
        }
        let mut heads: Vec<(u32, u32, CellValue, Option<u32>)> = vec![];
        if has_headers {
            if r1 == r0 {
                let free = {
                    let d = self.doc(&part)?;
                    !(c0..=c1).any(|c| has_content(&d.root, r0 + 1, c))
                };
                if !free {
                    return Err(format!(
                        "{sname}!{range}: a table needs a data row under its headers"
                    ));
                }
                r1 += 1;
            }
            let sst = self.shared_texts()?;
            let d = self.doc(&part)?;
            let mut cells = vec![];
            for c in c0..=c1 {
                let cell = find_cell(&d.root, r0, c);
                let plain = cell.is_some_and(|x| {
                    x.child("f").is_none() && matches!(x.get("t"), Some("s" | "str" | "inlineStr"))
                });
                let text = cell
                    .map(|x| match super::inspect::cell_value(x, &sst) {
                        serde_json::Value::String(s) => s,
                        serde_json::Value::Null => String::new(),
                        serde_json::Value::Number(n) => match n.as_f64() {
                            Some(f) if f.fract() == 0.0 && f.abs() < 1e15 => {
                                format!("{}", f as i64)
                            }
                            _ => n.to_string(),
                        },
                        other => other.to_string(),
                    })
                    .unwrap_or_default()
                    .trim()
                    .to_string();
                cells.push((c, text, plain));
            }
            // Distinct names: filled texts first, then `ColumnN` for the empty ones.
            let mut names: Vec<String> = vec![String::new(); cells.len()];
            for (i, (_, text, _)) in cells.iter().enumerate() {
                if text.is_empty() {
                    continue;
                }
                let mut n = text.clone();
                let mut k = 2;
                while names.iter().any(|x| x.eq_ignore_ascii_case(&n)) {
                    n = format!("{text}{k}");
                    k += 1;
                }
                names[i] = n;
            }
            let empty = names.iter().filter(|n| n.is_empty()).count() as u32;
            let mut fresh = super::table_cols::new_names(&names, empty).into_iter();
            for (i, (c, text, plain)) in cells.into_iter().enumerate() {
                if names[i].is_empty() {
                    names[i] = fresh.next().unwrap_or_default();
                }
                if !plain || names[i] != text {
                    heads.push((r0, c, CellValue::Text(names[i].clone()), None));
                }
            }
        } else {
            let band = format!("{}:{}", cell_name(r0, c0), cell_name(r0, c1));
            self.shift_cells_op(&sname, &band, CellShift::Down, false, false, scope)?;
            r1 += 1;
            for (i, n) in super::table_cols::new_names(&[], c1 - c0 + 1)
                .into_iter()
                .enumerate()
            {
                heads.push((r0, c0 + i as u32, CellValue::Text(n), None));
            }
        }
        let r = format!("{}:{}", cell_name(r0, c0), cell_name(r1, c1));
        if let Some(why) = self.table_overlap(&part, (r0, c0, r1, c1))? {
            return Err(format!("{sname}!{r}: {why}"));
        }
        if !heads.is_empty() {
            for (row, col, _, _) in &heads {
                scope.cell(&sname, *row, *col);
            }
            self.write_cells(&part, &heads)?;
        }
        let t = self.add_table(&part, &r, name, style)?;
        scope.object(&sname, Obj::Tables);
        Ok(format!("{sname}: created table {t} over {r}"))
    }
}

#[cfg(test)]
#[path = "table_create_tests.rs"]
mod tests;
