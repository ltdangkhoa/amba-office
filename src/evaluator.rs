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
use std::sync::Arc;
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
/// Why a formula that is stored plain has no value where it is not certain which cells of a range it
/// takes, as in `SUM(A1:A3*B1:B3)`; the reason of an
/// [`UnresolvedCell`](crate::xlsx::recalc::UnresolvedCell). It says what to write instead.
pub const UNSURE_RANGE: &str =
    "a plain formula may take one cell of a range here, or all of them; \
     SUMPRODUCT or an array formula takes them all";

/// Why a formula has no value whose turn did not come before the evaluation ran out of time
/// ([`EVAL_TIME_BUDGET`]) or steps ([`MAX_EVAL_STEPS`]); the reason of an
/// [`UnresolvedCell`](crate::xlsx::recalc::UnresolvedCell). Its saved value may be out of date.
pub const OUT_OF_TIME: &str = "the calculation ran out of time before this formula";

/// Why a part of a formula that is not read has no value.
fn unread(sign: char) -> String {
    match sign {
        // Put there by [`own_row::one_value`]; a colon of the formula is a part of its own.
        ':' => UNSURE_RANGE.into(),
        _ => format!("{sign} is not computable here"),
    }
}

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
    /// Those of `texts` that are results of formulas.
    pub formula_texts: HashSet<(usize, usize)>,
    /// Logical cells and logical results of formulas (not in `values`: ranges skip them).
    pub bools: HashMap<(usize, usize), bool>,
    /// Last used row (1-based); whole-column references stop here.
    pub max_row: usize,
    /// Last used column (1-based).
    pub max_col: usize,
    /// Cells whose value is an Excel error (`#N/A`, `#DIV/0!`), by cell.
    pub errors: HashMap<(usize, usize), &'static str>,
    /// Those of `errors` that a spreadsheet surely shows as well.
    pub sure_errors: HashSet<(usize, usize)>,
    /// Those of `errors` where a spreadsheet may well have a value.
    pub gap_errors: HashSet<(usize, usize)>,
    /// Spill ranges of the sheet by anchor, for `Sheet2!A1#`.
    pub spills: HashMap<(usize, usize), (usize, usize)>,
}

/// What a `SUBTOTAL` of another sheet leaves out of a sheet: rows and cells from 1.
#[derive(Debug, Clone, Default)]
struct LeftOut {
    hidden_rows: HashSet<usize>,
    filtered_rows: HashSet<usize>,
    /// The formulas that are subtotals themselves.
    subtotals: HashSet<(usize, usize)>,
}

/// Tells each of the sheets what a `SUBTOTAL` leaves out of the others.
fn share_left_out(sheets: &mut [SheetGrid]) {
    if sheets.len() < 2 {
        return;
    }
    let all: HashMap<String, Arc<LeftOut>> = sheets
        .iter()
        .filter_map(|g| Some((sheet_key(g.name.as_deref()?), Arc::new(g.left_out()))))
        .collect();
    for g in sheets {
        g.left_outside = all.clone();
    }
}

