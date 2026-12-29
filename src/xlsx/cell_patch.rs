//! The fast path of a few typed cells (`set_cells`), like [`super::size_patch`] for sizes.
//!
//! The engine's edit parses the whole worksheet into a tree, recalculates every formula of
//! it and serialises it again. Here only the rows that matter are parsed: those of the
//! written cells and of the formulas to recalculate. They go to the engine as a stand-in of
//! the sheet, so the ops run with the engine's own rules (shared strings, formats, `_xlfn.`
//! prefixes, the format of a new cell), and the formulas that depend on the written cells,
//! transitively, are evaluated on a grid holding only the cells they read. The changed `<c>`
//! elements are then spliced into the sheet's bytes; everything else is copied.
//!
//! The result equals the engine's edit for a workbook whose cached values are current, except that
//! only a formula that was evaluated is marked when it keeps its value (`recalc::mark_kept`).
//! `Ok(None)` hands the edit to the engine when:
//! - an op is not `set_cells`, takes a format from another cell (`style_from`) or keeps those
//!   inside a text (`runs`), the batch
//!   writes more than one sheet or more than [`MAX_CELLS`] cells, or a formula it writes has
//!   a structured reference (`[`, `@`);
//! - the sheet is not an unprefixed worksheet with `<sheetData>`, has rows without `r` or out
//!   of order, array or data-table formulas or dynamic arrays (`cm`), a written cell is the
//!   master of a shared formula, or a written cell's row is an empty `<row/>`;
//! - text is written and the workbook has no shared string table;
//! - a formula of the sheet has precedents its text does not show (defined names, `LET`,
//!   `INDIRECT`, `OFFSET`, spill references, a structured reference that is no range of cells) or a
//!   volatile function;
//! - a formula of another sheet reads a cell that may change, has no cached value or has unknown
//!   precedents;
//! - more than [`MAX_MARKED`] formulas wait for a calculation (`ca="1"`): the engine does it once;
//! - a formula to evaluate reads another sheet or uses `SUBTOTAL`/`AGGREGATE`, more than
//!   [`MAX_DEPENDENTS`] formulas depend on the written cells, the grid would pass
//!   [`MAX_GRID_CELLS`], or a result spills;
//! - the ops changed a part other than the sheet, the shared strings and the styles, or a
//!   cell outside the written and recalculated ones;
//! - the sheet part is over the per-part cap (the engine refuses it as well).
//!
//! [`crate::gate_cells::verify_cell_patch`] checks the result. The spliced sheet is
//! compressed at level 1 on several threads.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::time::Instant;

use serde_json::Value;

use super::cell_scan::{self, CellLoc, RowLoc};
use super::deps::{self, Area, DepIndex, FormulaInfo};
use super::ops::Op;
use super::recalc::{self, RecalcStats, REF_ERROR};
use super::scope::EditScope;
use super::size_patch::{find, find_tag, sheet_head, tag_end};
use super::structured_eval::{resolve, TableRefs};
use super::{apply::apply_ops, cell_name, resolve_sheet, EResult, Workbook};
use crate::clock::{is_asked, LocalTime};
use crate::evaluator::{evaluate_workbook, is_other_as_array, SheetGrid, Val};
use crate::numfmt::operation_formula;
use crate::verifier::refs::{self, RefEdit};
use crate::verifier::xml::{self, El};

/// Most cells one fast edit writes (the viewer's paste limit).
pub const MAX_CELLS: usize = 1_000;
/// Most formulas recalculated by one fast edit.
pub const MAX_DEPENDENTS: usize = 50_000;
/// Most cells the evaluation grid of one fast edit holds.
pub const MAX_GRID_CELLS: usize = 2_000_000;

/// Most formulas that wait for a calculation. The few that cannot be calculated keep the mark.
const MAX_MARKED: usize = 100;
#[cfg(test)]
thread_local! {
    static MAX_MARKED_HERE: std::cell::Cell<usize> = const { std::cell::Cell::new(MAX_MARKED) };
}
/// Most comparisons of a formula to evaluate with an area that another sheet reads.
const MAX_CHECKS: usize = 20_000_000;

const SST: &str = "xl/sharedStrings.xml";
const STYLES: &str = "xl/styles.xml";

/// One `<c>` element the patch wrote.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct PatchedCell {
    /// 0-based row.
    pub row: u32,
    /// 0-based column.
    pub col: u32,
    /// The element as written.
    pub xml: Vec<u8>,
    /// Written by the ops (else a recalculated formula).
    pub declared: bool,
}

/// What the cell splice changed in its worksheet.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct CellPatch {
    /// Sheet name.
    pub sheet: String,
    /// Index of the sheet in workbook order.
    pub index: usize,
    /// Worksheet part.
    pub part: String,
    /// The part before the patch.
    pub orig_xml: Vec<u8>,
    /// The part after the patch.
    pub xml: Vec<u8>,
    /// Every `<c>` written, by (row, column).
    pub cells: Vec<PatchedCell>,
    /// 0-based cells the ops wrote.
    pub declared: Vec<(u32, u32)>,
    /// Formula cells whose cached value, or the mark of one that is kept, the recalculation changed.
    pub recalculated: Vec<(u32, u32)>,
    /// The rows the patch inserted (none of their cells were in the sheet): 1-based number
    /// and the `<row>` element as written, its cells included.
    pub new_rows: Vec<(u32, Vec<u8>)>,
}

