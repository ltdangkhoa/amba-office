//! Cached formula values after an edit (ADR-054 evaluator). Viewers that do not calculate
//! (previews, graders, the app's own readers) show the cached `<v>`; Excel recalculates
//! anyway because the engine sets `fullCalcOnLoad`.
//!
//! Scope: the formulas of every sheet whose inputs may have changed are
//! re-evaluated in dependency order across the whole workbook: the sheets the batch
//! changed, and every sheet whose formulas reference one of them (transitively), so a
//! summary on an untouched sheet follows its detail sheet. Formulas without any cached
//! value are computed wherever they are. A value is written only when the evaluator
//! produces one (number or text), so unsupported functions keep their previous cache;
//! sheets without a changed value stay byte-identical.

use std::collections::{BTreeSet, HashMap, HashSet};

use crate::verifier::refs;
use crate::verifier::xml::{El, Node};

use super::spill::{self, Span};
use super::structured_eval;
use super::{fmt_num, shared, sheet_key, EResult, Workbook};
use crate::evaluator::{evaluate_workbook, SheetGrid, Val};

/// Beyond this many cells the evaluation is skipped (`fullCalcOnLoad` still applies).
const MAX_CELLS: usize = 2_000_000;
/// Cells named in [`RecalcStats::unresolved`].
const MAX_UNRESOLVED: usize = 5;
/// Cells listed in [`RecalcStats::unresolved_cells`] (whole-package recalc only).
pub const MAX_UNRESOLVED_CELLS: usize = 200;

/// What [`recalc`] did.
#[derive(Debug, Default, Clone, serde::Serialize)]
pub struct RecalcStats {
    /// Formula cells the evaluator was asked for.
    pub evaluated: usize,
    /// Formula cells whose cached `<v>` was rewritten with a new value.
    pub updated: usize,
    /// `true` when the workbook was too large (over 2,000,000 cells) and nothing was
    /// evaluated; Excel still recalculates on open.
    pub skipped: bool,
    /// Formulas the batch wrote that got no local value, with why (`Sheet!B5 (unsupported
    /// function LOOKUP)`, at most 5).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub unresolved: Vec<String>,
    /// How many formulas the batch wrote got no local value.
    #[serde(skip_serializing_if = "is_zero")]
    pub unresolved_total: usize,
    /// Functions the evaluator does not know, met in those formulas.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub unsupported: Vec<String>,
    /// [`recalc_package`] only: the formula cells left without a value, with why
    /// (`unsupported function LOOKUP`, `#N/A: MATCH: no match`, `circular reference`), at most
    /// [`MAX_UNRESOLVED_CELLS`]; `unresolved_total` counts them all.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub unresolved_cells: Vec<UnresolvedCell>,
    /// [`recalc_package`] only: the sheets whose part changed because a cached
    /// value was filled or changed; every other part keeps its bytes.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub changed_sheets: Vec<String>,
    /// Cells a dynamic-array spill filled or cleared (F-spill): sheet, 0-based row and
    /// column. They are results of a formula, so the edit's scope declares them.
    #[serde(skip)]
    pub spilled: Vec<(String, u32, u32)>,
}

/// A formula cell the recalculation left without a value.
#[derive(Debug, Default, Clone, PartialEq, serde::Serialize)]
pub struct UnresolvedCell {
    /// `Sheet!A1`.
    pub cell: String,
    /// Why it has no value.
    pub reason: String,
}

fn is_zero(n: &usize) -> bool {
    *n == 0
}

pub(super) fn sst_texts(wb: &mut Workbook) -> EResult<Vec<String>> {
    if !wb.has_part("xl/sharedStrings.xml") {
        return Ok(vec![]);
    }
    let d = wb.doc("xl/sharedStrings.xml")?;
    Ok(d.root
        .els()
        .map(|si| si.find_all("t").iter().map(|t| t.text()).collect())
        .collect())
}

/// A legacy (Ctrl+Shift+Enter) array or data table: the engine leaves its cache alone. A
/// dynamic-array anchor is not one; it is evaluated and spills (F-spill).
fn is_array(c: &El) -> bool {
    if spill::dynamic_range(c).is_some() {
        return false;
    }
    c.child("f")
        .is_some_and(|f| matches!(f.get("t"), Some("array") | Some("dataTable")))
        || c.get("cm").is_some()
}

