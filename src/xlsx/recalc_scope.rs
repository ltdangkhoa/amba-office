//! Which formulas an edit calculates again: those that read a changed cell, directly or through other
//! formulas, on any sheet. The changed cells are found by comparing each changed sheet with the
//! file's, so no operation has to name them.
//!
//! What a formula reads is taken from its text ([`deps::analyze`]). One whose text does not say it
//! (`INDIRECT`, a structured reference that stayed one) is calculated whenever its sheet, or one it
//! names, may have changed. Where this cannot be followed at all, every formula of the sheets that
//! may have changed is calculated.

use std::collections::{BTreeSet, HashMap, HashSet};

use super::super::deps::{self, Area};
use super::super::names::uses_any;
use super::super::{sheet_key, EResult, SheetInfo, Workbook};
use super::{read_cells, read_dates, SheetCells, Span};
use crate::clock::is_asked;
use crate::evaluator::{stored_form, StoredForm};
use crate::verifier::xml;

type Cell = (u32, u32);

/// More changed cells than this are not followed one by one.
const MAX_CHANGED: usize = 20_000;
/// Cells of an array that are followed one by one.
const MAX_SPAN: u64 = 100_000;
/// Steps through the areas of a sheet after which the search costs more than it saves.
const MAX_STEPS: usize = 50_000_000;

/// The formulas to calculate again.
pub(super) struct Again {
    /// Per sheet: all of them.
    all: Vec<bool>,
    /// Per sheet: these, when not all.
    cells: Vec<HashSet<Cell>>,
}

impl Again {
    /// Every formula of the sheets marked in `all`.
    pub(super) fn sheets(all: Vec<bool>) -> Again {
        let cells = vec![HashSet::new(); all.len()];
        Again { all, cells }
    }

    pub(super) fn has(&self, sheet: usize, at: Cell) -> bool {
        self.all[sheet] || self.cells[sheet].contains(&at)
    }
}

/// The cells of each changed sheet that are others than in the file; `None` when that cannot be told
/// or is not worth following.
pub(super) fn changed(
    wb: &mut Workbook,
    sheets: &[SheetInfo],
    dirty: &[bool],
    now: &[SheetCells],
) -> EResult<Option<Vec<HashSet<Cell>>>> {
    let mut out = vec![HashSet::new(); sheets.len()];
    // A table that grew or was renamed is read by references that do not name its cells.
    if wb.dirty.iter().any(|p| p.starts_with("xl/tables/")) {
        return Ok(None);
    }
    let rewritten = wb.pkg.modified_parts();
    let texts = "xl/sharedStrings.xml";
    if rewritten.iter().any(|p| p == texts) {
        return Ok(None);
    }
    let sst: Vec<String> = match wb.pkg.has(texts) {
        true => super::texts_of(&original(wb, texts)?),
        false => vec![],
    };
    let mut total = 0;
    for (i, s) in sheets.iter().enumerate().filter(|(i, _)| dirty[*i]) {
        if !wb.pkg.has(&s.part) || rewritten.contains(&s.part) {
            return Ok(None);
        }
        let doc = original(wb, &s.part)?;
        let (mut before, dates) = read_cells(&doc.root, &sst);
        read_dates(wb, dates, &mut before)?;
        differing(&before, &now[i], &mut out[i]);
        total += out[i].len();
        if total > MAX_CHANGED || before.hidden != now[i].hidden {
            return Ok(None);
        }
    }
    Ok(Some(out))
}

/// The part as the file has it.
fn original(wb: &mut Workbook, part: &str) -> EResult<xml::Doc> {
    let raw = wb.pkg.read_uncached(part)?;
    xml::parse(&raw).map_err(|e| format!("{part}: {e}"))
}

/// The cells that hold something else in one of the two.
fn differing(a: &SheetCells, b: &SheetCells, out: &mut HashSet<Cell>) {
    fn of<T: PartialEq>(a: &[T], b: &[T], key: fn(&T) -> Cell, out: &mut HashSet<Cell>) {
        // Both are in the order of the sheet, unless the file is not.
        let sorted = |v: &[T]| v.windows(2).all(|w| key(&w[0]) < key(&w[1]));
        if !sorted(a) || !sorted(b) {
            out.extend(a.iter().chain(b).map(|t| key(t)));
            return;
        }
        let (mut i, mut j) = (0, 0);
        while i < a.len() || j < b.len() {
            let (x, y) = (a.get(i).map(key), b.get(j).map(key));
            match (x, y) {
                (Some(x), Some(y)) if x == y => {
                    if a[i] != b[j] {
                        out.insert(x);
                    }
                    (i, j) = (i + 1, j + 1);
                }
                (Some(x), y) if y.is_none_or(|y| x < y) => {
                    out.insert(x);
                    i += 1;
                }
                (_, Some(y)) => {
                    out.insert(y);
                    j += 1;
                }
                _ => return,
            }
        }
    }
    of(&a.formulas, &b.formulas, |c| c.0, out);
    of(&a.numbers, &b.numbers, |c| c.0, out);
    of(&a.texts, &b.texts, |c| c.0, out);
    of(&a.bools, &b.bools, |c| c.0, out);
    of(&a.errors, &b.errors, |c| c.0, out);
    of(&a.unread, &b.unread, |c| *c, out);
}