/// A cell edit done by the splice, ready for the scoped gate.
#[non_exhaustive]
pub struct FastEdited {
    /// The saved package.
    pub bytes: Vec<u8>,
    /// What the ops declared (as the engine's edit).
    pub scope: EditScope,
    /// One summary line per op.
    pub applied: Vec<String>,
    /// The scoped recalculation (`evaluated` counts only the formulas evaluated).
    pub recalc: RecalcStats,
    /// What changed in the worksheet.
    pub patch: CellPatch,
    /// Milliseconds per phase, in order.
    pub timings: Vec<(&'static str, f64)>,
}

pub(super) fn cell_pos(r: &str) -> Option<(u32, u32)> {
    let c = refs::parse_cell(&r.trim().replace('$', "").to_ascii_uppercase())?;
    Some((c.row, c.col))
}

/// What the ops write: the sheet, the cells, the final formula per cell, whether text is
/// written. `None`: not a batch the splice takes.
type Plan<'a> = (&'a str, Vec<(u32, u32)>, BTreeMap<(u32, u32), String>, bool);

fn plan(ops: &[Op]) -> Option<Plan<'_>> {
    let mut sheet: Option<&str> = None;
    let mut cells = Vec::new();
    let mut formulas: BTreeMap<(u32, u32), Option<String>> = BTreeMap::new();
    let mut text = false;
    for op in ops {
        let Op::SetCells {
            sheet: s,
            cells: specs,
            style_from: None,
            ..
        } = op
        else {
            return None;
        };
        match sheet {
            None => sheet = Some(s),
            Some(n) if n != s => return None,
            _ => {}
        }
        for c in specs {
            if c.style_from.is_some() || c.runs.is_some() {
                return None;
            }
            let p = cell_pos(&c.cell)?;
            match &c.formula {
                Some(f) => {
                    // One with `;` between its arguments is stored otherwise, or refused.
                    let as_given = matches!(operation_formula(f), Ok(Cow::Borrowed(_)));
                    if f.contains(['[', '@']) || !as_given {
                        return None;
                    }
                    formulas.insert(p, Some(f.trim().trim_start_matches('=').to_string()));
                }
                None => {
                    formulas.insert(p, None);
                    text |= c.date.is_none() && matches!(c.value, Some(Value::String(_)));
                }
            }
            cells.push(p);
        }
    }
    cells.sort_unstable();
    cells.dedup();
    if cells.is_empty() || cells.len() > MAX_CELLS {
        return None;
    }
    let formulas = formulas
        .into_iter()
        .filter_map(|(p, f)| f.map(|f| (p, f)))
        .collect();
    Some((sheet?, cells, formulas, text))
}

/// A formula cell of the sheet.
struct FRec {
    at: (u32, u32),
    info: FormulaInfo,
}

/// Formula text of a cell read from bytes: its own, or its shared master's translated.
fn formula_text(
    tag: &[u8],
    raw: &[u8],
    at: (u32, u32),
    masters: &HashMap<Vec<u8>, ((u32, u32), String)>,
) -> Option<String> {
    if !raw.is_empty() {
        return cell_scan::unescape(raw);
    }
    if cell_scan::attr(tag, b"t") != Some(b"shared") {
        return None;
    }
    let (m, text) = masters.get(cell_scan::attr(tag, b"si")?)?;
    Some(translate(text, *m, at))
}

fn translate(f: &str, from: (u32, u32), to: (u32, u32)) -> String {
    refs::edit_formula(
        f,
        &RefEdit::Translate {
            drow: to.0 as i64 - from.0 as i64,
            dcol: to.1 as i64 - from.1 as i64,
        },
        None,
    )
}

/// The formulas of a sheet.
struct Formulas {
    recs: Vec<FRec>,
    masters: HashMap<Vec<u8>, ((u32, u32), String)>,
    /// Cells that are masters of a shared group.
    master_cells: HashSet<(u32, u32)>,
    /// Formulas without a cached value (no `<v>` or an error), as the engine reads them.
    uncached: Vec<(u32, u32)>,
    /// How many wait for a calculation.
    marked: usize,
}

/// `None` when a formula has unknown precedents, a volatile function, or a shared member
/// has no master.
/// What one thread of [`read_formulas`] reads: the formulas, the uncached ones, the
/// shared-formula masters and how many wait for a calculation.
type FormulaRun = (Vec<FRec>, Vec<(u32, u32)>, Vec<(u32, u32)>, usize);

