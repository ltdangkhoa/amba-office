//! Deleting every row or every column of a sheet, as Excel does on a whole-sheet selection:
//! one edit that empties the sheet instead of a million row deletions. Cells, merges, rules,
//! notes and threads, hyperlinks, tables, the drawings anchored to cells, and every row and
//! column format and size go; references to the sheet's cells become `#REF!` (refused unless
//! `allow_ref_errors`, as for any delete). The cost follows the sheet's content, not its size.

use crate::verifier::refs::{Axis, RefEdit};
use crate::verifier::xml::{El, Node};

use super::axis_format::{LAST_COL, LAST_ROW};
use super::{EResult, Workbook};

/// Whether deleting `n` rows/columns from 0-based `at` on `axis` covers the whole sheet.
pub fn covers_sheet(axis: Axis, at: u32, n: u32) -> bool {
    let last = if axis == Axis::Row {
        LAST_ROW
    } else {
        LAST_COL
    };
    at == 0 && n > last
}

/// The relationship ids (`r:id`, `r:embed`, `r:link`) an element and its children name.
fn rel_ids(e: &El, out: &mut Vec<String>) {
    for (k, v) in &e.attrs {
        if [":id", ":embed", ":link"].iter().any(|s| k.ends_with(s)) {
            out.push(v.clone());
        }
    }
    for c in e.els() {
        rel_ids(c, out);
    }
}

impl Workbook {
    /// Empties sheet `sheet` (see the module docs); returns the structural edit it made and
    /// whether drawings went, for the edit scope.
    pub fn clear_sheet(&mut self, sheet: &str, allow_ref_errors: bool) -> EResult<(RefEdit, bool)> {
        let name = self.sheet(sheet)?.name;
        let part = self.sheet_part(&name)?;
        let drawings = self.drop_cell_anchors(&part)?;
        // Every column deleted: tables lose all their columns and go with their structured
        // references, which a row deletion through a header would refuse.
        let edit = RefEdit::Delete {
            sheet: name,
            axis: Axis::Col,
            at: 0,
            n: LAST_COL + 1,
        };
        self.structural(&edit, allow_ref_errors)?;
        let d = self.doc(&part)?;
        if let Some(sd) = d.root.child_mut("sheetData") {
            sd.children.clear();
        }
        d.root
            .children
            .retain(|n| !matches!(n, Node::El(e) if matches!(e.local(), "cols" | "rowBreaks")));
        super::cells::update_dimension(d);
        self.touch(&part);
        Ok((edit, drawings))
    }

    /// Removes the pictures, shapes and charts anchored to cells of worksheet `part`
    /// (absolute anchors stay), with the relationships and chart parts only they used; true
    /// when any went.
    fn drop_cell_anchors(&mut self, part: &str) -> EResult<bool> {
        let mut any = false;
        for rel in self.rels_of(part)? {
            if rel.kind != "drawing" {
                continue;
            }
            let target = rel.target.clone();
            let (dropped, kept) = {
                let d = self.doc(&target)?;
                let (mut dropped, mut kept) = (vec![], vec![]);
                d.root.children.retain(|n| {
                    let Node::El(e) = n else { return true };
                    let cell = matches!(e.local(), "twoCellAnchor" | "oneCellAnchor");
                    rel_ids(e, if cell { &mut dropped } else { &mut kept });
                    !cell
                });
                (dropped, kept)
            };
            if dropped.is_empty() {
                continue;
            }
            any = true;
            self.touch(&target);
            for r in self.rels_of(&target)? {
                if !dropped.contains(&r.id) || kept.contains(&r.id) {
                    continue;
                }
                self.remove_rel(&target, &r.id)?;
                if r.kind == "chart" && !r.external && self.has_part(&r.target) {
                    for cr in self.rels_of(&r.target)? {
                        if !cr.external && self.has_part(&cr.target) && cr.kind != "image" {
                            self.remove_part(&cr.target)?;
                        }
                    }
                    self.remove_part(&r.target)?;
                }
            }
        }
        Ok(any)
    }
}

#[cfg(test)]
#[path = "clear_sheet_tests.rs"]
mod tests;
