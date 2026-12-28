//! Indexes of the columns that lookups and conditional sums ask again and again:
//! `VLOOKUP(A2,Items!$A$2:$D$12000,4,0)` in every row of a ledger reads the column once, not once for
//! each formula.
//!
//! An index is only a faster way to the result of the scan, never another one:
//!
//! - It holds *settled* cells: constants, and formulas that have a value or an error in this pass, which
//!   they keep. It ends before the first formula without a value. A lookup that comes to that end goes
//!   on with the scan from there, so the formula is calculated by the one that needs it, in the same
//!   order as ever. A conditional sum does the same.
//! - It lives for one pass over one sheet. An array that spills changes cells that were empty: the
//!   indexes of the sheet begin anew.
//! - A lookup takes from it the first cell that equals the value looked for, by the rule of
//!   [`compare`](super::parser::compare). A conditional sum takes from it the cells that *may* meet a
//!   criterion, from an index for each column of its block, and tests each of them as the scan does.
//! - Whether a lookup that finds nothing is sure of it ([`super::miss`]) is asked of the index as well,
//!   and has the answer of the scan.
//!
//! Left to the scan: wildcards, approximate matches, lookups along a row, criteria with an order, `<>`,
//! dates, errors and empty cells, ranges of [`MIN_ROWS`] rows or fewer and
//! those asked for only [`ASKED_BEFORE`] times.

use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap};

use super::decimal::{may_be_same_number, same_number, NEAR};
use super::miss::{bare, is_plain, Sought};
use super::{numeric_text, CellEntry, SheetGrid, Val};

/// Ranges with no more rows are scanned.
pub(super) const MIN_ROWS: usize = 32;
/// How often a range is scanned before it gets an index: ranges that move with their formula
/// (`A2:A$900`, `A3:A$900`) are not worth one.
const ASKED_BEFORE: usize = 2;
/// Cells in all indexes of a pass, which bounds their memory. What is over it is scanned.
const MAX_INDEXED: usize = 1_000_000;

/// The first cell of a column range: row and column, from 1.
type Start = (usize, usize);

/// A cell of a block: row and column, from 0.
pub(super) type At = (u32, u32);

/// A number as a key, in ascending order. Never NaN, and 0 for -0.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Key(f64);

impl Eq for Key {}

