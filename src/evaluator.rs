//! A small Excel formula evaluator, used to refresh cached formula values after an edit
//! (see [`crate::xlsx::recalc`]) and to compute results for new workbooks.
//!
//! # Data model
//!
//! A [`SheetGrid`] holds one worksheet's cells keyed by `(row, col)`, both **1-based**
//! (`(1, 1)` is `A1`). Cells are numbers, texts, logicals, formulas (the text with its leading `=`,
//! plus the cached result once known) or empty. Several grids form a workbook: give each a
//! name ([`SheetGrid::named`]) and evaluate them together with [`evaluate_workbook`] so
//! cross-sheet references resolve.
//!
//! The evaluator covers common arithmetic, comparison, text, lookup, criteria (`SUMIFS`,
//! `COUNTIFS`…) and date functions. A formula it cannot compute (an unknown function, a
//! cycle, a budget limit, a reference to a sheet it was not given) gets **no value** rather
//! than a guess, and [`SheetGrid::issues`] says why; the host leaves such cells for Excel to
//! recompute. Work is bounded by [`MAX_RANGE_CELLS`], [`MAX_EVAL_STEPS`],
//! [`MAX_EVAL_DEPTH`] and [`EVAL_TIME_BUDGET`].
//!
//! # Example
//!
//! ```
//! use amba_office::evaluator::{evaluate_formula, SheetGrid};
//!
//! let mut grid = SheetGrid::new();
//! grid.set_number(1, 1, 1200.0); // A1
//! grid.set_number(2, 1, 34.5); // A2
//! grid.set_formula(3, 1, "=SUM(A1:A2)".into(), None); // A3
//! grid.evaluate_all();
//! assert_eq!(grid.formula_value(3, 1), Some(amba_office::evaluator::Val::Num(1234.5)));
//! assert_eq!(evaluate_formula("=A3*2", &mut grid), Some(2469.0));
//! ```

use std::collections::{BTreeSet, HashMap, HashSet};
use std::time::{Duration, Instant};

use crate::a1::{
    col_idx_to_letters, parse_cell_ref, parse_col_ref, split_sheet_prefix, EXCEL_MAX_ROW,
};

use super::formula_tokens::{tokenize, Token};

/// Largest range (after clamping to the target sheet's used range) a formula may expand.
/// Larger ranges evaluate to "no value" (like `#REF!`) instead of being walked.
pub const MAX_RANGE_CELLS: usize = 5_000_000;
/// Cell visits allowed per evaluation pass before evaluation gives up.
pub const MAX_EVAL_STEPS: usize = 20_000_000;
/// Wall-clock budget for one `evaluate_all` / `evaluate_formula` / workbook evaluation.
pub const EVAL_TIME_BUDGET: Duration = Duration::from_secs(5);
/// Maximum formula dependency depth (recursion guard; deeper chains stay uncomputed).
pub const MAX_EVAL_DEPTH: usize = 256;

/// A single cell entry in the evaluation grid.
#[derive(Debug, Clone, PartialEq)]
pub enum CellEntry {
    /// A number constant.
    Number(f64),
    /// A text constant.
    Text(String),
    /// A logical constant (`t="b"`): `TRUE` or `FALSE`.
    Bool(bool),
    /// A formula.
    Formula {
        /// The formula text, with its leading `=`.
        raw: String,
        /// The numeric result once known (cached in the file or evaluated); `None` while
        /// unknown or when the result is a text or a logical (see
        /// [`SheetGrid::text_results`], [`SheetGrid::bool_results`]).
        cached_result: Option<f64>,
    },
    /// An empty cell.
    Empty,
}

/// A value inside formula evaluation: formulas such as
/// `="Q"&ROUNDUP(VALUE(RIGHT(A2,2))/3,0)` produce text, and criteria functions match it.
#[derive(Debug, Clone, PartialEq)]
pub enum Val {
    /// A number (dates are serial numbers).
    Num(f64),
    /// A text.
    Text(String),
    /// A logical (`TRUE`/`FALSE`, a comparison): 1 and 0 in arithmetic, skipped by
    /// aggregates in ranges and arrays, sorted after texts.
    Bool(bool),
    /// An empty cell (0 in arithmetic, `""` in text).
    Empty,
}