/// Whether `formula` calls `SUBTOTAL` or `AGGREGATE`: another one leaves its value out.
pub(crate) fn is_subtotal(formula: &str) -> bool {
    let bytes = formula.as_bytes();
    let ends = |at: usize, name: &[u8]| {
        at >= name.len() && bytes[at - name.len()..at].eq_ignore_ascii_case(name)
    };
    let opens = bytes.iter().enumerate().filter(|(_, b)| **b == b'(');
    opens
        .into_iter()
        .any(|(at, _)| ends(at, b"SUBTOTAL") || ends(at, b"AGGREGATE"))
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
    /// The steps of the passes before this one.
    #[cfg(test)]
    earlier: usize,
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
    pub external: HashMap<String, Arc<ExternalSheet>>,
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
    /// Those of `errors` that a spreadsheet surely shows as well: the ones the file has, and what
    /// [`SheetGrid::sure_error`] names. Any other may come from something this evaluator reads
    /// differently or does not know.
    pub sure_errors: HashSet<(usize, usize)>,
    /// Those of `errors` where a spreadsheet may well have a value: `IFERROR` does not catch them.
    pub gap_errors: HashSet<(usize, usize)>,
    /// A formula was met while it was being evaluated: the sheet has a circular reference.
    pub(crate) circular: bool,
    /// Dynamic-array results (F-spill): the anchor cell of each formula that spills, with the
    /// rows and columns of its range. The cells of the range other than the anchor hold the
    /// values as plain numbers and texts, so formulas that read them need nothing special.
    pub spills: HashMap<(usize, usize), (usize, usize)>,
    /// Formulas that are stored plain, by cell: where one value is needed they take from a range the
    /// cell of their own row or column, and they fill no other cell.
    pub(crate) plain: HashSet<(usize, usize)>,
    /// Formulas whose array has no room: `#SPILL!` is theirs, and not of a cell they read.
    pub(crate) blocked: HashSet<(usize, usize)>,
    /// Formulas that the file has as dynamic arrays, whatever their functions are.
    pub(crate) dynamic: HashSet<(usize, usize)>,
    /// Cells that arrays without a value here filled before: no obstacle for an array.
    pub(crate) held: HashSet<(usize, usize)>,
    /// Arrays whose turn to be calculated has not come.
    waiting: BTreeSet<(usize, usize)>,
    /// Arrays without a value here, which may fill empty cells.
    open: BTreeSet<(usize, usize)>,
    /// Those of the other sheets, by [`sheet_key`].
    open_outside: HashMap<String, Vec<(usize, usize)>>,
    /// What a `SUBTOTAL` leaves out of the other sheets, by [`sheet_key`].
    left_outside: HashMap<String, Arc<LeftOut>>,
    /// The other sheets with a circular reference, by [`sheet_key`].
    circles_outside: HashSet<String>,
    /// Hidden rows (1-based) of this sheet, which `SUBTOTAL(101…111, …)` skips.
    pub hidden_rows: HashSet<usize>,
    /// Rows (1-based) a filter hides: hidden rows inside the data rows of a sheet AutoFilter
    /// or a table filter with at least one filtered column (Excel counts every hidden row of
    /// a filtered range as filtered). Every `SUBTOTAL` skips them, 1–11 as well as 101–111.
    pub filtered_rows: HashSet<usize>,
    /// The workbook counts its days from 1904 (`workbookPr date1904`): the date functions, `TEXT`
    /// and dates in texts take and give such numbers.
    pub date1904: bool,
    /// The moment of `TODAY()` and `NOW()`; `None`: they are not known.
    pub(crate) clock: Option<crate::clock::LocalTime>,
    /// The defined names of the workbook, which `INDIRECT` finds by a text.
    pub(crate) names: Option<Arc<crate::xlsx::names::Names>>,
    budget: EvalBudget,
    /// The columns that lookups ask often, while an evaluation runs.
    index: index::Indexes,
}

/// The number of 1904-01-01, day 0 of the 1904 system, in the 1900 system.
pub(crate) const DAYS_TO_1904: i64 = 1462;

/// The number of a day in the 1900 system.
pub(crate) fn date_serial(year: i64, month: i64, day: i64) -> i64 {
    dates::serial(year, month, day)
}

impl SheetGrid {
    /// Says what moment `TODAY()` and `NOW()` stand for in the formulas of this sheet. Without one
    /// (the default) they are functions the evaluator does not know, and a formula with them has no
    /// value. The sheets that are calculated together take the same.
    pub fn set_clock(&mut self, clock: Option<crate::clock::LocalTime>) {
        self.clock = clock;
    }

    /// What a day number of this workbook lacks to one of the 1900 system.
    fn epoch(&self) -> i64 {
        if self.date1904 {
            DAYS_TO_1904
        } else {
            0
        }
    }

    /// The day a text with the year first names, as a number of this workbook.
    fn day_of(&self, text: &str) -> Option<f64> {
        let day = dates::iso_text(text)? - self.epoch();
        (day >= 0).then_some(day as f64)
    }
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
    evaluate_workbook_until(sheets, Instant::now() + EVAL_TIME_BUDGET);
}