fn read_formulas(
    xml: &[u8],
    cells: &[CellLoc],
    own: &str,
    tables: &[TableRefs],
) -> Option<Formulas> {
    let mut masters = HashMap::new();
    let mut master_info: HashMap<Vec<u8>, FormulaInfo> = HashMap::new();
    for c in cells {
        let raw = cell_scan::read_cell(xml, c);
        let (tag, text) = raw.f?;
        if cell_scan::attr(tag, b"t") == Some(b"shared") && !text.is_empty() {
            let si = cell_scan::attr(tag, b"si")?.to_vec();
            let t = cell_scan::unescape(text)?;
            // Its members would read the row of the first one.
            if t.contains('[') {
                return None;
            }
            master_info.insert(si.clone(), deps::analyze(&t, own));
            masters.insert(si, ((c.row, c.col), t));
        }
    }
    // Each formula is read on its own: split the cells over a few threads.
    let one = |part: &[CellLoc]| -> Option<FormulaRun> {
        let mut recs = Vec::with_capacity(part.len());
        let mut uncached = Vec::new();
        let mut masters_here = Vec::new();
        let mut marked = 0;
        for c in part {
            let at = (c.row, c.col);
            let raw = cell_scan::read_cell(xml, c);
            let (tag, text) = raw.f?;
            // Array formulas, data tables and dynamic arrays (cell metadata) are the
            // engine's.
            if matches!(cell_scan::attr(tag, b"t"), Some(b"array" | b"dataTable"))
                || cell_scan::attr(&xml[c.start..c.open_end], b"cm").is_some()
            {
                return None;
            }
            let shared = cell_scan::attr(tag, b"t") == Some(b"shared");
            let info = if !text.is_empty() {
                if shared {
                    masters_here.push(at);
                }
                deps::analyze(&in_cells(cell_scan::unescape(text)?, own, at, tables), own)
            } else if shared {
                let si = cell_scan::attr(tag, b"si")?;
                let ((mr, mc), _) = masters.get(si)?;
                let (dr, dc) = (c.row as i64 - *mr as i64, c.col as i64 - *mc as i64);
                let mi = master_info.get(si)?;
                FormulaInfo {
                    areas: mi.areas.iter().filter_map(|a| a.shifted(dr, dc)).collect(),
                    ..mi.clone()
                }
            } else {
                continue;
            };
            if !info.known() || info.volatile {
                return None;
            }
            marked += usize::from(is_marked(tag));
            if raw.v.is_none() || matches!(raw.t, Some(b"e" | b"d")) {
                uncached.push(at);
            }
            recs.push(FRec { at, info });
        }
        Some((recs, uncached, masters_here, marked))
    };
    let threads = std::thread::available_parallelism()
        .map_or(4, |n| n.get())
        .clamp(1, 8);
    let size = cells.len().div_ceil(threads).max(4_096);
    let parts: Vec<_> = std::thread::scope(|s| {
        let hs: Vec<_> = cells
            .chunks(size)
            .map(|p| s.spawn(move || one(p)))
            .collect();
        hs.into_iter().map(|h| h.join().ok().flatten()).collect()
    });
    let mut recs = Vec::with_capacity(cells.len());
    let mut uncached = Vec::new();
    let mut master_cells = HashSet::new();
    let mut marked = 0;
    for p in parts {
        let (r, u, m, n) = p?;
        marked += n;
        recs.extend(r);
        uncached.extend(u);
        master_cells.extend(m);
    }
    Some(Formulas {
        recs,
        masters,
        master_cells,
        uncached,
        marked,
    })
}

/// Whether the formula waits for a calculation.
fn is_marked(tag: &[u8]) -> bool {
    matches!(cell_scan::attr(tag, b"ca"), Some(b"1" | b"true"))
}

/// The formula of the cell `at` with its structured references as cells, where they are some.
fn in_cells(text: String, sheet: &str, at: (u32, u32), tables: &[TableRefs]) -> String {
    match text.contains('[') {
        true => resolve(&text, sheet, at.0, at.1, tables),
        false => text,
    }
}

/// What the formulas of the other sheets read of sheet `own`, and how many of them wait for a
/// calculation. `None` when one has no cached value, or precedents that are not known, or with a
/// clock asks for the time.
fn read_by_others(
    wb: &mut Workbook,
    own: &str,
    own_part: &str,
    tables: &[TableRefs],
) -> EResult<Option<(HashSet<Area>, usize)>> {
    let own_key = super::sheet_key(own);
    let timed = wb.clock.is_some();
    let one = |x: &[u8], cells: &[CellLoc], sheet: &str| -> Option<(HashSet<Area>, usize)> {
        let (mut read, mut marked) = (HashSet::new(), 0);
        for c in cells {
            let raw = cell_scan::read_cell(x, c);
            let (tag, text) = raw.f?;
            raw.v?;
            marked += usize::from(is_marked(tag));
            if text.is_empty() {
                continue;
            }
            let shared = cell_scan::attr(tag, b"t") == Some(b"shared");
            let t = cell_scan::unescape(text)?;
            if shared && t.contains('[') {
                return None;
            }
            let info = deps::analyze(&in_cells(t, sheet, (c.row, c.col), tables), sheet);
            if !info.known() {
                return None;
            }
            if timed && info.volatile && is_asked(&cell_scan::unescape(text)?) {
                return None;
            }
            let Some(k) = info.other_sheets.iter().position(|s| *s == own_key) else {
                continue;
            };
            // The other formulas that share this one read other cells.
            if shared {
                return None;
            }
            read.extend(info.outside.iter().filter(|(s, _)| *s == k).map(|x| x.1));
        }
        Some((read, marked))
    };
    let threads = std::thread::available_parallelism()
        .map_or(4, |n| n.get())
        .clamp(1, 8);
    let (mut read, mut marked) = (HashSet::new(), 0);
    for s in wb.sheets()? {
        if s.part.is_empty() || s.part == own_part || !wb.has_part(&s.part) {
            continue;
        }
        if wb.over_part_cap(&s.part) {
            return Ok(None);
        }
        let x = wb.read_raw(&s.part)?;
        if find(&x, b"<f", 0).is_none() {
            continue;
        }
        let Some(rows) = cell_scan::scan_rows(&x) else {
            return Ok(None);
        };
        let Some(cells) = cell_scan::formula_cells_par(&x, rows.body) else {
            return Ok(None);
        };
        let size = cells.len().div_ceil(threads).max(4_096);
        let parts: Vec<_> = std::thread::scope(|scope| {
            let (x, name, one) = (&x, &s.name, &one);
            let hs: Vec<_> = cells
                .chunks(size)
                .map(|p| scope.spawn(move || one(x, p, name)))
                .collect();
            hs.into_iter().map(|h| h.join().ok().flatten()).collect()
        });
        for p in parts {
            let Some((r, n)) = p else {
                return Ok(None);
            };
            read.extend(r);
            marked += n;
        }
    }
    Ok(Some((read, marked)))
}

