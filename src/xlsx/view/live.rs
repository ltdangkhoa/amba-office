//! The values of formulas that depend on the time.
//!
//! A file holds the day of its last calculation in `TODAY()` and in all that rests on it. A view
//! that was told what time it is ([`ViewWorkbook::with_clock`]) calculates these cells again and
//! shows the new values; the file is never written. Without a clock the saved values are shown.
//!
//! # Which cells
//!
//! Every formula that calls `TODAY` or `NOW`, and every one that reads such a cell, directly or
//! through others: on other sheets, by defined names, tables, shared formulas and the cells that
//! arrays fill. All other cells keep what the file has.
//!
//! A cell with a saved value takes a new one only when that is sure: a value, or an error that a
//! spreadsheet surely shows as well. In all other cases the saved value stays and the cell counts as
//! out of date ([`ViewSheet::is_outdated`]):
//! - the evaluator does not know a function of the formula, or its value rests on such a cell;
//! - it is an array formula entered as one or a data table, or an array that would fill other cells
//!   than it does in the file;
//! - what it reads is not in its text (`OFFSET`, a name for a formula) and may be such a cell;
//! - the sheets have more than [`MAX_COMPUTE_CELLS`] cells, or the evaluator ran out of time.
//!
//! A formula without a saved value is computed as in any view (`compute.rs`), with the new values; one
//! that rests on a cell that kept its value takes that, and counts as out of date too.
//!
//! # Cost
//!
//! For a sheet that does not depend on the time: one look for `TODAY(` and `NOW(` in the text of its
//! formulas, and in the sheets they name, whose parts are only searched, not parsed. Each sheet is
//! looked at once per view. A sheet that does depend on it is calculated once when it is first read, with
//! only the rows its formulas need, and all sheets of that calculation keep their values.
//!
//! One view has one moment: all of its sheets agree, however late they are read.

use std::borrow::Cow;
use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};
use std::io::Read;
use std::sync::{Arc, Mutex, MutexGuard};

use super::compute::{result_of, AllTables, ComputedCell, ComputedValue, MAX_COMPUTE_CELLS};
use super::outdated::{follow, Formula, Formulas, Functions, Known};
use super::{open_entry, CellRange, CellValue, SheetKind, ViewSheet, ViewWorkbook, NOT_COMPUTED};
use crate::clock::{may_be_asked, LocalTime};
use crate::evaluator::{evaluate_workbook, is_subtotal, sheet_key, CellEntry, SheetGrid, Val};
use crate::xlsx::names::{name_key, used_names, Names};

/// Most formulas looked at while references are followed.
const MAX_CHECKS: usize = 12_000_000;
/// How much of a part is searched at once, and how much of it again with the next piece: a function
/// or the name of a sheet may be cut.
const PIECE: usize = 1 << 20;
const AGAIN: usize = 1 << 10;

/// A cell, 0-based.
type At = (u32, u32);

/// What the cells of a sheet show in place of what the file has.
#[derive(Debug, Default)]
pub(super) struct Live {
    values: HashMap<At, ComputedCell>,
    /// Those with the value of the file, which may be of another day.
    kept: HashSet<At>,
    /// Some of `values` are in cells an array fills, which have no formula.
    fills: bool,
    /// The formulas without a saved value are in `values` too.
    pub whole: bool,
}

impl Live {
    /// The new value of the cell at `at`; `formula`: it has one.
    pub(super) fn value(&self, at: At, formula: bool) -> Option<&ComputedCell> {
        if self.values.is_empty() || !(formula || self.fills) {
            return None;
        }
        self.values.get(&at)
    }

    pub(super) fn is_kept(&self, at: At) -> bool {
        self.kept.contains(&at)
    }

    fn says_nothing(&self) -> bool {
        self.values.is_empty() && self.kept.is_empty()
    }
}

/// What a view keeps about the time.
#[derive(Default)]
pub(super) struct Times {
    clock: Option<LocalTime>,
    /// What the formulas of each sheet name, as far as looked at.
    seen: Mutex<HashMap<usize, Arc<Seen>>>,
    /// The sheets calculated so far.
    live: Mutex<HashMap<usize, Arc<Live>>>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

impl Times {
    /// For the view after a write that changed the formulas of no sheet but `edited`: the same
    /// moment, until the caller says another.
    pub(super) fn after(&self, edited: &[usize]) -> Self {
        let mut seen = lock(&self.seen).clone();
        for i in edited {
            seen.remove(i);
        }
        Self {
            clock: self.clock,
            seen: Mutex::new(seen),
            live: Mutex::default(),
        }
    }
}

/// What a formula calls, as far as that matters here.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Calls {
    /// `TODAY` or `NOW`, itself or by a defined name.
    pub time: bool,
    /// It may read cells beside those it names: `SUMIF` with a short sum range, `OFFSET`, `A1#`.
    beside: bool,
    /// It may leave subtotals out: `SUBTOTAL` and `AGGREGATE`, or a defined name.
    subtotal: bool,
}

