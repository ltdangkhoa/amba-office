//! The formulas of rules: conditional formats and data validation.
//!
//! A rule's formula is calculated for each cell it covers, moved from the first one. Most of them
//! ask the same cells again (`COUNTIF($A$2:$A$9000,$A2)>1`), so a sheet keeps the cells its rules
//! have read, with the indexes the evaluator makes of them, until its values change
//! ([`RuleCells`]). Who has no such store pays for the reading each time.
//!
//! What a formula may not have: functions the evaluator does not calculate, names, other sheets
//! unless the caller has them, and whatever depends on more than values (`SUBTOTAL`, `OFFSET`,
//! `RAND`). [`is_read`] tells that from the text. A formula without a *certain* value has none.

use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::a1::{parse_cell_ref, parse_col_ref, split_sheet_prefix};
use crate::clock::LocalTime;
use crate::evaluator::{self, ExternalSheet, SheetGrid, Val};
use crate::formula_tokens::{tokenize, Token};
use crate::verifier::refs::{self, RefEdit};
use crate::xlsx::cond_format::{CellLookup, CellRange};
use crate::xlsx::deps::{self, Area};

/// Cells with a value that one sheet keeps for its rules. A formula that reads more has no value.
pub(crate) const MAX_CELLS: usize = 1_000_000;
/// The rows that are read at once.
const BLOCK: u32 = 1024;
/// Results kept for formulas that read a range.
const MAX_KEPT: usize = 50_000;
/// A formula that takes longer for a cell is slow.
const SLOW: Duration = Duration::from_millis(5);
/// What the slow cells of a formula may take together until the values change. It has no value then.
const MAX_SLOW: Duration = Duration::from_secs(5);

/// Functions that make one number of ranges, however it is used.
const TOTALS: &[&str] = &[
    "AVERAGE",
    "AVERAGEA",
    "AVERAGEIF",
    "AVERAGEIFS",
    "COUNT",
    "COUNTA",
    "COUNTBLANK",
    "COUNTIF",
    "COUNTIFS",
    "GEOMEAN",
    "LARGE",
    "MAX",
    "MAXA",
    "MAXIFS",
    "MEDIAN",
    "MIN",
    "MINA",
    "MINIFS",
    "MODE",
    "MODE.SNGL",
    "PERCENTILE",
    "PERCENTILE.EXC",
    "PERCENTILE.INC",
    "PRODUCT",
    "QUARTILE",
    "QUARTILE.EXC",
    "QUARTILE.INC",
    "SMALL",
    "STDEV",
    "STDEV.P",
    "STDEV.S",
    "STDEVP",
    "SUM",
    "SUMIF",
    "SUMIFS",
    "SUMPRODUCT",
    "SUMSQ",
    "VAR",
    "VAR.P",
    "VAR.S",
    "VARP",
];

/// What a cell has for a formula.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum RuleCell {
    /// A value, and whether it is the result of a formula.
    Value(Val, bool),
    /// An error such as `#N/A`.
    Error(String),
    /// A formula without a value.
    Unknown,
}

impl RuleCell {
    /// The cell that shows `value`; `None` for an empty one.
    pub(crate) fn of(value: Val) -> Option<Self> {
        match value {
            Val::Empty => None,
            Val::Text(t) if crate::xlsx::cf_graphics::is_error(&Val::Text(t.clone())) => {
                Some(Self::Error(t))
            }
            v => Some(Self::Value(v, false)),
        }
    }
}

/// The cells that the rules of a sheet have read, for as long as no value changes.
#[derive(Debug, Default)]
pub struct RuleCells(Mutex<Option<Box<Kept>>>);

impl RuleCells {
    /// The values are others now.
    pub(crate) fn forget(&mut self) {
        self.0 = Mutex::default();
    }
}

/// A formula as it is written for the first cell of its rule.
#[derive(Clone, Debug)]
struct Read {
    areas: Vec<Area>,
    outside: Vec<(String, Area)>,
    /// It is the same for all cells for which its text is, and worth keeping.
    lasting: bool,
    /// Calls of [`TOTALS`] that are the same in every row (`MAX($B$2:$B$90)`), by their place in the
    /// text: each is calculated once.
    totals: Vec<Range<usize>>,
}

