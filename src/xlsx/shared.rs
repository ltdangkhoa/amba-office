//! Shared formulas (`<f t="shared" si=".." ref="..">master</f>` + empty member `<f>`s).
//!
//! Excel stores one master formula per group; members are the master translated by their
//! offset. A structural edit can break that relationship: inserting a row inside the group
//! moves the members below it while a reference to a row above stays put (TASK-412 X14:
//! `I101+F102` instead of `I100+F102`). [`rewrite_formulas`] therefore re-checks each group
//! after the edit and writes explicit per-cell formulas when the group is no longer a
//! translation of one master.

use std::collections::{BTreeMap, HashMap, HashSet};

use crate::verifier::refs::{self, RefEdit};
use crate::verifier::xml::El;

use super::{parse_range, EResult};

/// Maps an old (row, col) of the sheet to its new position; `None` = deleted.
pub type MovePos<'a> = &'a dyn Fn(u32, u32) -> Option<(u32, u32)>;

fn translate(f: &str, from: (u32, u32), to: (u32, u32)) -> String {
    refs::edit_formula(
        f,
        &RefEdit::Translate {
            drow: to.0 as i64 - from.0 as i64,
            dcol: to.1 as i64 - from.1 as i64,
        },
        None,
    )
}

fn pos_of(c: &El) -> Option<(u32, u32)> {
    c.get("r")
        .and_then(refs::parse_cell)
        .map(|r| (r.row, r.col))
}

struct Group {
    master: (u32, u32),
    text: String,
    members: Vec<(u32, u32)>,
}

fn groups(root: &El) -> BTreeMap<String, Group> {
    let mut g: BTreeMap<String, Group> = BTreeMap::new();
    let Some(sd) = root.child("sheetData") else {
        return g;
    };
    for row in sd.els() {
        for c in row.els() {
            let (Some(f), Some(p)) = (c.child("f"), pos_of(c)) else {
                continue;
            };
            if f.get("t") != Some("shared") {
                continue;
            }
            let si = f.get("si").unwrap_or("").to_string();
            let t = f.text();
            match g.get_mut(&si) {
                Some(gr) => gr.members.push(p),
                None if !t.is_empty() => {
                    g.insert(
                        si,
                        Group {
                            master: p,
                            text: t,
                            members: vec![p],
                        },
                    );
                }
                None => {}
            }
        }
    }
    g
}

/// Before cells are overwritten: refuse to break array formulas, and turn a shared group
/// whose master is overwritten into explicit formulas (the members would lose theirs).
pub fn prepare_overwrite(
    doc: &mut crate::verifier::xml::Doc,
    targets: &[(u32, u32)],
) -> EResult<Vec<(u32, u32)>> {
    let mut cleared = vec![];
    let set: HashSet<(u32, u32)> = targets.iter().copied().collect();
    let mut arrays = vec![];
    if let Some(sd) = doc.root.child("sheetData") {
        for row in sd.els() {
            for c in row.els() {
                if let (Some(f), Some(p)) = (c.child("f"), pos_of(c)) {
                    if f.get("t") == Some("array") || f.get("t") == Some("dataTable") {
                        if let Some(r) = f.get("ref") {
                            arrays.push((p, r.to_string(), c.get("cm").is_some()));
                        }
                    }
                }
            }
        }
    }
    for (master, r, dynamic) in arrays {
        let (a, b) = parse_range(&r)?;
        if a == b {
            continue;
        }
        if dynamic {
            // A dynamic array (F-spill) lets its spilled cells be typed over (the anchor
            // then shows #SPILL!); rewriting the anchor drops the values it spilled.
            if set.contains(&master) {
                for row in a.row..=b.row {
                    for col in a.col..=b.col {
                        if (row, col) != master
                            && !set.contains(&(row, col))
                            && super::spill::clear_cell(&mut doc.root, row, col)
                        {
                            cleared.push((row, col));
                        }
                    }
                }
            }
            continue;
        }
        if let Some(t) = set
            .iter()
            .find(|(row, col)| (a.row..=b.row).contains(row) && (a.col..=b.col).contains(col))
        {
            return Err(format!(
                "{} is part of the array formula in {r} (anchored at {}); clear or rewrite the whole array range instead",
                super::cell_name(t.0, t.1),
                super::cell_name(master.0, master.1)
            ));
        }
    }
    let hit: Vec<String> = groups(&doc.root)
        .into_iter()
        .filter(|(_, g)| set.contains(&g.master) && g.members.len() > 1)
        .map(|(si, _)| si)
        .collect();
    if !hit.is_empty() {
        let identity = |r: u32, c: u32| Some((r, c));
        let plan = plan_groups(
            &doc.root,
            &RefEdit::Translate { drow: 0, dcol: 0 },
            None,
            &identity,
            &hit.into_iter().collect(),
        );
        apply_plan(&mut doc.root, &plan);
    }
    Ok(cleared)
}

