//! The `.xls` gate's checks for page breaks, chart ranges and form control links under a
//! structural save (BIN28). A row or column edit moves them, so the ledger compares those
//! records with the moved parts masked ([`masked`]); this module checks the moved parts,
//! independently of the save's token shifter:
//!
//! - page breaks of the output are the original's moved by the scope's steps, with the
//!   twin's rule: a break whose row or column is deleted leaves;
//! - every chart range (BRAI) and OBJ formula of the output, printed as text, equals the
//!   original's text after the steps' reference edits ([`refs::edit_formula`], the xlsx
//!   path's rewrite). A formula the decoder cannot print must keep its bytes;
//! - data validation, conditional formats, hyperlinks and protected ranges (BIN31,
//!   [`xls::ranges`]) are owned by the structural save, so the ledger leaves them out and
//!   [`check_refs`] compares them whole: their ranges are the original's after the steps by
//!   `refs::edit_area` (a whole row or column stays, the grid clips), a record left without
//!   ranges leaves (a conditional format with its rules, DVAL when no DV is left), their
//!   formulas follow `refs::edit_anchored_formula`, and every other byte stays.

use std::collections::BTreeMap;

use crate::verifier::refs::{self, Axis, RefEdit};

use crate::gate_bin::BinReport;
use crate::xls::anchors::{obj_formulas, COL_BREAKS, ROW_BREAKS};
use crate::xls::ranges::{self, Rect};
use crate::xls::{self, formula, globals, Raw};
use crate::xlsx::scope::{EditScope, Step};

const OBJ: u16 = 0x005D;
const BRAI: u16 = 0x1051;

fn u16_at(b: &[u8], i: usize) -> u16 {
    b.get(i..i + 2)
        .map_or(0, |x| u16::from_le_bytes([x[0], x[1]]))
}

/// The (offset, length) of the formula tokens the save may move in a record.
fn spans(r: &Raw, body: &[u8]) -> Vec<(usize, usize)> {
    match r.id {
        BRAI => {
            let cce = u16_at(body, 6) as usize;
            if body.len() >= 8 + cce {
                vec![(8, cce)]
            } else {
                Vec::new()
            }
        }
        OBJ if r.depth == 1 => obj_formulas(body).unwrap_or_default(),
        _ => Vec::new(),
    }
}

fn is_breaks(r: &Raw) -> bool {
    r.depth == 1 && matches!(r.id, ROW_BREAKS | COL_BREAKS)
}

/// The bodies of a sheet's page breaks (emptied) and of its records with moved formulas
/// (tokens zeroed), by index in `recs`.
pub(crate) fn masked(s: &[u8], recs: &[Raw]) -> BTreeMap<usize, Vec<u8>> {
    let mut out = BTreeMap::new();
    for (i, r) in recs.iter().enumerate() {
        if is_breaks(r) {
            out.insert(i, Vec::new());
            continue;
        }
        let mut body = r.body(s).to_vec();
        let spans = spans(r, &body);
        if spans.is_empty() {
            continue;
        }
        for (at, n) in spans {
            body[at..at + n].fill(0);
        }
        out.insert(i, body);
    }
    out
}

#[derive(Debug, Clone, PartialEq)]
enum Fmla {
    Text(String),
    /// Tokens the decoder cannot print.
    Raw(Vec<u8>),
}

/// A range record ([`ranges::layout`]): its ranges, formulas, and the other bytes (formula
/// tokens and the fields that follow from the ranges zeroed, the ranges cut out).
#[derive(Debug, Clone, PartialEq)]
struct Item {
    id: u16,
    rects: Option<Vec<Rect>>,
    formulas: Vec<Fmla>,
    rest: Vec<u8>,
}

/// A sheet's page breaks (row or column, then the span across), moved formulas and range
/// records.
#[derive(Debug, Default, Clone, PartialEq)]
struct Refs {
    rows: Vec<[u16; 3]>,
    cols: Vec<[u16; 3]>,
    formulas: Vec<Fmla>,
    ranges: Vec<Item>,
}

/// Range records the structural save owns: the ledger leaves them to [`check_refs`].
pub(crate) fn owns(r: &Raw, body: &[u8]) -> bool {
    r.depth == 1 && ranges::layout(r.id, body).is_some()
}

