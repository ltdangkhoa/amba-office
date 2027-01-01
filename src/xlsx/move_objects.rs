//! What moves with the cells of a cut and paste besides references, as in Excel:
//!
//! - conditional formats and validations (x14 ones too): their ranges follow the cells, split
//!   where they only partly overlap the cut, and lose the pasted-over cells; formulas follow
//!   [`refs::move_objects`] (a moved part keeps pointing at the same cells, a part left behind
//!   is re-expressed for its new top-left). A move to another sheet leaves a copy there; a
//!   split on one sheet becomes two objects, the moved part a copy anchored on its
//!   own top-left, its rules ranked right after the originals (priorities renumbered, dxf ids
//!   shared, x14 rule ids made fresh);
//! - comments (legacy notes with their VML shape, threaded comments) and hyperlinks anchored
//!   in the cut; the pasted-over cells lose theirs;
//! - a table wholly inside the cut (`ref`, autoFilter, sort state).
//!
//! Refused, with Excel's reasons: a cut that covers part of a table (`cut refused [table]`),
//! and moving notes, tables or x14 objects to another sheet (`cut refused [sheet]`). Arrays:
//! see `move_arrays.rs`.

use crate::verifier::refs::move_objects::{object, Move, Rect};
use crate::verifier::refs::RefEdit;
use crate::verifier::xml::{El, Node};

use super::objects::AFTER_CF;
use super::{insert_ordered, EResult, Workbook};

/// One planned object: its part, its path of child indices under the sheet root, what
/// replaces it (`None` removes) and an x14 copy to insert right after it.
type ObjectEdit = (String, Vec<usize>, Option<El>, Option<El>);

/// Objects to replace, and copies added to the destination sheet (the object's own sheet
/// for the moved part of a split).
pub(super) struct CutPlan {
    arrays: arrays::Carried,
    edits: Vec<ObjectEdit>,
    cf_copies: Vec<El>,
    dv_copies: Vec<El>,
    /// Whether a split on one sheet added conditional-format rules (priorities renumbered).
    renumber: bool,
}

/// A deterministic new id for a copied x14 rule (`{GUID}`), the same for both halves of a
/// rule (the main `cfRule`'s `x14:id` and the `x14:cfRule/@id`).
fn fresh_id(old: &str) -> String {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    ("amba-cut-copy", old).hash(&mut h);
    let x = format!(
        "{:016X}{:016X}",
        h.finish(),
        h.finish().rotate_left(29) ^ 0x9E37_79B9_7F4A_7C15
    );
    format!(
        "{{{}-{}-{}-{}-{}}}",
        &x[0..8],
        &x[8..12],
        &x[12..16],
        &x[16..20],
        &x[20..32]
    )
}

/// `copy` with fresh x14 rule ids, so a copy and its original do not share one.
fn fresh_ids(mut copy: El) -> El {
    copy.walk_mut(&mut |e| {
        if e.local() == "cfRule" {
            if let Some(id) = e.get("id").map(fresh_id) {
                e.set("id", &id);
            }
        } else if e.local() == "id" && e.els().next().is_none() {
            let t = e.text();
            if t.starts_with('{') {
                e.set_text(&fresh_id(&t));
            }
        }
    });
    copy
}

/// Renumbers the conditional-format rules of a sheet 1, 2, … by (priority, document order):
/// a copy that kept its original's priority ranks right after it, the rest keep their order.
pub(super) fn renumber_priorities(root: &mut El) {
    let mut ps = Vec::new();
    root.walk(&mut |e| {
        if e.local() == "cfRule" {
            if let Some(p) = e.get("priority").and_then(|p| p.parse::<i64>().ok()) {
                ps.push(p);
            }
        }
    });
    let mut order: Vec<usize> = (0..ps.len()).collect();
    order.sort_by_key(|&i| (ps[i], i));
    let mut rank = vec![0; ps.len()];
    for (r, i) in order.into_iter().enumerate() {
        rank[i] = r + 1;
    }
    let mut n = 0;
    root.walk_mut(&mut |e| {
        if e.local() == "cfRule"
            && e.get("priority")
                .and_then(|p| p.parse::<i64>().ok())
                .is_some()
        {
            e.set("priority", &rank[n].to_string());
            n += 1;
        }
    });
}

