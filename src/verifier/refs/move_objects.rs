//! Range-anchored objects under a [`RefEdit::Move`] (cut and paste, F-x-cut2): conditional
//! formats, validations, comments, hyperlinks, tables and arrays, with Excel's rules. The
//! engine (`amba-office` `xlsx::move_objects`) and the verifier model apply the same ones.
//!
//! - An object's range (`sqref`) follows the cells: the part inside the cut moves, the part
//!   outside stays, the part on the pasted-over cells is gone (the pasted cells bring their
//!   own). A range that only partly overlaps the cut is split.
//! - Formulas of an object are written for the top-left cell of its first range (its anchor).
//!   A moved part keeps pointing at the cells it pointed at, like a moved cell formula; a part
//!   that stays and whose anchor changed is re-expressed for the new anchor.
//! - When part of an object moves and part stays (F-x-cut3), they become two objects, each
//!   anchored on its own top-left, so every cell still tests the cells it tested before: the
//!   object keeps the part left behind and a copy holds the moved part ([`ObjectMove::copy_sqref`],
//!   on the same sheet, or on the destination sheet for a move to another sheet).

use super::{edit_formula, fmt_cell, move_formula, parse_cell, CellRef, RefEdit};

/// A rectangle, 0-based inclusive: first row, first col, last row, last col.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub r0: u32,
    pub c0: u32,
    pub r1: u32,
    pub c1: u32,
}

impl Rect {
    /// `A1` or `A1:B2` (`$` allowed).
    pub fn parse(a: &str) -> Option<Rect> {
        let mut it = a.split(':');
        let p = parse_cell(it.next()?)?;
        let q = match it.next() {
            Some(b) => parse_cell(b)?,
            None => p,
        };
        if it.next().is_some() {
            return None;
        }
        Some(Rect {
            r0: p.row.min(q.row),
            c0: p.col.min(q.col),
            r1: p.row.max(q.row),
            c1: p.col.max(q.col),
        })
    }

    pub fn a1(&self) -> String {
        let cell = |row, col| {
            fmt_cell(&CellRef {
                row,
                col,
                abs_row: false,
                abs_col: false,
            })
        };
        if self.r0 == self.r1 && self.c0 == self.c1 {
            cell(self.r0, self.c0)
        } else {
            format!("{}:{}", cell(self.r0, self.c0), cell(self.r1, self.c1))
        }
    }

    pub fn meets(&self, o: &Rect) -> bool {
        self.r0 <= o.r1 && o.r0 <= self.r1 && self.c0 <= o.c1 && o.c0 <= self.c1
    }

    pub fn inside(&self, o: &Rect) -> bool {
        self.r0 >= o.r0 && self.r1 <= o.r1 && self.c0 >= o.c0 && self.c1 <= o.c1
    }

    pub fn contains(&self, row: u32, col: u32) -> bool {
        (self.r0..=self.r1).contains(&row) && (self.c0..=self.c1).contains(&col)
    }

    /// Whether `self` crosses the edge of `o` (meets it without lying inside it).
    pub fn splits(&self, o: &Rect) -> bool {
        self.meets(o) && !self.inside(o)
    }

    fn intersect(&self, o: &Rect) -> Rect {
        Rect {
            r0: self.r0.max(o.r0),
            c0: self.c0.max(o.c0),
            r1: self.r1.min(o.r1),
            c1: self.c1.min(o.c1),
        }
    }

    pub fn shift(&self, drow: i64, dcol: i64) -> Rect {
        let m = |v: u32, d: i64| (v as i64 + d).max(0) as u32;
        Rect {
            r0: m(self.r0, drow),
            c0: m(self.c0, dcol),
            r1: m(self.r1, drow),
            c1: m(self.c1, dcol),
        }
    }

