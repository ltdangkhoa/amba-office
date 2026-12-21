//! The compact cell store of [`super::ViewSheet`] (epic X5, P2): cells kept row-major in
//! columns rather than as one struct per cell.
//!
//! Per cell: a kind byte, a `u16` style and, for a dense row (consecutive columns), no column
//! at all; a sparse row keeps a `u16` column per cell. Values live in their own columns:
//! an `f64` for numbers, a `u32` (shared string or pool index) for text and errors, nothing
//! for empty and boolean cells. Each row run records where its cells, numbers and ids start,
//! so a cell's value is found by counting the kinds before it in its row. Rare values sit in
//! side tables searched by cell index: formulas, styles past `u16`, columns past `u16`.
//! A numeric 20-column row takes about 12 bytes a cell (the struct per cell took 32).
//!
//! Empty cells without a formula that follow each other in a row with one style (a template
//! formatted out to the last column writes millions of them) are kept as one [`Blanks`] run
//! instead of a cell each. Reads give the same cells either way: [`CellStore::iter`],
//! [`CellStore::window`] and [`CellStore::get`] return every cell of a run; only
//! [`CellStore::stored_window`] leaves runs out, for walks that want values.

use std::collections::BTreeMap;
use std::ops::Range;

use super::{Cell, Raw, NO_FORMULA};

const K_EMPTY: u8 = 0;
const K_NUM: u8 = 1;
const K_SHARED: u8 = 2;
const K_LOCAL: u8 = 3;
const K_FALSE: u8 = 4;
const K_TRUE: u8 = 5;
const K_ERROR: u8 = 6;
const K_MASK: u8 = 7;
/// The cell has a formula, in `formulas`.
const F_FORMULA: u8 = 8;
/// A style or column that does not fit `u16`: the value is in a side table.
const WIDE: u16 = u16::MAX;
/// `RowRun::col0` of a dense row: its first column, with this bit set.
const DENSE: u32 = 1 << 31;
/// Cells after which the value columns are reserved for the rest of a planned store, in the
/// proportions of these first cells.
const SAMPLE: usize = 1024;

/// The cells of one row, stored consecutively.
#[derive(Clone, Copy, Debug)]
struct RowRun {
    row: u32,
    /// Index of the row's first cell.
    start: u32,
    /// Numbers stored before the row.
    nums: u32,
    /// Ids stored before the row.
    ids: u32,
    /// Dense row: `DENSE | first column`. Sparse row: index of its first column in `cols`.
    col0: u32,
}

/// At least two empty cells without a formula, in one row, consecutive columns, one style.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Blanks {
    row: u32,
    first: u32,
    /// Last column, inclusive.
    last: u32,
    style: u32,
    /// Cells stored before the run was pushed: its place in file order.
    at: u32,
}

/// Sparse, row-major cells in columns. Cells are appended in file order with
/// [`CellStore::push`]; [`CellStore::finish`] sorts them when the file wrote them out of order.
#[derive(Clone, Debug, Default)]
pub(super) struct CellStore {
    kinds: Vec<u8>,
    styles: Vec<u16>,
    nums: Vec<f64>,
    ids: Vec<u32>,
    runs: Vec<RowRun>,
    /// Columns of the sparse rows.
    cols: Vec<u16>,
    /// (index in `cols`, column) of the columns from `u16::MAX` on.
    wide_cols: Vec<(u32, u32)>,
    /// (cell index, style) of the styles from `u16::MAX` on.
    wide_styles: Vec<(u32, u32)>,
    /// (cell index, formula) of the formula cells.
    formulas: Vec<(u32, u32)>,
    /// Runs of empty cells, in push order (by row and column once sorted).
    blanks: Vec<Blanks>,
    /// Cells in `blanks`.
    blank_cells: usize,
    /// The last push extended or made the last run of `blanks`.
    tail_blanks: bool,
    last: Option<(u32, u32)>,
    unsorted: bool,
    /// Cells reserved by [`CellStore::reserve`].
    planned: usize,
}