/// The cells a formula reads without naming them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum OpenRead {
    Anywhere,
    /// Somewhere on its own sheet or one that it names.
    Near,
    /// On these sheets ([`sheet_key`]).
    On(Vec<String>),
}

/// The defined names that are not resolved ([`Names`]), by [`name_key`]: whether they ask for the time,
/// and where the cells are that they stand for.
#[derive(Default)]
pub(super) struct OpenNames {
    names: HashMap<String, (bool, OpenRead)>,
    /// The view knows the time. Nothing is looked at otherwise.
    on: bool,
}

impl OpenNames {
    /// What the resolved formula `text` calls and reads.
    pub(super) fn look(&self, text: &str) -> (Calls, Option<OpenRead>) {
        let mut calls = Calls::default();
        let mut open = None;
        if !self.on {
            return (calls, open);
        }
        calls.beside = text.contains('#');
        if text.contains('(') {
            crate::xlsx::deps::calls(text, |name| {
                let is = |f: &str| name.eq_ignore_ascii_case(f);
                calls_of(&mut calls, &mut open, is);
                false
            });
        }
        if !self.names.is_empty() {
            for name in used_names(text) {
                let Some((time, read)) = self.names.get(&name) else {
                    continue;
                };
                calls.subtotal = true;
                calls.time |= time;
                open = Some(match (open, read.clone()) {
                    (None, read) => read,
                    (Some(OpenRead::On(mut a)), OpenRead::On(b)) => {
                        a.extend(b);
                        OpenRead::On(a)
                    }
                    _ => OpenRead::Anywhere,
                });
            }
        }
        (calls, open)
    }
}

fn calls_of(calls: &mut Calls, open: &mut Option<OpenRead>, is: impl Fn(&str) -> bool) {
    if is("TODAY") || is("NOW") {
        calls.time = true;
    } else if is("SUMIF") || is("AVERAGEIF") {
        calls.beside = true;
    } else if is("SUBTOTAL") || is("AGGREGATE") {
        calls.subtotal = true;
    } else if is("INDIRECT") {
        calls.beside = true;
        *open = Some(OpenRead::Anywhere);
    } else if is("OFFSET") {
        calls.beside = true;
        open.get_or_insert(OpenRead::Near);
    }
}

/// What some text with formulas names. It may name less than this says, never more.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Seen {
    /// `TODAY(` or `NOW(` is in it.
    time: bool,
    /// Any sheet may be meant.
    any: bool,
    /// The sheets, by [`sheet_key`].
    sheets: BTreeSet<String>,
}

impl Seen {
    fn look(&mut self, text: &[u8]) {
        self.time |= may_be_asked(text);
        if self.time {
            return;
        }
        let mut last: &[u8] = &[];
        for (at, b) in text.iter().enumerate() {
            match b {
                // A table, or another file.
                b'[' => self.any = true,
                b'!' if !self.any => match sheet_before(&text[..at]) {
                    Some(name) if name == last => {}
                    Some(name) => {
                        last = name;
                        self.add(name);
                    }
                    // A quote that XML writes in another way: `&apos;My Sheet&apos;!A1`.
                    None if text[..at].ends_with(b";") => self.any = true,
                    None => {}
                },
                _ => {}
            }
        }
    }

    /// Of a sheet that could not be searched.
    fn unread() -> Self {
        Self {
            time: true,
            ..Self::default()
        }
    }

    fn add(&mut self, name: &[u8]) {
        let Ok(name) = std::str::from_utf8(name) else {
            self.any = true;
            return;
        };
        // Several sheets (`Jan:Dec!A1`), or a sign that XML writes in another way.
        if name.contains([':', '&']) {
            self.any = true;
        } else {
            self.sheets.insert(sheet_key(&name.replace("''", "'")));
        }
    }
}

/// The name of the sheet that ends where `text` does, before a `!`; `None` when there is none.
fn sheet_before(text: &[u8]) -> Option<&[u8]> {
    if let [rest @ .., b'\''] = text {
        let mut from = rest.len();
        while from > 0 {
            from -= 1;
            if rest[from] == b'\'' {
                if from > 0 && rest[from - 1] == b'\'' {
                    from -= 1;
                } else {
                    return Some(&rest[from + 1..]);
                }
            }
        }
        return None;
    }
    let part = |b: &&u8| b.is_ascii_alphanumeric() || b"_.:\\?".contains(b) || **b >= 0x80;
    let length = text.iter().rev().take_while(part).count();
    (length > 0).then(|| &text[text.len() - length..])
}

