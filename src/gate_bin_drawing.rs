//! The `.xls` gate's checks for notes and drawings under a structural save (BIN22). A row or
//! column edit moves NOTE cells and OfficeArt client anchors, so the ledger compares those
//! records with their positions masked ([`masked`]); the positions are checked here instead,
//! independently of the save:
//!
//! - every note and client anchor of the output sits where the original's moves under the
//!   scope's steps, with the xlsx twin's rules: a corner on a deleted row or column goes to the
//!   first one after it;
//! - the pictures read back from the output are anchored on the same cells as the edited
//!   twin's pictures.

use std::collections::BTreeMap;

use crate::verifier::refs::{self, Axis, RefEdit};

use crate::gate_bin::BinReport;
use crate::xls::{self, anchors::client_anchors, Raw};
use crate::xlsx::scope::{EditScope, Step};

const NOTE: u16 = 0x001C;
const MSODRAWING: u16 = 0x00EC;

fn u16_at(b: &[u8], i: usize) -> u16 {
    b.get(i..i + 2)
        .map_or(0, |x| u16::from_le_bytes([x[0], x[1]]))
}

/// The sheet's MSODRAWING records (depth 1) joined, and their indexes in `recs`.
fn drawing(s: &[u8], recs: &[Raw]) -> (Vec<u8>, Vec<usize>) {
    let at: Vec<usize> = (0..recs.len())
        .filter(|&i| recs[i].id == MSODRAWING && recs[i].depth == 1)
        .collect();
    (
        at.iter().flat_map(|&i| recs[i].body(s).to_vec()).collect(),
        at,
    )
}

/// The bodies of a sheet's NOTE and MSODRAWING records with the moved positions zeroed, by
/// index in `recs`. A drawing that does not parse stays as it is.
pub(crate) fn masked(s: &[u8], recs: &[Raw]) -> BTreeMap<usize, Vec<u8>> {
    let mut out = BTreeMap::new();
    for (i, r) in recs.iter().enumerate() {
        if r.id == NOTE && r.depth == 1 {
            let mut b = r.body(s).to_vec();
            b.iter_mut().take(4).for_each(|x| *x = 0);
            out.insert(i, b);
        }
    }
    let (mut joined, at) = drawing(s, recs);
    if let Ok(anchors) = client_anchors(&joined) {
        for a in anchors {
            joined[a + 2..a + 18].fill(0);
        }
    }
    let mut from = 0;
    for i in at {
        let n = recs[i].end - recs[i].start - 4;
        out.insert(i, joined[from..from + n].to_vec());
        from += n;
    }
    out
}

/// Notes (row, column) and client anchors (colL, dxL, rwT, dyT, colR, dxR, rwB, dyB) of a sheet.
#[derive(Debug, Default, Clone, PartialEq)]
struct Placed {
    notes: Vec<[u16; 2]>,
    anchors: Vec<[u16; 8]>,
    /// The drawing does not parse: the ledger then compares it unmasked.
    unreadable: bool,
}

fn placed(s: &[u8]) -> Result<BTreeMap<String, Placed>, String> {
    let globals = xls::substream(s, 0).map_err(|e| e.to_string())?;
    let mut out = BTreeMap::new();
    for (k, b) in globals.iter().filter(|x| x.id == 0x0085).enumerate() {
        let body = b.body(s);
        let at = u32::from_le_bytes(body[..4].try_into().unwrap_or([0; 4])) as usize;
        let name = xls::sheet_name(body).unwrap_or_else(|| format!("#{k}"));
        let recs = xls::substream(s, at).map_err(|e| e.to_string())?;
        let mut p = Placed::default();
        for r in recs.iter().filter(|r| r.id == NOTE && r.depth == 1) {
            let b = r.body(s);
            p.notes.push([u16_at(b, 0), u16_at(b, 2)]);
        }
        let (joined, _) = drawing(s, &recs);
        match client_anchors(&joined) {
            Ok(list) => {
                for a in list {
                    p.anchors
                        .push(std::array::from_fn(|i| u16_at(&joined, a + 2 + 2 * i)));
                }
            }
            Err(_) => p.unreadable = true,
        }
        out.insert(name, p);
    }
    Ok(out)
}

/// `v` after inserting (`Some(true)`) or deleting `n` at `at`; `None` when deleted.
fn index(v: u16, at: u32, n: u32, insert: bool) -> Option<u16> {
    let v = v as u32;
    let new = if insert {
        Some(if v >= at { v + n } else { v })
    } else {
        refs::delete_index(v, at, n)
    };
    new.map(|x| x as u16)
}