fn has_payload(kind: u8) -> (bool, bool) {
    let k = kind & K_MASK;
    (k == K_NUM, matches!(k, K_SHARED | K_LOCAL | K_ERROR))
}

fn is_blank(c: &Cell) -> bool {
    matches!(c.value, Raw::Empty) && c.formula == NO_FORMULA
}

impl CellStore {
    /// Number of cells, those of empty runs included.
    pub(super) fn len(&self) -> usize {
        self.kinds.len() + self.blank_cells
    }

    /// Cells stored one by one plus one per run of empty cells: what the store holds.
    pub(super) fn held(&self) -> usize {
        self.kinds.len() + self.blanks.len()
    }

    /// Reserves room for `n` cells: the first [`SAMPLE`] now, the rest once those show
    /// their mix (values, rows, runs of empty cells).
    pub(super) fn reserve(&mut self, n: usize) {
        let first = n.min(SAMPLE).saturating_sub(self.kinds.len());
        self.kinds.reserve(first);
        self.styles.reserve(first);
        self.planned = n;
    }

    fn reserve_rest(&mut self) {
        let seen = self.len().max(1);
        let rest = self.planned.saturating_sub(seen);
        // The share of the cells seen, and a sixteenth more.
        let part = |of: usize| {
            let n = rest as u128 * of as u128 / seen as u128;
            (n + n / 16) as usize
        };
        self.kinds.reserve(part(self.kinds.len()));
        self.styles.reserve(part(self.styles.len()));
        self.nums.reserve(part(self.nums.len()));
        self.ids.reserve(part(self.ids.len()));
        self.runs.reserve(part(self.runs.len()));
        self.cols.reserve(part(self.cols.len()));
        self.planned = 0;
    }

    /// Appends a cell. Cells out of (row, column) order are allowed: [`CellStore::finish`]
    /// sorts them then.
    pub(super) fn push(&mut self, c: Cell) {
        let prev = self.last.replace((c.row, c.col));
        if prev.is_some_and(|p| p >= (c.row, c.col)) {
            self.unsorted = true;
        }
        if !(is_blank(&c) && self.join_blank(&c, prev)) {
            self.tail_blanks = false;
            self.push_cell(c);
        }
        if self.planned > SAMPLE && self.len() >= SAMPLE {
            self.reserve_rest();
        }
    }

    /// Adds blank `c` to a run when it follows one, or the lone blank cell before it, in
    /// its row with its style. `prev`: the place pushed before `c`.
    fn join_blank(&mut self, c: &Cell, prev: Option<(u32, u32)>) -> bool {
        let Some(before) = c.col.checked_sub(1) else {
            return false;
        };
        if prev != Some((c.row, before)) {
            return false;
        }
        if self.tail_blanks {
            let run = self.blanks.last_mut().expect("a run");
            if run.style != c.style {
                return false;
            }
            run.last = c.col;
            self.blank_cells += 1;
            return true;
        }
        let Some(&kind) = self.kinds.last() else {
            return false;
        };
        let idx = self.kinds.len() - 1;
        if kind != K_EMPTY || self.style_at(idx) != c.style {
            return false;
        }
        self.pop_cell();
        self.blanks.push(Blanks {
            row: c.row,
            first: before,
            last: c.col,
            style: c.style,
            at: self.kinds.len() as u32,
        });
        self.blank_cells += 2;
        self.tail_blanks = true;
        true
    }

    /// Removes the last cell pushed, an empty one without a formula.
    fn pop_cell(&mut self) {
        let idx = self.kinds.len() - 1;
        self.kinds.pop();
        if self.styles.pop() == Some(WIDE) {
            self.wide_styles.pop();
        }
        let run = *self.runs.last().expect("a run");
        if run.col0 & DENSE == 0 && self.cols.pop() == Some(WIDE) {
            self.wide_cols.pop();
        }
        if run.start as usize == idx {
            self.runs.pop();
        }
    }