pub(super) fn serialize(e: &El) -> Vec<u8> {
    let mut s = String::new();
    xml::write_el(e, &mut s);
    s.into_bytes()
}

pub(super) fn row_num(e: &El) -> Option<u32> {
    e.get("r")?.trim().parse().ok()
}

/// The `<c>` elements of the stand-in sheet by cell, serialised.
pub(super) fn mini_cells(root: &El) -> BTreeMap<(u32, u32), Vec<u8>> {
    let mut out = BTreeMap::new();
    if let Some(sd) = root.child("sheetData") {
        for row in sd.els() {
            for c in row.els() {
                if let Some(p) = c.get("r").and_then(refs::parse_cell) {
                    out.insert((p.row, p.col), serialize(c));
                }
            }
        }
    }
    out
}

/// A serialised row with its location in its own buffer.
fn own_row(bytes: Vec<u8>, r: u32) -> Option<(Vec<u8>, RowLoc)> {
    let oe = tag_end(&bytes, 0)?;
    let loc = RowLoc {
        r,
        start: 0,
        open_end: oe,
        end: bytes.len(),
    };
    Some((bytes, loc))
}

/// Applies `ops` by the cell splice (see the module docs); `Ok(None)`: use the engine.
pub fn edit_cells_fast(input: &[u8], ops: &[Op]) -> EResult<Option<FastEdited>> {
    edit_cells_fast_at(input, ops, None)
}