/// Evaluated values of another sheet of the same workbook, used for cross-sheet refs.
#[derive(Debug, Clone, Default)]
pub struct ExternalSheet {
    /// Numeric values by 1-based `(row, col)`.
    pub values: HashMap<(usize, usize), f64>,
    /// Formula cells whose value is not known (yet): refs to them yield no value.
    pub pending: HashSet<(usize, usize)>,
    /// Text cells and text results of formulas (`SUMIFS` over another sheet, `&`).
    pub texts: HashMap<(usize, usize), String>,
    /// Text results of formulas (not counted by `SUM` even when they look numeric).
    pub formula_texts: HashSet<(usize, usize)>,
    /// Logical cells and logical results of formulas (not in `values`: ranges skip them).
    pub bools: HashMap<(usize, usize), bool>,
    /// Last used row (1-based); whole-column references stop here.
    pub max_row: usize,
    /// Last used column (1-based).
    pub max_col: usize,
    /// Cells whose value is an Excel error (`#N/A`, `#DIV/0!`), by cell.
    pub errors: HashMap<(usize, usize), &'static str>,
    /// Spill ranges of the sheet by anchor, for `Sheet2!A1#`.
    pub spills: HashMap<(usize, usize), (usize, usize)>,
}

/// Case-insensitive key for sheet-name lookups (Excel sheet names are case-insensitive).
pub fn sheet_key(name: &str) -> String {
    name.to_uppercase()
}

#[derive(Debug, Clone, Default)]
struct EvalBudget {
    steps: usize,
    deadline: Option<Instant>,
    exhausted: bool,
}

/// A 2D grid of cells for a single worksheet (1-indexed row and col).
/// Row 1 is usually headers, Row 2 is first data row.
/// Col 1 is 'A', Col 2 is 'B', etc.
#[derive(Debug, Clone, Default)]
pub struct SheetGrid {
    /// The cells by 1-based `(row, col)`; absent cells are empty.
    pub cells: HashMap<(usize, usize), CellEntry>,
    /// Last used row (1-based); grows as cells are set.
    pub max_row: usize,
    /// Last used column (1-based); grows as cells are set.
    pub max_col: usize,
    /// This sheet's name, so `ThisSheet!A1` resolves locally.
    pub name: Option<String>,
    /// Other sheets of the workbook keyed by [`sheet_key`]; refs to sheets not listed
    /// here evaluate to no value (the formula is left for Excel to compute).
    pub external: HashMap<String, ExternalSheet>,
    /// Formulas whose value is a text (`="Q"&B2`), by cell.
    pub text_results: HashMap<(usize, usize), String>,
    /// Formulas whose value is a logical (`=A1>2`, `=AND(…)`), by cell.
    pub bool_results: HashMap<(usize, usize), bool>,
    /// Why a formula has no value (`unsupported function LOOKUP`, `division by zero`,
    /// `needs 'Du lieu'!D2`), by cell; cleared when a later pass computes it.
    pub issues: HashMap<(usize, usize), String>,
    /// Functions met that the evaluator does not know.
    pub unsupported: BTreeSet<String>,
    /// Formulas (and cached error literals) whose value is an Excel error such as `#N/A`
    /// or `#DIV/0!`, by cell. Such a cell has no number or text value; a formula
    /// that refers to it gets the same error, unless `IFERROR` catches it.
    pub errors: HashMap<(usize, usize), &'static str>,
    /// Dynamic-array results (F-spill): the anchor cell of each formula that spills, with the
    /// rows and columns of its range. The cells of the range other than the anchor hold the
    /// values as plain numbers and texts, so formulas that read them need nothing special.
    pub spills: HashMap<(usize, usize), (usize, usize)>,
    /// Hidden rows (1-based) of this sheet, which `SUBTOTAL(101…111, …)` skips.
    pub hidden_rows: HashSet<usize>,
    /// Rows (1-based) a filter hides: hidden rows inside the data rows of a sheet AutoFilter
    /// or a table filter with at least one filtered column (Excel counts every hidden row of
    /// a filtered range as filtered). Every `SUBTOTAL` skips them, 1–11 as well as 101–111.
    pub filtered_rows: HashSet<usize>,
    budget: EvalBudget,
}

/// Clean numeric text like "123.45", "$1,200" or "50%".
pub(super) fn numeric_text(s: &str) -> Option<f64> {
    let clean = s.trim().trim_start_matches('$').replace(',', "");
    if clean.ends_with('%') {
        clean
            .trim_end_matches('%')
            .trim()
            .parse::<f64>()
            .ok()
            .map(|p| p / 100.0)
    } else {
        clean.parse::<f64>().ok()
    }
}

/// Evaluates every sheet of a workbook, resolving cross-sheet references
/// (`Ledger!D2`, `'P&L'!B3`, `Ledger!D:D`). Each grid must carry its `name`.
/// Repeats until no new values appear (at most one pass per sheet + 1), all passes
/// sharing one [`EVAL_TIME_BUDGET`].
pub fn evaluate_workbook(sheets: &mut [SheetGrid]) {
    let deadline = Instant::now() + EVAL_TIME_BUDGET;
    for pass in 0..=sheets.len() {
        if pass > 0 {
            let snapshots: HashMap<String, ExternalSheet> = sheets
                .iter()
                .filter_map(|g| g.name.as_deref().map(|n| (sheet_key(n), g.snapshot())))
                .collect();
            for g in sheets.iter_mut() {
                g.external = snapshots.clone();
            }
        }
        let before: usize = sheets.iter().map(SheetGrid::uncached_formulas).sum();
        for g in sheets.iter_mut() {
            g.evaluate_all_until(deadline);
        }
        let after: usize = sheets.iter().map(SheetGrid::uncached_formulas).sum();
        if after == 0 || (pass > 0 && after == before) || Instant::now() > deadline {
            break;
        }
    }
}