    fn style_at(&self, pos: usize) -> u32 {
        match self.styles[pos] {
            WIDE => {
                let i = self
                    .wide_styles
                    .binary_search_by_key(&(pos as u32), |s| s.0)
                    .expect("a wide style");
                self.wide_styles[i].1
            }
            s => u32::from(s),
        }
    }

    /// Appends `c` as a cell of its own.
    fn push_cell(&mut self, c: Cell) {
        let idx = self.kinds.len() as u32;
        let same_row = self.runs.last().is_some_and(|r| r.row == c.row);
        if !same_row {
            let col0 = if c.col < DENSE {
                DENSE | c.col
            } else {
                self.push_col(c.col);
                (self.cols.len() - 1) as u32
            };
            self.runs.push(RowRun {
                row: c.row,
                start: idx,
                nums: self.nums.len() as u32,
                ids: self.ids.len() as u32,
                col0,
            });
        } else {
            let run = *self.runs.last().expect("a run");
            // The column after the row's last cell (cells may have been taken into a run).
            let dense_next = run.col0 & DENSE != 0
                && (run.col0 & !DENSE).checked_add(idx - run.start) == Some(c.col);
            if !dense_next {
                if run.col0 & DENSE != 0 {
                    // The row stops being dense: its columns so far go to `cols`.
                    let first = run.col0 & !DENSE;
                    let at = self.cols.len() as u32;
                    for i in 0..idx - run.start {
                        self.push_col(first + i);
                    }
                    self.runs.last_mut().expect("a run").col0 = at;
                }
                self.push_col(c.col);
            }
        }
        let mut kind = match c.value {
            Raw::Empty => K_EMPTY,
            Raw::Number(n) => {
                self.nums.push(n);
                K_NUM
            }
            Raw::Shared(i) => {
                self.ids.push(i);
                K_SHARED
            }
            Raw::Local(i) => {
                self.ids.push(i);
                K_LOCAL
            }
            Raw::Bool(false) => K_FALSE,
            Raw::Bool(true) => K_TRUE,
            Raw::Error(i) => {
                self.ids.push(i);
                K_ERROR
            }
        };
        if c.formula != NO_FORMULA {
            kind |= F_FORMULA;
            self.formulas.push((idx, c.formula));
        }
        self.kinds.push(kind);
        match u16::try_from(c.style) {
            Ok(s) if s != WIDE => self.styles.push(s),
            _ => {
                self.styles.push(WIDE);
                self.wide_styles.push((idx, c.style));
            }
        }
    }

    fn push_col(&mut self, col: u32) {
        match u16::try_from(col) {
            Ok(c) if c != WIDE => self.cols.push(c),
            _ => {
                self.wide_cols.push((self.cols.len() as u32, col));
                self.cols.push(WIDE);
            }
        }
    }

    /// Sorts cells written out of order (the last one written at a place wins) and releases
    /// unused capacity. True when the cells were reordered.
    pub(super) fn finish(&mut self) -> bool {
        let reordered = self.unsorted;
        if reordered {
            let mut cells: Vec<Cell> = self.in_push_order().collect();
            cells.reverse();
            cells.sort_by_key(|c| (c.row, c.col));
            cells.dedup_by_key(|c| (c.row, c.col));
            let mut s = CellStore::default();
            s.reserve(cells.len());
            for c in cells {
                s.push(c);
            }
            *self = s;
        }
        self.kinds.shrink_to_fit();
        self.styles.shrink_to_fit();
        self.nums.shrink_to_fit();
        self.ids.shrink_to_fit();
        self.runs.shrink_to_fit();
        self.cols.shrink_to_fit();
        self.wide_cols.shrink_to_fit();
        self.wide_styles.shrink_to_fit();
        self.formulas.shrink_to_fit();
        self.blanks.shrink_to_fit();
        self.planned = 0;
        reordered
    }

