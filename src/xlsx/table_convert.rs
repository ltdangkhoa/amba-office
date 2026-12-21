//! Excel's Table Design ▸ Convert to Range ([`super::ops::Op::ConvertTableToRange`]; the
//! owner's grid, not in the agents' op table).
//!
//! The table part, its relationship and content type, and the sheet's `tablePart` go; the
//! cells keep their values and formats. Every structured reference to the table, in cell
//! formulas on any sheet, defined names and other tables' formulas, becomes the absolute A1
//! reference it reads (`Sales[Qty]` → `$B$2:$B$4`, `[@Qty]` → `$B2`, with the sheet name from
//! other sheets and in names), as Excel does. A pivot cache built on the table reads its range instead.

use crate::verifier::refs;
use crate::verifier::xml::Node;

use super::scope::{EditScope, Obj};
use super::structured_eval::{resolve_absolute, TableRefs};
use super::{cell_name, rid_attr, EResult, Workbook, WORKBOOK};

impl Workbook {
    /// The `convert_table_to_range` op (see the module docs).
    pub(super) fn convert_table_to_range_op(
        &mut self,
        name: &str,
        scope: &mut EditScope,
    ) -> EResult<String> {
        let t = self.table_at(name)?;
        let (part, tpart) = self.find_table(name)?;
        let (table, display) = {
            let d = self.doc(&tpart)?;
            if d.root.get("tableType").is_some_and(|x| x != "worksheet") {
                return Err(format!(
                    "table '{name}' is linked to a query or an XML map; converting it is not supported"
                ));
            }
            let display = d
                .root
                .get("displayName")
                .or(d.root.get("name"))
                .unwrap_or(name)
                .to_string();
            let tr = TableRefs::parse(&t.sheet, &d.root)
                .ok_or_else(|| format!("table '{name}' has no valid ref"))?;
            (tr, display)
        };
        let tables = [table];
        // Cell formulas on every sheet.
        for s in self.sheets()? {
            if s.part.is_empty() || !self.has_part(&s.part) {
                continue;
            }
            let doc = self.doc(&s.part)?;
            let mut hits = vec![];
            if let Some(sd) = doc.root.child_mut("sheetData") {
                for row in sd.els_mut() {
                    for c in row.els_mut() {
                        let Some(p) = c.get("r").and_then(refs::parse_cell) else {
                            continue;
                        };
                        let Some(f) = c.child_mut("f") else { continue };
                        let text = f.text();
                        let nt = resolve_absolute(&text, &s.name, p.row, p.col, &tables);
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
            // Other tables' calculated and totals formulas.
            for rel in self
                .rels_of(&s.part)?
                .into_iter()
                .filter(|r| r.kind == "table" && r.target != tpart)
            {
                if !self.has_part(&rel.target) {
                    continue;
                }
                let d = self.doc(&rel.target)?;
                let mut changed = false;
                d.root.walk_mut(&mut |x| {
                    if matches!(x.local(), "calculatedColumnFormula" | "totalsRowFormula") {
                        let f = x.text();
                        let nf = resolve_absolute(&f, "", 0, 0, &tables);
                        if nf != f {
                            x.set_text(&nf);
                            changed = true;
                        }
                    }
                });
                if changed {
                    self.touch(&rel.target);
                    scope.object(&s.name, Obj::Tables);
                }
            }
        }
        // Defined names (always with the sheet name).
        let sheets = self.sheets()?;
        let wb = self.doc(WORKBOOK)?;
        let mut names = vec![];
        if let Some(dn) = wb.root.child_mut("definedNames") {
            for e in dn.els_mut() {
                let text = e.text();
                let nt = resolve_absolute(&text, "", 0, 0, &tables);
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
        // Pivot caches on the table read its header and data rows.
        let source = format!(
            "{}:{}",
            cell_name(t.first_row, t.first_col),
            cell_name(t.last_data_row(), t.last_col)
        );
        for rel in self
            .rels_of(WORKBOOK)?
            .into_iter()
            .filter(|r| r.kind == "pivotCacheDefinition")
        {
            if !self.has_part(&rel.target) {
                continue;
            }
            let d = self.doc(&rel.target)?;
            let mut changed = false;
            d.root.walk_mut(&mut |e| {
                if e.local() == "worksheetSource"
                    && e.get("name")
                        .is_some_and(|n| n.eq_ignore_ascii_case(&display))
                {
                    e.remove("name");
                    e.set("ref", &source);
                    e.set("sheet", &t.sheet);
                    changed = true;
                }
            });
            if changed {
                self.touch(&rel.target);
                scope.pivot_caches = true;
            }
        }
        // The table itself.
        let rid = self
            .rels_of(&part)?
            .into_iter()
            .find(|r| r.kind == "table" && r.target == tpart)
            .map(|r| r.id)
            .ok_or_else(|| format!("no Excel table named '{name}'"))?;
        let d = self.doc(&part)?;
        if let Some(tp) = d.root.child_mut("tableParts") {
            tp.children.retain(
                |c| !matches!(c, Node::El(e) if rid_attr(e).as_deref() == Some(rid.as_str())),
            );
            let k = tp.els().count();
            tp.set("count", &k.to_string());
        }
        d.root.children.retain(
            |c| !matches!(c, Node::El(e) if e.local() == "tableParts" && e.els().next().is_none()),
        );
        self.touch(&part);
        self.remove_rel(&part, &rid)?;
        self.remove_part(&tpart)?;
        scope.object(&t.sheet, Obj::Tables);
        let r = format!(
            "{}:{}",
            cell_name(t.first_row, t.first_col),
            cell_name(t.last_row, t.last_col)
        );
        Ok(format!(
            "{}: table {display} converted to the range {r}",
            t.sheet
        ))
    }
}

#[cfg(test)]
#[path = "table_convert_tests.rs"]
mod tests;