    /// `self` without `o`, as up to four rectangles (bands above and below, then sides).
    pub fn minus(&self, o: &Rect) -> Vec<Rect> {
        if !self.meets(o) {
            return vec![*self];
        }
        let mut out = Vec::new();
        if self.r0 < o.r0 {
            out.push(Rect {
                r1: o.r0 - 1,
                ..*self
            });
        }
        if self.r1 > o.r1 {
            out.push(Rect {
                r0: o.r1 + 1,
                ..*self
            });
        }
        let (r0, r1) = (self.r0.max(o.r0), self.r1.min(o.r1));
        if self.c0 < o.c0 {
            out.push(Rect {
                r0,
                r1,
                c1: o.c0 - 1,
                ..*self
            });
        }
        if self.c1 > o.c1 {
            out.push(Rect {
                r0,
                r1,
                c0: o.c1 + 1,
                ..*self
            });
        }
        out
    }
}

/// The parts of a move: cut sheet, cut rectangle, destination sheet, destination rectangle,
/// and the shift.
pub struct Move<'a> {
    pub sheet: &'a str,
    pub src: Rect,
    pub to_sheet: &'a str,
    pub dest: Rect,
    pub drow: i64,
    pub dcol: i64,
}

impl<'a> Move<'a> {
    pub fn of(edit: &'a RefEdit) -> Option<Move<'a>> {
        let RefEdit::Move {
            sheet,
            area,
            to_sheet,
            drow,
            dcol,
            ..
        } = edit
        else {
            return None;
        };
        let src = Rect {
            r0: area[0],
            c0: area[1],
            r1: area[2],
            c1: area[3],
        };
        Some(Move {
            sheet,
            src,
            to_sheet,
            dest: src.shift(*drow, *dcol),
            drow: *drow,
            dcol: *dcol,
        })
    }

    pub fn same_sheet(&self) -> bool {
        self.sheet.eq_ignore_ascii_case(self.to_sheet)
    }

    pub fn on_src(&self, sheet: &str) -> bool {
        self.sheet.eq_ignore_ascii_case(sheet)
    }

    pub fn on_dest(&self, sheet: &str) -> bool {
        self.to_sheet.eq_ignore_ascii_case(sheet)
    }

    /// Where a cell or range anchored on `sheet` goes: `Some(Some(r))` moves, `Some(None)` is
    /// pasted over (gone), `None` stays. Only an anchor wholly inside the cut moves.
    pub fn place(&self, sheet: &str, r: Rect) -> Option<Option<Rect>> {
        if self.on_src(sheet) && r.inside(&self.src) {
            return Some(Some(r.shift(self.drow, self.dcol)));
        }
        if self.on_dest(sheet) && r.inside(&self.dest) {
            return Some(None);
        }
        None
    }
}

/// What a move does to one object with range `sqref` on `sheet` ([`object`]).
pub struct ObjectMove<'a> {
    mv: Move<'a>,
    edit: &'a RefEdit,
    sheet: String,
    /// Areas left on the object's sheet (unchanged ones keep their text).
    kept: Vec<(String, Option<Rect>)>,
    /// Areas that moved, in destination coordinates.
    moved: Vec<Rect>,
    /// Top-left of the original first area.
    anchor: (u32, u32),
}

/// The move of an object whose range is `sqref` on `sheet`; `None` when the move does not
/// touch it (its formulas then only follow absolute references, see [`RefEdit::anchored`]).
pub fn object<'a>(sqref: &str, sheet: &str, edit: &'a RefEdit) -> Option<ObjectMove<'a>> {
    let mv = Move::of(edit)?;
    let (on_src, on_dest) = (mv.on_src(sheet), mv.on_dest(sheet));
    let first = Rect::parse(sqref.split_whitespace().next()?)?;
    let mut touched = false;
    let mut kept = Vec::new();
    let mut moved = Vec::new();
    for a in sqref.split_whitespace() {
        let Some(r) = Rect::parse(a) else {
            kept.push((a.to_string(), None));
            continue;
        };
        let hits = (on_src && r.meets(&mv.src)) || (on_dest && r.meets(&mv.dest));
        if !hits {
            kept.push((a.to_string(), Some(r)));
            continue;
        }
        touched = true;
        let mut rest = vec![r];
        if on_src && r.meets(&mv.src) {
            moved.push(r.intersect(&mv.src).shift(mv.drow, mv.dcol));
            rest = r.minus(&mv.src);
        }
        if on_dest {
            rest = rest.iter().flat_map(|x| x.minus(&mv.dest)).collect();
        }
        kept.extend(rest.into_iter().map(|x| (x.a1(), Some(x))));
    }
    touched.then(|| ObjectMove {
        mv,
        edit,
        sheet: sheet.to_string(),
        kept,
        moved,
        anchor: (first.r0, first.c0),
    })
}