#[derive(Debug, Default)]
struct Kept {
    grid: SheetGrid,
    /// Blocks of [`BLOCK`] rows of a column that are in the grid.
    blocks: HashSet<(u32, u32)>,
    /// Columns of other sheets that are in the grid, from 0.
    outside: HashSet<(String, u32)>,
    formulas: HashMap<String, Option<Arc<Read>>>,
    results: HashMap<String, Option<Val>>,
    /// The time the slow cells of a formula took.
    slow: HashMap<String, Duration>,
    asked: usize,
}

/// Whether the formula of a rule can be calculated here; `outside`: also one that reads other sheets.
pub(crate) fn is_read(formula: &str, outside: bool) -> bool {
    let formula = bare(formula);
    let Some(read) = read(formula) else {
        return false;
    };
    if !outside && !read.outside.is_empty() {
        return false;
    }
    // With nothing in the cells it has some value, or an error, but meets what it does not know.
    let mut grid = SheetGrid::new();
    grid.set_clock(LocalTime::new(2000, 1, 1, 0, 0, 0));
    for (sheet, _) in &read.outside {
        grid.external
            .entry(evaluator::sheet_key(sheet))
            .or_default();
    }
    evaluator::evaluate_rule(formula, (1, 1), &mut grid, true);
    grid.unsupported.is_empty()
}

/// The cells of other sheets that a formula which [`is_read`] names, each with the name of its sheet.
pub(crate) fn sheets_read(formula: &str) -> Vec<(String, CellRange)> {
    let read = read(bare(formula)).map(|r| r.outside).unwrap_or_default();
    read.into_iter().map(|(s, a)| (s, range(&a))).collect()
}

fn bare(formula: &str) -> &str {
    let f = formula.trim();
    f.strip_prefix('=').unwrap_or(f).trim()
}

/// Whether every bracket is closed and every name is a cell, a column, a logical or a function.
fn is_whole(formula: &str) -> bool {
    let Ok(tokens) = tokenize(formula) else {
        return false;
    };
    let mut open = 0usize;
    for (i, token) in tokens.iter().enumerate() {
        match token {
            Token::LParen => open += 1,
            Token::RParen if open == 0 => return false,
            Token::RParen => open -= 1,
            Token::Ident(name) if tokens.get(i + 1) != Some(&Token::LParen) => {
                let (_, cell) = split_sheet_prefix(name);
                let column = || {
                    let beside = |t: Option<&Token>| t == Some(&Token::Colon);
                    parse_col_ref(cell).is_some()
                        && (beside(tokens.get(i + 1)) || (i > 0 && beside(tokens.get(i - 1))))
                };
                let logical = ["TRUE", "FALSE"]
                    .iter()
                    .any(|l| l.eq_ignore_ascii_case(name));
                if !logical && parse_cell_ref(cell).is_none() && !column() {
                    return false;
                }
            }
            _ => {}
        }
    }
    open == 0
}

fn read(formula: &str) -> Option<Read> {
    if formula.is_empty() || !evaluator::reads_signs(formula) || !is_whole(formula) {
        return None;
    }
    let info = deps::analyze(formula, "");
    let no = |name: &str| {
        let name = name.to_ascii_uppercase();
        evaluator::is_not_calculated(&name) || matches!(&*name, "CELL" | "INFO")
    };
    if !info.known()
        || info.subtotal
        || (info.volatile && !crate::clock::is_asked(formula))
        || deps::calls(formula, no)
        || deps::calls(formula, |f| f.to_ascii_uppercase().starts_with("RAND"))
    {
        return None;
    }
    let outside = info.outside.iter();
    Some(Read {
        outside: outside
            .map(|(i, a)| (info.other_sheets[*i].clone(), *a))
            .collect(),
        lasting: info.areas.iter().any(|a| (a.r0, a.c0) != (a.r1, a.c1))
            && !deps::calls(formula, of_place),
        areas: info.areas,
        totals: totals(formula),
    })
}