/// [`edit_cells_fast`] at the moment `clock`: a typed formula that calls `TODAY` or `NOW` gets a
/// value, and a workbook that already has one is left to the engine, which calculates them all.
pub fn edit_cells_fast_at(
    input: &[u8],
    ops: &[Op],
    clock: Option<LocalTime>,
) -> EResult<Option<FastEdited>> {
    let t0 = Instant::now();
    let mut timings: Vec<(&'static str, f64)> = Vec::new();
    let mut last = 0.0;
    let mut lap = |name: &'static str, timings: &mut Vec<(&'static str, f64)>| {
        let now = t0.elapsed().as_secs_f64() * 1000.0;
        timings.push((name, now - last));
        last = now;
    };
    let Some((sheet_name, edits, new_formulas, text)) = plan(ops) else {
        return Ok(None);
    };
    let mut wb = Workbook::open(input.to_vec())?;
    wb.set_clock(clock);
    let sheets = wb.sheets()?;
    let Ok(info) = resolve_sheet(&sheets, sheet_name).cloned() else {
        return Ok(None);
    };
    let index = sheets.iter().position(|s| s.name == info.name).unwrap_or(0);
    let (name, part) = (info.name.clone(), info.part.clone());
    if part.is_empty() || !wb.has_part(&part) || wb.over_part_cap(&part) {
        return Ok(None);
    }
    if text && !wb.has_part(SST) {
        return Ok(None);
    }
    let xml = wb.read_raw(&part)?;
    lap("read", &mut timings);
    if sheet_head(&xml).is_none() {
        return Ok(None);
    }
    let Some(rows) = cell_scan::scan_rows(&xml) else {
        return Ok(None);
    };
    // `<sheetData/>`: nothing to splice into.
    if rows.body.is_empty() && xml[rows.body.start - 2] == b'/' {
        return Ok(None);
    }
    lap("scan", &mut timings);

    let Some(fcells) = cell_scan::formula_cells_par(&xml, rows.body.clone()) else {
        return Ok(None);
    };
    let tables = recalc::table_refs(&mut wb, &sheets)?;
    let Some(formulas) = read_formulas(&xml, &fcells, &name, &tables) else {
        return Ok(None);
    };
    drop(fcells);
    let written: HashSet<(u32, u32)> = edits.iter().copied().collect();
    if edits.iter().any(|p| formulas.master_cells.contains(p)) {
        return Ok(None);
    }
    let mut ix = DepIndex::default();
    for f in &formulas.recs {
        if !written.contains(&f.at) {
            ix.add(f.at, &f.info.areas);
        }
    }
    ix.finish();
    lap("index", &mut timings);
    let Some((read, marked)) = read_by_others(&mut wb, &name, &part, &tables)? else {
        return Ok(None);
    };
    #[cfg(not(test))]
    let most = MAX_MARKED;
    #[cfg(test)]
    let most = MAX_MARKED_HERE.get();
    if marked + formulas.marked > most {
        return Ok(None);
    }
    let elsewhere = |p: &(u32, u32)| read.iter().any(|a| a.contains(p.0, p.1));
    if edits.iter().any(elsewhere) {
        return Ok(None);
    }
    lap("other sheets", &mut timings);

    // The formulas to evaluate, with their precedents.
    let Some(dependents) = ix.dependents(&edits, MAX_DEPENDENTS) else {
        return Ok(None);
    };
    let dep_cells: Vec<(u32, u32)> = dependents.iter().map(|&i| ix.cells[i as usize]).collect();
    let by_cell: HashMap<(u32, u32), usize> = formulas
        .recs
        .iter()
        .enumerate()
        .map(|(i, f)| (f.at, i))
        .collect();
    let mut evals: BTreeMap<(u32, u32), Vec<Area>> = BTreeMap::new();
    for p in dep_cells
        .iter()
        .chain(formulas.uncached.iter().filter(|p| !written.contains(p)))
    {
        let Some(&i) = by_cell.get(p) else {
            return Ok(None);
        };
        let f = &formulas.recs[i];
        if !f.info.other_sheets.is_empty() || f.info.subtotal {
            return Ok(None);
        }
        evals.insert(*p, f.info.areas.clone());
    }
    for (p, f) in &new_formulas {
        let info = deps::analyze(f, &name);
        if !info.known() || !info.other_sheets.is_empty() || info.subtotal {
            return Ok(None);
        }
        // A new formula reading one of its own dependents makes a cycle.
        if dep_cells
            .iter()
            .any(|d| info.areas.iter().any(|a| a.contains(d.0, d.1)))
        {
            return Ok(None);
        }
        evals.insert(*p, info.areas);
    }

    // Another sheet reads one of these.
    if evals.len().saturating_mul(read.len()) > MAX_CHECKS || evals.keys().any(elsewhere) {
        return Ok(None);
    }

    // A formula outside the row it is written in is a damaged sheet: the engine's.
    for p in evals.keys() {
        let in_row = rows
            .row(p.0 + 1)
            .and_then(|loc| cell_scan::row_cells(&xml, loc))
            .is_some_and(|cells| cells.iter().any(|c| (c.row, c.col) == *p));
        if !in_row && !new_formulas.contains_key(p) {
            return Ok(None);
        }
    }

    // The stand-in sheet: the rows of the written and evaluated cells.
    let mini_rows: BTreeSet<u32> = edits.iter().chain(evals.keys()).map(|p| p.0 + 1).collect();
    let mut mini = Vec::with_capacity(rows.body.start + 4096);
    mini.extend_from_slice(&xml[..rows.body.start]);
    for &r in &mini_rows {
        if let Some(loc) = rows.row(r) {
            if loc.is_empty_tag() && edits.iter().any(|p| p.0 + 1 == r) {
                return Ok(None);
            }
            mini.extend_from_slice(&xml[loc.start..loc.end]);
        }
    }
    mini.extend_from_slice(&xml[rows.body.end..]);
    let Ok(doc) = xml::parse(&mini) else {
        return Ok(None);
    };
    let before = mini_cells(&doc.root);
    wb.put_parsed(&part, doc);
    let (scope, applied) = apply_ops(&mut wb, ops)?;
    // The other written formulas are copies of plain ones.
    let typed = wb.take_typed()?.remove(&part).unwrap_or_default();
    if !wb.spill_cleared.is_empty()
        || wb
            .dirty
            .iter()
            .any(|p| p != &part && p != SST && p != STYLES)
    {
        return Ok(None);
    }
    lap("apply", &mut timings);

    // Rows after the ops, for the grid.
    let mut overlay: HashMap<u32, (Vec<u8>, RowLoc)> = HashMap::new();
    if let Some(sd) = wb.doc(&part)?.root.child("sheetData") {
        for row in sd.els() {
            let Some(r) = row_num(row) else {
                return Ok(None);
            };
            let Some(o) = own_row(serialize(row), r) else {
                return Ok(None);
            };
            overlay.insert(r, o);
        }
    }
    let Some(mut grid) = build_grid(
        &mut wb, &name, &xml, &rows, &overlay, &evals, &formulas, &tables, &typed,
    )?
    else {
        return Ok(None);
    };
    evaluate_workbook(std::slice::from_mut(&mut grid));
    let written_here: HashSet<(u32, u32)> = wb
        .written
        .iter()
        .filter(|(p, _, _)| p == &part)
        .map(|(_, r, c)| (*r, *c))
        .collect();
    let Some(mut stats) = collect_results(&mut wb, &part, &name, &grid, &evals, &written_here)?
    else {
        return Ok(None);
    };
    stats.evaluated = evals.len();
    lap("recalc", &mut timings);

    // What changed in the stand-in, spliced into the sheet.
    let after_doc = wb.doc(&part)?;
    let after = mini_cells(&after_doc.root);
    let mut new_rows: Vec<(u32, Vec<u8>)> = Vec::new();
    if let Some(sd) = after_doc.root.child("sheetData") {
        for row in sd.els() {
            let r = row_num(row).unwrap_or(0);
            if rows.row(r).is_none() {
                new_rows.push((r, serialize(row)));
            }
        }
    }
    if before.keys().any(|p| !after.contains_key(p)) {
        return Ok(None);
    }
    let mut cells = Vec::new();
    for (p, x) in &after {
        if before.get(p) == Some(x) {
            continue;
        }
        let declared = written.contains(p);
        if !declared && !evals.contains_key(p) {
            return Ok(None);
        }
        cells.push(PatchedCell {
            row: p.0,
            col: p.1,
            xml: x.clone(),
            declared,
        });
    }
    let Some(out_xml) = splice(&xml, &rows, &cells, &new_rows, &edits)? else {
        return Ok(None);
    };
    lap("splice", &mut timings);
    let recalculated: Vec<(u32, u32)> = cells
        .iter()
        .filter(|c| !c.declared)
        .map(|c| (c.row, c.col))
        .collect();
    let bytes = wb.save_spliced(&part, out_xml.clone())?;
    lap("save", &mut timings);
    Ok(Some(FastEdited {
        bytes,
        scope,
        applied,
        recalc: stats,
        patch: CellPatch {
            sheet: name,
            index,
            part,
            orig_xml: xml,
            xml: out_xml,
            cells,
            declared: edits,
            recalculated,
            new_rows,
        },
        timings,
    }))
}