impl PartialOrd for Key {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Key {
    fn cmp(&self, other: &Self) -> Ordering {
        self.0.total_cmp(&other.0)
    }
}

/// Rows by number, each list ascending.
type Numbers = BTreeMap<Key, Vec<u32>>;

fn add(numbers: &mut Numbers, n: f64, row: u32) {
    numbers.entry(Key(n + 0.0)).or_default().push(row);
}

/// The lists of the numbers that count as equal to `n` ([`same_number`]).
fn equal_to(numbers: &Numbers, n: f64) -> impl Iterator<Item = &Vec<u32>> {
    // Wider than what `same_number` takes for equal, which decides.
    let off = if n.is_finite() {
        n.abs() * 1.2e-14
    } else {
        0.0
    };
    let range = (!n.is_nan()).then_some(Key(n - off + 0.0)..=Key(n + off + 0.0));
    range
        .into_iter()
        .flat_map(|range| numbers.range(range))
        .filter(move |(k, _)| same_number(k.0, n))
        .map(|(_, rows)| rows)
}

/// Whether one of the numbers in the first `rows` rows may be `n` for a spreadsheet.
fn any_near(numbers: &Numbers, n: f64, rows: usize) -> bool {
    // Wider than what `may_be_same_number` takes for the same, which decides.
    let off = (n.abs() * 2.0 * NEAR).max(2e-9);
    numbers
        .range(Key(n - off + 0.0)..=Key(n + off + 0.0))
        .any(|(k, at)| may_be_same_number(k.0, n) && is_before(at.first(), rows))
}

fn is_before(row: Option<&u32>, rows: usize) -> bool {
    row.is_some_and(|r| (*r as usize) < rows)
}

/// What a cell holds that will not change in this pass.
pub(super) enum Settled<'a> {
    Empty,
    Num(f64),
    Text(&'a str),
    Bool(bool),
    /// An error, and whether a spreadsheet surely shows it too.
    Error(bool),
}

/// The values of a column from one cell down. Rows count from 0 at that cell.
#[derive(Debug, Clone, Default)]
struct Column {
    /// Rows read so far.
    rows: usize,
    numbers: Numbers,
    /// Texts in lower case.
    texts: HashMap<String, Vec<u32>>,
    /// The first row of each text that is not plain, as [`bare`] gives it.
    bare_texts: HashMap<String, u32>,
    /// Texts that a criterion with a number takes for one (`"111"`).
    number_texts: Numbers,
    /// The rows of `FALSE` and of `TRUE`.
    bools: [Vec<u32>; 2],
    /// The first NaN, which [`compare`](super::parser::compare) finds equal to every number.
    nan: Option<usize>,
    /// The first error that is not sure: a criterion over it has no result.
    unsure: Option<usize>,
}

impl Column {
    fn push(&mut self, cell: &Settled) {
        let row = self.rows as u32;
        match cell {
            Settled::Empty => {}
            Settled::Num(n) if n.is_nan() => {
                self.nan.get_or_insert(self.rows);
            }
            Settled::Num(n) => add(&mut self.numbers, *n, row),
            Settled::Text(t) => {
                if let Some(n) = numeric_text(t).filter(|n| n.is_finite()) {
                    add(&mut self.number_texts, n, row);
                }
                if !is_plain(t) {
                    self.bare_texts.entry(bare(t).collect()).or_insert(row);
                }
                self.texts.entry(t.to_lowercase()).or_default().push(row);
            }
            Settled::Bool(b) => self.bools[usize::from(*b)].push(row),
            Settled::Error(true) => {}
            Settled::Error(false) => {
                self.unsure.get_or_insert(self.rows);
            }
        }
        self.rows += 1;
    }

    /// The first row read that equals `want`; a text of `want` is in lower case.
    fn first(&self, want: &Val) -> Option<usize> {
        let first = |rows: &Vec<u32>| rows.first().map(|r| *r as usize);
        match want {
            Val::Num(n) => equal_to(&self.numbers, *n)
                .filter_map(first)
                .chain(self.nan)
                .min(),
            Val::Text(t) => self.texts.get(t).and_then(first),
            Val::Bool(b) => first(&self.bools[usize::from(*b)]),
            Val::Empty => None,
        }
    }

    /// Whether a lookup that finds nothing in the first `rows` rows read is sure of it, as
    /// [`Passed`](super::miss::Passed) is after all these cells.
    fn surely_none(&self, sought: Option<&Sought>, rows: usize) -> bool {
        let Some(sought) = sought else {
            return false;
        };
        let before = |at: Option<usize>| at.is_some_and(|at| at < rows);
        if before(self.unsure) {
            return false;
        }
        let near = |n| any_near(&self.numbers, n, rows) || before(self.nan);
        let text = |t: &str| {
            let plain = is_plain(t);
            if plain && self.bare_texts.is_empty() {
                return false;
            }
            let t: String = bare(t).collect();
            // A plain text is in lower case what is left of it.
            is_before(self.bare_texts.get(&t), rows)
                || (!plain && is_before(self.texts.get(&t).and_then(|at| at.first()), rows))
        };
        let zero = || near(0.0) || is_before(self.bools[0].first(), rows);
        let no_text = || {
            is_before(self.bare_texts.get(""), rows)
                || is_before(self.texts.get("").and_then(|at| at.first()), rows)
        };
        !match sought {
            Sought::Number(n) => near(*n),
            Sought::Text(t) => text(t),
            Sought::Bool => false,
            Sought::Empty => zero() || no_text(),
        }
    }