/// A range record read with `ctx`, whose base is the first cell of the rule's range (the
/// record's own, else the last conditional format's) so `ptgRefN` prints as cells.
fn item(id: u16, body: &[u8], ctx: &formula::Ctx, anchor: &mut (u32, u16)) -> Option<Item> {
    let l = ranges::layout(id, body)?;
    let own = l.rects.as_ref().and_then(|(_, _, _, r)| r.first());
    let base = match own {
        Some(r) if id != ranges::CFEX => (r[0] as u32, r[2]),
        _ => *anchor,
    };
    if matches!(id, ranges::CONDFMT | ranges::CONDFMT12) {
        *anchor = base;
    }
    let ctx = formula::Ctx { base, ..*ctx };
    let ctx = &ctx;
    let mut rest = body.to_vec();
    let formulas = l
        .formulas
        .iter()
        .map(|&(at, n)| {
            let rgce = &body[at..at + n];
            rest[at..at + n].fill(0);
            match formula::decode(rgce, &[], ctx) {
                Ok(t) => Fmla::Text(t),
                Err(_) => Fmla::Raw(rgce.to_vec()),
            }
        })
        .collect();
    for &(at, n) in &l.derived {
        rest[at..at + n].fill(0);
    }
    let rects = l.rects.map(|(at, end, _, rects)| {
        rest.drain(at..end);
        rects
    });
    Some(Item {
        id,
        rects,
        formulas,
        rest,
    })
}

fn area_text(r: &Rect) -> String {
    let cell =
        |row: u16, col: u16| format!("{}{}", refs::col_to_letters(col as u32), row as u32 + 1);
    format!("{}:{}", cell(r[0], r[2]), cell(r[1], r[3]))
}

/// The rectangles after `edit` by the xlsx path's area rule, on the 65536 × 256 grid: a
/// whole row or column on the edited axis stays, as Excel 97-2003 keeps it.
fn edit_rects(rects: &[Rect], edit: &RefEdit, axis: Axis) -> Vec<Rect> {
    rects
        .iter()
        .filter_map(|r| {
            let whole = match axis {
                Axis::Row => r[0] == 0 && r[1] == 65_535,
                Axis::Col => r[2] == 0 && r[3] == 255,
            };
            if whole {
                return Some(*r);
            }
            let text = refs::edit_area(&area_text(r), edit, true);
            let (a, b) = text.split_once(':')?;
            let (a, b) = (refs::parse_cell(a)?, refs::parse_cell(b)?);
            (a.row <= 65_535 && a.col <= 255).then(|| {
                [
                    a.row as u16,
                    b.row.min(65_535) as u16,
                    a.col as u16,
                    b.col.min(255) as u16,
                ]
            })
        })
        .collect()
}

fn sqref_text(rects: &[Rect]) -> String {
    rects.iter().map(area_text).collect::<Vec<_>>().join(" ")
}

/// A sheet's range records after `edit`; `edited` when it is the edited sheet.
fn edit_items(items: &mut Vec<Item>, edit: &RefEdit, name: &str, edited: Option<Axis>) {
    let mut anchor = String::new();
    let mut drop_rules = false;
    let mut dropped_dv = false;
    let mut out = Vec::new();
    for mut it in std::mem::take(items) {
        let rule = matches!(it.id, ranges::CF | ranges::CF12);
        if rule && drop_rules {
            continue;
        }
        let own = it.rects.as_ref().map(|r| sqref_text(r));
        if let (Some(axis), Some(rects)) = (edited, &it.rects) {
            let new = edit_rects(rects, edit, axis);
            if new.is_empty() {
                drop_rules = matches!(it.id, ranges::CONDFMT | ranges::CONDFMT12);
                dropped_dv |= it.id == ranges::DV;
                continue;
            }
            it.rects = Some(new);
        }
        let anchored = if rule {
            &anchor
        } else {
            own.as_ref().unwrap_or(&anchor)
        };
        for f in &mut it.formulas {
            if let Fmla::Text(t) = f {
                *t = refs::edit_anchored_formula(t, anchored, edit, name);
            }
        }
        if matches!(it.id, ranges::CONDFMT | ranges::CONDFMT12) {
            anchor = own.unwrap_or_default();
            drop_rules = false;
        }
        out.push(it);
    }
    if dropped_dv && !out.iter().any(|it| it.id == ranges::DV) {
        out.retain(|it| it.id != ranges::DVAL);
    }
    *items = out;
}