/// A sheet of one calculation.
struct Member {
    index: usize,
    sheet: Arc<ViewSheet>,
    formulas: Arc<Formulas>,
}

/// The formulas of one sheet to calculate.
#[derive(Default)]
struct Targets {
    cells: HashSet<At>,
    /// Those of them, with a saved value, that are never calculated here: arrays entered as such.
    fixed: HashSet<At>,
    /// The rows they need, first and last; all of them when `all`.
    rows: Vec<(u32, u32)>,
    all: bool,
    /// One of them leaves subtotals out, on whichever sheet.
    subtotals: bool,
}

impl ViewWorkbook {
    /// The view at the moment `clock`: it shows the values that `TODAY()`, `NOW()` and all formulas
    /// that depend on them have then, whatever the file holds (see [`ViewSheet::is_outdated`] for
    /// those that cannot be calculated). `None`, as for a view just opened: the values of the file.
    ///
    /// A workbook that is calculated by hand (`calcMode="manual"`) keeps its saved values.
    ///
    /// The crate asks no clock itself. Take the time once, when the file is opened, and again for
    /// the view after an edit, which has the moment of the view before until it is told another.
    ///
    /// ```no_run
    /// use amba_office::clock::LocalTime;
    /// use amba_office::xlsx::view::ViewWorkbook;
    ///
    /// let now = LocalTime::new(2026, 3, 15, 9, 30, 0);
    /// let wb = ViewWorkbook::open("invoices.xlsx")?.with_clock(now);
    /// # Ok::<(), String>(())
    /// ```
    pub fn with_clock(mut self, clock: Option<LocalTime>) -> Self {
        let before = self.times.clock;
        if before == clock {
            return self;
        }
        self.times.clock = clock;
        *lock(&self.times.live) = HashMap::new();
        for index in 0..self.sheets.len() {
            let Some(mut slot) = self.loaded.slot(index) else {
                continue;
            };
            let Some(sheet) = slot.as_mut() else { continue };
            if let Some(own) = Arc::get_mut(sheet) {
                own.tell_time(clock);
                continue;
            }
            // The view before the edit still has it. One that does not depend on the time says the
            // same in both.
            let same = before.is_some() == clock.is_some() && !sheet.depends_on_time();
            if !same {
                *slot = None;
            }
        }
        // Whether `TODAY` can be calculated is part of what was read of the formulas.
        self.outdated = match before.is_some() == clock.is_some() {
            true => self.outdated.again(),
            false => self.outdated.anew(),
        };
        self
    }

    /// The moment of this view ([`Self::with_clock`]).
    pub fn clock(&self) -> Option<LocalTime> {
        self.times.clock
    }

    /// The defined names that a calculation does not resolve, for a view that knows the time.
    pub(super) fn open_names(&self, names: &Names) -> OpenNames {
        let mut out = OpenNames {
            on: self.clock().is_some(),
            ..OpenNames::default()
        };
        if !out.on {
            return out;
        }
        for n in self.defined_names() {
            let own = n.local_sheet.and_then(|i| self.sheets.get(i));
            let own = own.map_or("", |s| &*s.name);
            if n.name.starts_with("_xlnm.") || matches!(names.resolve(&n.name, own), Cow::Owned(_))
            {
                continue;
            }
            let mut seen = Seen::default();
            seen.look(n.value.as_bytes());
            let read = if seen.any || seen.time || !n.value.contains('!') {
                OpenRead::Anywhere
            } else {
                OpenRead::On(seen.sheets.into_iter().collect())
            };
            // Without cells and functions it stands for a constant that is not read here.
            if seen.time || n.value.contains(['!', '(']) {
                // Of the same name on several sheets either may be meant.
                let entry = out.names.entry(name_key(&n.name));
                entry
                    .and_modify(|(time, read)| {
                        *time |= seen.time;
                        *read = OpenRead::Anywhere;
                    })
                    .or_insert((seen.time, read));
            }
        }
        out
    }