/// A formula cell as read: (row, col) 0-based, formula text, cached number, cached text,
/// array formula, the spill range of a dynamic-array anchor.
type FormulaCell = (
    (u32, u32),
    String,
    Option<f64>,
    Option<String>,
    bool,
    Option<Span>,
);

/// What a sheet holds before evaluation.
struct SheetCells {
    formulas: Vec<FormulaCell>,
    numbers: Vec<((u32, u32), f64)>,
    texts: Vec<((u32, u32), String)>,
    /// `t="b"` constants.
    bools: Vec<((u32, u32), bool)>,
    /// Formulas whose cached value is a logical (`t="b"`).
    formula_bools: HashSet<(u32, u32)>,
    /// Hidden rows (0-based), for `SUBTOTAL(109,…)`.
    hidden: Vec<u32>,
    /// The data rows (0-based, inclusive) of each filter with a filtered column (the sheet's
    /// AutoFilter, a table's filter); read only when the sheet has hidden rows.
    filtered: Vec<(u32, u32)>,
}

/// The data rows (0-based, inclusive: the filter range without its header row) of the
/// AutoFilter of worksheet `part` and of its tables' filters, those with at least one
/// `<filterColumn>`.
fn filter_spans(wb: &mut Workbook, part: &str) -> EResult<Vec<(u32, u32)>> {
    let span = |af: &El| {
        let f = super::auto_filter::filter_of(af)?;
        let first = f.range.first_row + 1;
        (!f.columns.is_empty() && first <= f.range.last_row).then_some((first, f.range.last_row))
    };
    let mut out: Vec<(u32, u32)> = vec![];
    if let Some(s) = wb.doc(part)?.root.child("autoFilter").and_then(span) {
        out.push(s);
    }
    for rel in wb.rels_of(part)?.into_iter().filter(|r| r.kind == "table") {
        if !wb.has_part(&rel.target) {
            continue;
        }
        if let Some(s) = wb.doc(&rel.target)?.root.child("autoFilter").and_then(span) {
            out.push(s);
        }
    }
    Ok(out)
}

fn read_sheet(wb: &mut Workbook, part: &str, sst: &[String]) -> EResult<SheetCells> {
    let d = wb.doc(part)?;
    let expanded = shared::expanded_formulas(&d.root);
    let mut out = SheetCells {
        formulas: vec![],
        numbers: vec![],
        texts: vec![],
        bools: vec![],
        formula_bools: HashSet::new(),
        hidden: vec![],
        filtered: vec![],
    };
    let Some(sd) = d.root.child("sheetData") else {
        return Ok(out);
    };
    for row in sd.els() {
        if matches!(row.get("hidden"), Some("1" | "true")) {
            if let Some(r) = row.get("r").and_then(|r| r.parse::<u32>().ok()) {
                out.hidden.push(r.saturating_sub(1));
            }
        }
        for c in row.els() {
            let Some(p) = c.get("r").and_then(refs::parse_cell) else {
                continue;
            };
            let at = (p.row, p.col);
            let v = c.child("v").map(|v| v.text());
            let number = match c.get("t") {
                None | Some("n") | Some("b") => v.as_deref().and_then(|v| v.parse::<f64>().ok()),
                _ => None,
            };
            if let Some(f) = expanded.get(&at) {
                if c.get("t") == Some("b") && number.is_some() {
                    out.formula_bools.insert(at);
                }
                let text = match c.get("t") {
                    Some("str") => Some(v.unwrap_or_default()),
                    _ => None,
                };
                out.formulas.push((
                    at,
                    f.clone(),
                    number,
                    text,
                    is_array(c),
                    spill::dynamic_range(c),
                ));
                continue;
            }
            match c.get("t") {
                Some("s") => {
                    if let Some(text) = v
                        .and_then(|v| v.parse::<usize>().ok())
                        .and_then(|i| sst.get(i))
                    {
                        out.texts.push((at, text.clone()));
                    }
                }
                // A spilled text is `t="str"` with its text in `<v>` and no formula.
                Some("str") => out.texts.push((at, v.unwrap_or_default())),
                Some("inlineStr") => {
                    out.texts.push((
                        at,
                        c.find_all("t").iter().map(|x| x.text()).collect::<String>(),
                    ));
                }
                Some("e") => {}
                Some("b") => {
                    if let Some(n) = number {
                        out.bools.push((at, n != 0.0));
                    }
                }
                _ => {
                    if let Some(n) = number {
                        out.numbers.push((at, n));
                    }
                }
            }
        }
    }
    Ok(out)
}