fn refused(tag: &str, msg: String) -> String {
    format!("cut refused [{tag}]: {msg}")
}

const FORMULA: [&str; 4] = ["formula", "formula1", "formula2", "f"];

fn is_object(e: &El) -> bool {
    matches!(e.local(), "conditionalFormatting" | "dataValidation") && sqref_of(e).is_some()
}

fn sqref_of(e: &El) -> Option<String> {
    e.get("sqref")
        .map(String::from)
        .or_else(|| e.child("sqref").map(|s| s.text()))
}

/// Paths of the conditional formats and validations under `e` (cells are skipped).
fn object_paths(e: &El, path: &mut Vec<usize>, out: &mut Vec<Vec<usize>>) {
    for (i, n) in e.children.iter().enumerate() {
        let Node::El(c) = n else { continue };
        if c.local() == "sheetData" {
            continue;
        }
        path.push(i);
        if is_object(c) {
            out.push(path.clone());
        } else {
            object_paths(c, path, out);
        }
        path.pop();
    }
}

fn at<'a>(e: &'a El, path: &[usize]) -> Option<&'a El> {
    path.iter().try_fold(e, |e, i| match e.children.get(*i) {
        Some(Node::El(c)) => Some(c),
        _ => None,
    })
}

fn at_mut<'a>(e: &'a mut El, path: &[usize]) -> Option<&'a mut El> {
    path.iter()
        .try_fold(e, |e, i| match e.children.get_mut(*i) {
            Some(Node::El(c)) => Some(c),
            _ => None,
        })
}

/// `o` with range `sqref` and its formulas mapped by `f`.
fn rewrite(o: &El, sqref: &str, f: &dyn Fn(&str) -> String) -> El {
    let mut n = o.clone();
    if n.get("sqref").is_some() {
        n.set("sqref", sqref);
    } else if let Some(s) = n.child_mut("sqref") {
        s.set_text(sqref);
    }
    n.walk_mut(&mut |e| {
        if FORMULA.contains(&e.local()) && e.els().next().is_none() {
            let t = e.text();
            if !t.is_empty() {
                e.set_text(&f(&t));
            }
        }
    });
    n
}

/// Drops containers a removal left empty and keeps `dataValidations/@count` right.
fn prune(e: &mut El) {
    for n in e.children.iter_mut() {
        if let Node::El(c) = n {
            if c.local() != "sheetData" {
                prune(c);
            }
        }
    }
    e.children.retain(|n| {
        let Node::El(c) = n else { return true };
        let empty = c.els().next().is_none();
        !(empty
            && matches!(
                c.local(),
                "dataValidations" | "conditionalFormattings" | "ext" | "extLst"
            ))
    });
    if e.local() == "dataValidations" && e.get("count").is_some() {
        let n = e.els().count();
        e.set("count", &n.to_string());
    }
}

impl Workbook {
    fn part_tables(&mut self, part: &str) -> EResult<Vec<(String, String, Rect)>> {
        let mut out = Vec::new();
        for rel in self
            .rels_of(part)?
            .into_iter()
            .filter(|r| r.kind == "table" && !r.external)
        {
            let d = self.doc(&rel.target)?;
            let name = d
                .root
                .get("displayName")
                .or(d.root.get("name"))
                .unwrap_or("")
                .to_string();
            if let Some(r) = d.root.get("ref").and_then(Rect::parse) {
                out.push((rel.target.clone(), name, r));
            }
        }
        Ok(out)
    }