/// See [`Read::totals`]. None is in another one.
fn totals(formula: &str) -> Vec<Range<usize>> {
    let b = formula.as_bytes();
    let quoted = |i: usize| i + 1 + b[i + 1..].iter().take_while(|c| **c != b[i]).count();
    let end = |open: usize| {
        let (mut i, mut depth) = (open, 0);
        while i < b.len() {
            match b[i] {
                b'"' | b'\'' => i = quoted(i),
                b'(' => depth += 1,
                b')' if depth == 1 => return Some(i + 1),
                b')' => depth -= 1,
                _ => {}
            }
            i += 1;
        }
        None
    };
    let mut out = Vec::new();
    let (mut word, mut i) = (0, 0);
    while i < b.len() {
        match b[i] {
            b'"' | b'\'' => i = quoted(i),
            b'(' if is_total(&formula[word..i]) => {
                let call = end(i).map(|end| word..end);
                let still = |c: &Range<usize>| {
                    let text = &formula[c.clone()];
                    let info = deps::analyze(text, "");
                    let areas = || info.areas.iter().chain(info.outside.iter().map(|o| &o.1));
                    areas().any(|a| a.r0 != a.r1)
                        && areas().all(|a| a.whole || (a.abs[0] && a.abs[2]))
                        && !info.volatile
                        && !deps::calls(text, of_place)
                };
                if let Some(call) = call.filter(still) {
                    i = call.end - 1;
                    out.push(call);
                }
            }
            c if c.is_ascii_alphanumeric() || matches!(c, b'.' | b'_') || !c.is_ascii() => {
                i += 1;
                continue;
            }
            _ => {}
        }
        i += 1;
        word = i;
    }
    out
}

fn is_total(name: &str) -> bool {
    let name = name.to_ascii_uppercase();
    TOTALS.contains(&name.trim_start_matches("_XLFN."))
}

fn of_place(name: &str) -> bool {
    ["ROW", "COLUMN"]
        .iter()
        .any(|f| f.eq_ignore_ascii_case(name))
}

pub(crate) fn moved(formula: &str, (drow, dcol): (i64, i64)) -> String {
    match (drow, dcol) {
        (0, 0) => formula.to_string(),
        _ => refs::edit_formula(formula, &RefEdit::Translate { drow, dcol }, None),
    }
}

/// The value of `formula`, written for the cell `anchor`, for the cell (`row`, `col`), all from 1. `None`
/// when it has none that is certain.
pub(crate) fn eval(
    formula: &str,
    anchor: (u32, u32),
    row: u32,
    col: u32,
    cells: &dyn CellLookup,
) -> Option<Val> {
    let f = bare(formula);
    if let Ok(n) = f.parse::<f64>() {
        return Some(Val::Num(n));
    }
    let by = (
        i64::from(row) - i64::from(anchor.0),
        i64::from(col) - i64::from(anchor.1),
    );
    let text = moved(f, by);
    // A text or one cell as it is, the cell with its "nothing".
    if !text.contains('(') {
        match tokenize(&text).ok()?.as_slice() {
            [Token::StringLit(s)] => return Some(Val::Text(s.clone())),
            [Token::Ident(name)] => {
                if let Some((c, r)) = parse_cell_ref(name) {
                    return Some(cells.value(r as u32, c as u32));
                }
            }
            _ => {}
        }
    }
    let at = (row as usize, col as usize);
    match cells.rule_cells() {
        Some(kept) => {
            let mut kept = kept.0.lock().unwrap_or_else(|p| p.into_inner());
            (kept.get_or_insert_with(Default::default)).eval(f, text, by, at, cells)
        }
        None => alone(&read(f)?, &text, by, at, cells),
    }
}

fn ready(grid: &mut SheetGrid, cells: &dyn CellLookup) {
    grid.date1904 = cells.date1904();
    grid.set_clock(Some(moment(cells)));
}

