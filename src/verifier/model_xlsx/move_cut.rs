//! The verifier's replay of a cut and paste ([`RefEdit::Move`], F-x-cut2): conditional
//! formats, validations, x14 objects, comments and tables follow the cells by the rules of
//! [`refs::move_objects`], computed from the original model before the generic pass of
//! [`Workbook::apply_edit`] and written over its result afterwards.

use super::{edit_cf_formulas, edit_dv_formulas, norm_formula, Workbook};
use crate::verifier::refs::move_objects::{object, Move, Rect};
use crate::verifier::refs::RefEdit;

/// Rebuilds a comment or table line around a moved range.
type Rebuild<'a> = Box<dyn Fn(&str) -> String + 'a>;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Fam {
    Cf,
    Dv,
    Ext,
    Comment,
    Table,
}

enum Entry {
    Text(String),
    Ext((String, String, String)),
    /// The kept part and the moved part's copy of a split x14 object.
    ExtSplit((String, String, String), (String, String, String)),
}

/// Entries to replace (`None` removes) and entries added to a sheet (the destination sheet,
/// or the object's own sheet for the moved part of a split, F-x-cut3). An x14 object's copy
/// on its own sheet goes right after it ([`Entry::ExtSplit`]), as the engine places it.
pub(super) struct Plan {
    sets: Vec<(usize, Fam, usize, Option<Entry>)>,
    adds: Vec<(usize, Fam, Entry)>,
}

fn sqref_of(c: &str) -> Option<(&str, &str)> {
    c.split_once(" type=").filter(|_| !c.starts_with("ext:"))
}

pub(super) fn plan(wb: &Workbook, edit: &RefEdit) -> Option<Plan> {
    let mv = Move::of(edit)?;
    let dest = wb.sheets.iter().position(|s| mv.on_dest(&s.name));
    let mut p = Plan {
        sets: Vec::new(),
        adds: Vec::new(),
    };
    for (si, sh) in wb.sheets.iter().enumerate() {
        if !mv.on_src(&sh.name) && !mv.on_dest(&sh.name) {
            continue;
        }
        for (i, c) in sh.cond_formats.iter().enumerate() {
            let Some((sq, rest)) = sqref_of(c) else {
                continue;
            };
            let Some(o) = object(sq, &sh.name, edit) else {
                continue;
            };
            let entry = |sq: String, f: &dyn Fn(&str) -> String| {
                edit_cf_formulas(&format!("{sq} type={rest}"), &|x| norm_formula(&f(x)))
            };
            let s = o.sqref();
            p.sets.push((
                si,
                Fam::Cf,
                i,
                (!s.is_empty()).then(|| Entry::Text(entry(s, &|x| o.formula(x)))),
            ));
            if let (Some(cs), Some(d)) = (o.copy_sqref(), dest) {
                p.adds
                    .push((d, Fam::Cf, Entry::Text(entry(cs, &|x| o.copy_formula(x)))));
            }
        }
        for (i, v) in sh.validations.iter().enumerate() {
            let Some((sq, rest)) = v.split_once(' ') else {
                continue;
            };
            let Some(o) = object(sq, &sh.name, edit) else {
                continue;
            };
            let entry = |sq: String, f: &dyn Fn(&str) -> String| {
                edit_dv_formulas(&format!("{sq} {rest}"), &|x| norm_formula(&f(x)))
            };
            let s = o.sqref();
            p.sets.push((
                si,
                Fam::Dv,
                i,
                (!s.is_empty()).then(|| Entry::Text(entry(s, &|x| o.formula(x)))),
            ));
            if let (Some(cs), Some(d)) = (o.copy_sqref(), dest) {
                p.adds
                    .push((d, Fam::Dv, Entry::Text(entry(cs, &|x| o.copy_formula(x)))));
            }
        }
        for (i, x) in sh.ext_refs.iter().enumerate() {
            let Some(o) = object(&x.2, &sh.name, edit) else {
                continue;
            };
            let s = o.sqref();
            let kept = (!s.is_empty()).then(|| (x.0.clone(), o.formula(&x.1), s));
            match (o.copy_sqref(), dest) {
                (Some(cs), Some(d)) => {
                    let copy = (x.0.clone(), o.copy_formula(&x.1), cs);
                    match kept {
                        Some(k) if o.copy_on_same_sheet() => {
                            p.sets
                                .push((si, Fam::Ext, i, Some(Entry::ExtSplit(k, copy))))
                        }
                        k => {
                            p.sets.push((si, Fam::Ext, i, k.map(Entry::Ext)));
                            p.adds.push((d, Fam::Ext, Entry::Ext(copy)));
                        }
                    }
                }
                _ => p.sets.push((si, Fam::Ext, i, kept.map(Entry::Ext))),
            }
        }
        let place = |r: &str| Rect::parse(r).and_then(|r| mv.place(&sh.name, r));
        let cross = !mv.same_sheet();
        for (fam, list) in [(Fam::Comment, &sh.comments), (Fam::Table, &sh.tables)] {
            for (i, c) in list.iter().enumerate() {
                let (r, rebuild): (&str, Rebuild) = match fam {
                    Fam::Comment => match c.split_once(": ") {
                        Some((r, t)) => (r, Box::new(move |n: &str| format!("{n}: {t}"))),
                        None => continue,
                    },
                    _ => match c
                        .split_once(" ref=")
                        .and_then(|(h, rest)| rest.split_once(' ').map(|(a, t)| (h, a, t)))
                    {
                        Some((h, a, t)) => (a, Box::new(move |n: &str| format!("{h} ref={n} {t}"))),
                        None => continue,
                    },
                };
                match place(r) {
                    Some(Some(n)) if cross => {
                        p.sets.push((si, fam, i, None));
                        if let Some(d) = dest {
                            p.adds.push((d, fam, Entry::Text(rebuild(&n.a1()))));
                        }
                    }
                    Some(Some(n)) => p
                        .sets
                        .push((si, fam, i, Some(Entry::Text(rebuild(&n.a1()))))),
                    // Pasted over: a comment goes; a table stays (the paste only wrote its cells).
                    Some(None) if fam == Fam::Comment => p.sets.push((si, fam, i, None)),
                    _ => {}
                }
            }
        }
    }
    Some(p)
}