/// The cells of row `r` (from the stand-in when it was rewritten) and the bytes they are in.
fn cells_of<'a>(
    xml: &'a [u8],
    rows: &cell_scan::SheetRows,
    overlay: &'a HashMap<u32, (Vec<u8>, RowLoc)>,
    r: u32,
) -> Option<(&'a [u8], Vec<CellLoc>)> {
    if let Some((buf, loc)) = overlay.get(&r) {
        return Some((buf.as_slice(), cell_scan::row_cells(buf, loc)?));
    }
    match rows.row(r) {
        Some(loc) => Some((xml, cell_scan::row_cells(xml, loc)?)),
        None => Some((xml, Vec::new())),
    }
}

/// The evaluation grid: every cell of the rows the formulas to evaluate read, as the
/// engine's recalculation reads them, with those formulas uncached and the bounds of the
/// whole sheet. `Ok(None)` past [`MAX_GRID_CELLS`] or on an unreadable cell.
#[allow(clippy::too_many_arguments)]
fn build_grid(
    wb: &mut Workbook,
    name: &str,
    xml: &[u8],
    rows: &cell_scan::SheetRows,
    overlay: &HashMap<u32, (Vec<u8>, RowLoc)>,
    evals: &BTreeMap<(u32, u32), Vec<Area>>,
    formulas: &Formulas,
    tables: &[TableRefs],
    typed: &HashSet<(u32, u32)>,
) -> EResult<Option<SheetGrid>> {
    let last_row = rows
        .rows
        .last()
        .map_or(0, |r| r.r)
        .max(overlay.keys().copied().max().unwrap_or(0));
    let mut need: BTreeSet<u32> = evals.keys().map(|p| p.0 + 1).collect();
    for areas in evals.values() {
        for a in areas {
            let (lo, hi) = (a.r0 + 1, (a.r1 + 1).min(last_row));
            if lo > hi {
                continue;
            }
            let from = rows.first_at_or_after(lo);
            for loc in rows.rows[from..].iter().take_while(|l| l.r <= hi) {
                need.insert(loc.r);
            }
            need.extend(overlay.keys().filter(|r| (lo..=hi).contains(*r)));
        }
    }
    let mut sst: Option<Vec<String>> = None;
    let mut g = SheetGrid::named(name);
    g.date1904 = super::recalc::counts_from_1904(wb)?;
    g.set_clock(wb.clock);
    let mut count = 0usize;
    for r in need {
        let Some((buf, cells)) = cells_of(xml, rows, overlay, r) else {
            return Ok(None);
        };
        count += cells.len();
        if count > MAX_GRID_CELLS {
            return Ok(None);
        }
        for c in &cells {
            let at = (c.row, c.col);
            let (r1, c1) = (c.row as usize + 1, c.col as usize + 1);
            let raw = cell_scan::read_cell(buf, c);
            let v = raw.v.and_then(cell_scan::unescape);
            let number = match raw.t {
                None | Some(b"n") | Some(b"b") => v.as_deref().and_then(|v| v.parse::<f64>().ok()),
                _ => None,
            };
            if let Some((tag, ftext)) = raw.f {
                // An empty plain `<f/>` reads as no formula.
                if let Some(text) = formula_text(tag, ftext, at, &formulas.masters) {
                    let f = format!("={}", in_cells(text, name, at, tables));
                    // No sheet with an array formula comes here: all are plain but the typed ones.
                    if evals.contains_key(&at) && !typed.contains(&at) {
                        g.set_plain_formula(r1, c1, f);
                    } else if evals.contains_key(&at) {
                        // To be stored as an array: the engine's.
                        if is_other_as_array(&f) {
                            return Ok(None);
                        }
                        g.set_formula(r1, c1, f, None);
                    } else if raw.t == Some(b"str") {
                        g.set_formula_text(r1, c1, f, v.unwrap_or_default());
                    } else if let (Some(n), Some(b"b")) = (number, raw.t) {
                        g.set_formula_bool(r1, c1, f, n != 0.0);
                    } else {
                        g.set_formula(r1, c1, f, number);
                    }
                    continue;
                }
            }
            match raw.t {
                Some(b"s") => {
                    if sst.is_none() {
                        sst = Some(recalc::sst_texts(wb)?);
                    }
                    let texts = sst.as_deref().unwrap_or_default();
                    if let Some(t) = v
                        .and_then(|v| v.parse::<usize>().ok())
                        .and_then(|i| texts.get(i))
                    {
                        g.set_text(r1, c1, t.clone());
                    }
                }
                Some(b"str") => g.set_text(r1, c1, v.unwrap_or_default()),
                Some(b"inlineStr") => g.set_text(r1, c1, raw.inline.unwrap_or_default()),
                Some(b"e") if raw.rich => g.set_unsure_error(r1, c1, "#VALUE!"),
                Some(b"e") => g.set_error(r1, c1, &v.unwrap_or_default()),
                Some(b"d") => match recalc::date_value(wb, v.as_deref())? {
                    Some(n) => g.set_number(r1, c1, n),
                    None => g.set_unsure_error(r1, c1, "#VALUE!"),
                },
                Some(b"b") => {
                    if let Some(n) = number {
                        g.set_bool(r1, c1, n != 0.0);
                    }
                }
                _ => {
                    if let Some(n) = number {
                        g.set_number(r1, c1, n);
                    }
                }
            }
        }
    }
    // The bounds of the whole sheet, as a grid of every cell has them.
    let (mut max_row, mut max_col) = (0usize, 0usize);
    for loc in &rows.rows {
        let last = match overlay.get(&loc.r) {
            Some((buf, own)) => cell_scan::last_value_col(buf, own),
            None => cell_scan::last_value_col(xml, loc),
        };
        if let Some(c) = last {
            max_row = loc.r as usize;
            max_col = max_col.max(c as usize + 1);
        }
    }
    for (r, (buf, own)) in overlay {
        if rows.row(*r).is_none() {
            if let Some(c) = cell_scan::last_value_col(buf, own) {
                max_row = max_row.max(*r as usize);
                max_col = max_col.max(c as usize + 1);
            }
        }
    }
    g.max_row = max_row;
    g.max_col = max_col;
    Ok(Some(g))
}