    /// The rows that may equal `want`, in lists that are ascending each.
    fn all(&self, want: &Wanted) -> Vec<&[u32]> {
        match want {
            Wanted::Number(n) => equal_to(&self.numbers, *n)
                .chain(equal_to(&self.number_texts, *n))
                .map(Vec::as_slice)
                .collect(),
            Wanted::Text(t) => self.texts.get(*t).map(Vec::as_slice).into_iter().collect(),
            Wanted::Bool(b) => vec![&self.bools[usize::from(*b)]],
        }
    }
}

/// What a criterion that asks for equal cells looks for.
pub(super) enum Wanted<'a> {
    /// The number, as a number or as a text.
    Number(f64),
    /// In lower case, without wildcards.
    Text(&'a str),
    Bool(bool),
}

/// The indexes of one sheet.
#[derive(Debug, Clone, Default)]
struct Columns {
    /// How often a range that has no index was asked for.
    asked: HashMap<Start, usize>,
    columns: HashMap<Start, Column>,
}

/// What a conditional sum found: the sum, how many numbers or cells, the largest or smallest one.
pub(super) type Sums = (f64, usize, Option<f64>);

/// The indexes of a pass over one sheet: of its own columns and of those of the other sheets.
#[derive(Debug, Clone, Default)]
pub(super) struct Indexes {
    /// An evaluation is under way: no cell changes but by it.
    on: bool,
    /// Everything is scanned: what the indexes are compared with.
    #[cfg(test)]
    pub(super) scan_only: bool,
    /// How many lookups, lists of rows and known sums an index answered.
    #[cfg(test)]
    answers: [usize; 3],
    here: Columns,
    outside: HashMap<String, Columns>,
    /// Conditional sums that were calculated before, by what they ask.
    sums: HashMap<String, Sums>,
    /// Cells in `here` and `outside`.
    cells: usize,
    /// How often an array filled cells.
    fills: usize,
}

impl Indexes {
    fn clear(&mut self) {
        self.here = Columns::default();
        self.outside = HashMap::new();
        self.sums = HashMap::new();
        self.cells = 0;
    }

    /// An evaluation begins.
    pub(super) fn begin(&mut self) {
        self.clear();
        self.on = true;
    }

    /// The evaluation is over: whoever has the sheet may change it now.
    pub(super) fn end(&mut self) {
        self.clear();
        self.on = false;
    }

    /// Cells of this sheet that were empty have values now.
    pub(super) fn cells_filled(&mut self) {
        let gone: usize = self.here.columns.values().map(|c| c.rows).sum();
        self.cells -= gone;
        self.here = Columns::default();
        self.sums = HashMap::new();
        self.fills += 1;
    }

    pub(super) fn fills(&self) -> usize {
        self.fills
    }

    fn is_on(&self) -> bool {
        #[cfg(test)]
        if self.scan_only {
            return false;
        }
        self.on
    }

    fn sheet(&mut self, target: &Option<String>) -> &mut Columns {
        match target {
            None => &mut self.here,
            Some(key) => {
                if !self.outside.contains_key(key) {
                    self.outside.insert(key.clone(), Columns::default());
                }
                self.outside.entry(key.clone()).or_default()
            }
        }
    }

    /// The sums of a question that was asked before.
    pub(super) fn sums(&mut self, asked: &str) -> Option<Sums> {
        let sums = self.sums.get(asked).copied();
        self.answered(2, sums.is_some());
        sums
    }

    /// Counts an answer of a kind, for the tests.
    fn answered(&mut self, _kind: usize, _yes: bool) {
        #[cfg(test)]
        {
            self.answers[_kind] += usize::from(_yes);
        }
    }