/// [`evaluate_workbook`] with an explicit wall-clock deadline.
pub(crate) fn evaluate_workbook_until(sheets: &mut [SheetGrid], deadline: Instant) {
    share_left_out(sheets);
    for pass in 0..=sheets.len() {
        if pass > 0 {
            let snapshots: HashMap<String, Arc<ExternalSheet>> = sheets
                .iter()
                .filter_map(|g| {
                    g.name
                        .as_deref()
                        .map(|n| (sheet_key(n), Arc::new(g.snapshot())))
                })
                .collect();
            let open: HashMap<String, Vec<(usize, usize)>> = sheets
                .iter()
                .filter(|g| !g.open.is_empty())
                .filter_map(|g| {
                    Some((
                        sheet_key(g.name.as_deref()?),
                        g.open.iter().copied().collect(),
                    ))
                })
                .collect();
            let circles: HashSet<String> = sheets
                .iter()
                .filter(|g| g.circular)
                .filter_map(|g| g.name.as_deref().map(sheet_key))
                .collect();
            for g in sheets.iter_mut() {
                g.external = snapshots.clone();
                g.circles_outside = circles.clone();
                g.open_outside = open.clone();
            }
        }
        let before: usize = sheets.iter().map(SheetGrid::uncached_formulas).sum();
        for g in sheets.iter_mut() {
            g.evaluate_all_until(deadline);
        }
        let after: usize = sheets.iter().map(SheetGrid::uncached_formulas).sum();
        if after == 0 || (pass > 0 && after == before) {
            break;
        }
        if Instant::now() > deadline {
            // Another pass might have given them a value.
            let waiting = sheets.iter_mut().filter(|g| g.uncached_formulas() > 0);
            waiting.for_each(|g| g.budget.exhausted = true);
            break;
        }
    }
}

/// Whether the operands of a formula have operators between them, and ranges are between two cells or
/// columns: `A1:A3 A2:A4` and `A1:INDEX(A:A,3)` are not plain.
fn is_plain(tokens: &[Token]) -> bool {
    let corner = |t: Option<&Token>| {
        let Some(Token::Ident(name)) = t else {
            return false;
        };
        let at = split_sheet_prefix(name).1;
        parse_cell_ref(at).is_some() || parse_col_ref(at).is_some()
    };
    // `ended`: an operand is complete, so that an operator or the end has to follow.
    let (mut depth, mut ended) = (0usize, false);
    for (i, t) in tokens.iter().enumerate() {
        let after_name = i > 0 && matches!(tokens[i - 1], Token::Ident(_));
        ended = match t {
            Token::Ident(_) | Token::Number(_) | Token::StringLit(_) | Token::Error(_) if ended => {
                return false
            }
            Token::Ident(_) | Token::Number(_) | Token::StringLit(_) | Token::Error(_) => true,
            Token::LParen if ended && !after_name => return false,
            Token::LParen => {
                depth += 1;
                false
            }
            Token::RParen if depth == 0 => return false,
            Token::RParen => {
                depth -= 1;
                true
            }
            Token::Percent => ended,
            Token::Hash | Token::Unread(_) => return false,
            Token::Colon => {
                let call = tokens.get(i + 2) == Some(&Token::LParen);
                if !after_name || call || !corner(tokens.get(i - 1)) || !corner(tokens.get(i + 1)) {
                    return false;
                }
                false
            }
            _ => false,
        };
    }
    depth == 0
}

/// An Excel error, whether a spreadsheet surely shows it too, and whether it may well have a value
/// there.
type ErrorSeen = (&'static str, bool, bool);

/// Whether a formula has another value stored as an array than stored plain, or may have: it has a
/// range where one value is needed (`SUM(A1:A3*2)`).
pub(crate) fn is_other_as_array(raw: &str) -> bool {
    raw.contains([':', '#', '(']) && tokenize(raw).is_ok_and(|t| own_row::is_other_as_array(&t))
}

/// How a formula has to be stored in a new file: see [`stored_form`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum StoredForm {
    /// Plain: `SUM(A1:A3)`, `SUMPRODUCT(A1:A3*2)`.
    Plain,
    /// As a dynamic array (`t="array"` with its mark): stored plain, a spreadsheet takes one cell
    /// of a range. The result is one value (`SUM(A1:A3*2)`), or what an array function gives
    /// (`FILTER`), which a spreadsheet shows whole.
    Array,
    /// Neither: it calculates with a range and has several results, or it is not certain that it has
    /// one (`A1:A3*2`, `VLOOKUP(A1:A3,D:E,2,0)`).
    Several,
}