    /// Refusals and the moved objects, from the workbook before its references are rewritten.
    pub(super) fn plan_cut(&mut self, edit: &RefEdit) -> EResult<CutPlan> {
        let mv = Move::of(edit).ok_or("not a move")?;
        let (src_part, dest_part) = (self.sheet_part(mv.sheet)?, self.sheet_part(mv.to_sheet)?);
        let cross = !mv.same_sheet();
        let tables = self.part_tables(&src_part)?;
        let moving = tables.iter().filter(|t| t.2.inside(&mv.src)).count();
        if let Some(t) = tables.iter().find(|t| t.2.splits(&mv.src)) {
            return Err(refused(
                "table",
                format!(
                    "{} covers part of the table {}; cut the whole table, or copy instead",
                    mv.src.a1(),
                    t.1
                ),
            ));
        }
        if moving > 0 {
            if cross {
                return Err(refused(
                    "sheet",
                    format!(
                        "{} holds a table; tables move within their sheet only",
                        mv.src.a1()
                    ),
                ));
            }
            if let Some(t) = self
                .part_tables(&dest_part)?
                .iter()
                .find(|t| !t.2.inside(&mv.src) && t.2.meets(&mv.dest))
            {
                return Err(refused(
                    "table",
                    format!("a moved table cannot land on the table {}", t.1),
                ));
            }
        }
        if cross && self.cut_has_notes(&src_part, &mv)? {
            return Err(refused(
                "sheet",
                format!(
                    "{} holds notes or comments; they move within their sheet only",
                    mv.src.a1()
                ),
            ));
        }
        let arrays = self.plan_arrays(edit, &src_part, &dest_part)?;
        let mut plan = CutPlan {
            arrays,
            edits: Vec::new(),
            cf_copies: Vec::new(),
            dv_copies: Vec::new(),
            renumber: false,
        };
        let parts = if cross {
            vec![(src_part, mv.sheet), (dest_part, mv.to_sheet)]
        } else {
            vec![(src_part, mv.sheet)]
        };
        for (part, sheet) in parts {
            let d = self.doc(&part)?;
            let mut paths = Vec::new();
            object_paths(&d.root, &mut Vec::new(), &mut paths);
            for path in paths {
                let Some(o) = at(&d.root, &path) else {
                    continue;
                };
                let Some(sq) = sqref_of(o) else { continue };
                let Some(m) = object(&sq, sheet, edit) else {
                    continue;
                };
                let new_sq = m.sqref();
                let new = (!new_sq.is_empty()).then(|| rewrite(o, &new_sq, &|f| m.formula(f)));
                let mut after = None;
                if let Some(cs) = m.copy_sqref() {
                    let in_ext = o.get("sqref").is_none();
                    let x14 = in_ext
                        || o.child("extLst").is_some()
                        || o.els().any(|r| r.child("extLst").is_some());
                    if x14 && !m.copy_on_same_sheet() {
                        return Err(refused("sheet", format!("{} has data bars or other Excel 2010 formats; they move within their sheet only", mv.src.a1())));
                    }
                    let copy = fresh_ids(rewrite(o, &cs, &|f| m.copy_formula(f)));
                    let cf = o.local() == "conditionalFormatting";
                    plan.renumber |= cf && m.copy_on_same_sheet();
                    match (in_ext, cf) {
                        // An x14 object goes next to its original, in the same extension list.
                        (true, _) => after = Some(copy),
                        (false, true) => plan.cf_copies.push(copy),
                        (false, false) => plan.dv_copies.push(copy),
                    }
                }
                plan.edits.push((part.clone(), path, new, after));
            }
        }
        Ok(plan)
    }

