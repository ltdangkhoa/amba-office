//! The values that may be out of date.
//!
//! A workbook that asks to be calculated when it is opened (`fullCalcOnLoad`, which every edit
//! of this engine sets) was changed since a spreadsheet calculated it. The engine calculates
//! the formulas it can; one that it cannot, and every formula that reads such a cell, keeps the
//! value it had before. These cells are marked. The value may well be right. A cell without a
//! saved value that reads a marked one is marked too, although its own value was computed
//! ([`super::compute`]): it rests on the old one.
//!
//! # What is looked at
//!
//! A formula is one the engine cannot calculate when it calls a function the evaluator does not
//! have, or holds a defined name that is not resolved ([`crate::xlsx::names`]), a sign the evaluator
//! does not read (an array in braces, several sheets, a whole row) or a cell of another file or of a
//! sheet that is not there. That is read from its text; nothing is calculated. An array formula
//! entered as one and a data table are never calculated either, nor is a formula stored for one value
//! where it is not certain what a spreadsheet takes from its range. References are followed from there,
//! also through other sheets, around cycles and from the cells an array formula fills.
//!
//! Some values are kept for a reason the text does not show: the formula came to an error that may be
//! none in a spreadsheet, or the calculation ended before it. An edit marks each formula whose value it
//! kept with `ca="1"` ([`crate::xlsx::recalc`]), "to be calculated the next time", and it is looked at
//! as one that cannot be calculated. A spreadsheet writes the same for volatile functions (`NOW`,
//! `OFFSET`), so there the attribute says nothing.
//!
//! Not marked: what an edit left out because it calculated nothing at all (too many cells, or no time
//! for the cells the arrays fill).
//!
//! # Cost
//!
//! Nothing runs without the flag. With it, the text of each formula of the sheet is read once,
//! a shared formula once for all its cells. A sheet it refers to is read as well while all of
//! these together stay under [`MAX_OTHER_BYTES`]. Following the references ends after
//! [`MAX_CHECKS`] formulas looked at. Beyond a bound cells stay without a mark. What was read is
//! kept for the view after an edit, but for the sheet that was edited and those with a formula that
//! names a table: it may have grown.
//!
//! # Late marks
//!
//! After [`ViewWorkbook::marks_later`] nobody waits for the other sheets. A sheet is given out with
//! the marks that need none of them read, and with those it had before an edit;
//! [`ViewWorkbook::finish_marks`] makes the rest.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};

use super::compute::AllTables;
use super::live::{Calls, OpenNames, OpenRead};
use super::sheet::Filled;
use super::{find_entry, CellRange, SheetKind, ViewSheet, ViewWorkbook};
use crate::clock::LocalTime;
use crate::evaluator::{
    evaluate_formula_value, is_certain_plain, is_other_as_array, reads_signs, sheet_key, SheetGrid,
};
use crate::verifier::refs::{edit_formula, RefEdit};
use crate::xlsx::deps::is_volatile;
use crate::xlsx::names::{after_brackets, after_quotes, Names};

/// Most bytes (inflated) of the other sheets that are read for the marks of one sheet.
const MAX_OTHER_BYTES: u64 = 8 * 1024 * 1024;
/// Most formulas of a sheet that are read while a layout or a tile waits, when marks may come late.
/// These take about 30 ms, with as many of another sheet that is kept.
const MAX_NEAR_FORMULAS: usize = 50_000;
/// Most formulas looked at while references are followed.
const MAX_CHECKS: usize = 4_000_000;
/// The last row and the last column of a sheet, 0-based.
const LAST: (u32, u32) = (1_048_575, 16_383);

/// Cells by row and column, 0-based.
type Cells = HashSet<(u32, u32)>;

/// The marks of a sheet, the view they were made for, and whether some may be missing.
#[derive(Default)]
pub(super) struct Marks(RwLock<(u64, Arc<Cells>, bool)>);

impl Marks {
    fn get(&self) -> (u64, Arc<Cells>, bool) {
        self.0.read().unwrap_or_else(|p| p.into_inner()).clone()
    }