    /// Gives `sheet`, at `index`, the values of the moment of this view.
    pub(super) fn calculate_time(&self, index: usize, sheet: &Arc<ViewSheet>) {
        // A preview reads only a part of the sheet, and has no clock. In a workbook that is calculated
        // by hand `TODAY()` keeps its day like every other value.
        if self.by_hand
            || self.clock().is_none()
            || sheet.live.get().is_some()
            || self.max_cells.is_some()
        {
            return;
        }
        let _one_at_a_time = lock(&self.compute_lock);
        if sheet.live.get().is_some() {
            return;
        }
        let known = lock(&self.times.live).get(&index).cloned();
        let live = known.unwrap_or_else(|| {
            if self.reaches_time(index, sheet) {
                let all = self.live_values(index, sheet);
                lock(&self.times.live).extend(all);
            }
            let live = lock(&self.times.live).get(&index).cloned();
            live.unwrap_or_default()
        });
        let _ = sheet.live.set(live);
    }

    /// Whether a formula of the sheet, or of a sheet that it names, and so on, may ask for the
    /// time. `false` is sure.
    fn reaches_time(&self, index: usize, sheet: &ViewSheet) -> bool {
        let mut own = Seen::default();
        own.look(sheet.texts());
        if own == Seen::default() && !sheet.has_formulas() {
            return false;
        }
        // A name may be in any formula.
        let mut named = Seen::default();
        for n in self.defined_names() {
            if !n.name.starts_with("_xlnm.") {
                named.look(n.value.as_bytes());
            }
        }
        if own.time || named.time {
            return true;
        }
        lock(&self.times.seen).insert(index, Arc::new(own));
        let keys: Vec<String> = self.sheets.iter().map(|s| sheet_key(&s.name)).collect();
        let mut done = vec![false; keys.len()];
        let mut next = vec![index];
        done[index] = true;
        while !next.is_empty() {
            let seen = self.seen_in(&next);
            if seen.iter().any(|s| s.time) {
                return true;
            }
            let meant = |s: &Seen, i: usize| s.any || s.sheets.contains(&keys[i]);
            let wanted =
                |i: &usize| !done[*i] && (meant(&named, *i) || seen.iter().any(|s| meant(s, *i)));
            let found: Vec<usize> = (0..keys.len()).filter(wanted).collect();
            for i in &found {
                done[*i] = true;
            }
            next = found;
        }
        false
    }

    /// What the formulas of the sheets at `indexes` name.
    fn seen_in(&self, indexes: &[usize]) -> Vec<Arc<Seen>> {
        let missing: Vec<usize> = {
            let seen = lock(&self.times.seen);
            let missing = indexes.iter().filter(|i| !seen.contains_key(i));
            missing.copied().collect()
        };
        let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
        for some in missing.chunks(threads.clamp(1, 8)) {
            let read: Vec<(usize, Seen)> = std::thread::scope(|s| {
                let all = some
                    .iter()
                    .map(|i| (*i, s.spawn(move || self.search(*i))))
                    .collect::<Vec<_>>();
                all.into_iter()
                    // As if it asked: it is read then, and what cannot be is no value of today.
                    .map(|(i, t)| (i, t.join().ok().flatten().unwrap_or_else(Seen::unread)))
                    .collect()
            });
            let mut seen = lock(&self.times.seen);
            seen.extend(read.into_iter().map(|(i, s)| (i, Arc::new(s))));
        }
        let seen = lock(&self.times.seen);
        indexes
            .iter()
            .filter_map(|i| seen.get(i).cloned())
            .collect()
    }

    /// Searches the part of the sheet at `index`; `None` when it cannot be read.
    fn search(&self, index: usize) -> Option<Seen> {
        let mut seen = Seen::default();
        let entry = &self.sheets[index];
        let (Some(part), SheetKind::Worksheet) = (&entry.part, entry.kind) else {
            return Some(seen);
        };
        if let Some(sheet) = self.loaded.peek(index) {
            seen.look(sheet.texts());
            return Some(seen);
        }
        let mut archive = self.archive.clone();
        let Some(mut reader) = open_entry(&mut archive, part).ok()? else {
            return Some(seen);
        };
        let mut piece = vec![0; PIECE + AGAIN];
        let mut left = 0;
        loop {
            let read = reader.read(&mut piece[left..]).ok()?;
            let end = left + read;
            // Filled, or at the end of the part.
            if read > 0 && end < piece.len() {
                left = end;
                continue;
            }
            seen.look(&piece[..end]);
            if read == 0 || seen.time {
                return Some(seen);
            }
            piece.copy_within(end - AGAIN..end, 0);
            left = AGAIN;
        }
    }