/// Turns every shared group with a cell where `inside` holds into explicit per-cell
/// formulas (the owner's sort moves those cells one by one). Returns whether anything changed.
pub fn unshare_where(root: &mut El, inside: &dyn Fn(u32, u32) -> bool) -> bool {
    let hit: HashSet<String> = groups(root)
        .into_iter()
        .filter(|(_, g)| g.members.iter().any(|&(r, c)| inside(r, c)))
        .map(|(si, _)| si)
        .collect();
    if hit.is_empty() {
        return false;
    }
    let identity = |r: u32, c: u32| Some((r, c));
    let plan = plan_groups(
        root,
        &RefEdit::Translate { drow: 0, dcol: 0 },
        None,
        &identity,
        &hit,
    );
    apply_plan(root, &plan)
}

/// What a cell's `<f>` becomes.
enum NewF {
    /// Explicit (unshared) formula text.
    Explicit(String),
    /// Shared master: text and new `ref`.
    Master(String, String),
    /// Shared member (empty `<f>`), unchanged.
    Member,
}

/// New formula of every shared-group cell, keyed by old position. `force` lists groups
/// that must become explicit formulas regardless of consistency.
fn plan_groups(
    root: &El,
    edit: &RefEdit,
    ctx: Option<&str>,
    mv: MovePos,
    force: &HashSet<String>,
) -> HashMap<(u32, u32), NewF> {
    let mut out = HashMap::new();
    for (si, g) in groups(root) {
        // (old position, new position, edited formula) of each member that survives.
        type Member = ((u32, u32), (u32, u32), String);
        let mut surviving: Vec<Member> = vec![];
        for &p in &g.members {
            let Some(q) = mv(p.0, p.1) else { continue };
            let edited = refs::edit_formula(&translate(&g.text, g.master, p), edit, ctx);
            surviving.push((p, q, edited));
        }
        let Some((m_old, m_new, m_text)) = surviving.first().cloned() else {
            continue;
        };
        let consistent = !force.contains(&si)
            && surviving
                .iter()
                .all(|(_, q, t)| translate(&m_text, m_new, *q) == *t);
        if consistent {
            let (mut r0, mut c0, mut r1, mut c1) = (u32::MAX, u32::MAX, 0, 0);
            for (_, q, _) in &surviving {
                r0 = r0.min(q.0);
                c0 = c0.min(q.1);
                r1 = r1.max(q.0);
                c1 = c1.max(q.1);
            }
            let rf = if (r0, c0) == (r1, c1) {
                super::cell_name(r0, c0)
            } else {
                format!("{}:{}", super::cell_name(r0, c0), super::cell_name(r1, c1))
            };
            out.insert(m_old, NewF::Master(m_text, rf));
            for (p, _, _) in surviving.iter().skip(1) {
                out.insert(*p, NewF::Member);
            }
        } else {
            for (p, _, t) in surviving {
                out.insert(p, NewF::Explicit(t));
            }
        }
    }
    out
}

fn apply_plan(root: &mut El, plan: &HashMap<(u32, u32), NewF>) -> bool {
    let mut changed = false;
    let Some(sd) = root.child_mut("sheetData") else {
        return false;
    };
    for row in sd.els_mut() {
        for c in row.els_mut() {
            let Some(p) = pos_of(c) else { continue };
            let Some(nf) = plan.get(&p) else { continue };
            let Some(f) = c.child_mut("f") else { continue };
            let before = format!("{:?}{:?}", f.attrs, f.children);
            match nf {
                NewF::Explicit(t) => {
                    for a in ["t", "si", "ref"] {
                        f.remove(a);
                    }
                    f.set_text(t);
                }
                NewF::Master(t, rf) => {
                    f.set_text(t);
                    f.set("ref", rf);
                }
                NewF::Member => {
                    f.remove("ref");
                    f.children.clear();
                }
            }
            changed |= before != format!("{:?}{:?}", f.attrs, f.children);
        }
    }
    changed
}

/// Rewrite every cell formula of one worksheet for a structural edit, before its cells
/// move. `ctx` is this sheet's name, `on_sheet` whether the edit moves this sheet's cells
/// (array ranges follow). Returns whether anything changed.
pub fn rewrite_formulas(
    root: &mut El,
    edit: &RefEdit,
    ctx: &str,
    on_sheet: bool,
    mv: MovePos,
) -> bool {
    let plan = plan_groups(root, edit, Some(ctx), mv, &HashSet::new());
    let mut changed = apply_plan(root, &plan);
    let Some(sd) = root.child_mut("sheetData") else {
        return changed;
    };
    for row in sd.els_mut() {
        for c in row.els_mut() {
            let Some(p) = pos_of(c) else { continue };
            if plan.contains_key(&p) {
                continue;
            }
            let Some(f) = c.child_mut("f") else { continue };
            let t = f.text();
            if !t.is_empty() {
                let n = refs::edit_formula(&t, edit, Some(ctx));
                if n != t {
                    f.set_text(&n);
                    changed = true;
                }
            }
            if on_sheet && matches!(f.get("t"), Some("array") | Some("dataTable")) {
                if let Some(r) = f.get("ref").map(String::from) {
                    let n = refs::edit_area(&r, edit, true);
                    if n != r {
                        f.set("ref", &n);
                        changed = true;
                    }
                }
            }
        }
    }
    changed
}