/// Indices of the sheets to re-evaluate: the dirty ones and, transitively, every sheet
/// with a formula that references one of them.
fn affected(names: &[String], dirty: &[bool], cells: &[SheetCells]) -> Vec<bool> {
    let keys: Vec<String> = names.iter().map(|n| sheet_key(n)).collect();
    let refs_of: Vec<HashSet<usize>> = cells
        .iter()
        .map(|s| {
            s.formulas
                .iter()
                .flat_map(|(_, f, ..)| refs::referenced_sheets(f))
                .filter_map(|n| keys.iter().position(|k| *k == sheet_key(&n)))
                .collect()
        })
        .collect();
    let mut on = dirty.to_vec();
    loop {
        let mut grew = false;
        for i in 0..on.len() {
            if !on[i] && refs_of[i].iter().any(|j| on[*j]) {
                on[i] = true;
                grew = true;
            }
        }
        if !grew {
            return on;
        }
    }
}

/// Recomputes cached formula values of the sheets the edit changed and the sheets that
/// depend on them (see the module docs). Does nothing when no worksheet part is dirty.
pub fn recalc(wb: &mut Workbook) -> EResult<RecalcStats> {
    recalc_with(wb, false)
}

/// `whole`: every sheet counts as changed, and every formula left without a value is
/// reported (not only those the batch wrote).
fn recalc_with(wb: &mut Workbook, whole: bool) -> EResult<RecalcStats> {
    let sheets: Vec<_> = wb
        .sheets()?
        .into_iter()
        .filter(|s| !s.part.is_empty() && wb.has_part(&s.part))
        .collect();
    let dirty: Vec<bool> = sheets
        .iter()
        .map(|s| whole || wb.is_dirty(&s.part))
        .collect();
    let cleared: Vec<(String, u32, u32)> = std::mem::take(&mut wb.spill_cleared)
        .into_iter()
        .filter_map(|(p, r, c)| {
            let name = sheets.iter().find(|s| s.part == p)?.name.clone();
            Some((name, r, c))
        })
        .collect();
    if !dirty.iter().any(|d| *d) {
        return Ok(RecalcStats {
            spilled: cleared,
            ..Default::default()
        });
    }
    // A sheet part past the per-part cap cannot be read whole, and holds far more cells than
    // the evaluation takes (tens of bytes per cell): skipped as over `MAX_CELLS`, without
    // inflating it.
    if sheets.iter().any(|s| wb.over_part_cap(&s.part)) {
        return Ok(RecalcStats {
            skipped: true,
            spilled: cleared,
            ..Default::default()
        });
    }
    let sst = sst_texts(wb)?;
    let mut cells = Vec::with_capacity(sheets.len());
    for s in &sheets {
        let mut c = read_sheet(wb, &s.part, &sst)?;
        if !c.hidden.is_empty() {
            c.filtered = filter_spans(wb, &s.part)?;
        }
        cells.push(c);
    }
    let total: usize = cells
        .iter()
        .map(|c| c.formulas.len() + c.numbers.len() + c.texts.len() + c.bools.len())
        .sum();
    if total > MAX_CELLS {
        return Ok(RecalcStats {
            skipped: true,
            spilled: cleared,
            ..Default::default()
        });
    }
    let names: Vec<String> = sheets.iter().map(|s| s.name.clone()).collect();
    // Structured references the evaluator does not read become cell references (calculated
    // columns, sums of a table column); only when a formula has a bracket.
    if cells
        .iter()
        .any(|c| c.formulas.iter().any(|(_, f, ..)| f.contains('[')))
    {
        let tables = table_refs(wb, &sheets)?;
        for (i, c) in cells.iter_mut().enumerate() {
            for ((r, col), f, ..) in c.formulas.iter_mut() {
                if f.contains('[') {
                    *f = structured_eval::resolve(f, &names[i], *r, *col, &tables);
                }
            }
        }
    }
    let recompute = affected(&names, &dirty, &cells);

    let mut grids = Vec::with_capacity(sheets.len());
    let mut targets: Vec<Vec<(u32, u32)>> = Vec::with_capacity(sheets.len());
    // Per sheet: the cells the owner wrote in this batch, and the dynamic-array anchors
    // evaluated again with the range they filled before.
    let mut written_of: Vec<HashSet<(u32, u32)>> = Vec::with_capacity(sheets.len());
    let mut old_spills: Vec<Vec<((u32, u32), Span)>> = Vec::with_capacity(sheets.len());
    let mut ghosts: Vec<HashSet<(u32, u32)>> = Vec::with_capacity(sheets.len());
    for (i, s) in cells.iter().enumerate() {
        let written: HashSet<(u32, u32)> = wb
            .written
            .iter()
            .filter(|(p, _, _)| p == &sheets[i].part)
            .map(|(_, r, c)| (*r, *c))
            .collect();
        let anchors: Vec<((u32, u32), Span)> = s
            .formulas
            .iter()
            .filter(|(_, _, n, t, _, range)| {
                range.is_some() && (recompute[i] || (n.is_none() && t.is_none()))
            })
            .filter_map(|(at, .., range)| range.map(|r| (*at, r)))
            .collect();
        // What an anchor spilled before is its result, not an input that could block it.
        ghosts.push(spill::ghosts(&anchors, &written));
        old_spills.push(anchors);
        written_of.push(written);
    }
    for (i, s) in cells.iter().enumerate() {
        let mut g = SheetGrid::named(&names[i]);
        g.hidden_rows
            .extend(s.hidden.iter().map(|r| *r as usize + 1));
        for &(first, last) in &s.filtered {
            g.filter_rows(first as usize + 1, last as usize + 1);
        }
        let mut t = vec![];
        for &((r, c), n) in &s.numbers {
            if !ghosts[i].contains(&(r, c)) {
                g.set_number(r as usize + 1, c as usize + 1, n);
            }
        }
        for ((r, c), text) in &s.texts {
            if !ghosts[i].contains(&(*r, *c)) {
                g.set_text(*r as usize + 1, *c as usize + 1, text.clone());
            }
        }
        for &((r, c), b) in &s.bools {
            if !ghosts[i].contains(&(r, c)) {
                g.set_bool(r as usize + 1, c as usize + 1, b);
            }
        }
        for ((r, c), f, number, text, array, range) in &s.formulas {
            let (r1, c1) = (*r as usize + 1, *c as usize + 1);
            let uncached = number.is_none() && text.is_none();
            // An anchor kept as the file has it still spills over its range: `A1#` reads it.
            if let (Some((r0, c0, r2, c2)), false) = (range, recompute[i] || uncached) {
                g.spills
                    .insert((r1, c1), ((r2 - r0 + 1) as usize, (c2 - c0 + 1) as usize));
            }
            if !array && (recompute[i] || uncached) {
                g.set_formula(r1, c1, format!("={f}"), None);
                t.push((*r, *c));
            } else if let Some(text) = text {
                g.set_formula_text(r1, c1, format!("={f}"), text.clone());
            } else if let (Some(n), true) = (number, s.formula_bools.contains(&(*r, *c))) {
                g.set_formula_bool(r1, c1, format!("={f}"), *n != 0.0);
            } else {
                g.set_formula(r1, c1, format!("={f}"), *number);
            }
        }
        grids.push(g);
        targets.push(t);
    }
    evaluate_workbook(&mut grids);

    let mut stats = RecalcStats::default();
    let mut unsupported = BTreeSet::new();
    for (i, s) in sheets.iter().enumerate() {
        if targets[i].is_empty() {
            continue;
        }
        let written = std::mem::take(&mut written_of[i]);
        let mut results: HashMap<(u32, u32), Val> = HashMap::new();
        // A formula holding `#REF!` (a deleted reference) that evaluates to it shows it.
        let ref_errors: HashSet<(u32, u32)> = cells[i]
            .formulas
            .iter()
            .filter(|(_, f, ..)| f.to_ascii_uppercase().contains(REF_ERROR))
            .map(|(at, ..)| *at)
            .collect();
        let mut errors: HashSet<(u32, u32)> = HashSet::new();
        let mut plans: Vec<spill::Plan> = vec![];
        for &(r, c) in &targets[i] {
            stats.evaluated += 1;
            let (r1, c1) = (r as usize + 1, c as usize + 1);
            let old = old_spills[i]
                .iter()
                .find(|(a, _)| *a == (r, c))
                .map(|x| x.1);
            // A dynamic formula with a one-cell result is marked as one (`<f t="array"
            // ref="A1">` + `cm`) when typed now or already an anchor, as Excel 365 stores
            // it; formulas of older files are left as they are.
            let spilled = grids[i]
                .spills
                .get(&(r1, c1))
                .copied()
                .filter(|d| *d != (1, 1) || old.is_some() || written.contains(&(r, c)));
            let blocked = grids[i].formula_error(r1, c1) == Some("#SPILL!");
            // An anchor the evaluator could not compute (an unsupported function such as
            // TAKE) keeps the spill and the values the file has: shrinking it to the anchor
            // would drop the spilled values on any edit of the workbook.
            let unknown = spilled.is_none()
                && grids[i].formula_value(r1, c1).is_none()
                && grids[i].formula_error(r1, c1).is_none();
            if (spilled.is_some() || blocked || old.is_some()) && !unknown {
                plans.push(spill::Plan {
                    anchor: (r, c),
                    range: spilled,
                    blocked,
                    old,
                });
            }
            if let Some(v) = grids[i].formula_value(r1, c1) {
                results.insert((r, c), v);
                continue;
            }
            if blocked {
                continue;
            }
            if ref_errors.contains(&(r, c)) && grids[i].formula_error(r1, c1) == Some(REF_ERROR) {
                errors.insert((r, c));
                continue;
            }
            if whole || written.contains(&(r, c)) {
                stats.unresolved_total += 1;
                let (r1, c1) = (r as usize + 1, c as usize + 1);
                let at = format!("{}!{}", s.name, super::cell_name(r, c));
                if stats.unresolved.len() < MAX_UNRESOLVED {
                    let why = grids[i].issues.get(&(r1, c1));
                    stats.unresolved.push(match why {
                        Some(w) => format!("{at} ({w})"),
                        None => at.clone(),
                    });
                }
                if whole && stats.unresolved_cells.len() < MAX_UNRESOLVED_CELLS {
                    let why = grids[i]
                        .issues
                        .get(&(r1, c1))
                        .cloned()
                        .unwrap_or_else(|| "not computable here".into());
                    let reason = match grids[i].formula_error(r1, c1) {
                        Some(e) => format!("{e}: {why}"),
                        None => why,
                    };
                    stats
                        .unresolved_cells
                        .push(UnresolvedCell { cell: at, reason });
                }
                if let Some(why) = grids[i].issues.get(&(r as usize + 1, c as usize + 1)) {
                    if let Some(f) = why.strip_prefix("unsupported function ") {
                        unsupported.insert(f.to_string());
                    }
                }
            }
        }
        unsupported.extend(grids[i].unsupported.iter().cloned());
        let mut updated = write_results(wb, &s.part, &results, &written)?;
        updated += write_ref_errors(wb, &s.part, &errors)?;
        let moved = spill::apply(wb, &s.part, &plans, &grids[i], &written)?;
        updated += moved.len();
        stats
            .spilled
            .extend(moved.into_iter().map(|(r, c)| (s.name.clone(), r, c)));
        stats.updated += updated;
        if whole && updated > 0 {
            stats.changed_sheets.push(s.name.clone());
        }
    }
    if stats.unresolved_total > 0 {
        stats.unsupported = unsupported.into_iter().collect();
    }
    stats.spilled.extend(cleared);
    Ok(stats)
}