    pub(super) fn contains(&self, row: u32, col: u32) -> bool {
        let marks = self.0.read().unwrap_or_else(|p| p.into_inner());
        marks.1.contains(&(row, col))
    }

    /// False, and nothing is changed, when the marks are those of a later view.
    pub(super) fn set(&self, view: u64, cells: Cells, open: bool) -> bool {
        let mut marks = self.0.write().unwrap_or_else(|p| p.into_inner());
        let newer = view >= marks.0;
        if newer {
            *marks = (view, Arc::new(cells), open);
        }
        newer
    }

    /// For the sheet after an edit, until its own are made: those of the cells that `stay`.
    pub(super) fn carried(&self, stay: impl Fn(&(u32, u32)) -> bool) -> Self {
        let cells = self.get().1.iter().copied().filter(stay).collect();
        Self(RwLock::new((0, Arc::new(cells), false)))
    }
}

/// How far a look goes.
#[derive(Default)]
struct Look {
    /// Reads no other sheet, and not many formulas of its own.
    near: bool,
    /// Something was left out for that.
    open: bool,
    /// Bytes of the other sheets read so far.
    bytes: u64,
}

/// What a view keeps for the marks.
pub(super) struct Outdated {
    /// The workbook has `fullCalcOnLoad`.
    recalculates: bool,
    /// Higher for every later view: a sheet that two views share has the marks of the later one.
    view: u64,
    /// The formulas read so far, by sheet index.
    read: Mutex<HashMap<usize, Arc<Formulas>>>,
    /// Marks that need other sheets may come late.
    late: AtomicBool,
    /// Held by [`ViewWorkbook::finish_marks`], so that no reader of a sheet waits for it.
    finishing: Mutex<()>,
}

impl Outdated {
    pub(super) fn new(recalculates: bool) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        Self {
            recalculates,
            view: NEXT.fetch_add(1, Ordering::Relaxed),
            read: Mutex::default(),
            late: AtomicBool::default(),
            finishing: Mutex::default(),
        }
    }

    /// For the view after a write that changed no defined name, and the formulas of no sheet but
    /// `edited`.
    pub(super) fn after(self, before: &Self, edited: &[usize]) -> Self {
        let mut read = before.kept().clone();
        for i in edited {
            read.remove(i);
        }
        if !edited.is_empty() {
            read.retain(|_, f| !f.in_tables);
        }
        *self.kept() = read;
        self
    }

    /// The same workbook in another view.
    pub(super) fn again(&self) -> Self {
        let again = Self::new(self.recalculates);
        again.late_as(self);
        again.after(self, &[])
    }

    /// The same workbook in a view that can calculate other functions: all formulas are read again.
    pub(super) fn anew(&self) -> Self {
        let anew = Self::new(self.recalculates);
        anew.late_as(self);
        anew
    }

    /// Marks may come late if they may in the view `before`.
    pub(super) fn late_as(&self, before: &Self) {
        let late = before.late.load(Ordering::Relaxed);
        self.late.store(late, Ordering::Relaxed);
    }

    fn kept(&self) -> std::sync::MutexGuard<'_, HashMap<usize, Arc<Formulas>>> {
        self.read.lock().unwrap_or_else(|p| p.into_inner())
    }
}

/// The sheet of an area: the formula's own, or one of [`Formulas::sheets`].
const OWN: u32 = u32::MAX;

/// Cells a formula reads, 0-based with both ends.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Area {
    pub sheet: u32,
    pub rows: (u32, u32),
    pub cols: (u32, u32),
}

pub(super) struct Formula {
    pub row: u32,
    pub col: u32,
    /// The engine can calculate it.
    known: bool,
    /// Its part of [`Formulas::areas`].
    areas: (u32, u32),
    /// What it calls that matters when it depends on the time (`live.rs`).
    pub calls: Calls,
}