fn apply(p: &mut Placed, axis: Axis, at: u32, n: u32, insert: bool) {
    let (note_i, anchor_i): (usize, [usize; 2]) = match axis {
        Axis::Row => (0, [2, 6]),
        Axis::Col => (1, [0, 4]),
    };
    p.notes
        .retain_mut(|c| match index(c[note_i], at, n, insert) {
            Some(v) => {
                c[note_i] = v;
                true
            }
            None => false,
        });
    for a in &mut p.anchors {
        for i in anchor_i {
            a[i] = index(a[i], at, n, insert).unwrap_or(at as u16);
        }
    }
}

/// Notes and client anchors of `out` are where the steps move those of `original`.
pub(crate) fn check_placed(original: &[u8], out: &[u8], scope: &EditScope, r: &mut BinReport) {
    let (mut want, got) = match (placed(original), placed(out)) {
        (Ok(a), Ok(b)) => (a, b),
        (Err(e), _) | (_, Err(e)) => return r.fail(format!("drawing: {e}")),
    };
    for step in &scope.steps {
        match step {
            Step::AddSheet(name) => {
                want.insert(name.clone(), Placed::default());
            }
            Step::Edit(RefEdit::Rename { from, to }) => {
                if let Some(p) = want.remove(from) {
                    want.insert(to.clone(), p);
                }
            }
            Step::Edit(RefEdit::DeleteSheet { name }) => {
                want.remove(name);
            }
            Step::Edit(RefEdit::Insert { sheet, axis, at, n }) => {
                if let Some(p) = want.get_mut(sheet) {
                    apply(p, *axis, *at, *n, true);
                }
            }
            Step::Edit(RefEdit::Delete { sheet, axis, at, n }) => {
                if let Some(p) = want.get_mut(sheet) {
                    apply(p, *axis, *at, *n, false);
                }
            }
            Step::Edit(_) => {}
        }
    }
    for (name, p) in &got {
        let w = want.get(name).cloned().unwrap_or_default();
        if w.notes != p.notes {
            r.fail(format!(
                "drawing: {name} notes at {:?}, expected {:?}",
                p.notes, w.notes
            ));
        }
        if w.anchors != p.anchors || w.unreadable != p.unreadable {
            r.fail(format!(
                "drawing: {name} shapes anchored at {:?}, expected {:?}",
                p.anchors, w.anchors
            ));
        }
    }
}

/// The cells (col, row of the top-left, then of the bottom-right) of each sheet's pictures.
pub(crate) fn picture_cells(xlsx: &[u8]) -> Result<BTreeMap<String, Vec<[u32; 4]>>, String> {
    let mut wb = crate::xlsx::Workbook::open(xlsx.to_vec())?;
    let mut out = BTreeMap::new();
    for s in wb.sheets()? {
        let mut cells = Vec::new();
        let rels = if s.part.is_empty() {
            Vec::new()
        } else {
            wb.rels_of(&s.part)?
        };
        for rel in rels.iter().filter(|r| r.kind == "drawing" && !r.external) {
            let d = wb.doc(&rel.target)?;
            for anchor in d.root.els() {
                let num = |side: &str, k: &str| {
                    anchor
                        .child(side)
                        .and_then(|e| e.child(k))
                        .and_then(|e| e.text().trim().parse::<u32>().ok())
                        .unwrap_or(0)
                };
                cells.push([
                    num("from", "col"),
                    num("from", "row"),
                    num("to", "col"),
                    num("to", "row"),
                ]);
            }
        }
        out.insert(s.name, cells);
    }
    Ok(out)
}

/// The output's pictures, read back, sit on the same cells as the edited twin's.
pub(crate) fn check_pictures(converted: &[u8], edited_xlsx: &[u8], r: &mut BinReport) {
    match (picture_cells(converted), picture_cells(edited_xlsx)) {
        (Ok(a), Ok(b)) => {
            for (name, cells) in &b {
                let got = a.get(name).cloned().unwrap_or_default();
                if &got != cells {
                    r.fail(format!(
                        "drawing: {name} pictures on cells {got:?}, the edited twin has {cells:?}"
                    ));
                }
            }
        }
        (Err(e), _) | (_, Err(e)) => r.fail(format!("drawing: cannot read the pictures: {e}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_corner_on_deleted_rows_goes_to_the_first_row_after_them() {
        let mut p = Placed {
            notes: vec![[1, 0], [5, 2]],
            anchors: vec![[0, 0, 2, 9, 1, 0, 6, 0]],
            unreadable: false,
        };
        apply(&mut p, Axis::Row, 1, 3, false);
        assert_eq!(p.notes, [[2, 2]]);
        assert_eq!(p.anchors, [[0, 0, 1, 9, 1, 0, 3, 0]]);
        apply(&mut p, Axis::Col, 1, 2, true);
        assert_eq!(p.notes, [[2, 4]]);
        assert_eq!(p.anchors, [[0, 0, 1, 9, 3, 0, 3, 0]]);
    }
}
