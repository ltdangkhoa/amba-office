//! What moves with a row when the owner sorts a range (F-x-sort-filter), as in Excel:
//!
//! - cell comments: legacy `<comment ref>` with its VML note shape (`x:Row`, the anchor
//!   rows), and threaded comments (`<threadedComment ref>`);
//! - hyperlinks (`<hyperlink ref>`; the relationship id is unchanged, so `.rels` stay);
//! - conditional formats and data validations whose ranges all lie inside one sorted row
//!   (and inside the sorted columns): the ranges move and their formulas are translated by
//!   the rows moved, since they are relative to the range's top-left cell.
//!
//! Anything spanning several sorted rows, or reaching outside the sorted columns, stays.

use std::collections::BTreeMap;

use crate::verifier::refs::{self, RefEdit};
use crate::verifier::xml::El;

use super::sort::Rect;
use super::{EResult, Workbook};

/// The rows that move (old → new, 0-based) and the sorted columns.
pub(super) struct RowMoves<'a> {
    pub dest: &'a BTreeMap<u32, u32>,
    pub first_col: u32,
    pub last_col: u32,
}

impl RowMoves<'_> {
    /// Where `g` goes: `Some` when it lies in one moved row inside the sorted columns.
    fn rect(&self, g: Rect) -> Option<Rect> {
        if g.first_row != g.last_row || g.first_col < self.first_col || g.last_col > self.last_col {
            return None;
        }
        let to = *self.dest.get(&g.first_row)?;
        (to != g.first_row).then_some(Rect {
            first_row: to,
            last_row: to,
            ..g
        })
    }

    /// `ref` text moved, if it moves.
    fn a1(&self, a1: &str) -> Option<String> {
        self.rect(Rect::parse(a1)?).map(|r| r.to_a1())
    }

    /// The new row of cell (row, col), if it moves.
    fn cell(&self, row: u32, col: u32) -> Option<u32> {
        self.rect(Rect::cell(row, col)).map(|r| r.first_row)
    }
}

/// Moves a conditional format or data validation (`sqref` attribute, or the x14 `xm:sqref`
/// child) when all its ranges lie in the same moved row; its formulas follow.
fn move_object(o: &mut El, m: &RowMoves<'_>) {
    let in_attr = o.get("sqref").is_some();
    let Some(sq) = o
        .get("sqref")
        .map(String::from)
        .or_else(|| o.child("sqref").map(|e| e.text()))
    else {
        return;
    };
    let mut from: Option<u32> = None;
    let mut moved = vec![];
    for part in sq.split_whitespace() {
        let Some(g) = Rect::parse(part) else { return };
        if from.is_some_and(|f| f != g.first_row) {
            return;
        }
        let Some(n) = m.rect(g) else { return };
        from = Some(g.first_row);
        moved.push(n.to_a1());
    }
    let (Some(from), Some(first)) = (from, moved.first()) else {
        return;
    };
    let to = Rect::parse(first).map_or(from, |r| r.first_row);
    let text = moved.join(" ");
    if in_attr {
        o.set("sqref", &text);
    } else if let Some(e) = o.child_mut("sqref") {
        e.set_text(&text);
    }
    let edit = RefEdit::Translate {
        drow: i64::from(to) - i64::from(from),
        dcol: 0,
    };
    o.walk_mut(&mut |e| {
        if matches!(e.local(), "formula" | "formula1" | "formula2" | "f")
            && e.els().next().is_none()
        {
            let t = e.text();
            if !t.is_empty() {
                e.set_text(&refs::edit_formula(&t, &edit, None));
            }
        }
    });
}

impl Workbook {
    /// Moves the comments, hyperlinks, conditional formats and validations of worksheet
    /// `part` that belong to one moved row (see the module docs).
    pub(super) fn move_row_objects(&mut self, part: &str, m: &RowMoves<'_>) -> EResult<()> {
        let d = self.doc(part)?;
        let mut touched = false;
        for top in d.root.els_mut() {
            match top.local() {
                "hyperlinks" => {
                    for h in top.els_mut() {
                        if let Some(n) = h.get("ref").and_then(|r| m.a1(r)) {
                            h.set("ref", &n);
                            touched = true;
                        }
                    }
                }
                "conditionalFormatting" => {
                    move_object(top, m);
                    touched = true;
                }
                "dataValidations" => {
                    for v in top.els_mut() {
                        move_object(v, m);
                    }
                    touched = true;
                }
                "extLst" => {
                    top.walk_mut(&mut |e| {
                        if matches!(e.local(), "conditionalFormatting" | "dataValidation") {
                            move_object(e, m);
                        }
                    });
                    touched = true;
                }
                _ => {}
            }
        }
        if touched {
            self.touch(part);
        }
        for rel in self.rels_of(part)? {
            let target = rel.target.clone();
            match rel.kind.as_str() {
                "comments" | "threadedComment" => {
                    let d = self.doc(&target)?;
                    let mut any = false;
                    d.root.walk_mut(&mut |e| {
                        if matches!(e.local(), "comment" | "threadedComment") {
                            if let Some(n) = e.get("ref").and_then(|r| m.a1(r)) {
                                e.set("ref", &n);
                                any = true;
                            }
                        }
                    });
                    if any {
                        self.touch(&target);
                    }
                }
                "vmlDrawing" => {
                    let d = self.doc(&target)?;
                    let mut any = false;
                    for shape in d.root.els_mut() {
                        let Some(cd) = shape.child_mut("ClientData") else {
                            continue;
                        };
                        if cd.get("ObjectType") != Some("Note") {
                            continue;
                        }
                        let num = |cd: &El, k: &str| {
                            cd.child(k)
                                .and_then(|e| e.text().trim().parse::<u32>().ok())
                        };
                        let (Some(row), Some(col)) = (num(cd, "Row"), num(cd, "Column")) else {
                            continue;
                        };
                        let Some(to) = m.cell(row, col) else { continue };
                        let drow = i64::from(to) - i64::from(row);
                        if let Some(e) = cd.child_mut("Row") {
                            e.set_text(&to.to_string());
                        }
                        if let Some(a) = cd.child_mut("Anchor") {
                            let mut nums: Vec<i64> = a
                                .text()
                                .split(',')
                                .filter_map(|x| x.trim().parse().ok())
                                .collect();
                            if nums.len() == 8 {
                                for i in [2, 6] {
                                    nums[i] = (nums[i] + drow).max(0);
                                }
                                a.set_text(
                                    &nums
                                        .iter()
                                        .map(|x| x.to_string())
                                        .collect::<Vec<_>>()
                                        .join(", "),
                                );
                            }
                        }
                        any = true;
                    }
                    if any {
                        self.touch(&target);
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "sort_objects_tests.rs"]
mod tests;