    /// The values of the sheet at `index` and of all sheets its formulas reach.
    fn live_values(&self, index: usize, first: &Arc<ViewSheet>) -> HashMap<usize, Arc<Live>> {
        let tables = AllTables::of(self);
        let names = Arc::new(self.names(&tables));
        let open = self.open_names(&names);
        let known = Known {
            tables: &tables,
            names: &names,
            open: &open,
        };
        let keys: Vec<String> = self.sheets.iter().map(|s| sheet_key(&s.name)).collect();
        let (members, whole) = self.members(index, first, &known, &keys);
        // Reading the others may have dropped the one that is wanted.
        if self.loaded.peek(index).is_none() {
            if let Some(mut slot) = self.loaded.slot(index) {
                *slot = Some(first.clone());
            }
            self.loaded.filled(index);
        }
        let place_of = |name: &String| {
            let key = sheet_key(name);
            members.iter().position(|m| keys[m.index] == key)
        };
        let formulas: Vec<&Formulas> = members.iter().map(|m| &*m.formulas).collect();
        let places: Vec<Vec<Option<usize>>> = formulas
            .iter()
            .map(|f| f.sheets.iter().map(place_of).collect())
            .collect();
        // One that reads a sheet that was not: what is there may be of another day.
        let unread: Vec<Vec<bool>> = formulas
            .iter()
            .map(|f| {
                let left_out = |name: &String| {
                    let key = sheet_key(name);
                    let there = keys.iter().position(|k| *k == key);
                    let there = there.is_some_and(|i| self.sheets[i].kind == SheetKind::Worksheet);
                    there && place_of(name).is_none()
                };
                f.sheets.iter().map(left_out).collect()
            })
            .collect();
        let reads_unread = |s: usize, c: &Formula| {
            let mut areas = formulas[s].areas_of(c).iter();
            areas.any(|a| unread[s].get(a.sheet as usize).is_some_and(|u| *u))
        };
        let starts: Vec<Vec<bool>> = formulas
            .iter()
            .enumerate()
            .map(|(s, f)| {
                let cells = f.cells.iter();
                cells.map(|c| c.calls.time || reads_unread(s, c)).collect()
            })
            .collect();
        let nothing = || members.iter().map(|m| (m.index, Arc::default())).collect();
        if !starts.iter().flatten().any(|s| *s) {
            return nothing();
        }
        let (mut marked, mut complete) =
            follow(&formulas, &places, |s, i, _| starts[s][i], MAX_CHECKS);
        // Those that may read one of these cells without naming it.
        let on: Vec<bool> = marked.iter().map(|m| m.contains(&true)).collect();
        let near = |s: usize| on[s] || places[s].iter().flatten().any(|p| on[*p]);
        let may_read = |s: usize, i: usize| match formulas[s].open.get(&i) {
            None => false,
            Some(OpenRead::Anywhere) => true,
            Some(OpenRead::Near) => near(s),
            Some(OpenRead::On(sheets)) => members
                .iter()
                .zip(&on)
                .any(|(m, on)| *on && sheets.contains(&keys[m.index])),
        };
        let more = |s: usize| {
            formulas[s]
                .open
                .keys()
                .any(|i| !marked[s][*i] && may_read(s, *i))
        };
        if (0..members.len()).any(more) {
            let start = |s: usize, i: usize, _: &_| marked[s][i] || may_read(s, i);
            (marked, complete) = follow(&formulas, &places, start, MAX_CHECKS);
        }
        if !complete || !whole {
            return self.all_kept(&members, &marked, complete);
        }
        self.calculated(&members, &places, &marked, &known)
    }

    /// The sheet at `index` and those its formulas reach; `false` when some were left out.
    fn members(
        &self,
        index: usize,
        first: &Arc<ViewSheet>,
        known: &Known<'_>,
        keys: &[String],
    ) -> (Vec<Member>, bool) {
        let mut functions = Functions::of(self.clock());
        let mut members = Vec::new();
        let mut queue = VecDeque::from([index]);
        let mut seen = HashSet::from([index]);
        let mut cells = 0;
        let mut whole = true;
        while let Some(i) = queue.pop_front() {
            if self.sheets[i].kind != SheetKind::Worksheet {
                continue;
            }
            let sheet = if i == index {
                first.clone()
            } else if cells > MAX_COMPUTE_CELLS {
                whole = false;
                continue;
            } else {
                match self.loaded_sheet(i) {
                    Ok(sheet) => sheet,
                    // What reads it keeps its value.
                    Err(_) => continue,
                }
            };
            cells += sheet.cell_count();
            whole &= cells <= MAX_COMPUTE_CELLS;
            let formulas = self.formulas_of(i, &sheet, known, &mut functions);
            for name in &formulas.sheets {
                let key = sheet_key(name);
                if let Some(j) = keys.iter().position(|k| *k == key) {
                    if seen.insert(j) {
                        queue.push_back(j);
                    }
                }
            }
            members.push(Member {
                index: i,
                sheet,
                formulas,
            });
        }
        (members, whole)
    }

