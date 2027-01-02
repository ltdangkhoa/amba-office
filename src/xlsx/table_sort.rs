//! A sort inside an Excel table, as Excel does it (the header filter button's sort, or
//! Data ▸ Sort with the active cell in the table).
//!
//! A sort range with the table's columns that lies inside the table sorts only its data
//! rows: the header row stays (the sort keeps it in place whatever `header` says) and the
//! totals row is never moved. Rows the table's own filter hides stay where they are, like
//! the sheet filter's. A sort of the whole data body writes the table's `<sortState>`
//! (after its `<autoFilter>`), so Excel shows the column's sort arrow and Reapply sorts
//! again.

use crate::opc::insert_ordered;
use crate::verifier::xml::{El, Node};

use super::filter_criteria::NO_COLOR;
use super::sort::{Rect, SortKey};
use super::sort_apply::SortSpec;
use super::{EResult, Workbook};

/// The table a sort works in.
pub(super) struct TableSort {
    /// The table part.
    pub part: String,
    /// The table's data rows (no header, no totals) in its columns.
    pub body: Rect,
    /// The table has its own filter (rows it hides stay in place).
    pub filtered: bool,
}

impl TableSort {
    /// Whether the sort of `spec` covers every data row of the table.
    pub fn whole(&self, spec: &SortSpec) -> bool {
        spec.range.first_row + u32::from(spec.header) == self.body.first_row
            && spec.range.last_row == self.body.last_row
    }
}

impl Workbook {
    /// `spec` fitted to the table it lies in on worksheet `part`, if any: its rows inside the
    /// table's header and data rows (the totals row dropped), the header row kept in place.
    pub(super) fn table_sort_spec(
        &mut self,
        part: &str,
        spec: &SortSpec,
    ) -> EResult<(SortSpec, Option<TableSort>)> {
        let r = spec.range;
        for rel in self
            .rels_of(part)?
            .into_iter()
            .filter(|x| x.kind == "table")
        {
            let d = self.doc(&rel.target)?;
            let Some(t) = d.root.get("ref").and_then(Rect::parse) else {
                continue;
            };
            if r.first_col != t.first_col || r.last_col != t.last_col || !t.covers(&r) {
                continue;
            }
            let count = |k: &str, def: u32| {
                d.root
                    .get(k)
                    .and_then(|v| v.parse::<u32>().ok())
                    .unwrap_or(def)
                    .min(1)
            };
            let header_rows = count("headerRowCount", 1);
            let totals_rows = count("totalsRowCount", 0);
            let body = Rect {
                first_row: t.first_row + header_rows,
                last_row: t.last_row.saturating_sub(totals_rows),
                ..t
            };
            let filtered = header_rows > 0 && d.root.child("autoFilter").is_some();
            let mut fit = spec.clone();
            if header_rows > 0 && r.first_row < body.first_row {
                fit.range.first_row = t.first_row;
                fit.header = true;
            }
            fit.range.last_row = r.last_row.min(body.last_row);
            return Ok((
                fit,
                Some(TableSort {
                    part: rel.target,
                    body,
                    filtered,
                }),
            ));
        }
        Ok((spec.clone(), None))
    }

    /// Writes the table's `<sortState>` for a sort of its data rows by the columns of
    /// `keys`: the data body and a sort condition for each, replacing what it had.
    pub(super) fn write_table_sort_state(
        &mut self,
        t: &TableSort,
        keys: &[SortKey],
    ) -> EResult<()> {
        let formats = keys
            .iter()
            .map(|k| {
                let Some(c) = &k.color else { return Ok(None) };
                let color = (c.color != NO_COLOR).then_some(c.color.as_str());
                self.filter_dxf(c.cell, color).map(Some)
            })
            .collect::<EResult<Vec<_>>>()?;
        let d = self.doc(&t.part)?;
        let root = &mut d.root;
        root.children
            .retain(|n| !matches!(n, Node::El(e) if e.local() == "sortState"));
        if let Some(af) = root.child_mut("autoFilter") {
            af.children
                .retain(|n| !matches!(n, Node::El(e) if e.local() == "sortState"));
        }
        let mut state = El::new("sortState").with_attr("ref", &t.body.to_a1());
        for (key, format) in keys.iter().zip(formats) {
            let mut cond = El::new("sortCondition");
            if key.descending {
                cond.set("descending", "1");
            }
            let col = Rect {
                first_col: key.col,
                last_col: key.col,
                ..t.body
            };
            if let (Some(color), Some(format)) = (&key.color, format) {
                cond.set("sortBy", if color.cell { "cellColor" } else { "fontColor" });
                cond.set("dxfId", &format.to_string());
            }
            cond.set("ref", &col.to_a1());
            state = state.with_child(cond);
        }
        insert_ordered(root, state, &["tableColumns", "tableStyleInfo", "extLst"]);
        self.touch(&t.part);
        Ok(())
    }
}

#[cfg(test)]
#[path = "table_sort_tests.rs"]
mod tests;