/// Writes the evaluated values into the stand-in as the engine's recalculation does.
/// `Ok(None)` when a result spills or is blocked (the engine then moves other cells).
fn collect_results(
    wb: &mut Workbook,
    part: &str,
    name: &str,
    grid: &SheetGrid,
    evals: &BTreeMap<(u32, u32), Vec<Area>>,
    written: &HashSet<(u32, u32)>,
) -> EResult<Option<RecalcStats>> {
    let mut stats = RecalcStats::default();
    let mut results: HashMap<(u32, u32), Val> = HashMap::new();
    let mut errors: HashMap<(u32, u32), &'static str> = HashMap::new();
    let mut ref_errors: HashSet<(u32, u32)> = HashSet::new();
    let mut kept: HashSet<(u32, u32)> = HashSet::new();
    if let Some(sd) = wb.doc(part)?.root.child("sheetData") {
        for row in sd.els() {
            for c in row.els() {
                if let (Some(f), Some(p)) = (c.child("f"), c.get("r").and_then(refs::parse_cell)) {
                    if f.text().to_ascii_uppercase().contains(REF_ERROR) {
                        ref_errors.insert((p.row, p.col));
                    }
                }
            }
        }
    }
    for &(r, c) in evals.keys() {
        let (r1, c1) = (r as usize + 1, c as usize + 1);
        if grid.spills.contains_key(&(r1, c1)) || grid.formula_error(r1, c1) == Some("#SPILL!") {
            return Ok(None);
        }
        if let Some(v) = grid.formula_value(r1, c1) {
            results.insert((r, c), v);
            continue;
        }
        if ref_errors.contains(&(r, c)) && grid.formula_error(r1, c1) == Some(REF_ERROR) {
            errors.insert((r, c), REF_ERROR);
            continue;
        }
        if let Some(e) = grid.sure_error(r1, c1) {
            errors.insert((r, c), e);
        } else {
            kept.insert((r, c));
        }
        if written.contains(&(r, c)) {
            stats.unresolved_total += 1;
            let at = format!("{name}!{}", cell_name(r, c));
            if stats.unresolved.len() < 5 {
                stats.unresolved.push(match grid.issues.get(&(r1, c1)) {
                    Some(w) => format!("{at} ({w})"),
                    None => at,
                });
            }
        }
    }
    stats.updated =
        recalc::write_results(wb, part, &results)? + recalc::write_errors(wb, part, &errors)?;
    // None is volatile: such a sheet is the engine's.
    let done = |at: &(u32, u32)| results.contains_key(at) || errors.contains_key(at);
    recalc::mark_kept(wb, part, &kept, done)?;
    if stats.unresolved_total > 0 {
        let mut unsupported: BTreeSet<String> = grid.unsupported.iter().cloned().collect();
        for (r, c) in written {
            if let Some(f) = grid
                .issues
                .get(&(*r as usize + 1, *c as usize + 1))
                .and_then(|w| w.strip_prefix("unsupported function "))
            {
                unsupported.insert(f.to_string());
            }
        }
        stats.unsupported = unsupported.into_iter().collect();
    }
    Ok(Some(stats))
}