    /// Nothing is calculated: the cells that are `marked` keep their value, or all when it is not
    /// known which ones those are.
    fn all_kept(
        &self,
        members: &[Member],
        marked: &[Vec<bool>],
        complete: bool,
    ) -> HashMap<usize, Arc<Live>> {
        let mut out = HashMap::new();
        for (m, marked) in members.iter().zip(marked) {
            let mut live = Live::default();
            for (c, marked) in m.formulas.cells.iter().zip(marked) {
                if *marked || !complete {
                    live.keep(&m.sheet, (c.row, c.col));
                }
            }
            out.insert(m.index, Arc::new(live));
        }
        out
    }

    /// The `marked` formulas calculated, together with those that have no saved value.
    fn calculated(
        &self,
        members: &[Member],
        places: &[Vec<Option<usize>>],
        marked: &[Vec<bool>],
        known: &Known<'_>,
    ) -> HashMap<usize, Arc<Live>> {
        let uncached: Vec<HashSet<At>> = members.iter().map(|m| m.sheet.uncached_cells()).collect();
        let mut wanted: Vec<HashSet<At>> = uncached.clone();
        for (s, m) in members.iter().enumerate() {
            let cells = m.formulas.cells.iter().zip(&marked[s]);
            wanted[s].extend(cells.filter(|(_, on)| **on).map(|(c, _)| (c.row, c.col)));
        }
        let mut live: Vec<Live> = members.iter().map(|_| Live::default()).collect();
        let grids = self.evaluated(members, places, &wanted, &uncached, &live, known);
        let timed_out = grids.iter().flatten().any(SheetGrid::out_of_time);
        let circular = grids.iter().flatten().any(|g| g.circular);
        // Formulas without a saved value that rest on a cell without a new one.
        let mut again: Vec<HashSet<At>> = vec![HashSet::new(); members.len()];
        for (s, m) in members.iter().enumerate() {
            let Some(grid) = &grids[s] else { continue };
            let live = &mut live[s];
            for at in &wanted[s] {
                if uncached[s].contains(at) {
                    let result = result_of(grid, at.0 as usize + 1, at.1 as usize + 1);
                    if result.value == ComputedValue::Error(NOT_COMPUTED) {
                        again[s].insert(*at);
                    }
                    live.values.insert(*at, result);
                } else if timed_out || !live.take(&m.sheet, grid, *at, circular) {
                    live.keep(&m.sheet, *at);
                }
            }
        }
        let kept = live.iter().any(|l| !l.kept.is_empty());
        if kept && again.iter().any(|a| !a.is_empty()) {
            let grids = self.evaluated(members, places, &again, &uncached, &live, known);
            for (s, cells) in again.iter().enumerate() {
                let Some(grid) = &grids[s] else { continue };
                for at in cells {
                    let result = result_of(grid, at.0 as usize + 1, at.1 as usize + 1);
                    if result.note.is_none() {
                        live[s].kept.insert(*at);
                    }
                    live[s].values.insert(*at, result);
                }
            }
        }
        let whole = |live: Live| {
            Arc::new(Live {
                whole: true,
                ..live
            })
        };
        let all = members.iter().zip(live);
        all.map(|(m, live)| (m.index, whole(live))).collect()
    }

    /// The grids of the `members` after the `wanted` formulas were calculated in them, those without a
    /// value included; `None` for a sheet nothing is needed of. The other cells have their value in
    /// `live`, or that of the file.
    fn evaluated(
        &self,
        members: &[Member],
        places: &[Vec<Option<usize>>],
        wanted: &[HashSet<At>],
        uncached: &[HashSet<At>],
        live: &[Live],
        known: &Known<'_>,
    ) -> Vec<Option<SheetGrid>> {
        let mut targets: Vec<Targets> = members.iter().map(|_| Targets::default()).collect();
        // An array may be blocked by any cell, and only the evaluator knows how far one goes.
        let mut all = false;
        let mut subtotals = false;
        for (s, m) in members.iter().enumerate() {
            for c in &m.formulas.cells {
                let at = (c.row, c.col);
                if !wanted[s].contains(&at) {
                    continue;
                }
                targets[s].cells.insert(at);
                targets[s].rows.push((c.row, c.row));
                all |= c.calls.beside;
                subtotals |= c.calls.subtotal;
                if let Some(filled) = m.sheet.arrays().get(&at) {
                    all = true;
                    if filled.kept && !uncached[s].contains(&at) {
                        targets[s].fixed.insert(at);
                    }
                }
                for a in m.formulas.areas_of(c) {
                    let on = places[s].get(a.sheet as usize);
                    // One's own sheet has no place.
                    if let Some(on) = on.map_or(Some(s), |on| *on) {
                        targets[on].rows.push(a.rows);
                    }
                }
            }
        }
        let mut at = Vec::new();
        let mut grids = Vec::new();
        for (s, m) in members.iter().enumerate() {
            let t = &mut targets[s];
            t.all = all;
            t.subtotals = subtotals;
            if t.rows.is_empty() && !all {
                continue;
            }
            t.rows = joined(std::mem::take(&mut t.rows));
            at.push(s);
            grids.push(self.time_grid(m, t, &live[s], known));
        }
        evaluate_workbook(&mut grids);
        let mut out: Vec<Option<SheetGrid>> = members.iter().map(|_| None).collect();
        for (s, grid) in at.into_iter().zip(grids) {
            out[s] = Some(grid);
        }
        out
    }