pub(super) const REF_ERROR: &str = "#REF!";

/// The tables of every sheet, for [`structured_eval::resolve`].
fn table_refs(
    wb: &mut Workbook,
    sheets: &[super::SheetInfo],
) -> EResult<Vec<structured_eval::TableRefs>> {
    let mut out = vec![];
    for s in sheets {
        for rel in wb
            .rels_of(&s.part)?
            .into_iter()
            .filter(|r| r.kind == "table")
        {
            if !wb.has_part(&rel.target) {
                continue;
            }
            let d = wb.doc(&rel.target)?;
            out.extend(structured_eval::TableRefs::parse(&s.name, &d.root));
        }
    }
    Ok(out)
}

/// Writes `#REF!` (`t="e"`) into the cells of `errors`; marks the part changed when one
/// changed.
pub(super) fn write_ref_errors(
    wb: &mut Workbook,
    part: &str,
    errors: &HashSet<(u32, u32)>,
) -> EResult<usize> {
    if errors.is_empty() {
        return Ok(0);
    }
    let mut updated = 0;
    {
        let d = wb.doc(part)?;
        let Some(sd) = d.root.child_mut("sheetData") else {
            return Ok(0);
        };
        for row in sd.els_mut() {
            for c in row.els_mut() {
                let Some(p) = c.get("r").and_then(refs::parse_cell) else {
                    continue;
                };
                if !errors.contains(&(p.row, p.col)) {
                    continue;
                }
                if c.get("t") == Some("e")
                    && c.child("v").map(|x| x.text()).as_deref() == Some(REF_ERROR)
                {
                    continue;
                }
                c.set("t", "e");
                c.children
                    .retain(|n| !matches!(n, Node::El(e) if e.local() == "v"));
                c.children.push(Node::El(El::new("v").with_text(REF_ERROR)));
                updated += 1;
            }
        }
    }
    if updated > 0 {
        wb.touch(part);
    }
    Ok(updated)
}