/// The moment of `TODAY()` in a rule. A preview pins it (no clock or time zone read); everyone else
/// who does not say what time it is gets the local clock.
pub(crate) fn moment(cells: &dyn CellLookup) -> LocalTime {
    use chrono::{Datelike, Timelike};
    if let Some(clock) = cells.clock() {
        return clock;
    }
    let first = LocalTime::new(2000, 1, 1, 0, 0, 0);
    let now = if crate::preview::guard::in_scope() {
        crate::preview::guard::today().and_hms_opt(0, 0, 0)
    } else {
        Some(chrono::Local::now().naive_local())
    };
    now.and_then(|t| {
        LocalTime::new(
            t.year(),
            t.month(),
            t.day(),
            t.hour(),
            t.minute(),
            t.second(),
        )
    })
    .or(first)
    .expect("a day of the year 2000")
}

/// A formula with just the cells it reads.
fn alone(
    read: &Read,
    moved: &str,
    by: (i64, i64),
    at: (usize, usize),
    cells: &dyn CellLookup,
) -> Option<Val> {
    let mut grid = SheetGrid::new();
    ready(&mut grid, cells);
    for a in &read.areas {
        let a = a.shifted(by.0, by.1)?;
        put(&mut grid, &range(&a), cells);
    }
    for (sheet, a) in &read.outside {
        let a = a.shifted(by.0, by.1)?;
        let to = grid
            .external
            .entry(evaluator::sheet_key(sheet))
            .or_default();
        if !put_outside(Arc::make_mut(to), sheet, &range(&a), cells) {
            return None;
        }
    }
    evaluator::evaluate_rule(moved, at, &mut grid, true)
}

fn range(a: &Area) -> CellRange {
    CellRange {
        first_row: a.r0 + 1,
        first_col: a.c0 + 1,
        last_row: a.r1 + 1,
        last_col: a.c1 + 1,
    }
}

fn put(grid: &mut SheetGrid, r: &CellRange, cells: &dyn CellLookup) {
    cells.for_each_cell(r, &mut |row, col, cell| {
        let (r, c) = (row as usize, col as usize);
        match cell {
            RuleCell::Value(Val::Num(n), _) => grid.set_number(r, c, n),
            RuleCell::Value(Val::Bool(b), _) => grid.set_bool(r, c, b),
            RuleCell::Value(Val::Text(t), true) => grid.set_formula_text(r, c, String::new(), t),
            RuleCell::Value(Val::Text(t), false) => grid.set_text(r, c, t),
            RuleCell::Value(Val::Empty, _) => {}
            RuleCell::Error(e) => grid.set_error(r, c, &e),
            RuleCell::Unknown => grid.set_unsure_error(r, c, "#VALUE!"),
        }
    });
}

/// Puts the cells of another sheet into `to`; false when there is no such sheet.
fn put_outside(to: &mut ExternalSheet, sheet: &str, r: &CellRange, cells: &dyn CellLookup) -> bool {
    cells.for_each_outside(sheet, r, &mut |row, col, cell| {
        let at = (row as usize, col as usize);
        to.max_row = to.max_row.max(at.0);
        to.max_col = to.max_col.max(at.1);
        match cell {
            RuleCell::Value(Val::Num(n), _) => {
                to.values.insert(at, n);
            }
            RuleCell::Value(Val::Bool(b), _) => {
                to.bools.insert(at, b);
            }
            RuleCell::Value(Val::Text(t), formula) => {
                to.texts.insert(at, t);
                if formula {
                    to.formula_texts.insert(at);
                }
            }
            RuleCell::Value(Val::Empty, _) => {}
            RuleCell::Error(e) => {
                to.errors.insert(at, evaluator::error_literal(&e));
                to.sure_errors.insert(at);
            }
            RuleCell::Unknown => {
                to.pending.insert(at);
            }
        }
    })
}