    /// `fills`: [`Self::fills`] when the calculation began.
    pub(super) fn keep_sums(&mut self, asked: String, sums: Sums, fills: usize) {
        if self.is_on() && fills == self.fills {
            self.sums.insert(asked, sums);
        }
    }
}

/// How a lookup in an index ended.
pub(super) enum Looked {
    /// The first equal cell, or that there is none and whether that is sure.
    Done(Result<usize, bool>),
    /// No cell of this many first ones is equal, and whether that is sure; those behind them are to be
    /// scanned.
    From(usize, bool),
}

impl SheetGrid {
    /// What a cell of this sheet or of another one holds; `None` while it waits for a value.
    fn settled(&self, target: &Option<String>, at: (usize, usize)) -> Option<Settled<'_>> {
        let Some(key) = target else {
            return match self.cells.get(&at) {
                None | Some(CellEntry::Empty) => Some(Settled::Empty),
                Some(CellEntry::Number(n)) => Some(Settled::Num(*n)),
                Some(CellEntry::Text(t)) => Some(Settled::Text(t)),
                Some(CellEntry::Bool(b)) => Some(Settled::Bool(*b)),
                Some(CellEntry::Formula {
                    cached_result: Some(n),
                    ..
                }) => Some(Settled::Num(*n)),
                Some(CellEntry::Formula { .. }) => {
                    if let Some(b) = self.bool_results.get(&at) {
                        return Some(Settled::Bool(*b));
                    }
                    if let Some(t) = self.text_results.get(&at) {
                        return Some(Settled::Text(t));
                    }
                    let error = self.errors.contains_key(&at);
                    error.then(|| Settled::Error(self.sure_errors.contains(&at)))
                }
            };
        };
        let ext = self.external.get(key)?;
        if ext.errors.contains_key(&at) {
            return Some(Settled::Error(ext.sure_errors.contains(&at)));
        }
        if ext.pending.contains(&at) {
            return None;
        }
        if let Some(b) = ext.bools.get(&at) {
            return Some(Settled::Bool(*b));
        }
        Some(match (ext.texts.get(&at), ext.values.get(&at)) {
            (Some(t), _) => Settled::Text(t),
            (None, Some(n)) => Settled::Num(*n),
            (None, None) => Settled::Empty,
        })
    }

    /// Takes the index of the `rows` cells from `start` down out of its place, to be put back with
    /// [`Self::put_column`]. `None` when the range is to be scanned: until it was asked for `before`
    /// times.
    fn take_column(
        &mut self,
        target: &Option<String>,
        start: Start,
        rows: usize,
        before: usize,
    ) -> Option<Column> {
        if rows <= MIN_ROWS || !self.index.is_on() {
            return None;
        }
        let sheet = self.index.sheet(target);
        if let Some(column) = sheet.columns.remove(&start) {
            return Some(column);
        }
        let asked = sheet.asked.entry(start).or_default();
        *asked += 1;
        (*asked > before).then(Column::default)
    }

    fn put_column(&mut self, target: &Option<String>, start: Start, column: Column) {
        self.index.sheet(target).columns.insert(start, column);
    }

    /// Reads cells into `column` up to `rows`, or to the first one that waits for a value, or until
    /// `enough` of the one just read. Each is a step of the budget; `None` when that is spent.
    fn read_on(
        &mut self,
        target: &Option<String>,
        start: Start,
        column: &mut Column,
        rows: usize,
        enough: impl Fn(&Column) -> bool,
    ) -> Option<()> {
        while column.rows < rows && self.index.cells < MAX_INDEXED {
            let at = (start.0 + column.rows, start.1);
            match self.settled(target, at) {
                Some(cell) => column.push(&cell),
                None => break,
            }
            self.index.cells += 1;
            if !self.spend() {
                return None;
            }
            if enough(column) {
                break;
            }
        }
        Some(())
    }