/// The formulas by the cells they read, on one sheet.
#[derive(Default)]
struct Readers {
    /// Formulas that read one cell.
    of_cell: HashMap<Cell, Vec<usize>>,
    /// The areas of several cells, each with the formulas that read it. Many formulas read the same.
    areas: Vec<(Area, Vec<usize>)>,
    at: HashMap<[u32; 4], usize>,
}

impl Readers {
    fn add(&mut self, a: &Area, formula: usize) {
        if (a.r0, a.c0) == (a.r1, a.c1) {
            self.of_cell.entry((a.r0, a.c0)).or_default().push(formula);
            return;
        }
        let areas = &mut self.areas;
        let i = *self.at.entry([a.r0, a.c0, a.r1, a.c1]).or_insert_with(|| {
            areas.push((*a, vec![]));
            areas.len() - 1
        });
        areas[i].1.push(formula);
    }
}

/// The areas of a sheet that no changed cell was found in yet, by column.
struct Open {
    /// Per column: (first row, last row, area), by first row, and the most rows of one.
    by_col: HashMap<u32, (Vec<(u32, u32, usize)>, u32)>,
    /// The tall and wide ones.
    big: Vec<usize>,
    found: Vec<bool>,
}

/// Rows and columns from which an area is a big one.
const TALL: u32 = 1_024;
const WIDE: u32 = 64;

impl Open {
    fn new(areas: &[(Area, Vec<usize>)]) -> Open {
        let mut by_col: HashMap<u32, (Vec<(u32, u32, usize)>, u32)> = HashMap::new();
        let mut big = vec![];
        for (i, (a, _)) in areas.iter().enumerate() {
            if a.r1 - a.r0 >= TALL || a.c1 - a.c0 >= WIDE {
                big.push(i);
                continue;
            }
            for col in a.c0..=a.c1 {
                let (list, tallest) = by_col.entry(col).or_default();
                list.push((a.r0, a.r1, i));
                *tallest = (*tallest).max(a.r1 - a.r0);
            }
        }
        for (list, _) in by_col.values_mut() {
            list.sort_unstable();
        }
        Open {
            by_col,
            big,
            found: vec![false; areas.len()],
        }
    }

    /// The areas with the cell `(row, col)` that were not found before. `steps` counts what is looked at.
    fn take(
        &mut self,
        (row, col): Cell,
        areas: &[(Area, Vec<usize>)],
        steps: &mut usize,
    ) -> Vec<usize> {
        let mut out = vec![];
        if let Some((list, tallest)) = self.by_col.get(&col) {
            let end = list.partition_point(|e| e.0 <= row);
            let floor = row.saturating_sub(*tallest);
            for &(_, last, i) in list[..end].iter().rev().take_while(|e| e.0 >= floor) {
                *steps += 1;
                if last >= row && !self.found[i] {
                    self.found[i] = true;
                    out.push(i);
                }
            }
        }
        *steps += self.big.len();
        self.big.retain(|&i| {
            let hit = areas[i].0.contains(row, col);
            if hit {
                out.push(i);
            }
            !hit
        });
        out
    }
}

/// What besides the changed cells decides which formulas are calculated.
pub(super) struct Edit<'a> {
    pub names: &'a [String],
    /// The sheets that may have changed, by [`super::affected`]. Nothing on another one is calculated.
    pub sheets: Vec<bool>,
    pub changed: Vec<HashSet<Cell>>,
    /// Formulas that read a changed defined name, per sheet.
    pub renamed: Vec<Vec<Cell>>,
    /// Whether the time is known, so that `TODAY` and `NOW` have another value.
    pub timed: bool,
}

/// The formulas on each sheet that read a changed name, before names are replaced in them.
pub(super) fn reading_names(cells: &[SheetCells], changed: &BTreeSet<String>) -> Vec<Vec<Cell>> {
    let of = |s: &SheetCells| {
        let read = s.formulas.iter().filter(|(_, f, ..)| uses_any(f, changed));
        read.map(|(at, ..)| *at).collect()
    };
    match changed.is_empty() {
        true => vec![vec![]; cells.len()],
        false => cells.iter().map(of).collect(),
    }
}