/// The formulas of one sheet, as far as the marks need them.
#[derive(Default)]
pub(super) struct Formulas {
    pub cells: Vec<Formula>,
    areas: Vec<Area>,
    /// The cells an array formula or a data table fills, when there are several, by its place in
    /// `cells`.
    fills: HashMap<usize, Area>,
    /// The other sheets they name.
    pub sheets: Vec<String>,
    /// The formulas whose text does not name all they read, by their place in `cells`.
    pub open: HashMap<usize, OpenRead>,
    /// A formula has a bracket: what it reads depends on the tables.
    in_tables: bool,
}

/// What the text of a formula is resolved with.
pub(super) struct Known<'a> {
    pub tables: &'a AllTables<'a>,
    pub names: &'a Arc<Names>,
    /// The defined names that are not resolved, when the view knows the time.
    pub open: &'a OpenNames,
}

impl ViewWorkbook {
    /// Marks the cells of `sheet`, at `index`, whose value may be out of date.
    pub(super) fn mark_outdated(&self, index: usize, sheet: &ViewSheet) {
        // A preview reads only a part of the sheet.
        if sheet.marks.get().0 >= self.outdated.view || self.max_cells.is_some() {
            return;
        }
        let mut look = Look::default();
        let mut cells = if self.outdated.recalculates {
            let _one_at_a_time = self.compute_lock.lock().unwrap_or_else(|p| p.into_inner());
            if sheet.marks.get().0 >= self.outdated.view {
                return;
            }
            look.near = self.outdated.late.load(Ordering::Relaxed);
            self.outdated_cells(index, sheet, &mut look)
        } else {
            HashSet::new()
        };
        if look.open {
            cells.extend(sheet.marks.get().1.iter());
        }
        sheet.marks.set(self.outdated.view, cells, look.open);
    }

    /// From now on a sheet is given out before the marks that need its other sheets are made
    /// ([`ViewSheet::is_outdated`]), also in the views after an edit. Whoever shows it calls
    /// [`Self::finish_marks`] and shows it again.
    pub fn marks_later(&self) {
        self.outdated.late.store(true, Ordering::Relaxed);
    }

    /// Whether the sheet at `index`, as it was given out last, may lack marks.
    pub fn marks_open(&self, index: usize) -> bool {
        let marks = self.loaded.peek(index).map(|sheet| sheet.marks.get());
        marks.is_some_and(|(view, _, open)| open && view == self.outdated.view)
    }

    /// Makes the marks that are missing on the sheet at `index`. Reads its other sheets, so not on a
    /// thread somebody waits for. True when the sheet has other marks now than it was given out with.
    pub fn finish_marks(&self, index: usize) -> bool {
        let finishing = &self.outdated.finishing;
        let _one_at_a_time = finishing.lock().unwrap_or_else(|p| p.into_inner());
        let Ok(sheet) = self.sheet_at(index) else {
            return false;
        };
        let (view, before, open) = sheet.marks.get();
        if !open || view != self.outdated.view {
            return false;
        }
        let cells = self.outdated_cells(index, &sheet, &mut Look::default());
        let changed = *before != cells;
        sheet.marks.set(view, cells, false) && changed
    }