/// How a formula, with A1 references, has to be stored in a new file to have the value that
/// [`SheetGrid::set_formula`] gives it. A formula with a function that is not known here is plain as
/// long as the function gets its ranges as they are (`FTEST(A1:A9)`), and so is one that cannot be
/// read. An array may have no value here: `FTEST(IF(A1:A9>2,B1:B9))` has one result for certain,
/// which this crate does not calculate.
pub fn stored_form(raw: &str) -> StoredForm {
    if !raw.contains([':', '#', '(']) {
        return StoredForm::Plain;
    }
    tokenize(raw).map_or(StoredForm::Plain, |t| {
        own_row::stored_form(&moving::as_ranges(t))
    })
}

/// Whether it is certain what a formula that is stored plain in the cell `at` (row and column from 1)
/// takes from its ranges ([`SheetGrid::plain`]). True for one that is not read at all.
pub(crate) fn is_certain_plain(raw: &str, at: (usize, usize)) -> bool {
    !raw.contains([':', '#', '(']) || tokenize(raw).map_or(true, |t| own_row::is_certain(t, at))
}

/// The value of a formula and, when it has none, why and which error it is, if the evaluator can
/// tell. `plain`: the cell (row, column) of a formula that is stored plain, see [`SheetGrid::plain`].
fn evaluate_formula_internal(
    raw: &str,
    at: Option<(usize, usize)>,
    plain: Option<(usize, usize)>,
    grid: &mut SheetGrid,
    visited: &mut HashSet<(usize, usize)>,
) -> (
    Option<Val>,
    Option<String>,
    Option<ErrorSeen>,
    Option<spill::Arr>,
) {
    let tokens = match tokenize(raw) {
        Ok(t) if !t.is_empty() => t,
        Ok(_) => return (None, Some("empty formula".into()), None, None),
        Err(e) => return (None, Some(e), None, None),
    };
    let tokens = moving::references(tokens, at, grid, visited);
    let tokens = match plain {
        Some(at) => own_row::one_value(tokens, at),
        None => tokens,
    };
    let mut parser = Parser::new(&tokens, at, grid, visited);
    let mut array = None;
    let v = if spill::is_dynamic(&tokens) {
        let lone = spill::is_lone_xlookup(&tokens);
        parser.doubt |= !lone;
        match parser.parse_array_formula() {
            Some(arr) if plain.is_some() && arr.rows * arr.cols > 1 => {
                parser.note("several values in a formula that is stored for one");
                None
            }
            Some(arr) => {
                let first = arr.cell(0, 0);
                let several = arr.rows * arr.cols > 1;
                if plain.is_none() && (several || spill::is_array_formula(&tokens)) {
                    array = Some(arr);
                }
                let v =
                    first.map_or_else(|e| parser.element_error(e, "the result is an error"), Some);
                parser.sure = lone && parser.missed;
                v
            }
            None => None,
        }
    } else {
        parser.parse_expression().map(|v| parser.result(v))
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
        let sure = parser.sure && !parser.doubt;
        parser.error_kind.map(|kind| (kind, sure, parser.gap))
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
    let v = evaluate_formula_internal(formula, None, None, grid, &mut visited).0;
    grid.index.end();
    v
}

/// The value of a rule's `formula` for the cell `at` (row and column from 1). `None` when it has none that is
/// certain, or is an array. Ranges are read as arrays, as rules do it. `new`: the cells of `grid` are
/// not those of the last call; otherwise its indexes are still good.
pub(crate) fn evaluate_rule(
    formula: &str,
    at: (usize, usize),
    grid: &mut SheetGrid,
    new: bool,
) -> Option<Val> {
    let deadline = Instant::now() + EVAL_TIME_BUDGET;
    match new {
        true => grid.begin_budget(deadline),
        false => grid.more_budget(deadline),
    }
    grid.circular = false;
    let mut visited = HashSet::new();
    let (v, _, _, array) = evaluate_formula_internal(formula, Some(at), None, grid, &mut visited);
    let several = array.is_some_and(|a| a.rows * a.cols > 1);
    v.filter(|_| !several && !grid.circular)
}

/// Whether every sign of `formula` is read here: false for an array in braces, a reference to
/// several sheets, a whole row, two ranges side by side and the like. What stands in brackets is
/// not judged.
pub(crate) fn reads_signs(formula: &str) -> bool {
    let Ok(tokens) = tokenize(formula) else {
        return false;
    };
    let is_name = |t: Option<&Token>| matches!(t, Some(Token::Ident(_)));
    !tokens.iter().enumerate().any(|(i, t)| match t {
        Token::Unread(sign) => *sign != '[',
        Token::Colon => {
            let last = match tokens.get(i + 1) {
                Some(Token::Ident(name)) => !name.contains('!'),
                _ => false,
            };
            i == 0
                || !is_name(tokens.get(i - 1))
                || !last
                || tokens.get(i + 2) == Some(&Token::LParen)
        }
        Token::Ident(_) | Token::RParen => is_name(tokens.get(i + 1)),
        _ => false,
    })
}

/// Like [`evaluate_formula_value`], with the Excel error (`#N/A`) when the formula has one.
pub fn evaluate_formula_result(
    formula: &str,
    grid: &mut SheetGrid,
) -> Result<Val, Option<&'static str>> {
    grid.begin_budget(Instant::now() + EVAL_TIME_BUDGET);
    let mut visited = HashSet::new();
    let (v, _, e, _) = evaluate_formula_internal(formula, None, None, grid, &mut visited);
    grid.index.end();
    v.ok_or(e.map(|(kind, ..)| kind))
}