/// The value of a formula and, when it has none, why and which Excel error it is (if the
/// evaluator can tell).
fn evaluate_formula_internal(
    raw: &str,
    grid: &mut SheetGrid,
    visited: &mut HashSet<(usize, usize)>,
) -> (
    Option<Val>,
    Option<String>,
    Option<&'static str>,
    Option<spill::Arr>,
) {
    let tokens = match tokenize(raw) {
        Ok(t) if !t.is_empty() => t,
        Ok(_) => return (None, Some("empty formula".into()), None, None),
        Err(e) => return (None, Some(e), None, None),
    };
    let mut parser = Parser {
        tokens: &tokens,
        pos: 0,
        grid,
        visited,
        error_value: false,
        error_kind: None,
        issue: None,
        scratch: Vec::new(),
    };
    let mut array = None;
    let v = if spill::is_dynamic(&tokens) {
        match parser.parse_array_formula() {
            Some(arr) => {
                let first = arr.cell(0, 0);
                if arr.rows * arr.cols > 1 || spill::is_array_formula(&tokens) {
                    array = Some(arr);
                }
                first.map_or_else(|e| parser.excel_error_as(e, "the result is an error"), Some)
            }
            None => None,
        }
    } else {
        parser.parse_expression()
    };
    parser.drop_scratch();
    if (v.is_some() || array.is_some()) && parser.pos < tokens.len() {
        return (
            None,
            Some("could not read the whole formula".into()),
            None,
            None,
        );
    }
    let error = if v.is_none() && parser.error_value {
        parser.error_kind
    } else {
        None
    };
    (v, parser.issue, error, array)
}

/// The canonical spelling of an Excel error literal (`#N/A`); `#VALUE!` for anything else.
pub fn error_literal(s: &str) -> &'static str {
    const KNOWN: [&str; 10] = [
        "#SPILL!",
        "#CALC!",
        "#NULL!",
        "#DIV/0!",
        "#VALUE!",
        "#REF!",
        "#NAME?",
        "#NUM!",
        "#N/A",
        "#GETTING_DATA",
    ];
    let t = s.trim();
    KNOWN
        .iter()
        .find(|k| k.eq_ignore_ascii_case(t))
        .copied()
        .unwrap_or("#VALUE!")
}

/// Evaluates an Excel formula against a SheetGrid, returning the computed number.
pub fn evaluate_formula(formula: &str, grid: &mut SheetGrid) -> Option<f64> {
    match evaluate_formula_value(formula, grid)? {
        Val::Num(n) => Some(n),
        Val::Text(t) => numeric_text(&t),
        Val::Bool(b) => Some(f64::from(u8::from(b))),
        Val::Empty => Some(0.0),
    }
}

/// Evaluates an Excel formula against a SheetGrid, returning its value (number or text).
pub fn evaluate_formula_value(formula: &str, grid: &mut SheetGrid) -> Option<Val> {
    grid.begin_budget(Instant::now() + EVAL_TIME_BUDGET);
    let mut visited = HashSet::new();
    evaluate_formula_internal(formula, grid, &mut visited).0
}

/// Like [`evaluate_formula_value`], with the Excel error (`#N/A`) when the formula has one.
pub fn evaluate_formula_result(
    formula: &str,
    grid: &mut SheetGrid,
) -> Result<Val, Option<&'static str>> {
    grid.begin_budget(Instant::now() + EVAL_TIME_BUDGET);
    let mut visited = HashSet::new();
    let (v, _, e, _) = evaluate_formula_internal(formula, grid, &mut visited);
    v.ok_or(e)
}

/// Cleanly formats a formula result for Excel caching:
/// `1234.0` -> `"1234"`
/// `1234.56` -> `"1234.56"`
pub fn format_formula_result(val: f64) -> String {
    if (val.fract()).abs() < 1e-9 {
        format!("{:.0}", val)
    } else {
        let s = format!("{:.6}", val);
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

#[path = "evaluator_criteria.rs"]
mod criteria;

#[path = "evaluator_functions.rs"]
mod functions;

#[path = "evaluator_dates.rs"]
mod dates;

#[path = "evaluator_refs.rs"]
mod refs;

#[path = "evaluator_grid.rs"]
mod grid;

#[path = "evaluator_parser.rs"]
mod parser;

use criteria::spill;
use parser::{compare, general, text_of, FnArg, Parser};

#[cfg(test)]
#[path = "evaluator_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "evaluator_bool_tests.rs"]
mod bool_tests;