    fn outdated_cells(&self, index: usize, sheet: &ViewSheet, look: &mut Look) -> Cells {
        let read = self.outdated.kept().contains_key(&index);
        if look.near && !read && sheet.formula_cells().nth(MAX_NEAR_FORMULAS).is_some() {
            look.open = true;
            return HashSet::new();
        }
        let keys: Vec<String> = self.sheets.iter().map(|s| sheet_key(&s.name)).collect();
        let index_of = |name: &String| keys.iter().position(|k| *k == sheet_key(name));
        let mut functions = Functions::of(self.clock());
        let tables = AllTables::of(self);
        let names = Arc::new(self.names(&tables));
        let open = self.open_names(&names);
        let known = Known {
            tables: &tables,
            names: &names,
            open: &open,
        };
        // The sheet and those its formulas reach.
        let mut order: Vec<(usize, Arc<Formulas>)> = Vec::new();
        let mut queue = VecDeque::from([index]);
        let mut seen = HashSet::from([index]);
        while let Some(i) = queue.pop_front() {
            let read = if i == index {
                Some(self.formulas_of(i, sheet, &known, &mut functions))
            } else {
                self.formulas_of_other(i, look, &known, &mut functions)
            };
            let Some(read) = read else { continue };
            queue.extend(
                read.sheets
                    .iter()
                    .filter_map(index_of)
                    .filter(|j| seen.insert(*j)),
            );
            order.push((i, read));
        }
        if order.iter().all(|(_, f)| f.cells.iter().all(|c| c.known)) {
            return HashSet::new();
        }
        // Where the sheets a formula names are in `order`.
        let places: Vec<Vec<Option<usize>>> = order
            .iter()
            .map(|(_, f)| {
                let place = |name| {
                    let i = index_of(name)?;
                    order.iter().position(|(j, _)| *j == i)
                };
                f.sheets.iter().map(place).collect()
            })
            .collect();
        let sheets: Vec<&Formulas> = order.iter().map(|(_, f)| &**f).collect();
        let (marked, _) = follow(&sheets, &places, |_, _, c| !c.known, MAX_CHECKS);
        let own = sheets[0].cells.iter().zip(&marked[0]);
        let mut cells: HashSet<(u32, u32)> = own
            .filter(|(_, marked)| **marked)
            .map(|(c, _)| (c.row, c.col))
            .collect();
        for (i, a) in &sheets[0].fills {
            if marked[0][*i] {
                cells.extend(sheet.stored_in(CellRange {
                    first_row: a.rows.0,
                    first_col: a.cols.0,
                    last_row: a.rows.1,
                    last_col: a.cols.1,
                }));
            }
        }
        cells
    }

    pub(super) fn formulas_of(
        &self,
        index: usize,
        sheet: &ViewSheet,
        known: &Known<'_>,
        functions: &mut Functions,
    ) -> Arc<Formulas> {
        if let Some(f) = self.outdated.kept().get(&index) {
            return f.clone();
        }
        let read = Arc::new(Formulas::read(
            &self.sheets[index].name,
            sheet,
            known,
            functions,
            |name| {
                let key = sheet_key(name);
                self.sheets.iter().any(|s| sheet_key(&s.name) == key)
            },
        ));
        self.outdated.kept().insert(index, read.clone());
        read
    }

    /// `None` when the sheet is not read: no worksheet, over [`MAX_OTHER_BYTES`] with those before
    /// it, or left for later. Of one that cannot be read every cell counts as out of date.
    fn formulas_of_other(
        &self,
        index: usize,
        look: &mut Look,
        known: &Known<'_>,
        functions: &mut Functions,
    ) -> Option<Arc<Formulas>> {
        if let Some(f) = self.outdated.kept().get(&index) {
            return Some(f.clone());
        }
        let entry = &self.sheets[index];
        if entry.kind != SheetKind::Worksheet {
            return None;
        }
        if look.near {
            look.open = true;
            return None;
        }
        let loaded = self.loaded.peek(index);
        if loaded.is_none() {
            let mut archive = self.archive.clone();
            let at = find_entry(&archive, entry.part.as_ref()?)?;
            let size = archive.by_index_raw(at).map_or(0, |part| part.size());
            if look.bytes + size > MAX_OTHER_BYTES {
                return None;
            }
            look.bytes += size;
        }
        // Not kept as a parsed sheet: that would drop one the reader looks at.
        let Ok(sheet) = loaded.map_or_else(|| self.values_sheet(index), Ok) else {
            // Not kept: the file may have been written meanwhile, and the next view can read it.
            return Some(Arc::new(Formulas::unread()));
        };
        Some(self.formulas_of(index, &sheet, known, functions))
    }
}