    fn run_end(&self, i: usize) -> usize {
        self.runs
            .get(i + 1)
            .map_or(self.kinds.len(), |r| r.start as usize)
    }

    /// Column of the cell at `pos` of run `run`.
    fn col_at(&self, run: &RowRun, pos: usize) -> u32 {
        let k = pos - run.start as usize;
        if run.col0 & DENSE != 0 {
            return (run.col0 & !DENSE) + k as u32;
        }
        let at = run.col0 as usize + k;
        match self.cols[at] {
            WIDE => {
                let i = self
                    .wide_cols
                    .binary_search_by_key(&(at as u32), |w| w.0)
                    .expect("a wide column");
                self.wide_cols[i].1
            }
            c => u32::from(c),
        }
    }

    /// Index of the first cell of run `i` (ending at `end`) at or past column `col`.
    fn seek_col(&self, i: usize, end: usize, col: u32) -> usize {
        let run = &self.runs[i];
        let start = run.start as usize;
        if run.col0 & DENSE != 0 {
            let first = run.col0 & !DENSE;
            return (start + col.saturating_sub(first) as usize).min(end);
        }
        let (mut lo, mut hi) = (start, end);
        while lo < hi {
            let mid = (lo + hi) / 2;
            if self.col_at(run, mid) < col {
                lo = mid + 1;
            } else {
                hi = mid;
            }
        }
        lo
    }

    /// Numbers and ids stored before the cell at `pos` of run `i`.
    fn ranks(&self, i: usize, pos: usize) -> (usize, usize) {
        let run = &self.runs[i];
        let (mut n, mut d) = (run.nums as usize, run.ids as usize);
        for &k in &self.kinds[run.start as usize..pos] {
            let (num, id) = has_payload(k);
            n += usize::from(num);
            d += usize::from(id);
        }
        (n, d)
    }

    /// The cell at `pos` of run `i`, whose value is at `ranks`; advances `ranks` past it.
    fn decode(&self, i: usize, pos: usize, ranks: &mut (usize, usize)) -> Cell {
        let run = &self.runs[i];
        let kind = self.kinds[pos];
        let value = match kind & K_MASK {
            K_NUM => {
                ranks.0 += 1;
                Raw::Number(self.nums[ranks.0 - 1])
            }
            K_SHARED | K_LOCAL | K_ERROR => {
                ranks.1 += 1;
                let id = self.ids[ranks.1 - 1];
                match kind & K_MASK {
                    K_SHARED => Raw::Shared(id),
                    K_LOCAL => Raw::Local(id),
                    _ => Raw::Error(id),
                }
            }
            K_FALSE => Raw::Bool(false),
            K_TRUE => Raw::Bool(true),
            _ => Raw::Empty,
        };
        let formula = if kind & F_FORMULA != 0 {
            let i = self
                .formulas
                .binary_search_by_key(&(pos as u32), |f| f.0)
                .expect("a formula");
            self.formulas[i].1
        } else {
            NO_FORMULA
        };
        let style = self.style_at(pos);
        Cell {
            row: run.row,
            col: self.col_at(run, pos),
            style,
            formula,
            value,
        }
    }

    /// The cell at (row, col) (sorted store).
    pub(super) fn get(&self, row: u32, col: u32) -> Option<Cell> {
        self.get_stored(row, col).or_else(|| {
            let i = self
                .blanks
                .partition_point(|b| (b.row, b.first) <= (row, col));
            let b = self.blanks[..i].last()?;
            (b.row == row && col <= b.last).then(|| blank_cell(b, col))
        })
    }

    fn get_stored(&self, row: u32, col: u32) -> Option<Cell> {
        let i = self.runs.binary_search_by_key(&row, |r| r.row).ok()?;
        let end = self.run_end(i);
        let pos = self.seek_col(i, end, col);
        if pos >= end || self.col_at(&self.runs[i], pos) != col {
            return None;
        }
        let mut ranks = self.ranks(i, pos);
        Some(self.decode(i, pos, &mut ranks))
    }