/// `f` re-expressed for an anchor moved by (`drow`, `dcol`): relative references shift.
fn translate(f: &str, drow: i64, dcol: i64) -> String {
    if drow == 0 && dcol == 0 {
        return f.to_string();
    }
    edit_formula(f, &RefEdit::Translate { drow, dcol }, None)
}

impl ObjectMove<'_> {
    /// Whether something of the object stays where it was.
    fn keeps(&self) -> bool {
        !self.kept.is_empty()
    }

    /// The object's range on its own sheet afterwards; empty when nothing of it is left there.
    /// A moved part that comes with a kept one is a separate copy ([`ObjectMove::copy_sqref`]).
    pub fn sqref(&self) -> String {
        if self.keeps() {
            return self
                .kept
                .iter()
                .map(|k| k.0.clone())
                .collect::<Vec<_>>()
                .join(" ");
        }
        if self.mv.same_sheet() {
            return self
                .moved
                .iter()
                .map(Rect::a1)
                .collect::<Vec<_>>()
                .join(" ");
        }
        String::new()
    }

    /// The range of the copy that holds the moved part: on the destination sheet for a move to
    /// another sheet, or next to the object when part of it stays.
    pub fn copy_sqref(&self) -> Option<String> {
        (self.moves() && (self.keeps() || !self.mv.same_sheet())).then(|| {
            self.moved
                .iter()
                .map(Rect::a1)
                .collect::<Vec<_>>()
                .join(" ")
        })
    }

    /// Whether the copy ([`ObjectMove::copy_sqref`]) stays on the object's own sheet.
    pub fn copy_on_same_sheet(&self) -> bool {
        self.mv.same_sheet()
    }

    /// Whether any of the object moves.
    pub fn moves(&self) -> bool {
        !self.moved.is_empty()
    }

    /// A moved part's formula: written for its first cell's old place, then moved like a cell.
    fn moved_formula(&self, f: &str) -> String {
        let m = self.moved[0];
        let (r0, c0) = (m.r0 as i64 - self.mv.drow, m.c0 as i64 - self.mv.dcol);
        let at = translate(f, r0 - self.anchor.0 as i64, c0 - self.anchor.1 as i64);
        move_formula(&at, self.edit, self.mv.sheet, self.mv.to_sheet)
    }

    /// Formula `f` (written for the old anchor) of the object as it is left on its own sheet.
    pub fn formula(&self, f: &str) -> String {
        match self.kept.iter().find_map(|k| k.1) {
            Some(k) => {
                let f = edit_formula(f, &self.edit.anchored(), Some(&self.sheet));
                translate(
                    &f,
                    k.r0 as i64 - self.anchor.0 as i64,
                    k.c0 as i64 - self.anchor.1 as i64,
                )
            }
            None if !self.keeps() && self.mv.same_sheet() && self.moves() => self.moved_formula(f),
            None => edit_formula(f, &self.edit.anchored(), Some(&self.sheet)),
        }
    }

    /// Formula `f` of the copy ([`ObjectMove::copy_sqref`]), anchored on its own top-left.
    pub fn copy_formula(&self, f: &str) -> String {
        self.moved_formula(f)
    }
}

#[cfg(test)]
#[path = "move_objects_tests.rs"]
mod tests;