/// The `<dimension>` tag grown to cover `cells`: (range of the old tag, new tag); `None`
/// when it covers them already or is absent.
type Grown = Option<(std::ops::Range<usize>, Vec<u8>)>;

fn grown_dimension(xml: &[u8], sheet_data: usize, cells: &[(u32, u32)]) -> EResult<Grown> {
    let Some(s) = find_tag(&xml[..sheet_data], b"dimension", 0) else {
        return Ok(None);
    };
    let e = tag_end(xml, s).ok_or("unterminated <dimension>")?;
    let tag = &xml[s..e];
    let Some(old) = cell_scan::attr(tag, b"ref") else {
        return Ok(None);
    };
    let old_s = std::str::from_utf8(old).map_err(|e| e.to_string())?;
    let Ok((a, b)) = super::parse_range(old_s) else {
        return Ok(None);
    };
    let (mut r0, mut c0, mut r1, mut c1) = (a.row, a.col, b.row, b.col);
    for &(r, c) in cells {
        r0 = r0.min(r);
        c0 = c0.min(c);
        r1 = r1.max(r);
        c1 = c1.max(c);
    }
    if (r0, c0, r1, c1) == (a.row, a.col, b.row, b.col) {
        return Ok(None);
    }
    let v = if (r0, c0) == (r1, c1) {
        cell_name(r0, c0)
    } else {
        format!("{}:{}", cell_name(r0, c0), cell_name(r1, c1))
    };
    let at = old.as_ptr() as usize - tag.as_ptr() as usize;
    let mut new = tag[..at].to_vec();
    new.extend_from_slice(v.as_bytes());
    new.extend_from_slice(&tag[at + old.len()..]);
    Ok(Some((s..e, new)))
}

/// The sheet with `cells` replaced or inserted, `new_rows` inserted and the dimension
/// grown. `Ok(None)` when a written cell's row is not where the splice can put it.
fn splice(
    xml: &[u8],
    rows: &cell_scan::SheetRows,
    cells: &[PatchedCell],
    new_rows: &[(u32, Vec<u8>)],
    declared: &[(u32, u32)],
) -> EResult<Option<Vec<u8>>> {
    let mut edits: Vec<ByteEdit> = Vec::new();
    if let Some((range, tag)) = grown_dimension(xml, rows.sheet_data, declared)? {
        edits.push((range.start, range.end, 0, tag));
    }
    let new_row_set: HashSet<u32> = new_rows.iter().map(|r| r.0).collect();
    let mut by_row: BTreeMap<u32, Vec<&PatchedCell>> = BTreeMap::new();
    for c in cells {
        if !new_row_set.contains(&(c.row + 1)) {
            by_row.entry(c.row + 1).or_default().push(c);
        }
    }
    for (r, list) in by_row {
        let Some(loc) = rows.row(r) else {
            return Ok(None);
        };
        if loc.is_empty_tag() {
            return Ok(None);
        }
        let Some(have) = cell_scan::row_cells(xml, loc) else {
            return Ok(None);
        };
        for c in list {
            match have.iter().find(|h| h.col == c.col) {
                Some(h) => edits.push((h.start, h.end, c.col, c.xml.clone())),
                None => {
                    let at = have
                        .iter()
                        .find(|h| h.col > c.col)
                        .map_or(loc.body().end, |h| h.start);
                    edits.push((at, at, c.col, c.xml.clone()));
                }
            }
        }
    }
    for (r, bytes) in new_rows {
        let i = rows.first_at_or_after(*r);
        let at = rows.rows.get(i).map_or(rows.body.end, |l| l.start);
        edits.push((at, at, *r, bytes.clone()));
    }
    apply_edits(xml, edits).map(Some)
}

/// One change of a text: offset, end of the replaced bytes (the offset for an insertion),
/// order among changes at the same offset, new bytes.
pub(super) type ByteEdit = (usize, usize, u32, Vec<u8>);

/// `xml` with `edits` applied; an error when two of them overlap.
pub(super) fn apply_edits(xml: &[u8], mut edits: Vec<ByteEdit>) -> EResult<Vec<u8>> {
    // Insertions before a replacement at the same offset, then by column or row.
    edits.sort_by_key(|e| (e.0, e.1 > e.0, e.2));
    let extra: usize = edits.iter().map(|e| e.3.len()).sum();
    let mut out = Vec::with_capacity(xml.len() + extra);
    let mut copied = 0;
    for (at, end, _, bytes) in edits {
        if at < copied {
            return Err("cell splice: overlapping edits".into());
        }
        out.extend_from_slice(&xml[copied..at]);
        out.extend_from_slice(&bytes);
        copied = end;
    }
    out.extend_from_slice(&xml[copied..]);
    Ok(out)
}

#[cfg(test)]
#[path = "cell_patch_tests.rs"]
pub(crate) mod tests;