    /// The rows of the first and the last cell (sorted store).
    pub(super) fn row_span(&self) -> Option<(u32, u32)> {
        let first = [
            self.runs.first().map(|r| r.row),
            self.blanks.first().map(|b| b.row),
        ];
        let last = [
            self.runs.last().map(|r| r.row),
            self.blanks.last().map(|b| b.row),
        ];
        Some((
            first.into_iter().flatten().min()?,
            last.into_iter().flatten().max()?,
        ))
    }

    /// Every cell, row-major (in the order pushed until [`CellStore::finish`]).
    pub(super) fn iter(&self) -> Box<dyn Iterator<Item = Cell> + '_> {
        if self.unsorted {
            Box::new(self.in_push_order())
        } else {
            Box::new(self.merged(None))
        }
    }

    /// Every cell in the order pushed: a run comes where its first cell was pushed.
    fn in_push_order(&self) -> impl Iterator<Item = Cell> + '_ {
        let mut cells = self.scan(None).enumerate().peekable();
        let mut runs = self.blanks.iter().peekable();
        let mut open: Option<(Blanks, u32)> = None;
        std::iter::from_fn(move || loop {
            if let Some((b, col)) = open.as_mut() {
                if *col <= b.last {
                    *col += 1;
                    return Some(blank_cell(b, *col - 1));
                }
                open = None;
            }
            let next_cell = cells.peek().map(|(i, _)| *i as u32);
            match runs.peek() {
                Some(b) if next_cell.is_none_or(|i| b.at <= i) => {
                    open = Some((**b, b.first));
                    runs.next();
                }
                _ => return cells.next().map(|(_, c)| c),
            }
        })
    }

    /// The cells inside the half-open window, row-major (sorted store), runs of empty
    /// cells included.
    pub(super) fn window(
        &self,
        rows: Range<u32>,
        cols: Range<u32>,
    ) -> impl Iterator<Item = Cell> + '_ {
        self.merged(Some((rows, cols)))
    }

    /// The stored cells and the cells of the runs of `window` (all when `None`), merged.
    fn merged(&self, window: Option<(Range<u32>, Range<u32>)>) -> impl Iterator<Item = Cell> + '_ {
        let mut cells = self.scan(window.clone()).peekable();
        let mut blanks = self.blanks_in(window).peekable();
        std::iter::from_fn(move || match (cells.peek(), blanks.peek()) {
            (Some(c), Some(b)) if (b.row, b.col) < (c.row, c.col) => blanks.next(),
            (Some(_), _) => cells.next(),
            (None, _) => blanks.next(),
        })
    }

    /// The cells stored one by one inside the half-open window, row-major (sorted store):
    /// runs of empty cells are left out.
    pub(super) fn stored_window(
        &self,
        rows: Range<u32>,
        cols: Range<u32>,
    ) -> impl Iterator<Item = Cell> + '_ {
        self.scan(Some((rows, cols)))
    }

    /// Every cell stored one by one, row-major (sorted store): runs of empty cells are
    /// left out.
    pub(super) fn stored(&self) -> impl Iterator<Item = Cell> + '_ {
        self.scan(None)
    }

    /// The cells of the runs inside the half-open window, row-major (sorted store).
    fn blanks_in(
        &self,
        window: Option<(Range<u32>, Range<u32>)>,
    ) -> impl Iterator<Item = Cell> + '_ {
        let from = window.as_ref().map_or(0, |(rows, _)| {
            self.blanks.partition_point(|b| b.row < rows.start)
        });
        let w2 = window.clone();
        self.blanks[from..]
            .iter()
            .take_while(move |b| w2.as_ref().is_none_or(|(rows, _)| b.row < rows.end))
            .flat_map(move |b| {
                let (lo, hi) = match &window {
                    None => (b.first, b.last),
                    Some((_, cols)) => (
                        b.first.max(cols.start),
                        b.last.min(cols.end.saturating_sub(1)),
                    ),
                };
                let empty = window.as_ref().is_some_and(|(_, c)| c.is_empty()) || lo > hi;
                (lo..=hi)
                    .filter(move |_| !empty)
                    .map(move |col| blank_cell(b, col))
            })
    }

    /// The runs of empty cells, row-major (sorted store): row, first and last column, style.
    pub(super) fn blank_runs(&self) -> impl Iterator<Item = (u32, u32, u32, u32)> + '_ {
        self.blanks
            .iter()
            .map(|b| (b.row, b.first, b.last, b.style))
    }

    /// The cells of `window` (every cell when `None`), run by run.
    fn scan(&self, window: Option<(Range<u32>, Range<u32>)>) -> impl Iterator<Item = Cell> + '_ {
        let mut i = window.as_ref().map_or(0, |(rows, _)| {
            self.runs.partition_point(|r| r.row < rows.start)
        });
        // (position, end of the window in the run, ranks) of the run being read.
        let mut at: Option<(usize, usize, (usize, usize))> = None;
        std::iter::from_fn(move || loop {
            if let Some((pos, end, ranks)) = at.as_mut() {
                if *pos < *end {
                    let p = *pos;
                    *pos += 1;
                    return Some(self.decode(i, p, ranks));
                }
                at = None;
                i += 1;
            }
            let run = self.runs.get(i)?;
            let end = self.run_end(i);
            let (from, to) = match &window {
                None => (run.start as usize, end),
                Some((rows, _)) if run.row >= rows.end => return None,
                Some((_, cols)) => (
                    self.seek_col(i, end, cols.start),
                    self.seek_col(i, end, cols.end),
                ),
            };
            if from < to {
                at = Some((from, to, self.ranks(i, from)));
            } else {
                i += 1;
            }
        })
    }

    /// A copy of this sorted store with `cells` written over it: a cell of `cells` replaces
    /// the cell at its place (a cell of a run of empty cells included) or is added there.
    /// The rows `cells` touches are pushed again cell by cell, so runs of empty cells form in
    /// them exactly as a parse of the same cells forms them; every other row is copied as it
    /// is stored, in bulk. The result reads the same as a store pushed with the merged cells
    /// in row-major order.
    pub(super) fn spliced(&self, cells: &BTreeMap<(u32, u32), Cell>) -> CellStore {
        let mut out = CellStore::default();
        out.kinds.reserve(self.kinds.len() + cells.len());
        out.styles.reserve(self.styles.len() + cells.len());
        out.nums.reserve(self.nums.len() + cells.len());
        out.ids.reserve(self.ids.len() + cells.len());
        out.runs.reserve(self.runs.len() + cells.len());
        out.cols.reserve(self.cols.len());
        out.formulas.reserve(self.formulas.len() + cells.len());
        out.blanks.reserve(self.blanks.len() + 2);
        let mut from = 0u32;
        let mut at = cells.iter().peekable();
        while let Some((&(row, _), _)) = at.peek() {
            out.copy_rows(self, from..row);
            let mut new =
                std::iter::from_fn(|| at.next_if(|(p, _)| p.0 == row).map(|(_, c)| *c)).peekable();
            let mut old = self.window(row..row + 1, 0..u32::MAX).peekable();
            loop {
                let c = match (old.peek(), new.peek()) {
                    (Some(o), Some(n)) if o.col < n.col => old.next(),
                    (Some(o), Some(n)) => {
                        if o.col == n.col {
                            old.next();
                        }
                        new.next()
                    }
                    (Some(_), None) => old.next(),
                    (None, Some(_)) => new.next(),
                    (None, None) => break,
                };
                if let Some(c) = c {
                    out.push(c);
                }
            }
            from = row.saturating_add(1);
        }
        out.copy_rows(self, from..u32::MAX);
        out.finish();
        out
    }

    /// Appends the cells of `src` (sorted) in `rows`, which all come after the cells of
    /// `self`, as `src` stores them.
    fn copy_rows(&mut self, src: &CellStore, rows: Range<u32>) {
        if rows.is_empty() {
            return;
        }
        let i0 = src.runs.partition_point(|r| r.row < rows.start);
        let i1 = src.runs.partition_point(|r| r.row < rows.end);
        let mark = |i: usize| match src.runs.get(i) {
            Some(r) => (r.start as usize, r.nums as usize, r.ids as usize),
            None => (src.kinds.len(), src.nums.len(), src.ids.len()),
        };
        let (c0, n0, d0) = mark(i0);
        let (c1, n1, d1) = mark(i1);
        let base = (self.kinds.len(), self.nums.len(), self.ids.len());
        let shift = |i: u32, from: usize, to: usize| (i as usize - from + to) as u32;
        self.kinds.extend_from_slice(&src.kinds[c0..c1]);
        self.styles.extend_from_slice(&src.styles[c0..c1]);
        self.nums.extend_from_slice(&src.nums[n0..n1]);
        self.ids.extend_from_slice(&src.ids[d0..d1]);
        for i in i0..i1 {
            let mut run = src.runs[i];
            if run.col0 & DENSE == 0 {
                let len = src.run_end(i) - run.start as usize;
                let (a, b) = (run.col0 as usize, run.col0 as usize + len);
                let to = self.cols.len();
                self.cols.extend_from_slice(&src.cols[a..b]);
                let w0 = src.wide_cols.partition_point(|w| (w.0 as usize) < a);
                let w1 = src.wide_cols.partition_point(|w| (w.0 as usize) < b);
                self.wide_cols.extend(
                    src.wide_cols[w0..w1]
                        .iter()
                        .map(|&(at, col)| (shift(at, a, to), col)),
                );
                run.col0 = to as u32;
            }
            run.start = shift(run.start, c0, base.0);
            run.nums = shift(run.nums, n0, base.1);
            run.ids = shift(run.ids, d0, base.2);
            self.runs.push(run);
        }
        let in_cells = |v: &[(u32, u32)]| {
            let a = v.partition_point(|e| (e.0 as usize) < c0);
            let b = v.partition_point(|e| (e.0 as usize) < c1);
            a..b
        };
        let r = in_cells(&src.wide_styles);
        self.wide_styles.extend(
            src.wide_styles[r]
                .iter()
                .map(|&(at, st)| (shift(at, c0, base.0), st)),
        );
        let r = in_cells(&src.formulas);
        self.formulas.extend(
            src.formulas[r]
                .iter()
                .map(|&(at, f)| (shift(at, c0, base.0), f)),
        );
        let b0 = src.blanks.partition_point(|b| b.row < rows.start);
        let b1 = src.blanks.partition_point(|b| b.row < rows.end);
        for b in &src.blanks[b0..b1] {
            self.blank_cells += (b.last - b.first + 1) as usize;
            self.blanks.push(Blanks {
                at: shift(b.at, c0, base.0),
                ..*b
            });
        }
        // The next push starts another row: no run of empty cells continues across.
        self.last = None;
        self.tail_blanks = false;
    }

    /// Heap bytes held, for tests and benches.
    #[cfg(test)]
    pub(super) fn heap_bytes(&self) -> usize {
        self.kinds.capacity()
            + self.styles.capacity() * 2
            + self.nums.capacity() * 8
            + self.ids.capacity() * 4
            + self.runs.capacity() * std::mem::size_of::<RowRun>()
            + self.cols.capacity() * 2
            + (self.wide_cols.capacity() + self.wide_styles.capacity() + self.formulas.capacity())
                * 8
            + self.blanks.capacity() * std::mem::size_of::<Blanks>()
    }
}

fn blank_cell(b: &Blanks, col: u32) -> Cell {
    Cell {
        row: b.row,
        col,
        style: b.style,
        formula: NO_FORMULA,
        value: Raw::Empty,
    }
}