fn text(e: Entry) -> String {
    match e {
        Entry::Text(t) => t,
        Entry::Ext(x) | Entry::ExtSplit(x, _) => x.0,
    }
}

pub(super) fn apply(wb: &mut Workbook, mut p: Plan) {
    // Replacements first, then removals from the end so the indices stay valid.
    p.sets.sort_by_key(|s| (s.0, s.1, std::cmp::Reverse(s.2)));
    for (si, fam, i, e) in p.sets {
        let sh = &mut wb.sheets[si];
        match (fam, e) {
            (Fam::Ext, Some(Entry::Ext(x))) => sh.ext_refs[i] = x,
            (Fam::Ext, Some(Entry::ExtSplit(x, copy))) => {
                sh.ext_refs[i] = x;
                sh.ext_refs.insert(i + 1, copy);
            }
            (Fam::Ext, _) => {
                sh.ext_refs.remove(i);
            }
            (f, e) => {
                let list = match f {
                    Fam::Cf => &mut sh.cond_formats,
                    Fam::Dv => &mut sh.validations,
                    Fam::Comment => &mut sh.comments,
                    _ => &mut sh.tables,
                };
                match e {
                    Some(e) => list[i] = text(e),
                    None => {
                        list.remove(i);
                    }
                }
            }
        }
    }
    for (si, fam, e) in p.adds {
        let sh = &mut wb.sheets[si];
        match (fam, e) {
            (Fam::Ext, Entry::Ext(x)) => sh.ext_refs.push(x),
            // Rules of a copied conditional format come before the x14 extension markers.
            (Fam::Cf, e) => {
                let at = sh
                    .cond_formats
                    .iter()
                    .position(|c| c.starts_with("ext:"))
                    .unwrap_or(sh.cond_formats.len());
                sh.cond_formats.insert(at, text(e));
            }
            (Fam::Dv, e) => sh.validations.push(text(e)),
            (Fam::Comment, e) => sh.comments.push(text(e)),
            (_, e) => sh.tables.push(text(e)),
        }
    }
}