/// Writes the computed values into the cells' `<v>`; marks the part changed only when a
/// value changed. A logical result is `t="b"`; a number computed for a cell the
/// file caches as a logical, outside the edit, is left alone (a function the evaluator may
/// not see as logical).
pub(super) fn write_results(
    wb: &mut Workbook,
    part: &str,
    results: &HashMap<(u32, u32), Val>,
    written: &HashSet<(u32, u32)>,
) -> EResult<usize> {
    let mut updated = 0;
    {
        let d = wb.doc(part)?;
        let Some(sd) = d.root.child_mut("sheetData") else {
            return Ok(0);
        };
        for row in sd.els_mut() {
            for c in row.els_mut() {
                let Some(p) = c.get("r").and_then(refs::parse_cell) else {
                    continue;
                };
                let Some(v) = results.get(&(p.row, p.col)) else {
                    continue;
                };
                if c.get("t") == Some("b")
                    && !written.contains(&(p.row, p.col))
                    && !matches!(v, Val::Bool(_))
                {
                    continue;
                }
                let (t, nv) = match v {
                    Val::Num(n) => (None, fmt_num(*n)),
                    Val::Bool(b) => (Some("b"), u8::from(*b).to_string()),
                    Val::Text(s) => (Some("str"), s.clone()),
                    Val::Empty => (None, "0".to_string()),
                };
                let same_type = match t {
                    None => matches!(c.get("t"), None | Some("n")),
                    Some(k) => c.get("t") == Some(k),
                };
                if same_type && c.child("v").map(|x| x.text()).as_deref() == Some(nv.as_str()) {
                    continue;
                }
                match t {
                    Some(k) => c.set("t", k),
                    None => c.remove("t"),
                }
                c.children
                    .retain(|n| !matches!(n, Node::El(e) if e.local() == "v"));
                c.children.push(Node::El(El::new("v").with_text(&nv)));
                updated += 1;
            }
        }
    }
    if updated > 0 {
        wb.touch(part);
    }
    Ok(updated)
}

