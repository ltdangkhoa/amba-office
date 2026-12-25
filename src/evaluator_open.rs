//! Cells that an array without a value here may fill: they look empty, and a formula that reads one of
//! them has no value either.
//!
//! How many cells such an array fills is not known. It fills a block from its own cell to the right and
//! down, and only when all cells of the block are empty: that bounds it. An array whose turn has not come
//! is such an array too; a formula that needs one of its cells is calculated again after it.

use std::collections::HashSet;

use super::own_row::stored_form;
use super::{spill, tokenize, CellEntry, Parser, SheetGrid, StoredForm, Token};
use crate::a1::col_idx_to_letters;

/// A cell as row and column, from 1.
type At = (usize, usize);

/// A block of cells: first row and column, last row and column.
pub(super) type Block = (usize, usize, usize, usize);

/// Cells between an array and a cell that are looked at; behind that many it may fill the cell.
const MAX_BETWEEN: usize = 4_000;

/// Functions with one result, whatever is in them.
const ONE_RESULT: &[&str] = &[
    "SUM",
    "SUMPRODUCT",
    "AVERAGE",
    "COUNT",
    "COUNTA",
    "MAX",
    "MIN",
    "PRODUCT",
    "MEDIAN",
    "ROWS",
    "COLUMNS",
    "TEXTJOIN",
    "AND",
    "OR",
];

fn is_in(at: At, block: Block) -> bool {
    (block.0..=block.2).contains(&at.0) && (block.1..=block.3).contains(&at.1)
}

/// Whether an array at `anchor` may fill a cell of `block`, as `empty` tells which cells are empty. True
/// for a block that holds the anchor itself.
fn reaches(anchor: At, block: Block, empty: impl Fn(&At) -> bool) -> bool {
    // The nearest cell of the block: an array that fills any other one fills it too.
    let (row, col) = (block.0.max(anchor.0), block.1.max(anchor.1));
    if row > block.2 || col > block.3 {
        return false;
    }
    let between = (anchor.0..=row).flat_map(|r| (anchor.1..=col).map(move |c| (r, c)));
    between
        .take(MAX_BETWEEN)
        .all(|at| at == anchor || empty(&at))
}

/// Whether a formula that the file has as a dynamic array has one result for certain.
fn gives_one(raw: &str) -> bool {
    let Ok(tokens) = tokenize(raw) else {
        return false;
    };
    // An array function may stand in one that is not known: `TAKE(SORT(A1:A9),3)`.
    let array = |t: &Token| matches!(t, Token::Ident(name) if spill::ARRAY_FNS.contains(&spill::base_name(name)));
    if !tokens.iter().any(array) && stored_form(&tokens) == StoredForm::Array {
        return true;
    }
    let [Token::Ident(name), Token::LParen, rest @ ..] = tokens.as_slice() else {
        return false;
    };
    let mut depth = 1usize;
    let closes = rest.iter().position(|t| {
        match t {
            Token::LParen => depth += 1,
            Token::RParen => depth -= 1,
            _ => {}
        }
        depth == 0
    });
    closes == rest.len().checked_sub(1) && ONE_RESULT.contains(&name.as_str())
}

impl SheetGrid {
    /// Whether the formula of the cell `at` may fill other cells.
    pub(super) fn may_fill(&self, at: At, raw: &str) -> bool {
        !self.plain.contains(&at)
            && (spill::may_spill(raw) || (self.dynamic.contains(&at) && !gives_one(raw)))
    }

    fn has_no_value_yet(&self, at: &At) -> bool {
        self.waiting.contains(at) || self.open.contains(at)
    }

    /// The first array without a value (none here, or not yet) that may fill a cell of `block`. The formulas
    /// being evaluated (`visited`) are passed over: what fills a cell it depends on would be a circle.
    fn open_array(&self, block: Block, visited: &HashSet<At>) -> Option<At> {
        let empty = |at: &At| {
            matches!(self.cells.get(at), None | Some(CellEntry::Empty)) || self.held.contains(at)
        };
        let mut all = self.waiting.iter().chain(&self.open).copied();
        all.find(|a| !visited.contains(a) && reaches(*a, block, empty))
    }
}

impl Parser<'_> {
    /// Whether no array without a value here may fill a cell of `block` in the sheet `target`. Where one
    /// may, the formula has no value, and no error either.
    pub(super) fn is_settled(&mut self, target: &Option<String>, block: Block) -> bool {
        let found = match target {
            None => loop {
                let found = self.grid.open_array(block, self.visited);
                let Some(at) = found.filter(|a| is_in(*a, block)) else {
                    break found;
                };
                // One of the block is read like its other cells, and may have a value by now.
                let _ = self.grid.evaluate_value(at.0, at.1, self.visited);
                if self.grid.has_no_value_yet(&at) {
                    break found;
                }
            },
            Some(key) => {
                let open = self.grid.open_outside.get(key);
                let ext = self.grid.external.get(key);
                open.zip(ext).and_then(|(open, ext)| {
                    let empty = |at: &At| {
                        !(ext.values.contains_key(at)
                            || ext.texts.contains_key(at)
                            || ext.bools.contains_key(at)
                            || (ext.errors.contains_key(at) && !ext.gap_errors.contains(at)))
                    };
                    let mut all = open.iter().copied();
                    all.find(|a| reaches(*a, block, empty))
                })
            }
        };
        let Some((row, col)) = found else {
            return true;
        };
        let at = format!("{}{row}", col_idx_to_letters(col));
        self.note(format!("needs {at} (an array that may fill more cells)"));
        false
    }
}

#[cfg(test)]
#[path = "evaluator_open_tests.rs"]
mod tests;