impl Formulas {
    fn read(
        name: &str,
        sheet: &ViewSheet,
        Known {
            tables,
            names,
            open,
        }: &Known<'_>,
        functions: &mut Functions,
        exists: impl Fn(&str) -> bool,
    ) -> Self {
        let mut out = Self::default();
        let arrays = sheet.arrays();
        // The master of each shared formula: whether it is known, what it reads, and its text when it
        // has a range where one value is needed, whether it is volatile, and what else it calls.
        type Master = (
            bool,
            Vec<Found>,
            Option<String>,
            bool,
            (Calls, Option<OpenRead>),
        );
        let mut masters: HashMap<u32, Master> = HashMap::new();
        let mut found = Vec::new();
        for c in sheet.formula_cells() {
            let start = out.areas.len() as u32;
            // Stored for one value, as every formula that is no array.
            let plain = !arrays.contains_key(&(c.row, c.col));
            let at = (c.row as usize + 1, c.col as usize + 1);
            let certain = |text: &str| !plain || is_certain_plain(text, at);
            // Its value was kept.
            let old = |text: &str| c.asked && !is_volatile(text);
            let calls;
            let known = if let Some(text) = c.with_tables {
                out.in_tables = true;
                let text = tables.resolve(text, name, (c.row, c.col));
                let text = names.resolve(&text, name);
                found.clear();
                let known = read_formula(&text, &mut out.sheets, functions, &mut found);
                out.areas.extend(found.iter().filter_map(|f| f.moved(0, 0)));
                calls = open.look(&text);
                known && !old(&text) && certain(&text)
            } else if let Some((si, row, col)) = c.shared {
                let sheets = &mut out.sheets;
                let (known, found, several, volatile, called) =
                    masters.entry(si).or_insert_with(|| {
                        let mut found = Vec::new();
                        // What a name stands for has a fixed place: it does not move with the cell.
                        let text = names.resolve(c.text, name);
                        let known = read_formula(&text, sheets, functions, &mut found);
                        let several = is_other_as_array(&text).then(|| text.to_string());
                        let volatile = is_volatile(&text);
                        (known, found, several, volatile, open.look(&text))
                    });
                calls = called.clone();
                let by = (
                    i64::from(c.row) - i64::from(row),
                    i64::from(c.col) - i64::from(col),
                );
                out.areas
                    .extend(found.iter().filter_map(|f| f.moved(by.0, by.1)));
                *known
                    && (!c.asked || *volatile)
                    && several.as_ref().is_none_or(|text| {
                        let (drow, dcol) = by;
                        certain(&edit_formula(
                            text,
                            &RefEdit::Translate { drow, dcol },
                            None,
                        ))
                    })
            } else {
                found.clear();
                let text = names.resolve(c.text, name);
                let known = read_formula(&text, &mut out.sheets, functions, &mut found);
                out.areas.extend(found.iter().filter_map(|f| f.moved(0, 0)));
                calls = open.look(&text);
                known && !old(&text) && certain(&text)
            };
            let kept = arrays.get(&(c.row, c.col)).is_some_and(|a| a.kept);
            let (calls, unnamed) = calls;
            if let Some(unnamed) = unnamed {
                out.open.insert(out.cells.len(), unnamed);
            }
            out.cells.push(Formula {
                row: c.row,
                col: c.col,
                known: known && !kept,
                areas: (start, out.areas.len() as u32),
                calls,
            });
        }
        if !arrays.is_empty() {
            out.add_arrays(arrays);
        }
        let gone: Vec<bool> = out.sheets.iter().map(|s| !exists(s)).collect();
        if gone.contains(&true) {
            for c in &mut out.cells {
                let areas = &out.areas[c.areas.0 as usize..c.areas.1 as usize];
                c.known &= !areas
                    .iter()
                    .any(|a| a.sheet != OWN && gone[a.sheet as usize]);
            }
        }
        out
    }
}

impl Formulas {
    /// Of a sheet that could not be read: as if one formula filled it that cannot be calculated.
    fn unread() -> Self {
        let whole = Area {
            sheet: OWN,
            rows: (0, LAST.0),
            cols: (0, LAST.1),
        };
        let unknown = Formula {
            row: 0,
            col: 0,
            known: false,
            areas: (0, 0),
            calls: Calls::default(),
        };
        Self {
            cells: vec![unknown],
            fills: HashMap::from([(0, whole)]),
            ..Self::default()
        }
    }