    /// The first of the `rows` cells from `start` down that equals `want`. `None` when the budget is
    /// spent. `sought` is `want` where finding nothing can be sure.
    pub(super) fn look_up(
        &mut self,
        target: &Option<String>,
        start: Start,
        rows: usize,
        want: &Val,
        sought: Option<&Sought>,
    ) -> Option<Looked> {
        if matches!(want, Val::Num(n) if n.is_nan()) {
            return Some(Looked::From(0, true));
        }
        let Some(mut column) = self.take_column(target, start, rows, ASKED_BEFORE) else {
            return Some(Looked::From(0, true));
        };
        let lower = match want {
            Val::Text(t) => Val::Text(t.to_lowercase()),
            v => v.clone(),
        };
        let mut found = column.first(&lower);
        let mut paid = Some(());
        if found.is_none() && column.rows < rows {
            // Only the cell that was read last can be equal: none before it is.
            let hit = |c: &Column| c.first(&lower).is_some();
            paid = self.read_on(target, start, &mut column, rows, hit);
            found = column.first(&lower);
        } else if !self.spend() {
            paid = None;
        }
        let read = column.rows;
        let found = found
            .filter(|row| *row < rows)
            .ok_or_else(|| column.surely_none(sought, rows));
        self.put_column(target, start, column);
        paid?;
        self.index.answered(0, found.is_ok() || read >= rows);
        Some(match found {
            Err(sure) if read < rows => Looked::From(read, sure),
            found => Looked::Done(found),
        })
    }

    /// [`Self::look_up`] for a function that has no result while one of the cells waits for a value.
    /// `Some(None)`: the range is to be scanned.
    pub(super) fn look_up_whole(
        &mut self,
        target: &Option<String>,
        start: Start,
        rows: usize,
        want: &Val,
        sought: Option<&Sought>,
    ) -> Option<Option<Result<usize, bool>>> {
        let Some(mut column) = self.take_column(target, start, rows, ASKED_BEFORE) else {
            return Some(None);
        };
        let paid = self.read_on(target, start, &mut column, rows, |_| false);
        let whole = column.rows >= rows;
        self.put_column(target, start, column);
        paid?;
        if !whole {
            return Some(None);
        }
        Some(match self.look_up(target, start, rows, want, sought)? {
            Looked::Done(found) => Some(found),
            Looked::From(..) => None,
        })
    }

    /// How many cells of a block, row by row, come before the first one that waits for a value or has an
    /// error that is not sure; and those among them that may equal `want`, if that is given. `None` when
    /// the block is to be scanned or the budget is spent. `size`: its rows and columns; `more`: how many
    /// times it is scanned beyond [`ASKED_BEFORE`].
    pub(super) fn cells_like(
        &mut self,
        target: &Option<String>,
        start: Start,
        (rows, cols): (usize, usize),
        want: Option<&Wanted>,
        more: usize,
    ) -> Option<(usize, Option<Vec<At>>)> {
        let mut found = Vec::new();
        let mut clean = rows * cols;
        for c in 0..cols {
            let start = (start.0, start.1 + c);
            // The first column counts for the block.
            let before = if c == 0 { ASKED_BEFORE + more } else { 0 };
            let mut column = self.take_column(target, start, rows, before)?;
            let paid = self.read_on(target, start, &mut column, rows, |_| false);
            let end = column.unsure.map_or(column.rows, |at| at.min(column.rows));
            if end < rows {
                clean = clean.min(end * cols + c);
            }
            for list in want.map_or(vec![], |want| column.all(want)) {
                let inside = list.iter().take_while(|r| (**r as usize) < end.min(rows));
                found.extend(inside.map(|r| (*r, c as u32)));
            }
            self.put_column(target, start, column);
            paid?;
        }
        found.retain(|at| at.0 as usize * cols + (at.1 as usize) < clean);
        // As the scan goes: the order in which numbers are added shows in the last digits of a sum.
        found.sort_unstable();
        self.index.answered(1, want.is_some());
        Some((clean, want.map(|_| found)))
    }
}

#[cfg(test)]
#[path = "evaluator_index_tests.rs"]
mod tests;