/// The text of a number with the 15 digits a spreadsheet keeps: `1234.0` is `1234` and `0.1+0.2`
/// is `0.3`. An exponent stands where a spreadsheet writes one for a cell without a number format:
/// below 0.0001 (`3.93700787401575E-05`) and from 1E+21 on. A whole number keeps all its digits.
pub fn format_formula_result(val: f64) -> String {
    let digits = if val.fract() == 0.0 {
        val
    } else {
        format!("{val:.14e}").parse().unwrap_or(val)
    };
    if digits == 0.0 {
        return "0".into();
    }
    if !digits.is_finite() || (1e-4..1e21).contains(&digits.abs()) {
        return format!("{digits}");
    }
    let text = format!("{digits:e}");
    let (number, exponent) = text.split_once('e').unwrap_or((&text, "0"));
    let (sign, exponent) = match exponent.strip_prefix('-') {
        Some(e) => ('-', e),
        None => ('+', exponent),
    };
    format!("{number}E{sign}{exponent:0>2}")
}

#[path = "evaluator_criteria.rs"]
mod criteria;

#[path = "evaluator_moving.rs"]
mod moving;

#[path = "evaluator_functions.rs"]
mod functions;

#[path = "evaluator_dates.rs"]
mod dates;

#[path = "evaluator_decimal.rs"]
pub(crate) mod decimal;

#[path = "evaluator_text_fns.rs"]
mod text_fns;

#[path = "evaluator_math_fns.rs"]
mod math_fns;

#[path = "evaluator_stats.rs"]
mod stats;

#[path = "evaluator_finance.rs"]
mod finance;

#[path = "evaluator_numbers.rs"]
mod numbers;

#[path = "evaluator_assets.rs"]
mod assets;

#[path = "evaluator_parts.rs"]
mod parts;

#[path = "evaluator_times.rs"]
mod times;

#[path = "evaluator_number_text.rs"]
mod number_text;

#[path = "evaluator_refs.rs"]
mod refs;

#[path = "evaluator_grid.rs"]
mod grid;

#[path = "evaluator_index.rs"]
mod index;

#[path = "evaluator_rounds.rs"]
pub(crate) mod rounds;

#[path = "evaluator_miss.rs"]
mod miss;

#[path = "evaluator_open.rs"]
mod open;

#[path = "evaluator_parser.rs"]
mod parser;

pub(crate) use criteria::own_row::is_not_calculated;
use criteria::{own_row, spill};
#[cfg(test)]
use parser::general;
use parser::{compare, text_of, FnArg, Parser};

#[cfg(test)]
#[path = "evaluator_try.rs"]
pub(crate) mod try_formula;

#[cfg(test)]
#[path = "evaluator_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "evaluator_bool_tests.rs"]
mod bool_tests;