    /// Writes the planned objects over the rewritten references, then moves tables,
    /// comments, hyperlinks and arrays; returns the destination cells the arrays wrote.
    pub(super) fn finish_cut(
        &mut self,
        edit: &RefEdit,
        mut plan: CutPlan,
    ) -> EResult<Vec<(u32, u32)>> {
        let mv = Move::of(edit).ok_or("not a move")?;
        let (src_part, dest_part) = (self.sheet_part(mv.sheet)?, self.sheet_part(mv.to_sheet)?);
        // Deepest and last first, so the paths of the others stay valid.
        plan.edits.sort_by(|a, b| (&b.0, &b.1).cmp(&(&a.0, &a.1)));
        let mut touched: Vec<String> = Vec::new();
        for (part, path, new, after) in plan.edits {
            let d = self.doc(&part)?;
            match new {
                Some(n) => {
                    if let Some(o) = at_mut(&mut d.root, &path) {
                        *o = n;
                    }
                    // Later siblings were handled already, so inserting here moves no path.
                    if let (Some(c), Some((last, parent))) = (after, path.split_last()) {
                        if let Some(p) = at_mut(&mut d.root, parent) {
                            p.children.insert(*last + 1, Node::El(c));
                        }
                    }
                }
                None => {
                    let (last, parent) = path.split_last().expect("object path");
                    if let Some(p) = at_mut(&mut d.root, parent) {
                        p.children.remove(*last);
                    }
                }
            }
            if !touched.contains(&part) {
                touched.push(part);
            }
        }
        for part in &touched {
            prune(&mut self.doc(part)?.root);
            self.touch(part);
        }
        if plan.renumber {
            // A split on one sheet: its copies keep the original priorities, ranked after them.
            let d = self.doc(&src_part)?;
            for cf in plan.cf_copies.drain(..) {
                insert_ordered(&mut d.root, cf, AFTER_CF);
            }
            renumber_priorities(&mut d.root);
            self.touch(&src_part);
        }
        self.add_cut_copies(&dest_part, plan.cf_copies, plan.dv_copies)?;
        if mv.same_sheet() {
            self.move_tables(&src_part, &mv)?;
        }
        self.move_notes(&src_part, &dest_part, &mv)?;
        self.carry_arrays(&mv, &src_part, &dest_part, plan.arrays)
    }

    fn add_cut_copies(&mut self, part: &str, cfs: Vec<El>, dvs: Vec<El>) -> EResult<()> {
        if cfs.is_empty() && dvs.is_empty() {
            return Ok(());
        }
        let d = self.doc(part)?;
        let mut prio = Self::max_cf_priority(&d.root);
        for mut cf in cfs {
            for r in cf.els_mut().filter(|r| r.local() == "cfRule") {
                prio += 1;
                r.set("priority", &prio.to_string());
            }
            insert_ordered(&mut d.root, cf, AFTER_CF);
        }
        if !dvs.is_empty() {
            if d.root.child("dataValidations").is_none() {
                insert_ordered(
                    &mut d.root,
                    El::new("dataValidations").with_attr("count", "0"),
                    &AFTER_CF[1..],
                );
            }
            let list = d
                .root
                .child_mut("dataValidations")
                .expect("dataValidations");
            list.children.extend(dvs.into_iter().map(Node::El));
            let n = list.els().count();
            list.set("count", &n.to_string());
        }
        self.touch(part);
        Ok(())
    }

    /// A table wholly inside the cut follows it (same sheet; see [`Workbook::plan_cut`]).
    fn move_tables(&mut self, part: &str, mv: &Move<'_>) -> EResult<()> {
        for (target, _, r) in self.part_tables(part)? {
            if !r.inside(&mv.src) {
                continue;
            }
            let d = self.doc(&target)?;
            let shift = |v: &str| Rect::parse(v).map(|r| r.shift(mv.drow, mv.dcol).a1());
            d.root.walk_mut(&mut |e| {
                if matches!(
                    e.local(),
                    "table" | "autoFilter" | "sortState" | "sortCondition"
                ) {
                    if let Some(n) = e.get("ref").and_then(shift) {
                        e.set("ref", &n);
                    }
                }
            });
            self.touch(&target);
        }
        Ok(())
    }
}

#[path = "move_arrays.rs"]
mod arrays;
#[path = "move_notes.rs"]
mod notes;

#[cfg(test)]
#[path = "move_objects_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "move_split_tests.rs"]
mod split_tests;

#[cfg(test)]
#[path = "move_spill_tests.rs"]
mod spill_tests;