    /// What the arrays fill, and the data tables, whose cell has no text of a formula.
    fn add_arrays(&mut self, arrays: &HashMap<(u32, u32), Filled>) {
        let mut left = arrays.clone();
        let fill = |i: usize, f: &Filled, fills: &mut HashMap<usize, Area>| {
            let r = f.range;
            if (r.first_row, r.first_col) != (r.last_row, r.last_col) {
                let area = Area {
                    sheet: OWN,
                    rows: (r.first_row, r.last_row),
                    cols: (r.first_col, r.last_col),
                };
                fills.insert(i, area);
            }
        };
        for (i, c) in self.cells.iter().enumerate() {
            if let Some(f) = left.remove(&(c.row, c.col)) {
                fill(i, &f, &mut self.fills);
            }
        }
        for ((row, col), f) in left.into_iter().filter(|(_, f)| f.kept) {
            fill(self.cells.len(), &f, &mut self.fills);
            // The corner of a data table says what it calculates: any cell.
            self.open.insert(self.cells.len(), OpenRead::Anywhere);
            self.cells.push(Formula {
                row,
                col,
                known: false,
                areas: (0, 0),
                calls: Calls::default(),
            });
        }
    }
}

impl Formulas {
    /// The cells formula `c` reads.
    pub(super) fn areas_of(&self, c: &Formula) -> &[Area] {
        &self.areas[c.areas.0 as usize..c.areas.1 as usize]
    }
}

/// Which formulas of each sheet are a `start` (by sheet, place in it and formula) or read one that is,
/// and whether that is all of them: the look ends after `max_checks`. `places` has the place in
/// `sheets` of every sheet a formula names. Goes over the formulas down and up in turns until
/// nothing changes: the usual chains need two rounds.
pub(super) fn follow(
    sheets: &[&Formulas],
    places: &[Vec<Option<usize>>],
    start: impl Fn(usize, usize, &Formula) -> bool,
    max_checks: usize,
) -> (Vec<Vec<bool>>, bool) {
    let mut marked: Vec<Vec<bool>> = sheets
        .iter()
        .enumerate()
        .map(|(s, f)| {
            let cells = f.cells.iter().enumerate();
            cells.map(|(i, c)| start(s, i, c)).collect()
        })
        .collect();
    // The marked rows by column.
    let mut rows: Vec<BTreeMap<u32, BTreeSet<u32>>> = vec![BTreeMap::new(); sheets.len()];
    // What the marked array formulas fill.
    let mut filled: Vec<Vec<Area>> = vec![Vec::new(); sheets.len()];
    for (s, f) in sheets.iter().enumerate() {
        for (i, c) in f.cells.iter().enumerate().filter(|(i, _)| marked[s][*i]) {
            rows[s].entry(c.col).or_default().insert(c.row);
            filled[s].extend(f.fills.get(&i));
        }
    }
    let mut checks = 0;
    let mut down = true;
    loop {
        let mut changed = false;
        for at in 0..sheets.len() {
            let s = if down { at } else { sheets.len() - 1 - at };
            let f = sheets[s];
            for at in 0..f.cells.len() {
                let i = if down { at } else { f.cells.len() - 1 - at };
                let c = &f.cells[i];
                if marked[s][i] || c.areas.0 == c.areas.1 {
                    continue;
                }
                checks += 1 + filled[s].len();
                if checks > max_checks {
                    return (marked, false);
                }
                let reads = f.areas[c.areas.0 as usize..c.areas.1 as usize]
                    .iter()
                    .any(|a| {
                        let on = if a.sheet == OWN {
                            Some(s)
                        } else {
                            places[s][a.sheet as usize]
                        };
                        on.is_some_and(|on| {
                            let mut columns = rows[on].range(a.cols.0..=a.cols.1);
                            columns.any(|(_, r)| r.range(a.rows.0..=a.rows.1).next().is_some())
                                || filled[on].iter().any(|b| overlap(a, b))
                        })
                    });
                if reads {
                    marked[s][i] = true;
                    rows[s].entry(c.col).or_default().insert(c.row);
                    filled[s].extend(f.fills.get(&i));
                    changed = true;
                }
            }
        }
        if !changed {
            return (marked, true);
        }
        down = !down;
    }
}

