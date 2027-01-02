//! Which formulas an edit calculates again: those that read a changed cell, directly or through other
//! formulas, on any sheet. The changed cells are found by comparing each changed sheet with the
//! file's, so no operation has to name them.
//!
//! What a formula reads is taken from its text ([`deps::analyze`]). One whose text does not say it
//! (`INDIRECT`, a structured reference that stayed one) is calculated whenever its sheet, or one it
//! names, may have changed. Where this cannot be followed at all, every formula of the sheets that
//! may have changed is calculated.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::time::Instant;

use super::super::deps::{self, Area, FormulaInfo};
use super::super::names::uses_any;
use super::super::{sheet_key, EResult, SheetInfo, Workbook};
use super::{diff, read_cells, read_dates, SheetCells, Span};
use crate::clock::is_asked;
use crate::evaluator::rounds::{At, Rounds};
use crate::evaluator::{stored_form, SheetGrid, StoredForm, EVAL_TIME_BUDGET};
use crate::verifier::xml::{self, El, Node};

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
    /// Per sheet: these, when not all. They may have another value; most do not.
    cells: Vec<HashSet<Cell>>,
    /// How to find those that do.
    pub(super) rounds: Option<Plan>,
}

impl Again {
    /// Every formula of the sheets marked in `all`.
    pub(super) fn sheets(all: Vec<bool>) -> Again {
        let cells = vec![HashSet::new(); all.len()];
        Again {
            all,
            cells,
            rounds: None,
        }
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
    texts_now: &[String],
) -> EResult<Option<Vec<HashSet<Cell>>>> {
    let mut out = vec![HashSet::new(); sheets.len()];
    #[cfg(test)]
    if ALL_AT_ONCE.get() {
        return Ok(None);
    }
    if !saved_values_hold(wb)? {
        return Ok(None);
    }
    // A table that grew or was renamed is read by references that do not name its cells.
    let tables = wb.dirty.iter().filter(|p| p.starts_with("xl/tables/"));
    for table in tables.cloned().collect::<Vec<_>>() {
        if !only_filtered(wb, &table)? {
            return Ok(None);
        }
    }
    let rewritten = wb.pkg.modified_parts();
    let texts = "xl/sharedStrings.xml";
    if rewritten.iter().any(|p| p == texts) {
        return Ok(None);
    }
    // Texts are added behind the others. Were one changed, all cells with it would be.
    let mut added = vec![];
    let sst: &[String] = match (wb.pkg.has(texts), wb.is_dirty(texts)) {
        (true, false) => texts_now,
        (true, true) => {
            added = super::texts_of(&original(wb, texts)?);
            &added
        }
        _ => &added,
    };
    let same_texts = texts_now.starts_with(sst);
    let mut total = 0;
    for (i, s) in sheets.iter().enumerate().filter(|(i, _)| dirty[*i]) {
        if !wb.pkg.has(&s.part) || rewritten.contains(&s.part) {
            return Ok(None);
        }
        let found = match same_texts {
            true => {
                let file = wb.pkg.read_uncached(&s.part)?;
                diff::changed_cells(&file, &wb.doc(&s.part)?.root)
            }
            false => None,
        };
        match found {
            Some(cells) => out[i] = cells,
            // Both are read, which takes the memory of a second tree.
            None => {
                let doc = original(wb, &s.part)?;
                let (mut before, dates) = read_cells(&doc.root, sst);
                read_dates(wb, dates, &mut before)?;
                differing(&before, &now[i], &mut out[i]);
            }
        }
        total += out[i].len();
        if total > MAX_CHANGED {
            return Ok(None);
        }
    }
    Ok(Some(out))
}

#[cfg(test)]
thread_local! {
    /// Every formula of the sheets is calculated, as a comparison.
    pub(super) static ALL_AT_ONCE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// What the libraries that write 0 for every formula, and leave the calculation to whoever opens the
/// file, call the program that calculated it last.
const NOT_CALCULATED: &str = "124519";

/// Whether the values that the file has for its formulas are the ones of its cells. Not in a file that
/// was written without calculating it, or saved with a calculation outstanding.
pub(super) fn saved_values_hold(wb: &mut Workbook) -> EResult<bool> {
    let rewritten = wb.pkg.modified_parts();
    if rewritten.iter().any(|p| p == super::super::WORKBOOK) {
        return Ok(false);
    }
    let doc = original(wb, super::super::WORKBOOK)?;
    Ok(doc.root.child("calcPr").is_none_or(|calc| {
        // This engine asks for a calculation too, and leaves the number of the program.
        let asks = matches!(calc.get("fullCalcOnLoad"), Some("1" | "true"));
        !(is_open(calc)
            || (asks && matches!(calc.get("calcId"), None | Some("0")) && !is_done(calc)))
    }))
}

/// Whether the file says that its formulas were not calculated, all or some.
pub(in crate::xlsx) fn never_calculated(wb: &mut Workbook) -> EResult<bool> {
    let doc = original(wb, super::super::WORKBOOK)?;
    Ok(doc.root.child("calcPr").is_some_and(is_open))
}

/// Written by this engine once it had calculated everything ([`Workbook::say_calculated`]). It is the
/// default, which other programs leave out.
fn is_done(calc: &El) -> bool {
    matches!(calc.get("calcCompleted"), Some("1" | "true"))
}

fn is_open(calc: &El) -> bool {
    let off = |name: &str| matches!(calc.get(name), Some("0" | "false"));
    !is_done(calc)
        && (calc.get("calcId") == Some(NOT_CALCULATED) || off("calcOnSave") || off("calcCompleted"))
}

/// Whether nothing but its filter changed in the table: that hides rows, which only `SUBTOTAL` and
/// `AGGREGATE` read.
fn only_filtered(wb: &mut Workbook, table: &str) -> EResult<bool> {
    if !wb.pkg.has(table) || wb.pkg.modified_parts().iter().any(|p| p == table) {
        return Ok(false);
    }
    fn rest(mut root: El) -> String {
        let filter = |n: &Node| matches!(n, Node::El(e) if e.local() == "autoFilter");
        root.children.retain(|n| !filter(n));
        let mut out = String::new();
        xml::write_el(&root, &mut out);
        out
    }
    let before = rest(original(wb, table)?.root);
    Ok(before == rest(wb.doc(table)?.root.clone()))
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
            out.extend(a.iter().chain(b).map(key));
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

/// The areas of a sheet by column, to find those with a cell.
struct Open {
    by_col: HashMap<u32, Column>,
    /// The tall and wide ones.
    big: Vec<usize>,
    /// The areas that were found since [`Open::again`].
    found: Vec<bool>,
}

#[derive(Default)]
struct Column {
    /// First row, last row and area, by first row.
    areas: Vec<(u32, u32, usize)>,
    /// The most rows that one has below its first.
    tallest: u32,
}

/// Rows and columns from which an area is a big one.
const TALL: u32 = 1_024;
const WIDE: u32 = 64;

impl Open {
    fn new(areas: &[(Area, Vec<usize>)]) -> Open {
        let mut by_col: HashMap<u32, Column> = HashMap::new();
        let mut big = vec![];
        for (i, (a, _)) in areas.iter().enumerate() {
            if a.r1 - a.r0 >= TALL || a.c1 - a.c0 >= WIDE {
                big.push(i);
                continue;
            }
            for col in a.c0..=a.c1 {
                let column = by_col.entry(col).or_default();
                column.areas.push((a.r0, a.r1, i));
                column.tallest = column.tallest.max(a.r1 - a.r0);
            }
        }
        for column in by_col.values_mut() {
            column.areas.sort_unstable();
        }
        Open {
            by_col,
            big,
            found: vec![false; areas.len()],
        }
    }

    /// Every area can be found again.
    fn again(&mut self) {
        self.found.fill(false);
    }

    /// The areas with the cell `(row, col)` that were not found before. `steps` counts what is looked at.
    fn take(
        &mut self,
        (row, col): Cell,
        areas: &[(Area, Vec<usize>)],
        steps: &mut usize,
    ) -> Vec<usize> {
        let mut out = vec![];
        if let Some(column) = self.by_col.get(&col) {
            let end = column.areas.partition_point(|e| e.0 <= row);
            let floor = row.saturating_sub(column.tallest);
            let near = column.areas[..end].iter().rev();
            for &(_, last, i) in near.take_while(|e| e.0 >= floor) {
                *steps += 1;
                if last >= row && !self.found[i] {
                    self.found[i] = true;
                    out.push(i);
                }
            }
        }
        *steps += self.big.len();
        for &i in &self.big {
            if !self.found[i] && areas[i].0.contains(row, col) {
                self.found[i] = true;
                out.push(i);
            }
        }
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
        // `INDIRECT` finds a name in a text.
        let any = |f: &str| {
            uses_any(f, changed) || deps::calls(f, |name| name.eq_ignore_ascii_case("INDIRECT"))
        };
        let read = s.formulas.iter().filter(|(_, f, ..)| any(f));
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
    follow(&edit, cells).unwrap_or_else(|| Again::sheets(edit.sheets))
}

/// The formulas of a workbook with what they read, for a [`Graph`].
pub(in crate::xlsx) struct Links {
    all: Vec<Formula>,
    readers: Vec<Readers>,
}

impl Links {
    pub(in crate::xlsx) fn new(sheets: usize) -> Links {
        Links {
            all: vec![],
            readers: (0..sheets).map(|_| Readers::default()).collect(),
        }
    }

    /// Adds the formula in cell `at` of `sheet` and gives its number. `place` is where a sheet that it
    /// names is.
    pub(in crate::xlsx) fn add(
        &mut self,
        sheet: usize,
        at: Cell,
        info: &FormulaInfo,
        place: impl Fn(&String) -> Option<usize>,
    ) -> usize {
        let id = self.all.len();
        for a in &info.areas {
            self.readers[sheet].add(a, id);
        }
        let places: Vec<Option<usize>> = info.other_sheets.iter().map(place).collect();
        for (k, a) in &info.outside {
            if let Some(sheet) = places[*k] {
                self.readers[sheet].add(a, id);
            }
        }
        self.all.push(Formula {
            sheet,
            at,
            fills: None,
            spills: false,
        });
        id
    }

    pub(in crate::xlsx) fn graph(self) -> Graph {
        Graph {
            open: self.readers.iter().map(|r| Open::new(&r.areas)).collect(),
            all: self.all,
            readers: self.readers,
            steps: 0,
        }
    }
}

/// Which formula reads which cells, on the sheets that may have changed.
pub(in crate::xlsx) struct Graph {
    all: Vec<Formula>,
    readers: Vec<Readers>,
    open: Vec<Open>,
    /// How many areas were looked at.
    steps: usize,
}

impl Graph {
    /// Where the formulas are, for [`Rounds`].
    fn places(&self, formulas: &[usize]) -> Vec<At> {
        let place = |id: &usize| {
            let f = &self.all[*id];
            (f.sheet, (f.at.0 as usize + 1, f.at.1 as usize + 1))
        };
        formulas.iter().map(place).collect()
    }

    /// The formulas that read one of `cells`, each once.
    pub(in crate::xlsx) fn reading(
        &mut self,
        cells: impl Iterator<Item = (usize, Cell)>,
    ) -> Vec<usize> {
        self.open.iter_mut().for_each(Open::again);
        let mut out = vec![];
        for (sheet, at) in cells {
            self.read(sheet, at, &mut out);
        }
        out.sort_unstable();
        out.dedup();
        out
    }

    /// Adds the formulas that read the cell, without those of an area that was found before.
    fn read(&mut self, sheet: usize, at: Cell, out: &mut Vec<usize>) {
        let r = &self.readers[sheet];
        out.extend(r.of_cell.get(&at).into_iter().flatten());
        for area in self.open[sheet].take(at, &r.areas, &mut self.steps) {
            out.extend(&r.areas[area].1);
        }
    }

    /// The formulas `from` and all that read them, directly or through others. `None` when it takes too
    /// long, or when one of them may fill other cells than before, which only an evaluation tells.
    pub(in crate::xlsx) fn reach(&mut self, from: &[usize]) -> Option<Vec<bool>> {
        self.open.iter_mut().for_each(Open::again);
        let mut seen = vec![false; self.all.len()];
        let mut found = from.to_vec();
        while let Some(id) = found.pop() {
            if std::mem::replace(&mut seen[id], true) {
                continue;
            }
            let f = &self.all[id];
            if f.spills || self.steps > MAX_STEPS {
                return None;
            }
            let (sheet, at) = (f.sheet, f.at);
            let (r0, c0, r1, c1) = f.fills.unwrap_or((at.0, at.1, at.0, at.1));
            if u64::from(r1 - r0 + 1) * u64::from(c1 - c0 + 1) > MAX_SPAN {
                return None;
            }
            for at in (r0..=r1).flat_map(|r| (c0..=c1).map(move |c| (r, c))) {
                self.read(sheet, at, &mut found);
            }
        }
        Some(seen)
    }
}

/// The calculation of an edit in rounds: the formulas that read what changed, then those that read one
/// of these that came to another value, and so on. A lookup depends on two whole columns, and has
/// the same value as before for nearly every edit in them.
pub(in crate::xlsx) struct Plan {
    pub(in crate::xlsx) graph: Graph,
    /// The formulas of the first round.
    pub(in crate::xlsx) first: Vec<usize>,
    /// Those that may read other cells than they name (`OFFSET`): calculated again after every round that
    /// came to another value.
    pub(in crate::xlsx) moving: Vec<usize>,
}

/// After so many rounds all that is left is calculated at once.
const MAX_ROUNDS: usize = 40;
/// So often a formula is calculated because another of its inputs came to a new value. One that asks for
/// more may read itself.
const MAX_TIMES: u8 = 4;

impl Plan {
    /// The formulas that were calculated, per sheet. In `sheets` every formula has the value of the file.
    /// `None` when all are to be calculated at once.
    pub(in crate::xlsx) fn run(mut self, sheets: &mut [SheetGrid]) -> Option<Vec<HashSet<Cell>>> {
        let count = sheets.len();
        let mut rounds = Rounds::new(sheets, Instant::now() + EVAL_TIME_BUDGET);
        let graph = &mut self.graph;
        let mut times = vec![0u8; graph.all.len()];
        let mut next = self.first;
        for round in 0.. {
            if next.is_empty() {
                break;
            }
            // Calculated together, all that is left goes in its order, and a circle is seen.
            let last = round == MAX_ROUNDS || next.iter().any(|id| times[*id] == MAX_TIMES);
            if last {
                let reached = graph.reach(&next)?;
                next = (0..reached.len()).filter(|id| reached[*id]).collect();
            }
            next.iter().for_each(|id| times[*id] += 1);
            let other = rounds.calculate(&graph.places(&next));
            if last {
                break;
            }
            let changed = !other.is_empty();
            let other = other.into_iter();
            let other = other.map(|(sheet, (r, c))| (sheet, (r as u32 - 1, c as u32 - 1)));
            next = graph.reading(other);
            if changed {
                next.extend(&self.moving);
                next.sort_unstable();
                next.dedup();
            }
            if graph.steps > MAX_STEPS {
                return None;
            }
            if rounds.out_of_time() {
                // What was not reached keeps its value, with a mark.
                let left = graph.reach(&next)?;
                let left: Vec<usize> = (0..left.len()).filter(|id| left[*id]).collect();
                left.iter().for_each(|id| times[*id] += 1);
                rounds.give_up(&graph.places(&left));
                break;
            }
        }
        let mut out = vec![HashSet::new(); count];
        for (f, _) in graph.all.iter().zip(&times).filter(|(_, n)| **n > 0) {
            out[f.sheet].insert(f.at);
        }
        Some(out)
    }
}

/// `None` when every formula of the sheets is to be calculated.
fn follow(edit: &Edit, cells: &[SheetCells]) -> Option<Again> {
    let keys: Vec<String> = edit.names.iter().map(|n| sheet_key(n)).collect();
    let mut links = Links::new(cells.len());
    let mut first: Vec<usize> = vec![];
    // Those with an error or nothing for a value, which are calculated at every edit, and those of
    // this edit.
    let (mut unvalued, mut typed) = (vec![], vec![]);
    let mut moving = vec![];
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
        for (at, f, number, text, array, range) in &s.formulas {
            // A data table: it keeps the value it has.
            if *array && !blocks.contains_key(at) {
                continue;
            }
            let info = deps::analyze(f, &edit.names[i]);
            let place = |k: &String| keys.iter().position(|own| own == k);
            let id = links.add(i, *at, &info, place);
            links.all[id].fills = range.or_else(|| blocks.get(at).copied());
            links.all[id].spills = range.is_some();
            if info.dynamic_refs {
                moving.push(id);
            }
            if changed.contains(at) {
                // One typed now may fill cells that nothing filled before.
                if stored_form(f) != StoredForm::Plain {
                    return None;
                }
                typed.push(id);
            }
            let none = number.is_none() && text.is_none();
            if none {
                unvalued.push(id);
            }
            if changed.contains(at)
                || (none && !s.formula_errors.contains_key(at))
                || !info.known()
                || info.subtotal
                || s.outdated.contains(at)
                || renamed.contains(at)
                || (edit.timed && is_asked(f))
            {
                first.push(id);
            }
        }
    }

    let mut graph = links.graph();
    let sheets = edit.changed.iter().enumerate();
    let changed = sheets.flat_map(|(i, changed)| changed.iter().map(move |at| (i, *at)));
    first.extend(graph.reading(changed));
    let reached = graph.reach(&first)?;
    let mut out: Vec<HashSet<Cell>> = vec![HashSet::new(); cells.len()];
    for (f, _) in graph.all.iter().zip(&reached).filter(|(_, r)| **r) {
        out[f.sheet].insert(f.at);
    }
    // A formula of this edit that reads itself is found when all in the circle are calculated at once.
    let place = |id: &usize| (graph.all[*id].sheet, graph.all[*id].at);
    let cells_of_typed: Vec<_> = typed.iter().map(place).collect();
    let behind = graph.reading(cells_of_typed.into_iter());
    let behind = graph.reach(&behind)?;
    let circle = typed.iter().any(|id| behind[*id]);
    first.extend(unvalued);
    first.sort_unstable();
    first.dedup();
    Some(Again {
        all: vec![false; cells.len()],
        cells: out,
        rounds: (!circle).then_some(Plan {
            graph,
            first,
            moving,
        }),
    })
}