/// Explicit formula text of a cell (shared members expanded), for inspection and recalc.
pub fn expanded_formulas(root: &El) -> HashMap<(u32, u32), String> {
    let g = groups(root);
    let mut out = HashMap::new();
    let Some(sd) = root.child("sheetData") else {
        return out;
    };
    for row in sd.els() {
        for c in row.els() {
            let (Some(f), Some(p)) = (c.child("f"), pos_of(c)) else {
                continue;
            };
            let t = f.text();
            if f.get("t") == Some("shared") {
                if let Some(gr) = f.get("si").and_then(|si| g.get(si)) {
                    out.insert(
                        p,
                        if p == gr.master {
                            gr.text.clone()
                        } else {
                            translate(&gr.text, gr.master, p)
                        },
                    );
                }
            } else if !t.is_empty() {
                out.insert(p, t);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::verifier::refs::Axis;
    use crate::verifier::xml;

    fn sheet(cells: &str) -> El {
        xml::parse(format!("<worksheet><sheetData>{cells}</sheetData></worksheet>").as_bytes())
            .unwrap()
            .root
    }

    #[test]
    fn insert_inside_running_total_unshares_the_group() {
        // I3:I5 = I2+F3, I3+F4, I4+F5 (shared). Insert one row before row 4 (0-based 3).
        let mut root = sheet(
            r#"<row r="3"><c r="I3"><f t="shared" si="1" ref="I3:I5">I2+F3</f></c></row><row r="4"><c r="I4"><f t="shared" si="1"/></c></row><row r="5"><c r="I5"><f t="shared" si="1"/></c></row>"#,
        );
        let e = RefEdit::Insert {
            sheet: "L".into(),
            axis: Axis::Row,
            at: 3,
            n: 1,
        };
        let mv = |r: u32, c: u32| Some((if r >= 3 { r + 1 } else { r }, c));
        assert!(rewrite_formulas(&mut root, &e, "L", true, &mv));
        let f = expanded_formulas(&root);
        assert_eq!(f[&(2, 8)], "I2+F3");
        // Keys are positions before the move. I4 (→ I5) keeps I3 (above the insert), F4 → F5;
        // I5 (→ I6) references I4 → I5 and F5 → F6.
        assert_eq!(f[&(3, 8)], "I3+F5");
        assert_eq!(f[&(4, 8)], "I5+F6");
    }

    #[test]
    fn consistent_group_stays_shared() {
        let mut root = sheet(
            r#"<row r="2"><c r="H2"><f t="shared" si="0" ref="H2:H3">F2*Tax_Rate</f></c></row><row r="3"><c r="H3"><f t="shared" si="0"/></c></row>"#,
        );
        let e = RefEdit::Insert {
            sheet: "L".into(),
            axis: Axis::Row,
            at: 0,
            n: 2,
        };
        let mv = |r: u32, c: u32| Some((r + 2, c));
        rewrite_formulas(&mut root, &e, "L", true, &mv);
        let sd = root.child("sheetData").unwrap();
        let master = sd
            .els()
            .next()
            .unwrap()
            .els()
            .next()
            .unwrap()
            .child("f")
            .unwrap();
        assert_eq!(master.text(), "F4*Tax_Rate");
        assert_eq!(master.get("ref"), Some("H4:H5"));
        assert_eq!(master.get("t"), Some("shared"));
    }

    #[test]
    fn overwriting_a_master_keeps_member_formulas() {
        let mut doc = xml::parse(
            br#"<worksheet><sheetData><row r="2"><c r="H2"><f t="shared" si="0" ref="H2:H3">F2*2</f></c></row><row r="3"><c r="H3"><f t="shared" si="0"/></c></row></sheetData></worksheet>"#,
        )
        .unwrap();
        prepare_overwrite(&mut doc, &[(1, 7)]).unwrap();
        assert_eq!(expanded_formulas(&doc.root)[&(2, 7)], "F3*2");
        let arr = br#"<worksheet><sheetData><row r="4"><c r="B4"><f t="array" ref="B4:B7">SUM(A1:A2)</f></c></row></sheetData></worksheet>"#;
        let mut doc = xml::parse(arr).unwrap();
        assert!(prepare_overwrite(&mut doc, &[(5, 1)])
            .unwrap_err()
            .contains("array formula"));
    }
}
