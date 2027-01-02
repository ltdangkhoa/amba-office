//! The grid side of the evaluator: setting cells, evaluating them within the work budget,
//! and storing results (split from `evaluator.rs`).

use std::collections::{BTreeSet, HashSet};
use std::time::Instant;

use super::{
    error_literal, evaluate_formula_internal, is_subtotal, numeric_text, CellEntry, EvalBudget,
    ExternalSheet, LeftOut, SheetGrid, Val, EVAL_TIME_BUDGET, MAX_EVAL_DEPTH, MAX_EVAL_STEPS,
};

/// How often arrays without a value are calculated again while others get one.
const MAX_ARRAY_ROUNDS: usize = 8;

/// See [`SheetGrid::outcome`]: value, error, whether that is sure, whether it may be a value elsewhere.
pub(super) type Outcome = (Option<Val>, Option<&'static str>, bool, bool);

impl SheetGrid {
    /// An empty, unnamed grid.
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets a number at 1-based `(row, col)`.
    pub fn set_number(&mut self, row: usize, col: usize, val: f64) {
        self.max_row = self.max_row.max(row);
        self.max_col = self.max_col.max(col);
        self.cells.insert((row, col), CellEntry::Number(val));
    }

    /// Sets a text constant at 1-based `(row, col)`.
    pub fn set_text(&mut self, row: usize, col: usize, val: String) {
        self.max_row = self.max_row.max(row);
        self.max_col = self.max_col.max(col);
        self.cells.insert((row, col), CellEntry::Text(val));
    }

    /// Sets a logical (`TRUE`/`FALSE`) at 1-based `(row, col)`.
    pub fn set_bool(&mut self, row: usize, col: usize, val: bool) {
        self.max_row = self.max_row.max(row);
        self.max_col = self.max_col.max(col);
        self.cells.insert((row, col), CellEntry::Bool(val));
    }

    /// Sets a formula (`raw` with its leading `=`) at 1-based `(row, col)`, with a known
    /// numeric result if the file cached one; `None` leaves it to be evaluated.
    pub fn set_formula(&mut self, row: usize, col: usize, raw: String, precomputed: Option<f64>) {
        self.max_row = self.max_row.max(row);
        self.max_col = self.max_col.max(col);
        self.text_results.remove(&(row, col));
        self.bool_results.remove(&(row, col));
        self.plain.remove(&(row, col));
        self.cells.insert(
            (row, col),
            CellEntry::Formula {
                raw,
                cached_result: precomputed,
            },
        );
    }

    /// [`Self::set_formula`] for a formula that is stored plain (`<f>` without `t="array"`), to be
    /// evaluated: where one value is needed it takes from a range the cell of its own row or column.
    /// It has no value where it is not certain which cell that is, and it fills no other cell.
    pub fn set_plain_formula(&mut self, row: usize, col: usize, raw: String) {
        self.set_formula(row, col, raw, None);
        self.plain.insert((row, col));
    }

    /// A formula whose known value is a text (a cached `t="str"` result).
    pub fn set_formula_text(&mut self, row: usize, col: usize, raw: String, text: String) {
        self.set_formula(row, col, raw, None);
        self.text_results.insert((row, col), text);
    }

    /// A formula whose known value is a logical (a cached `t="b"` result).
    pub fn set_formula_bool(&mut self, row: usize, col: usize, raw: String, val: bool) {
        self.set_formula(row, col, raw, None);
        self.bool_results.insert((row, col), val);
    }

    /// The cell at 1-based `(row, col)`, if set.
    pub fn get(&self, row: usize, col: usize) -> Option<&CellEntry> {
        self.cells.get(&(row, col))
    }

    /// The value of a formula cell after evaluation: a number, a text, a logical, or `None`.
    pub fn formula_value(&self, row: usize, col: usize) -> Option<Val> {
        match self.cells.get(&(row, col))? {
            CellEntry::Formula {
                cached_result: Some(v),
                ..
            } => Some(Val::Num(*v)),
            CellEntry::Formula { .. } => self.known_result(&(row, col)),
            _ => None,
        }
    }

    /// The text or logical result of a formula without a numeric one.
    fn known_result(&self, coord: &(usize, usize)) -> Option<Val> {
        if let Some(b) = self.bool_results.get(coord) {
            return Some(Val::Bool(*b));
        }
        self.text_results.get(coord).map(|t| Val::Text(t.clone()))
    }

    /// A cell whose cached value is an Excel error literal (`#N/A`): references to it get
    /// that error, as in Excel. Unknown literals read as `#VALUE!`.
    pub fn set_error(&mut self, row: usize, col: usize, literal: &str) {
        self.set_formula(row, col, String::new(), None);
        let error = error_literal(literal);
        self.errors.insert((row, col), error);
        if error.eq_ignore_ascii_case(literal.trim()) {
            self.sure_errors.insert((row, col));
        }
    }

    /// A cell with an error whose cause is not known. No formula over it is surely that error, and over a
    /// `#VALUE!` or `#NUM!`, which may be a value in a spreadsheet, `IFERROR` has no value either.
    pub(crate) fn set_unsure_error(&mut self, row: usize, col: usize, literal: &str) {
        self.set_error(row, col, literal);
        self.sure_errors.remove(&(row, col));
        if super::parser::may_be_gap(literal) {
            self.gap_errors.insert((row, col));
        }
    }

    /// The steps of all passes over this sheet.
    #[cfg(test)]
    pub(crate) fn all_steps(&self) -> usize {
        self.budget.earlier + self.budget.steps
    }

    /// Whether an evaluation ended before every formula had its turn.
    pub(crate) fn out_of_time(&self) -> bool {
        self.budget.exhausted
    }

    /// The Excel error of a formula cell after evaluation (`#N/A`), if it has one.
    pub fn formula_error(&self, row: usize, col: usize) -> Option<&'static str> {
        self.errors.get(&(row, col)).copied()
    }

    /// The error of a formula cell when a spreadsheet surely shows the same: one that a cell of the
    /// file has, a division by zero or a lookup with an exact match that surely finds nothing, taken over
    /// by operators and by the functions of a short list.
    /// `None` for any other error, and on a sheet with a circular reference.
    pub fn sure_error(&self, row: usize, col: usize) -> Option<&'static str> {
        let sure = !self.circular && self.sure_errors.contains(&(row, col));
        self.formula_error(row, col).filter(|_| sure)
    }

    /// An empty grid for the sheet called `name` (needed by [`super::evaluate_workbook`]).
    pub fn named(name: &str) -> Self {
        Self {
            name: Some(name.to_string()),
            ..Self::default()
        }
    }

    /// Marks the hidden rows from `first` to `last` (1-based, inclusive), the data rows of a
    /// filter with at least one filtered column, as filtered ([`Self::filtered_rows`]).
    pub(crate) fn filter_rows(&mut self, first: usize, last: usize) {
        let rows: Vec<usize> = self
            .hidden_rows
            .iter()
            .copied()
            .filter(|r| (first..=last).contains(r))
            .collect();
        self.filtered_rows.extend(rows);
    }

    /// What a `SUBTOTAL` of another sheet leaves out of this one.
    pub(super) fn left_out(&self) -> LeftOut {
        let formulas = self.cells.iter().filter_map(|(at, cell)| match cell {
            CellEntry::Formula { raw, .. } if is_subtotal(raw) => Some(*at),
            _ => None,
        });
        LeftOut {
            hidden_rows: self.hidden_rows.clone(),
            filtered_rows: self.filtered_rows.clone(),
            subtotals: formulas.collect(),
        }
    }

    /// Values of this sheet as seen from other sheets (see [`ExternalSheet`]).
    pub fn snapshot(&self) -> ExternalSheet {
        let mut ext = ExternalSheet {
            max_row: self.max_row,
            max_col: self.max_col,
            spills: self.spills.clone(),
            ..ExternalSheet::default()
        };
        for (&coord, entry) in &self.cells {
            self.show(coord, entry, &mut ext);
        }
        ext
    }

    /// Puts what a cell holds into `ext`, which has nothing of it.
    fn show(&self, coord: (usize, usize), entry: &CellEntry, ext: &mut ExternalSheet) {
        match entry {
            CellEntry::Number(n) => {
                ext.values.insert(coord, *n);
            }
            CellEntry::Bool(b) => {
                ext.bools.insert(coord, *b);
            }
            CellEntry::Text(t) => {
                ext.texts.insert(coord, t.clone());
            }
            CellEntry::Formula {
                cached_result: Some(v),
                ..
            } => {
                ext.values.insert(coord, *v);
            }
            CellEntry::Formula {
                cached_result: None,
                ..
            } => match self.text_results.get(&coord) {
                Some(t) => {
                    ext.texts.insert(coord, t.clone());
                    ext.formula_texts.insert(coord);
                }
                None if self.bool_results.contains_key(&coord) => {
                    ext.bools.insert(coord, self.bool_results[&coord]);
                }
                None => {
                    if let Some(e) = self.errors.get(&coord) {
                        ext.errors.insert(coord, e);
                        if self.sure_errors.contains(&coord) {
                            ext.sure_errors.insert(coord);
                        }
                        if self.gap_errors.contains(&coord) {
                            ext.gap_errors.insert(coord);
                        }
                    }
                    ext.pending.insert(coord);
                }
            },
            CellEntry::Empty => {}
        }
    }

    /// Puts what the cells hold now into `ext`, whatever it had of them.
    pub(super) fn show_again(&self, cells: &[(usize, usize)], ext: &mut ExternalSheet) {
        for &at in cells {
            ext.values.remove(&at);
            ext.pending.remove(&at);
            ext.texts.remove(&at);
            ext.formula_texts.remove(&at);
            ext.bools.remove(&at);
            ext.errors.remove(&at);
            ext.sure_errors.remove(&at);
            ext.gap_errors.remove(&at);
            if let Some(entry) = self.cells.get(&at) {
                self.show(at, entry, ext);
            }
        }
    }

    /// The value the file has for the formula in a cell, which is calculated again only when one of
    /// its inputs changes.
    pub(crate) fn hold(&mut self, row: usize, col: usize, value: Val) {
        self.store(row, col, Some(value), None);
    }

    /// The error the file has for it, see [`Self::hold`].
    pub(crate) fn hold_error(&mut self, row: usize, col: usize, literal: &str) {
        let error = error_literal(literal);
        self.errors.insert((row, col), error);
        if error.eq_ignore_ascii_case(literal.trim()) {
            self.sure_errors.insert((row, col));
        }
    }

    /// Takes the value of a formula away, so that it is calculated again.
    pub(super) fn forget(&mut self, at: (usize, usize)) {
        if let Some(CellEntry::Formula { cached_result, .. }) = self.cells.get_mut(&at) {
            *cached_result = None;
        }
        self.text_results.remove(&at);
        self.bool_results.remove(&at);
        self.errors.remove(&at);
        self.sure_errors.remove(&at);
        self.gap_errors.remove(&at);
        self.issues.remove(&at);
    }

    /// What a formula has come to: its value, or its error and how certain that is.
    pub(super) fn outcome(&self, at: (usize, usize)) -> Outcome {
        let error = self.errors.get(&at).copied();
        let sure = self.sure_errors.contains(&at);
        let gap = self.gap_errors.contains(&at);
        (self.formula_value(at.0, at.1), error, sure, gap)
    }

    pub(super) fn has_value(&self, coord: &(usize, usize)) -> bool {
        match self.cells.get(coord) {
            Some(CellEntry::Formula {
                cached_result: None,
                ..
            }) => {
                self.text_results.contains_key(coord)
                    || self.bool_results.contains_key(coord)
                    || self.errors.contains_key(coord)
            }
            _ => true,
        }
    }

    pub(super) fn uncached_formulas(&self) -> usize {
        self.cells.keys().filter(|c| !self.has_value(c)).count()
    }

    pub(super) fn begin_budget(&mut self, deadline: Instant) {
        self.more_budget(deadline);
        self.index.begin();
    }

    /// The budget for a formula over the same cells as the one before.
    pub(super) fn more_budget(&mut self, deadline: Instant) {
        self.budget = EvalBudget {
            #[cfg(test)]
            earlier: self.all_steps(),
            steps: 0,
            deadline: Some(deadline),
            exhausted: false,
        };
    }

    /// Counts one unit of work; false once the step or time budget is spent.
    pub(super) fn spend(&mut self) -> bool {
        let b = &mut self.budget;
        if b.exhausted {
            return false;
        }
        b.steps += 1;
        if b.steps > MAX_EVAL_STEPS
            || (b.steps.is_multiple_of(1024)
                && (b.deadline.is_some_and(|d| Instant::now() > d)
                    || crate::preview::guard::expired()))
        {
            b.exhausted = true;
            tracing::warn!(
                steps = b.steps,
                "formula evaluation budget exhausted; remaining formulas left uncomputed"
            );
            return false;
        }
        true
    }

    /// Evaluates all formulas in the grid, caching results into each formula cell.
    pub fn evaluate_all(&mut self) {
        self.evaluate_all_until(Instant::now() + EVAL_TIME_BUDGET);
    }

    /// Like [`Self::evaluate_all`] with an explicit wall-clock deadline.
    pub fn evaluate_all_until(&mut self, deadline: Instant) {
        let mut coords: Vec<(usize, usize)> = self
            .cells
            .keys()
            .filter(|c| !self.has_value(c))
            .copied()
            .collect();
        // Top-down order keeps running-total chains shallow (each row's predecessor is cached).
        coords.sort_unstable();

        self.begin_budget(deadline);
        let mut visited = HashSet::new();
        // Formulas that spill go first: the cells they fill are inputs of the others.
        let is_array = |at: &(usize, usize)| matches!(self.cells.get(at), Some(CellEntry::Formula { raw, .. }) if self.may_fill(*at, raw));
        let mut arrays: BTreeSet<_> = coords.iter().copied().filter(is_array).collect();
        self.open
            .retain(|at| arrays.contains(at) || self.gap_errors.contains(at));
        // One that reads what a later one fills has its value in another round.
        for _ in 0..MAX_ARRAY_ROUNDS {
            let before = arrays.len();
            self.waiting = arrays.clone();
            while let Some(coord) = self.waiting.pop_first() {
                if self.budget.exhausted {
                    break;
                }
                let _ = self.evaluate_value(coord.0, coord.1, &mut visited);
            }
            arrays.retain(|at| !self.has_value(at));
            if arrays.is_empty() || arrays.len() == before || self.budget.exhausted {
                break;
            }
        }
        for coord in coords {
            if self.budget.exhausted {
                break;
            }
            let _ = self.evaluate_value(coord.0, coord.1, &mut visited);
        }
        self.index.end();
    }

    /// Evaluates those of `cells` that have no value, and what they need.
    pub(super) fn evaluate_these(&mut self, cells: &[(usize, usize)], deadline: Instant) {
        self.begin_budget(deadline);
        let mut visited = HashSet::new();
        for at in cells {
            if self.budget.exhausted {
                break;
            }
            if !self.has_value(at) {
                let _ = self.evaluate_value(at.0, at.1, &mut visited);
            }
        }
        self.index.end();
    }

    /// Recursively evaluate a single cell with cycle detection. A text value counts as a
    /// number only when it reads as one (`"1,200"`).
    pub fn evaluate_cell(
        &mut self,
        row: usize,
        col: usize,
        visited: &mut HashSet<(usize, usize)>,
    ) -> Option<f64> {
        match self.evaluate_value(row, col, visited)? {
            Val::Num(n) => Some(n),
            Val::Text(t) => numeric_text(&t),
            Val::Bool(b) => Some(f64::from(u8::from(b))),
            Val::Empty => Some(0.0),
        }
    }

    /// The value of a cell: numbers, texts and empty cells as they are, formulas evaluated
    /// (and cached) on first use; `None` while a formula has no value.
    pub fn evaluate_value(
        &mut self,
        row: usize,
        col: usize,
        visited: &mut HashSet<(usize, usize)>,
    ) -> Option<Val> {
        if visited.len() >= MAX_EVAL_DEPTH || !self.spend() {
            return None;
        }
        if !visited.insert((row, col)) {
            self.circular = true;
            self.issues
                .entry((row, col))
                .or_insert_with(|| "circular reference".into());
            return None;
        }
        let result = match self.cells.get(&(row, col)) {
            Some(CellEntry::Number(n)) => Some(Val::Num(*n)),
            Some(CellEntry::Text(s)) => Some(Val::Text(s.clone())),
            Some(CellEntry::Bool(b)) => Some(Val::Bool(*b)),
            Some(CellEntry::Formula {
                cached_result: Some(v),
                ..
            }) => Some(Val::Num(*v)),
            Some(CellEntry::Formula { raw, .. }) => match self.known_result(&(row, col)) {
                Some(v) => Some(v),
                // An Excel error is known: the referring formula takes it (see `Parser::cell_value`).
                None if self.errors.contains_key(&(row, col)) => None,
                None => {
                    let raw = raw.clone();
                    self.waiting.remove(&(row, col));
                    let plain = Some((row, col)).filter(|at| self.plain.contains(at));
                    let (mut value, mut issue, mut error, array) =
                        evaluate_formula_internal(&raw, Some((row, col)), plain, self, visited);
                    // An error that is not doubtful is all there is.
                    let failed = value.is_none() && array.is_none() && error.is_none_or(|e| e.2);
                    if failed && self.may_fill((row, col), &raw) {
                        self.open.insert((row, col));
                    } else {
                        self.open.remove(&(row, col));
                    }
                    // An anchor showing an error still spills the rest (`=1/A1:A3`).
                    if let Some(arr) = array {
                        if !self.place_spill(row, col, &arr) {
                            value = None;
                            self.blocked.insert((row, col));
                            error = Some(("#SPILL!", false, false));
                            issue = Some("spill range is not empty".into());
                        }
                    }
                    if value.is_none() {
                        if let Some((e, sure, gap)) = error {
                            self.errors.insert((row, col), e);
                            if sure {
                                self.sure_errors.insert((row, col));
                            }
                            if gap {
                                self.gap_errors.insert((row, col));
                            }
                        }
                    }
                    self.store(row, col, value, issue)
                }
            },
            Some(CellEntry::Empty) | None => Some(Val::Empty),
        };
        visited.remove(&(row, col));
        result
    }

    pub(super) fn store(
        &mut self,
        row: usize,
        col: usize,
        value: Option<Val>,
        issue: Option<String>,
    ) -> Option<Val> {
        let value = match value {
            Some(Val::Num(n)) if !n.is_finite() => None,
            Some(Val::Empty) => Some(Val::Num(0.0)),
            v => v,
        };
        match &value {
            Some(Val::Num(n)) => {
                if let Some(CellEntry::Formula { cached_result, .. }) =
                    self.cells.get_mut(&(row, col))
                {
                    *cached_result = Some(*n);
                }
            }
            Some(Val::Text(t)) => {
                self.text_results.insert((row, col), t.clone());
            }
            Some(Val::Bool(b)) => {
                self.bool_results.insert((row, col), *b);
            }
            _ => {}
        }
        if value.is_some() {
            self.issues.remove(&(row, col));
            self.errors.remove(&(row, col));
            self.sure_errors.remove(&(row, col));
            self.gap_errors.remove(&(row, col));
        } else if !self.budget.exhausted {
            self.issues.insert(
                (row, col),
                issue.unwrap_or_else(|| "not computable here".into()),
            );
        }
        value
    }
}