/// Recompute cached values of every worksheet of a package (engine C outputs, ADR-067 §3).
/// Only the sheets where a value was filled or changed are rewritten (and get
/// `fullCalcOnLoad`); `stats.changed_sheets` names them, `stats.unresolved_total` and
/// `stats.unresolved_cells` report every formula left without a value.
pub fn recalc_package(bytes: Vec<u8>) -> EResult<(Vec<u8>, RecalcStats)> {
    let mut wb = Workbook::open(bytes)?;
    let stats = recalc_with(&mut wb, true)?;
    Ok((wb.save()?, stats))
}

#[cfg(test)]
#[path = "recalc_package_tests.rs"]
mod package_tests;

#[cfg(test)]
#[path = "recalc_xlookup_tests.rs"]
mod xlookup_tests;

#[cfg(test)]
mod tests {
    use super::recalc_package;
    use crate::xlsx::test_support::part_text;

    #[test]
    fn whole_package_recalc_fills_missing_cached_values() {
        let mut wb = rust_xlsxwriter::Workbook::new();
        let ws = wb.add_worksheet().set_name("Data").unwrap();
        ws.write_number(0, 0, 4.0).unwrap();
        ws.write_formula(0, 1, "=A1*2").unwrap();
        let s = wb.add_worksheet().set_name("Sum").unwrap();
        s.write_formula(0, 0, "=Data!B1+1").unwrap();
        let (out, stats) = recalc_package(wb.save_to_buffer().unwrap()).unwrap();
        assert_eq!(stats.updated, 2, "{stats:?}");
        assert!(part_text(&out, "xl/worksheets/sheet1.xml").contains("<f>A1*2</f><v>8</v>"));
        assert!(part_text(&out, "xl/worksheets/sheet2.xml").contains("<f>Data!B1+1</f><v>9</v>"));
    }