/// A formula: its sheet, its cell and the cells it fills.
struct Formula {
    sheet: usize,
    at: Cell,
    fills: Option<Span>,
    spills: bool,
}

/// The formulas to calculate again after `edit`.
pub(super) fn formulas(edit: Edit, cells: &[SheetCells]) -> Again {
    match follow(&edit, cells) {
        Some(found) => Again {
            all: vec![false; cells.len()],
            cells: found,
        },
        None => Again::sheets(edit.sheets),
    }
}

/// `None` when every formula of the sheets is to be calculated.
fn follow(edit: &Edit, cells: &[SheetCells]) -> Option<Vec<HashSet<Cell>>> {
    let keys: Vec<String> = edit.names.iter().map(|n| sheet_key(n)).collect();
    let mut all: Vec<Formula> = vec![];
    let mut readers: Vec<Readers> = cells.iter().map(|_| Readers::default()).collect();
    let mut first: Vec<usize> = vec![];
    for (i, s) in cells.iter().enumerate().filter(|(i, _)| edit.sheets[*i]) {
        let blocks: HashMap<Cell, Span> = s.blocks.iter().map(|b| (b.at, b.span)).collect();
        let renamed: HashSet<Cell> = edit.renamed[i].iter().copied().collect();
        // What is written into an array, or beside one, may keep it from filling its cells.
        let changed = &edit.changed[i];
        let inside = |s: &Span| {
            let within = |at: &Cell| (s.0..=s.2).contains(&at.0) && (s.1..=s.3).contains(&at.1);
            changed.iter().any(within)
        };
        let arrays = s.formulas.iter().any(|f| f.5.is_some());
        if !changed.is_empty() && (arrays || blocks.values().any(inside)) {
            return None;
        }
        for (at, f, number, text, _, range) in &s.formulas {
            let info = deps::analyze(f, &edit.names[i]);
            let id = all.len();
            for a in &info.areas {
                readers[i].add(a, id);
            }
            let places: Vec<Option<usize>> = info
                .other_sheets
                .iter()
                .map(|k| keys.iter().position(|own| own == k))
                .collect();
            for (sheet, a) in &info.outside {
                if let Some(sheet) = places[*sheet] {
                    readers[sheet].add(a, id);
                }
            }
            let changed = changed.contains(at);
            // One typed now may fill cells that nothing filled before.
            if changed && stored_form(f) != StoredForm::Plain {
                return None;
            }
            let none = number.is_none() && text.is_none() && !s.formula_errors.contains(at);
            if changed
                || none
                || !info.known()
                || info.subtotal
                || s.outdated.contains(at)
                || renamed.contains(at)
                || (edit.timed && is_asked(f))
            {
                first.push(id);
            }
            all.push(Formula {
                sheet: i,
                at: *at,
                fills: range.or_else(|| blocks.get(at).copied()),
                spills: range.is_some(),
            });
        }
    }

    let mut open: Vec<Open> = readers.iter().map(|r| Open::new(&r.areas)).collect();
    let mut out: Vec<HashSet<Cell>> = vec![HashSet::new(); cells.len()];
    let mut seen = vec![false; all.len()];
    let mut work: Vec<(usize, Cell)> = vec![];
    for (i, changed) in edit.changed.iter().enumerate() {
        work.extend(changed.iter().map(|at| (i, *at)));
    }
    let mut found = first;
    let mut steps = 0;
    loop {
        for id in found.drain(..) {
            if std::mem::replace(&mut seen[id], true) {
                continue;
            }
            let f = &all[id];
            // It may fill other cells than before, which only an evaluation tells.
            if f.spills {
                return None;
            }
            out[f.sheet].insert(f.at);
            match f.fills {
                None => work.push((f.sheet, f.at)),
                Some((r0, c0, r1, c1)) => {
                    if u64::from(r1 - r0 + 1) * u64::from(c1 - c0 + 1) > MAX_SPAN {
                        return None;
                    }
                    let cells = (r0..=r1).flat_map(|r| (c0..=c1).map(move |c| (r, c)));
                    work.extend(cells.map(|at| (f.sheet, at)));
                }
            }
        }
        let Some((sheet, at)) = work.pop() else {
            return Some(out);
        };
        let r = &readers[sheet];
        found.extend(r.of_cell.get(&at).into_iter().flatten());
        for area in open[sheet].take(at, &r.areas, &mut steps) {
            found.extend(&r.areas[area].1);
        }
        if steps > MAX_STEPS {
            return None;
        }
    }
}