fn read(s: &[u8]) -> Result<BTreeMap<String, Refs>, String> {
    let book = globals::read(s).map_err(|e| e.to_string())?;
    let names: Vec<String> = book.sheets.iter().map(|m| m.name.clone()).collect();
    let ctx = formula::Ctx {
        book: &book,
        sheet_names: &names,
        base: (0, 0),
    };
    let mut out = BTreeMap::new();
    for meta in &book.sheets {
        let recs = xls::substream(s, meta.offset).map_err(|e| e.to_string())?;
        let mut p = Refs::default();
        let mut anchor = (0, 0);
        for r in &recs {
            let body = r.body(s);
            if is_breaks(r) {
                let n = (u16_at(body, 0) as usize).min(body.len().saturating_sub(2) / 6);
                let list = if r.id == ROW_BREAKS {
                    &mut p.rows
                } else {
                    &mut p.cols
                };
                list.extend(
                    (0..n).map(|i| std::array::from_fn(|k| u16_at(body, 2 + 6 * i + 2 * k))),
                );
                continue;
            }
            if r.depth == 1 {
                if let Some(it) = item(r.id, body, &ctx, &mut anchor) {
                    p.ranges.push(it);
                    continue;
                }
            }
            for (at, n) in spans(r, body) {
                let rgce = &body[at..at + n];
                p.formulas.push(match formula::decode(rgce, &[], &ctx) {
                    Ok(t) => Fmla::Text(t),
                    Err(_) => Fmla::Raw(rgce.to_vec()),
                });
            }
        }
        out.insert(meta.name.clone(), p);
    }
    Ok(out)
}

fn move_breaks(list: &mut Vec<[u16; 3]>, max: u32, at: u32, n: u32, insert: bool) {
    list.retain_mut(|b| {
        let v = b[0] as u32;
        let new = if insert {
            Some(v + if v >= at { n } else { 0 }).filter(|&x| x <= max)
        } else {
            refs::delete_index(v, at, n)
        };
        new.map(|x| b[0] = x as u16).is_some()
    });
}

/// Page breaks and moved formulas of `out` are the original's after the scope's steps.
pub(crate) fn check_refs(original: &[u8], out: &[u8], scope: &EditScope, r: &mut BinReport) {
    let (mut want, got) = match (read(original), read(out)) {
        (Ok(a), Ok(b)) => (a, b),
        (Err(e), _) | (_, Err(e)) => return r.fail(format!("references: {e}")),
    };
    for step in &scope.steps {
        let edit = match step {
            Step::AddSheet(name) => {
                want.insert(name.clone(), Refs::default());
                continue;
            }
            Step::Edit(e) => e,
        };
        let edited = match edit {
            RefEdit::Insert { sheet, axis, .. } | RefEdit::Delete { sheet, axis, .. } => {
                Some((sheet.as_str(), *axis))
            }
            _ => None,
        };
        for (name, p) in want.iter_mut() {
            for f in &mut p.formulas {
                if let Fmla::Text(t) = f {
                    *t = refs::edit_formula(t, edit, Some(name));
                }
            }
            let axis = edited.filter(|(s, _)| s == name).map(|(_, a)| a);
            edit_items(&mut p.ranges, edit, name, axis);
        }
        match edit {
            RefEdit::Rename { from, to } => {
                if let Some(p) = want.remove(from) {
                    want.insert(to.clone(), p);
                }
            }
            RefEdit::DeleteSheet { name } => {
                want.remove(name);
            }
            RefEdit::Insert { sheet, axis, at, n } | RefEdit::Delete { sheet, axis, at, n } => {
                let insert = matches!(edit, RefEdit::Insert { .. });
                if let Some(p) = want.get_mut(sheet) {
                    let (list, max) = if *axis == Axis::Row {
                        (&mut p.rows, 65_535)
                    } else {
                        (&mut p.cols, 255)
                    };
                    move_breaks(list, max, *at, *n, insert);
                }
            }
            _ => {}
        }
    }
    for (name, p) in &got {
        let w = want.get(name).cloned().unwrap_or_default();
        if (&w.rows, &w.cols) != (&p.rows, &p.cols) {
            r.fail(format!(
                "page breaks: {name} rows {:?} columns {:?}, expected {:?} {:?}",
                p.rows, p.cols, w.rows, w.cols
            ));
        }
        if let Some((a, b)) = w.ranges.iter().zip(&p.ranges).find(|(a, b)| a != b) {
            r.fail(format!(
                "{}: {name} has {:?}, expected {:?}",
                ranges::what(b.id),
                b,
                a
            ));
        } else if w.ranges.len() != p.ranges.len() {
            r.fail(format!(
                "validation, conditional format or link records: {name} has {}, expected {}",
                p.ranges.len(),
                w.ranges.len()
            ));
        }
        if w.formulas != p.formulas {
            r.fail(format!(
                "chart ranges or control links: {name} has {:?}, expected {:?}",
                p.formulas, w.formulas
            ));
        }
    }
}