    /// A formula the engine writes but cannot compute gets no `<v>` at all (never an
    /// empty `<v/>`) and the workbook recalculates on open; the empty `<v/>` openpyxl leaves
    /// on a sheet the engine edits is filled where the evaluator can (SUMPRODUCT over MID per
    /// cell, INDEX/MATCH on another sheet).
    #[test]
    fn engine_writes_never_leave_an_empty_cached_value() {
        use crate::verifier::package::Package;
        use crate::xlsx::test_support::run;
        use serde_json::json;

        let mut wb = rust_xlsxwriter::Workbook::new();
        let d = wb.add_worksheet().set_name("Data").unwrap();
        d.write_string(0, 0, "HD-01/2023-01").unwrap();
        d.write_number(0, 1, 5.0).unwrap();
        d.write_string(1, 0, "01/2023").unwrap();
        let r = wb.add_worksheet().set_name("Rec").unwrap();
        r.write_string(0, 0, "01/2023").unwrap();
        r.write_formula(
            0,
            1,
            "=SUMPRODUCT((MID(Data!$A$1:$A$9,4,7)=$A1)*Data!$B$1:$B$9)",
        )
        .unwrap();
        r.write_formula(
            0,
            2,
            "=INDEX(Data!$B$1:$B$2,MATCH(\"HD-01*\",Data!$A$1:$A$2,0))",
        )
        .unwrap();
        let mut p = Package::open(wb.save_to_buffer().unwrap()).unwrap();
        let xml = String::from_utf8(p.read("xl/worksheets/sheet2.xml").unwrap()).unwrap();
        // As openpyxl writes them: `<v/>` after every formula.
        let openpyxl = xml.replace("<v>0</v>", "<v/>");
        assert!(openpyxl.contains("<v/>"), "{openpyxl}");
        p.write("xl/worksheets/sheet2.xml", openpyxl.into_bytes());
        let input = p.save().unwrap();

        let (out, _) = run(
            &input,
            json!([{ "op": "set_cells", "sheet": "Rec", "cells": [
                { "ref": "D1", "formula": "LOOKUP(A1,Data!A1:A2,Data!B1:B2)" },
                { "ref": "E1", "formula": "B1+C1" }
            ] }]),
        );
        let sheet = part_text(&out.bytes, "xl/worksheets/sheet2.xml");
        assert!(
            sheet.contains("MID(Data!$A$1:$A$9,4,7)=$A1)*Data!$B$1:$B$9)</f><v>5</v>"),
            "{sheet}"
        );
        assert!(sheet.contains("</f><v>5</v></c>"), "INDEX/MATCH: {sheet}");
        assert!(sheet.contains("<f>B1+C1</f><v>10</v>"), "{sheet}");
        assert!(
            sheet.contains("<f>LOOKUP(A1,Data!A1:A2,Data!B1:B2)</f></c>"),
            "no <v> at all: {sheet}"
        );
        assert!(
            !sheet.contains("<v/>") && !sheet.contains("<v></v>"),
            "{sheet}"
        );
        assert!(part_text(&out.bytes, "xl/workbook.xml").contains(r#"fullCalcOnLoad="1""#));
    }
}

#[cfg(test)]
#[path = "bool_tests.rs"]
mod bool_tests;