impl Kept {
    fn eval(
        &mut self,
        formula: &str,
        moved: String,
        by: (i64, i64),
        at: (usize, usize),
        cells: &dyn CellLookup,
    ) -> Option<Val> {
        if !self.formulas.contains_key(formula) {
            self.formulas
                .insert(formula.to_string(), read(formula).map(Arc::new));
        }
        let read = self.formulas.get(formula)?.clone()?;
        if read.lasting {
            if let Some(v) = self.results.get(&moved) {
                return v.clone();
            }
        }
        if self.slow.get(formula).is_some_and(|t| *t > MAX_SLOW) {
            return None;
        }
        // The indexes hold the values of the grid, so cells that come in begin them anew. What was
        // asked of them is kept as well, which is not to grow for ever.
        let mut new = self.asked.is_multiple_of(MAX_KEPT);
        self.asked += 1;
        for a in &read.areas {
            new |= self.load(&a.shifted(by.0, by.1)?, cells)?;
        }
        for (sheet, a) in &read.outside {
            new |= self.load_outside(sheet, &a.shifted(by.0, by.1)?, cells)?;
        }
        if new {
            ready(&mut self.grid, cells);
        }
        let start = Instant::now();
        let short = self.with_totals(formula, &read.totals, by, at, &mut new);
        let text = short.as_deref().unwrap_or(&moved);
        let v = evaluator::evaluate_rule(text, at, &mut self.grid, new);
        let took = start.elapsed();
        if took > SLOW {
            *self.slow.entry(formula.to_string()).or_default() += took;
        }
        if read.lasting {
            self.keep(moved, v.clone());
        }
        v
    }

    fn keep(&mut self, text: String, v: Option<Val>) {
        if self.results.len() >= MAX_KEPT {
            self.results.clear();
        }
        self.results.insert(text, v);
    }

    /// The formula, moved, with their numbers in the place of `totals`. `None`: it has none of them. A total
    /// that is no number stays as it is written.
    fn with_totals(
        &mut self,
        formula: &str,
        totals: &[Range<usize>],
        by: (i64, i64),
        at: (usize, usize),
        new: &mut bool,
    ) -> Option<String> {
        let mut out = String::new();
        let mut done = 0;
        for call in totals {
            let text = moved(&formula[call.clone()], by);
            if !self.results.contains_key(&text) {
                let v = evaluator::evaluate_rule(&text, at, &mut self.grid, *new);
                *new = false;
                self.keep(text.clone(), v);
            }
            if let Some(Some(Val::Num(n))) = self.results.get(&text) {
                if n.is_finite() {
                    out.push_str(&formula[done..call.start]);
                    out.push_str(&format!("({n})"));
                    done = call.end;
                }
            }
        }
        (done > 0).then(|| {
            out.push_str(&formula[done..]);
            moved(&out, by)
        })
    }

    /// [`Self::load`] of another sheet, each column as a whole; `None` also when they are not known.
    fn load_outside(&mut self, sheet: &str, a: &Area, cells: &dyn CellLookup) -> Option<bool> {
        let key = evaluator::sheet_key(sheet);
        let mut new = false;
        for col in a.c0..=a.c1 {
            if self.outside.contains(&(key.clone(), col)) {
                continue;
            }
            let column = CellRange {
                first_row: 1,
                first_col: col + 1,
                last_row: crate::a1::EXCEL_MAX_ROW as u32,
                last_col: col + 1,
            };
            let to = self.grid.external.entry(key.clone()).or_default();
            if !put_outside(Arc::make_mut(to), sheet, &column, cells) {
                return None;
            }
            self.outside.insert((key.clone(), col));
            new = true;
        }
        Some(new)
    }

    /// Reads the cells of `a` that are not in the grid yet; whether there were any, and `None` when they
    /// are too many.
    fn load(&mut self, a: &Area, cells: &dyn CellLookup) -> Option<bool> {
        let mut new = false;
        let (first, last) = (a.r0 / BLOCK, a.r1 / BLOCK);
        for col in a.c0..=a.c1 {
            let mut from = first;
            while from <= last {
                if self.blocks.contains(&(col, from)) {
                    from += 1;
                    continue;
                }
                let mut to = from;
                while to <= last && !self.blocks.contains(&(col, to)) {
                    to += 1;
                }
                if self.grid.cells.len() > MAX_CELLS {
                    return None;
                }
                let r = CellRange {
                    first_row: from * BLOCK + 1,
                    first_col: col + 1,
                    last_row: (to * BLOCK).min(crate::a1::EXCEL_MAX_ROW as u32),
                    last_col: col + 1,
                };
                put(&mut self.grid, &r, cells);
                self.blocks.extend((from..to).map(|b| (col, b)));
                new = true;
                from = to;
            }
        }
        Some(new)
    }
}

#[cfg(test)]
#[path = "rule_cells_tests.rs"]
mod tests;