/// Two areas of one sheet have a cell in common.
fn overlap(a: &Area, b: &Area) -> bool {
    a.rows.0 <= b.rows.1 && b.rows.0 <= a.rows.1 && a.cols.0 <= b.cols.1 && b.cols.0 <= a.cols.1
}

/// Which functions the evaluator has, each asked once.
#[derive(Default)]
pub(super) struct Functions(HashMap<String, bool>, Option<LocalTime>);

impl Functions {
    /// Of an evaluator that is told the time `clock`.
    pub(super) fn of(clock: Option<LocalTime>) -> Self {
        Self(HashMap::new(), clock)
    }

    fn known(&mut self, name: &str) -> bool {
        if let Some(known) = self.0.get(name) {
            return *known;
        }
        let plain = name.to_uppercase();
        let plain = plain
            .trim_start_matches("_XLFN.")
            .trim_start_matches("_XLWS.");
        let mut grid = SheetGrid::default();
        grid.set_clock(self.1);
        evaluate_formula_value(&format!("={plain}()"), &mut grid);
        let known = !grid.unsupported.contains(plain);
        self.0.insert(name.to_string(), known);
        known
    }
}

/// A row or a column in a formula, 0-based; `fixed` with a `$`.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Line {
    at: u32,
    fixed: bool,
}

/// Cells named in a formula: two corners, without rows for whole columns and the other way round.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Found {
    sheet: u32,
    rows: Option<(Line, Line)>,
    cols: Option<(Line, Line)>,
}

impl Found {
    /// The cells it names in a cell this far below and to the right.
    fn moved(&self, down: i64, right: i64) -> Option<Area> {
        let span = |lines: Option<(Line, Line)>, by: i64, last: u32| {
            let Some((a, b)) = lines else {
                return Some((0, last));
            };
            let to = |l: Line| {
                let at = i64::from(l.at) + if l.fixed { 0 } else { by };
                u32::try_from(at).ok().filter(|at| *at <= last)
            };
            let (a, b) = (to(a)?, to(b)?);
            Some((a.min(b), a.max(b)))
        };
        Some(Area {
            sheet: self.sheet,
            rows: span(self.rows, down, LAST.0)?,
            cols: span(self.cols, right, LAST.1)?,
        })
    }
}

/// A corner of an area: `B7`, `$C`, `12`. `None` for any other word.
fn corner(word: &str) -> Option<(Option<Line>, Option<Line>)> {
    let line = |s: &str| match s.strip_prefix('$') {
        Some(rest) => (true, rest.len()),
        None => (false, s.len()),
    };
    let (fixed, left) = line(word);
    let rest = &word[word.len() - left..];
    let letters = rest.bytes().take_while(u8::is_ascii_alphabetic).count();
    let (name, rest) = rest.split_at(letters);
    if letters == 0 {
        return Some((Some(row_line(rest, fixed)?), None));
    }
    if letters > 3 {
        return None;
    }
    let number = name.bytes().fold(0, |n, b| {
        n * 26 + u32::from(b.to_ascii_uppercase() - b'A') + 1
    });
    let col = Line {
        at: number - 1,
        fixed,
    };
    if col.at > LAST.1 {
        return None;
    }
    if rest.is_empty() {
        return Some((None, Some(col)));
    }
    let (fixed, left) = line(rest);
    Some((
        Some(row_line(&rest[rest.len() - left..], fixed)?),
        Some(col),
    ))
}

fn row_line(digits: &str, fixed: bool) -> Option<Line> {
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let at = digits.parse::<u32>().ok()?.checked_sub(1)?;
    (at <= LAST.0).then_some(Line { at, fixed })
}