    fn time_grid(&self, m: &Member, t: &Targets, live: &Live, known: &Known<'_>) -> SheetGrid {
        let name = &*self.sheets[m.index].name;
        let sheet = &*m.sheet;
        let mut g = SheetGrid::named(name);
        g.date1904 = self.date1904;
        g.set_clock(self.clock());
        g.names = Some(known.names.clone());
        g.hidden_rows.extend(
            sheet
                .row_metas()
                .iter()
                .filter(|(_, m)| m.hidden || m.height == Some(0.0))
                .map(|(r, _)| *r as usize + 1),
        );
        if !g.hidden_rows.is_empty() {
            Self::filter_rows(sheet, &mut g);
        }
        // What the arrays to calculate fill now is their result and stands in nobody's way.
        let mut filled: HashSet<At> = HashSet::new();
        for (at, array) in sheet.arrays() {
            let r = array.range;
            if t.fixed.contains(at) {
                filled.extend(sheet.stored_in(r));
                filled.insert(*at);
            } else if t.cells.contains(at) {
                filled.extend(sheet.stored_in(r).filter(|cell| cell != at));
            } else if !array.kept && t.all {
                let size = (r.last_row - r.first_row + 1, r.last_col - r.first_col + 1);
                let at = (at.0 as usize + 1, at.1 as usize + 1);
                g.spills.insert(at, (size.0 as usize, size.1 as usize));
            }
        }
        let fixed = sheet.arrays().iter().filter(|(at, _)| t.fixed.contains(at));
        let unknown: HashSet<At> = fixed
            .flat_map(|(at, array)| sheet.stored_in(array.range).chain([*at]))
            .collect();
        for &(r, c) in &unknown {
            g.set_unsure_error(r as usize + 1, c as usize + 1, "#VALUE!");
        }
        let everything = [(0, u32::MAX - 1)];
        let rows = if t.all { &everything[..] } else { &t.rows };
        for &(from, to) in rows {
            for cell in sheet.scan_values(from..to + 1, 0..u32::MAX) {
                let at = (cell.row, cell.col);
                let (r, c) = (cell.row as usize + 1, cell.col as usize + 1);
                if t.cells.contains(&at) && !t.fixed.contains(&at) {
                    let text = sheet.scan_formula(&cell).unwrap_or_default();
                    let text = known.tables.resolve(text, name, at);
                    let text = format!("={}", known.names.resolve(&text, name));
                    match sheet.arrays().get(&at) {
                        None => g.set_plain_formula(r, c, text),
                        Some(array) => {
                            g.set_formula(r, c, text, None);
                            if !array.kept {
                                g.dynamic.insert((r, c));
                            }
                        }
                    }
                    continue;
                }
                if filled.contains(&at) {
                    continue;
                }
                let new = live.value(at, cell.has_formula());
                let value = new.map_or(cell.value, ComputedCell::value);
                // What it is matters only where it is left out.
                let text = || match t.subtotals {
                    true => sheet.scan_formula(&cell).filter(|f| is_subtotal(f)),
                    false => None,
                };
                let text = || text().unwrap_or_default().into_owned();
                match value {
                    CellValue::Error(e) if e == NOT_COMPUTED => g.set_unsure_error(r, c, "#VALUE!"),
                    CellValue::Error(e) => g.set_error(r, c, e),
                    CellValue::Number(n) if cell.has_formula() => {
                        g.set_formula(r, c, text(), Some(n))
                    }
                    CellValue::Bool(b) if cell.has_formula() => g.set_formula_bool(r, c, text(), b),
                    CellValue::Text(t) if cell.has_formula() => {
                        g.set_formula_text(r, c, text(), t.to_string())
                    }
                    CellValue::Number(n) => g.set_number(r, c, n),
                    CellValue::Bool(b) => g.set_bool(r, c, b),
                    CellValue::Text(t) => g.set_text(r, c, t.to_string()),
                    CellValue::Empty => {}
                }
            }
        }
        // Whole columns end where the sheet does, whichever rows were read.
        if let Some(used) = sheet.used_range() {
            g.max_row = g.max_row.max(used.last_row as usize + 1);
            g.max_col = g.max_col.max(used.last_col as usize + 1);
        }
        g
    }
}

