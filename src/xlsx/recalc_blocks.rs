//! Array formulas of the older kind (Ctrl+Shift+Enter): the file keeps their cells as they are, so after
//! an edit these may be out of date. Such an array is calculated here only to learn whether its saved
//! values still hold; where they do not, or where it has no value here, no formula reads them.

use std::collections::{HashMap, HashSet};

use super::super::spill::Span;
use super::SheetCells;
use crate::evaluator::{error_literal, CellEntry, SheetGrid, Val};

type At = (u32, u32);

/// An array formula of the older kind and the cells it fills.
pub(super) struct Block {
    pub at: At,
    pub span: Span,
    /// The error that its first cell has.
    pub error: Option<String>,
}

/// What the file has for a cell of a block.
pub(super) enum Saved {
    Value(Val),
    Error(String),
    /// Something this crate does not read.
    Unread,
}

pub(super) fn cells_of(span: Span) -> impl Iterator<Item = At> {
    (span.0..=span.2).flat_map(move |r| (span.1..=span.3).map(move |c| (r, c)))
}

/// The saved values of `blocks`, by cell; a cell without one is left out.
pub(super) fn saved_of(sheet: &SheetCells, blocks: &[&Block]) -> HashMap<At, Saved> {
    let mut out = HashMap::new();
    if blocks.is_empty() {
        return out;
    }
    let cells: HashSet<At> = blocks.iter().flat_map(|b| cells_of(b.span)).collect();
    let of = |at: &At| cells.contains(at);
    for (at, n) in sheet.numbers.iter().filter(|x| of(&x.0)) {
        out.insert(*at, Saved::Value(Val::Num(*n)));
    }
    for (at, t) in sheet.texts.iter().filter(|x| of(&x.0)) {
        out.insert(*at, Saved::Value(Val::Text(t.clone())));
    }
    for (at, b) in sheet.bools.iter().filter(|x| of(&x.0)) {
        out.insert(*at, Saved::Value(Val::Bool(*b)));
    }
    for (at, e) in sheet.errors.iter().filter(|x| of(&x.0)) {
        out.insert(*at, Saved::Error(e.clone()));
    }
    for at in sheet.unread.iter().filter(|at| of(at)) {
        out.insert(*at, Saved::Unread);
    }
    for (at, _, number, text, ..) in sheet.formulas.iter().filter(|x| of(&x.0)) {
        let value = match (number, text) {
            (Some(n), _) if sheet.formula_bools.contains(at) => Val::Bool(*n != 0.0),
            (Some(n), _) => Val::Num(*n),
            (None, Some(t)) => Val::Text(t.clone()),
            (None, None) => continue,
        };
        out.insert(*at, Saved::Value(value));
    }
    for b in blocks {
        if let Some(e) = &b.error {
            out.insert(b.at, Saved::Error(e.clone()));
        }
    }
    out
}

/// Whether the array of `block`, calculated in `grid`, has as many cells as the block and in each the
/// value that is saved, where one is.
pub(super) fn holds(grid: &SheetGrid, block: &Block, saved: &HashMap<At, Saved>) -> bool {
    let place = |at: At| (at.0 as usize + 1, at.1 as usize + 1);
    let (r0, c0, r1, c1) = block.span;
    let size = ((r1 - r0 + 1) as usize, (c1 - c0 + 1) as usize);
    let (row, col) = place(block.at);
    if grid.spills.get(&(row, col)).copied().unwrap_or((1, 1)) != size {
        return false;
    }
    if grid.formula_value(row, col).is_none() && grid.formula_error(row, col).is_none() {
        return false;
    }
    cells_of(block.span).all(|at| {
        let (r, c) = place(at);
        let value = match grid.get(r, c) {
            Some(CellEntry::Number(n)) => Some(Val::Num(*n)),
            Some(CellEntry::Text(t)) => Some(Val::Text(t.clone())),
            Some(CellEntry::Bool(b)) => Some(Val::Bool(*b)),
            _ => grid.formula_value(r, c),
        };
        match saved.get(&at) {
            None => true,
            Some(Saved::Unread) => false,
            Some(Saved::Error(e)) => grid.formula_error(r, c) == Some(error_literal(e)),
            Some(Saved::Value(Val::Num(a))) => {
                // A spreadsheet saves 15 to 17 digits, and the last ones may be others here.
                matches!(value, Some(Val::Num(b)) if (a - b).abs() <= 1e-12 * a.abs().max(b.abs()))
            }
            Some(Saved::Value(v)) => value.as_ref() == Some(v),
        }
    })
}

#[cfg(test)]
#[path = "recalc_blocks_tests.rs"]
mod tests;
