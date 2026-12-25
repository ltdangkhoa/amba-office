//! Array formulas under a cut and paste (see [`super`]): an array (`<f t="array" ref>`,
//! legacy or a dynamic spill anchor with `cm`) wholly inside the cut moves as it is: its
//! cells are carried to the destination, the anchor's formula moved like a cell's. The paste
//! skips those cells (`ViewWorkbook::array_ranges`). The cells a dynamic array spilled into stay
//! its results: they do not count as written, or they would block the spill. Like Excel ("You can't change part of an
//! array"), a cut or a paste that covers part of an array is refused (`cut refused [array]`).

use crate::verifier::refs::move_objects::{Move, Rect};
use crate::verifier::refs::{self, RefEdit};
use crate::verifier::xml::{El, Node};

use super::super::cells::cell_mut;
use super::super::spill::{clear_cell, dynamic_range};
use super::super::{cell_name, EResult, Workbook};

/// A cell of an array a cut carries.
pub(in crate::xlsx) struct CarriedCell {
    /// Where it was.
    row: u32,
    col: u32,
    /// The cell to write: an anchor has its moved formula and range.
    cell: El,
    /// A dynamic array spilled into it.
    spilled: bool,
}
pub(in crate::xlsx) type Carried = Vec<CarriedCell>;

/// The arrays of worksheet `part`: (anchor row, col, range, dynamic).
fn arrays(root: &El) -> Vec<(u32, u32, Rect, bool)> {
    let mut out = Vec::new();
    let Some(sd) = root.child("sheetData") else {
        return out;
    };
    for row in sd.els() {
        for c in row.els() {
            let Some(f) = c.child("f").filter(|f| f.get("t") == Some("array")) else {
                continue;
            };
            let (Some(at), Some(r)) = (
                c.get("r").and_then(Rect::parse),
                f.get("ref").and_then(Rect::parse),
            ) else {
                continue;
            };
            out.push((at.r0, at.c0, r, dynamic_range(c).is_some()));
        }
    }
    out
}

fn refuse(r: Rect) -> String {
    format!("cut refused [array]: you can't change part of the array {}; select all of it, or copy instead", r.a1())
}

impl Workbook {
    /// The cells of the arrays wholly inside the cut, with their moved formulas; refuses a
    /// cut or a destination that covers part of an array.
    pub(super) fn plan_arrays(
        &mut self,
        edit: &RefEdit,
        src_part: &str,
        dest_part: &str,
    ) -> EResult<Carried> {
        let mv = Move::of(edit).ok_or("not a move")?;
        let src = arrays(&self.doc(src_part)?.root);
        if let Some(a) = src.iter().find(|a| a.2.splits(&mv.src)) {
            return Err(refuse(a.2));
        }
        let dest = if mv.same_sheet() {
            src.clone()
        } else {
            arrays(&self.doc(dest_part)?.root)
        };
        let stays = |r: &Rect| !(mv.same_sheet() && r.inside(&mv.src));
        if let Some(a) = dest.iter().find(|a| stays(&a.2) && a.2.splits(&mv.dest)) {
            return Err(refuse(a.2));
        }
        let d = self.doc(src_part)?;
        let mut out = Vec::new();
        let Some(sd) = d.root.child("sheetData") else {
            return Ok(out);
        };
        let moving: Vec<&(u32, u32, Rect, bool)> =
            src.iter().filter(|a| a.2.inside(&mv.src)).collect();
        if moving.is_empty() {
            return Ok(out);
        }
        for row in sd.els() {
            for c in row.els() {
                let Some(at) = c.get("r").and_then(Rect::parse) else {
                    continue;
                };
                let Some(a) = moving.iter().find(|a| a.2.contains(at.r0, at.c0)) else {
                    continue;
                };
                let mut cell = c.clone();
                let anchor = (at.r0, at.c0) == (a.0, a.1);
                if anchor {
                    if let Some(f) = cell.child_mut("f") {
                        let t = f.text();
                        f.set_text(&refs::move_formula(&t, edit, mv.sheet, mv.to_sheet));
                        f.set("ref", &a.2.shift(mv.drow, mv.dcol).a1());
                    }
                }
                out.push(CarriedCell {
                    row: at.r0,
                    col: at.c0,
                    cell,
                    spilled: a.3 && !anchor,
                });
            }
        }
        Ok(out)
    }

    /// Carries the planned array cells to the destination; returns the cells written there.
    pub(super) fn carry_arrays(
        &mut self,
        mv: &Move<'_>,
        src_part: &str,
        dest_part: &str,
        cells: Carried,
    ) -> EResult<Vec<(u32, u32)>> {
        if cells.is_empty() {
            return Ok(Vec::new());
        }
        let d = self.doc(src_part)?;
        for x in &cells {
            if clear_cell(&mut d.root, x.row, x.col) {
                cell_mut(&mut d.root, x.row, x.col, |_| None)?.remove("cm");
            }
        }
        self.touch(src_part);
        let d = self.doc(dest_part)?;
        let mut carried = Vec::new();
        let mut written = Vec::new();
        for CarriedCell {
            row,
            col,
            cell,
            spilled,
        } in cells
        {
            let (nr, nc) = (
                (i64::from(row) + mv.drow) as u32,
                (i64::from(col) + mv.dcol) as u32,
            );
            let x = cell_mut(&mut d.root, nr, nc, |_| None)?;
            x.attrs = cell.attrs;
            x.set("r", &cell_name(nr, nc));
            x.children = cell
                .children
                .into_iter()
                .filter(|n| matches!(n, Node::El(_)))
                .collect();
            carried.push((nr, nc));
            if !spilled {
                written.push((nr, nc));
            }
        }
        self.touch(dest_part);
        self.formulas_changed = true;
        for (r, c) in written {
            self.written.insert((dest_part.to_string(), r, c));
        }
        Ok(carried)
    }
}