fn in_word(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'$' | b'\\') || b >= 0x80
}

/// Whether the engine can calculate the formula `text`. Adds the cells it names to `out` and
/// the sheets to `sheets`.
fn read_formula(
    text: &str,
    sheets: &mut Vec<String>,
    functions: &mut Functions,
    out: &mut Vec<Found>,
) -> bool {
    let mut number_of = |name: &str| {
        let at = sheets.iter().position(|s| s == name).unwrap_or_else(|| {
            sheets.push(name.to_string());
            sheets.len() - 1
        });
        at as u32
    };
    let b = text.as_bytes();
    let word_end = |from: usize| from + b[from..].iter().take_while(|c| in_word(**c)).count();
    let mut known = reads_signs(text);
    // The sheet named just before.
    let mut sheet = OWN;
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'"' => i = after_quotes(b, i),
            b'\'' => {
                let end = after_quotes(b, i);
                let name = text[i + 1..end].trim_end_matches('\'');
                i = end;
                if b.get(i) == Some(&b'!') {
                    i += 1;
                    if name.contains('[') {
                        // A sheet of another file.
                        known = false;
                        i = word_end(i);
                    } else {
                        sheet = number_of(&name.replace("''", "'"));
                        continue;
                    }
                }
            }
            b'[' => {
                let end = after_brackets(b, i);
                // `[1]Sheet1!A1`: another file. Else a table, a column or a row that is not there: the
                // others are cells by now.
                known = false;
                i = word_end(end);
                if b.get(i) == Some(&b'!') {
                    i = word_end(i + 1);
                }
            }
            // An error (`#N/A`), or the sign after the first cell of a spill.
            b'#' => {
                i += 1;
                i += b[i..]
                    .iter()
                    .take_while(|c| c.is_ascii_alphanumeric() || b"/!?_".contains(c))
                    .count();
            }
            c if in_word(c) => {
                let end = word_end(i);
                let word = &text[i..end];
                let next = b.get(end).copied();
                let first = corner(word);
                let second = || {
                    let to = word_end(end + 1);
                    Some((corner(&text[end + 1..to])?, to))
                };
                match (next, first) {
                    (Some(b'('), _) => {
                        known &= functions.known(word);
                        i = end;
                    }
                    (Some(b'!'), _) => {
                        sheet = number_of(word);
                        i = end + 1;
                        continue;
                    }
                    // A table.
                    (Some(b'['), _) => i = end,
                    (Some(b':'), Some(a)) if second().is_some_and(|(z, _)| same_kind(a, z)) => {
                        let (z, to) = second().unwrap_or((a, end));
                        out.push(Found {
                            sheet,
                            rows: a.0.zip(z.0),
                            cols: a.1.zip(z.1),
                        });
                        i = to;
                    }
                    (_, Some((Some(row), Some(col)))) => {
                        out.push(Found {
                            sheet,
                            rows: Some((row, row)),
                            cols: Some((col, col)),
                        });
                        i = end;
                    }
                    _ if c.is_ascii_digit() || c == b'.' => {
                        // The sign of an exponent: `1.5E-3`.
                        let exponent =
                            matches!(b[end - 1], b'e' | b'E') && matches!(next, Some(b'+' | b'-'));
                        i = if exponent { word_end(end + 1) } else { end };
                    }
                    _ => {
                        // A defined name that is not resolved.
                        known &= ["TRUE", "FALSE"]
                            .iter()
                            .any(|w| w.eq_ignore_ascii_case(word));
                        i = end;
                    }
                }
            }
            _ => i += 1,
        }
        sheet = OWN;
    }
    known
}

/// Both corners are cells, both columns or both rows.
fn same_kind(a: (Option<Line>, Option<Line>), b: (Option<Line>, Option<Line>)) -> bool {
    a.0.is_some() == b.0.is_some() && a.1.is_some() == b.1.is_some()
}

#[cfg(test)]
#[path = "tests_outdated.rs"]
mod tests;