/// `rows` in order, those that touch or overlap as one.
fn joined(mut rows: Vec<(u32, u32)>) -> Vec<(u32, u32)> {
    rows.sort_unstable();
    let mut out: Vec<(u32, u32)> = Vec::new();
    for (from, to) in rows {
        match out.last_mut() {
            Some(last) if from <= last.1.saturating_add(1) => last.1 = last.1.max(to),
            _ => out.push((from, to)),
        }
    }
    out
}

impl Live {
    /// The cell at `at`, and all that its array fills, keep the value of the file.
    fn keep(&mut self, sheet: &ViewSheet, at: At) {
        self.kept.insert(at);
        if let Some(array) = sheet.arrays().get(&at) {
            self.kept.extend(sheet.stored_in(array.range));
        }
    }

    /// Takes the value of the formula at `at` from `grid`; `false`, and nothing is taken, when there
    /// is no sure one.
    fn take(&mut self, sheet: &ViewSheet, grid: &SheetGrid, at: At, circular: bool) -> bool {
        let (r, c) = (at.0 as usize + 1, at.1 as usize + 1);
        let value = match grid.formula_value(r, c) {
            Some(Val::Num(n)) => ComputedValue::Number(n),
            Some(Val::Text(t)) => ComputedValue::Text(t),
            Some(Val::Bool(b)) => ComputedValue::Bool(b),
            Some(Val::Empty) => ComputedValue::Number(0.0),
            None => match grid.sure_error(r, c).filter(|_| !circular) {
                Some(e) => ComputedValue::Error(e),
                None => return false,
            },
        };
        let mut others = Vec::new();
        if let Some(array) = sheet.arrays().get(&at) {
            let range = array.range;
            let size = grid.spills.get(&(r, c)).copied().unwrap_or((1, 1));
            let end = (at.0 as usize + size.0, at.1 as usize + size.1);
            let same = (range.first_row, range.first_col) == at
                && (range.last_row as usize + 1, range.last_col as usize + 1) == end;
            if array.kept || !same {
                return false;
            }
            let Some(cells) = filled_by(sheet, grid, at, range) else {
                return false;
            };
            others = cells;
        }
        self.fills |= !others.is_empty();
        self.values.extend(others);
        self.values.insert(at, ComputedCell { value, note: None });
        true
    }
}

/// The cells of `range` beside its first, `at`, as the array there fills them in `grid`; `None` when
/// the file does not store one of them, so that there is nothing to show its value in.
fn filled_by(
    sheet: &ViewSheet,
    grid: &SheetGrid,
    at: At,
    range: CellRange,
) -> Option<Vec<(At, ComputedCell)>> {
    let stored: HashSet<At> = sheet.stored_in(range).collect();
    let mut out = Vec::new();
    for row in range.first_row..=range.last_row {
        for col in range.first_col..=range.last_col {
            if (row, col) == at {
                continue;
            }
            let (r, c) = (row as usize + 1, col as usize + 1);
            let value = match grid.get(r, c) {
                Some(CellEntry::Number(n)) => ComputedValue::Number(*n),
                Some(CellEntry::Text(t)) => ComputedValue::Text(t.clone()),
                Some(CellEntry::Bool(b)) => ComputedValue::Bool(*b),
                _ => ComputedValue::Error(grid.sure_error(r, c)?),
            };
            if !stored.contains(&(row, col)) {
                return None;
            }
            out.push(((row, col), ComputedCell { value, note: None }));
        }
    }
    Some(out)
}

impl ViewSheet {
    /// The sheet for a view at another moment: what depends on the time is calculated again.
    fn tell_time(&mut self, clock: Option<LocalTime>) {
        self.clock = clock;
        self.live = Default::default();
        self.forget_formats();
    }

    /// Its formulas without a saved value have one of the moment of the view.
    pub(super) fn is_calculated(&self) -> bool {
        self.live.get().is_some_and(|l| l.whole)
    }

    /// Whether something of the sheet looks different at another moment: a value, or a conditional
    /// format for a period of days.
    fn depends_on_time(&self) -> bool {
        self.live.get().is_some_and(|l| !l.says_nothing()) || self.has_period_formats()
    }
}

#[cfg(test)]
#[path = "tests_live.rs"]
pub(in crate::xlsx) mod tests;
