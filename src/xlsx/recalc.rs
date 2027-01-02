//! Cached formula values after an edit (ADR-054 evaluator). Viewers that do not calculate
//! (previews, graders, the app's own readers) show the cached `<v>`; Excel recalculates
//! anyway because the engine sets `fullCalcOnLoad`.
//!
//! Scope: the formulas that read a cell the batch changed, directly or through other formulas and on
//! any sheet, are re-evaluated in dependency order, so a summary on an untouched sheet follows its
//! detail sheet. Where that cannot be followed (dynamic arrays, a changed table), it is
//! every formula of the changed sheets and of those that reference one of them. Formulas without any
//! cached value are computed wherever they are. A value is written only when the evaluator
//! produces one (number or text), so unsupported functions keep their previous cache;
//! sheets without a changed value stay byte-identical. A sheet whose formulas read a defined
//! name that was changed or deleted counts as changed ([`super::names`]). So does a sheet whose
//! formulas call `TODAY` or `NOW`, when the workbook was told what time it is
//! ([`Workbook::set_clock`]).

use std::borrow::Cow;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use crate::verifier::refs;
use crate::verifier::xml::{Doc, El, Node};

use super::deps::is_volatile;
use super::names::{in_table, Names};
use super::spill::{self, Span};
use super::structured_eval;
use super::{cell_name, fmt_num, parse_range, shared, sheet_key, EResult, Workbook};
use crate::clock::is_asked;
use crate::evaluator::{
    evaluate_workbook, is_other_as_array, stored_form, SheetGrid, StoredForm, Val, OUT_OF_TIME,
};

/// Beyond this many cells the evaluation is skipped (`fullCalcOnLoad` still applies).
pub(super) const MAX_CELLS: usize = 2_000_000;
/// Cells named in [`RecalcStats::unresolved`].
const MAX_UNRESOLVED: usize = 5;
/// Cells named when formulas are refused.
const MAX_REFUSED: usize = 20;
/// Cells listed in [`RecalcStats::unresolved_cells`] (whole-package recalc only).
pub const MAX_UNRESOLVED_CELLS: usize = 200;

/// What [`recalc`] did.
#[derive(Debug, Default, Clone, serde::Serialize)]
#[non_exhaustive]
pub struct RecalcStats {
    /// Formula cells the evaluator was asked for.
    pub evaluated: usize,
    /// Formula cells whose cached `<v>` was rewritten with a new value.
    pub updated: usize,
    /// `true` when the workbook was too large (over 2,000,000 cells), or its evaluation ran out of time
    /// over an array that has no value here, and nothing was written; Excel still recalculates on open.
    pub skipped: bool,
    /// The time was over before every formula had its turn: those without a new value are calculated when a
    /// spreadsheet opens the file.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub out_of_time: bool,
    /// The workbook is calculated by hand, and formulas keep a value that may not be the one of their
    /// cells now: [`Op::Calculate`](super::ops::Op::Calculate) calculates them.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub values_wait: bool,
    /// Formulas the batch wrote that got no local value, with why (`Sheet!B5 (unsupported
    /// function PROB)`, at most 5).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub unresolved: Vec<String>,
    /// How many formulas the batch wrote got no local value.
    #[serde(skip_serializing_if = "is_zero")]
    pub unresolved_total: usize,
    /// How many of them have their error as their value in the file (`#N/A` of a lookup that finds nothing):
    /// the others have none until a spreadsheet calculates them.
    #[serde(skip_serializing_if = "is_zero")]
    pub unresolved_errors: usize,
    /// Functions the evaluator does not know, met in those formulas.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub unsupported: Vec<String>,
    /// [`recalc_package`] only: the formula cells left without a value, with why
    /// (`unsupported function PROB`, `#N/A: MATCH: no match`, `circular reference`), at most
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
    Ok(texts_of(wb.doc("xl/sharedStrings.xml")?))
}

fn texts_of(d: &Doc) -> Vec<String> {
    let text = |si: &El| si.find_all("t").iter().map(|t| t.text()).collect();
    d.root.els().map(text).collect()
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
    /// `t="e"` constants.
    errors: Vec<((u32, u32), String)>,
    /// Cells with a value this crate does not read: a picture or a record, which is stored as an error
    /// with `vm`, or a date (`t="d"`) in another form.
    unread: Vec<(u32, u32)>,
    /// The array formulas of the older kind.
    blocks: Vec<Block>,
    /// Formulas whose cached value is a logical (`t="b"`).
    formula_bools: HashSet<(u32, u32)>,
    /// Formulas that are stored plain, with a value or without.
    plain: HashSet<(u32, u32)>,
    /// The errors that formulas have for a cached value.
    formula_errors: HashMap<(u32, u32), String>,
    /// Formulas whose cached value may be out of date (`ca="1"`).
    outdated: HashSet<(u32, u32)>,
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
    let (mut out, dates) = read_cells(&wb.doc(part)?.root, sst);
    read_dates(wb, dates, &mut out)?;
    Ok(out)
}

/// The cells of the sheets that are parsed, read at the same time.
fn read_parsed(wb: &Workbook, parts: &[&str], sst: &[String]) -> Vec<Option<(SheetCells, Dates)>> {
    const AT_ONCE: usize = 4;
    let mut out = Vec::with_capacity(parts.len());
    for some in parts.chunks(AT_ONCE) {
        std::thread::scope(|s| {
            let one = |part: &&str| {
                let doc = wb.parsed(part)?;
                Some(s.spawn(move || read_cells(&doc.root, sst)))
            };
            let hs: Vec<_> = some.iter().map(one).collect();
            let join = |h: std::thread::ScopedJoinHandle<_>| h.join().ok();
            out.extend(hs.into_iter().map(|h| h.and_then(join)));
        });
    }
    out
}

/// Cells stored as dates (`t="d"`), with their text.
type Dates = Vec<((u32, u32), Option<String>)>;

fn read_dates(wb: &mut Workbook, dates: Dates, out: &mut SheetCells) -> EResult<()> {
    for (at, v) in dates {
        match date_value(wb, v.as_deref())? {
            Some(n) => out.numbers.push((at, n)),
            None => out.unread.push(at),
        }
    }
    Ok(())
}

fn read_cells(root: &El, sst: &[String]) -> (SheetCells, Dates) {
    let expanded = shared::expanded_formulas(root);
    let mut out = SheetCells {
        formulas: vec![],
        numbers: vec![],
        texts: vec![],
        bools: vec![],
        errors: vec![],
        unread: vec![],
        blocks: vec![],
        formula_bools: HashSet::new(),
        plain: HashSet::new(),
        formula_errors: HashMap::new(),
        outdated: HashSet::new(),
        hidden: vec![],
        filtered: vec![],
    };
    let mut dates = vec![];
    let Some(sd) = root.child("sheetData") else {
        return (out, dates);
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
                let (array, range) = (is_array(c), spill::dynamic_range(c));
                if !array && range.is_none() {
                    out.plain.insert(at);
                }
                let error = (c.get("t") == Some("e")).then(|| v.clone()).flatten();
                if let Some(e) = &error {
                    out.formula_errors.insert(at, e.clone());
                }
                let mark = c.child("f").and_then(|f| f.get("ca"));
                if matches!(mark, Some("1" | "true")) {
                    out.outdated.insert(at);
                }
                let text = match c.get("t") {
                    Some("str") => Some(v.unwrap_or_default()),
                    _ => None,
                };
                if let Some(f) = c
                    .child("f")
                    .filter(|f| array && f.get("t") == Some("array"))
                {
                    let range = f.get("ref").and_then(|r| parse_range(r).ok());
                    let span = range.map(|(a, b)| (a.row, a.col, b.row, b.col));
                    let span = span.filter(|s| (s.0, s.1) == at);
                    let span = span.unwrap_or((at.0, at.1, at.0, at.1));
                    out.blocks.push(Block { at, span, error });
                }
                out.formulas
                    .push((at, f.clone(), number, text, array, range));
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
                Some("e") if c.get("vm").is_some() => out.unread.push(at),
                Some("d") => dates.push((at, v)),
                Some("e") => out.errors.push((at, v.unwrap_or_default())),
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
    (out, dates)
}

/// Whether the workbook counts its days from 1904.
pub(super) fn counts_from_1904(wb: &mut Workbook) -> EResult<bool> {
    let book = &wb.doc("xl/workbook.xml")?.root;
    let props = book.child("workbookPr");
    Ok(props.is_some_and(|p| matches!(p.get("date1904"), Some("1" | "true"))))
}

/// The number that stands for an ISO date in this workbook.
pub(super) fn date_number(wb: &mut Workbook, iso: &str) -> EResult<f64> {
    let n = super::cells::iso_date_serial(iso)?;
    if !counts_from_1904(wb)? {
        return Ok(n);
    }
    let n = n - crate::evaluator::DAYS_TO_1904 as f64;
    match n < 0.0 {
        true => Err(format!(
            "'{iso}' is before 1904, where this workbook begins"
        )),
        false => Ok(n),
    }
}

/// The number of a cell stored as an ISO date (`t="d"`); `None` when it is not read, and in a workbook
/// that counts its days from 1904.
pub(super) fn date_value(wb: &mut Workbook, v: Option<&str>) -> EResult<Option<f64>> {
    let Some(n) = v.and_then(|v| super::cells::iso_date_serial(v).ok()) else {
        return Ok(None);
    };
    let of_1904 = counts_from_1904(wb)?;
    // Days before March 1900 have other numbers in a spreadsheet.
    Ok(Some(n).filter(|n| !of_1904 && *n >= 61.0))
}

/// The sheets that a formula names. One that names several at once (`Jan:Mar!A1`) may read any, and so may
/// `INDIRECT`, which takes the name from a text.
/// `seen`: the names found before, with their place in `keys`.
fn read_sheets(f: &str, keys: &[String], seen: &mut HashMap<String, Option<usize>>) -> Vec<usize> {
    if super::deps::calls(f, |name| name.eq_ignore_ascii_case("INDIRECT")) {
        return (0..keys.len()).collect();
    }
    if !f.contains('!') {
        return vec![];
    }
    let named = refs::referenced_sheets(f);
    let several = |n: &String| n.contains(':') || f.contains(&format!(":{n}!"));
    if named.iter().any(several) {
        return (0..keys.len()).collect();
    }
    let place = |n: String| match seen.get(&n) {
        Some(at) => *at,
        None => {
            let key = sheet_key(&n);
            let at = keys.iter().position(|k| *k == key);
            seen.insert(n, at);
            at
        }
    };
    named.into_iter().filter_map(place).collect()
}

/// Indices of the sheets that may have to be calculated: the dirty ones and, transitively, every sheet
/// with a formula that references one of them.
fn affected(names: &[String], dirty: &[bool], cells: &[SheetCells]) -> Vec<bool> {
    let keys: Vec<String> = names.iter().map(|n| sheet_key(n)).collect();
    let refs_of: Vec<HashSet<usize>> = cells
        .iter()
        .map(|s| {
            let mut seen = HashMap::new();
            s.formulas
                .iter()
                .flat_map(|(_, f, ..)| read_sheets(f, &keys, &mut seen))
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
/// depend on them (see the module docs). Does nothing when no worksheet part is dirty, no
/// defined name was changed, and no formula calls `TODAY` or `NOW` or no clock was set.
///
/// In a workbook that is calculated by hand (`calcMode="manual"`) only formulas without a value are
/// calculated, those that the edit wrote among them, until [`Op::Calculate`](super::ops::Op::Calculate).
/// [`RecalcStats::values_wait`] says that others may have another value.
///
/// Every formula of the workbook is calculated when the file says that this was never done: a library
/// that writes workbooks stores 0 for each of them.
pub fn recalc(wb: &mut Workbook) -> EResult<RecalcStats> {
    let hand = wb.calculates_by_hand()?;
    let by_hand = !wb.calculate && hand;
    let all = wb.calculate;
    let edited = !hand && wb.dirty.iter().any(|p| p.starts_with("xl/worksheets/"));
    let first = edited && scope::never_calculated(wb)?;
    let stats = recalc_with(wb, false, first, by_hand)?;
    if by_hand || all {
        wb.set_values_wait(stats.values_wait)?;
    }
    if first && !stats.skipped && !stats.out_of_time {
        wb.say_calculated()?;
    }
    wb.calculate = false;
    Ok(stats)
}

/// `whole`: every sheet counts as changed, and every formula left without a value is
/// reported (not only those the batch wrote). `first`: every sheet counts as changed.
fn recalc_with(wb: &mut Workbook, whole: bool, first: bool, by_hand: bool) -> EResult<RecalcStats> {
    // Every formula, for one reason or the other.
    let all = whole || first || wb.calculate;
    let mut wait = by_hand && wb.values_wait()?;
    // Only these may become arrays. Any other formula is what the file says, moved or filled as well.
    let mut typed_of = wb.take_typed()?;
    let sheets: Vec<_> = wb
        .sheets()?
        .into_iter()
        .filter(|s| !s.part.is_empty() && wb.has_part(&s.part))
        .collect();
    let mut dirty: Vec<bool> = sheets.iter().map(|s| all || wb.is_dirty(&s.part)).collect();
    let cleared: Vec<(String, u32, u32)> = std::mem::take(&mut wb.spill_cleared)
        .into_iter()
        .filter_map(|(p, r, c)| {
            let name = sheets.iter().find(|s| s.part == p)?.name.clone();
            Some((name, r, c))
        })
        .collect();
    let changed_names = std::mem::take(&mut wb.names_changed);
    // A formula may reach a name where it is not seen here: through another name, `LET`, `INDIRECT`.
    if !changed_names.is_empty() {
        wb.set_full_calc_on_load()?;
    }
    let clock = wb.clock;
    let timed = !by_hand && clock.is_some() && wb.may_ask_for_time()?;
    if changed_names.is_empty() && !timed && !dirty.iter().any(|d| *d) {
        return Ok(RecalcStats {
            values_wait: wait,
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
            values_wait: by_hand || wb.calculate,
            spilled: cleared,
            ..Default::default()
        });
    }
    let sst = sst_texts(wb)?;
    let mut cells = Vec::with_capacity(sheets.len());
    let parts: Vec<&str> = sheets.iter().map(|s| s.part.as_str()).collect();
    wb.parse_all(&parts);
    let mut read = read_parsed(wb, &parts, &sst);
    for (i, s) in sheets.iter().enumerate() {
        let mut c = match read[i].take() {
            Some((mut c, dates)) => {
                read_dates(wb, dates, &mut c)?;
                c
            }
            None => read_sheet(wb, &s.part, &sst)?,
        };
        if !c.hidden.is_empty() {
            c.filtered = filter_spans(wb, &s.part)?;
        }
        cells.push(c);
    }
    // What the edit changed; `None`: every formula of the sheets it may reach is calculated.
    let changed = match all || wait {
        true => None,
        false => scope::changed(wb, &sheets, &dirty, &cells, &sst)?,
    };
    let renamed = scope::reading_names(&cells, &changed_names);
    let total: usize = cells
        .iter()
        .map(|c| c.formulas.len() + c.numbers.len() + c.texts.len() + c.bools.len())
        .sum();
    // A formula with a changed name may have another value now.
    for (renamed, dirty) in renamed.iter().zip(&mut dirty) {
        *dirty |= !renamed.is_empty();
    }
    if !timed && !dirty.iter().any(|d| *d) {
        return Ok(RecalcStats {
            values_wait: wait,
            spilled: cleared,
            ..Default::default()
        });
    }
    if total > MAX_CELLS {
        return Ok(RecalcStats {
            skipped: true,
            values_wait: by_hand || wb.calculate,
            spilled: cleared,
            ..Default::default()
        });
    }
    let names: Vec<String> = sheets.iter().map(|s| s.name.clone()).collect();
    // Structured references the evaluator does not read become cell references (calculated
    // columns, sums of a table column); only when a formula or a defined name has a bracket.
    let named_part = wb
        .doc(super::WORKBOOK)?
        .root
        .child("definedNames")
        .is_some_and(|d| d.els().any(|e| in_table(&e.text())));
    let tables = if named_part
        || cells
            .iter()
            .any(|c| c.formulas.iter().any(|(_, f, ..)| f.contains('[')))
    {
        table_refs(wb, &sheets)?
    } else {
        vec![]
    };
    if !tables.is_empty() {
        for (i, c) in cells.iter_mut().enumerate() {
            for ((r, col), f, ..) in c.formulas.iter_mut() {
                if f.contains('[') {
                    *f = structured_eval::resolve(f, &names[i], *r, *col, &tables);
                }
            }
        }
    }
    // Defined names become what they stand for, as they are after the edit.
    let defined = Names::of_workbook_with(&wb.doc(super::WORKBOOK)?.root, &tables, clock.is_some());
    let defined = Arc::new(defined);
    for (i, c) in cells.iter_mut().enumerate() {
        for (_, f, ..) in c.formulas.iter_mut() {
            let resolved = match defined.resolve(f, &names[i]) {
                Cow::Owned(text) => Some(text),
                Cow::Borrowed(_) => None,
            };
            if let Some(text) = resolved {
                *f = text;
            }
        }
    }
    // A value of another day or moment is as old as one with changed inputs.
    if timed {
        for (c, dirty) in cells.iter().zip(&mut dirty) {
            *dirty |= c.formulas.iter().any(|(_, f, ..)| is_asked(f));
        }
        if !dirty.iter().any(|d| *d) {
            return Ok(RecalcStats {
                values_wait: wait,
                spilled: cleared,
                ..Default::default()
            });
        }
    }
    let reached = affected(&names, &dirty, &cells);
    let of_changed = changed.is_some();
    let mut again = match changed {
        None => scope::Again::sheets(reached),
        Some(changed) => scope::formulas(
            scope::Edit {
                names: &names,
                sheets: reached,
                changed,
                renamed,
                timed,
            },
            &cells,
        ),
    };
    // The formulas without a value. One with an error has it as a value, but where a calculation
    // follows every edit: this engine may have more to say about it than the file has.
    let open = |s: &SheetCells, (at, _, n, t, ..): &FormulaCell| {
        n.is_none() && t.is_none() && !(by_hand && s.formula_errors.contains_key(at))
    };
    if by_hand {
        // Where it is not known what the edit reaches, any formula may be.
        wait |= cells.iter().enumerate().any(|(i, s)| {
            let mut kept = s.formulas.iter().filter(|f| !open(s, f));
            kept.any(|f| !of_changed || again.has(i, f.0))
        });
        again = scope::Again::sheets(vec![false; sheets.len()]);
    }

    // Per sheet: the cells the owner wrote in this batch, and the dynamic-array anchors
    // evaluated again with the range they filled before.
    let mut written_of: Vec<HashSet<(u32, u32)>> = Vec::with_capacity(sheets.len());
    let mut old_spills: Vec<Vec<((u32, u32), Span)>> = Vec::with_capacity(sheets.len());
    let mut ghosts: Vec<HashSet<(u32, u32)>> = Vec::with_capacity(sheets.len());
    // The anchors with a saved value, which only a value or a sure error replaces. One that holds
    // `#REF!` itself has that error.
    let mut valued: Vec<HashSet<(u32, u32)>> = Vec::with_capacity(sheets.len());
    let mut doubtful_of: Vec<Vec<&Block>> = Vec::with_capacity(sheets.len());
    let mut saved = Vec::with_capacity(sheets.len());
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
            .filter(|f| f.5.is_some() && (again.has(i, f.0) || open(s, f)))
            .filter_map(|(at, .., range)| range.map(|r| (*at, r)))
            .collect();
        let keeps = s.formulas.iter().filter(|(_, f, n, t, _, range)| {
            range.is_some()
                && (n.is_some() || t.is_some())
                && !f.to_ascii_uppercase().contains(REF_ERROR)
        });
        valued.push(keeps.map(|(at, ..)| *at).collect());
        // Arrays of the older kind whose inputs may be others now, or that have no value.
        let none = s.formulas.iter().filter(|f| open(s, f));
        let uncached: HashSet<(u32, u32)> = none.map(|f| f.0).collect();
        let doubtful: Vec<&Block> = s
            .blocks
            .iter()
            .filter(|b| again.has(i, b.at) || uncached.contains(&b.at))
            .collect();
        saved.push(blocks::saved_of(s, &doubtful));
        // What an anchor spilled before is its result, not an input that could block it.
        let spans = doubtful.iter().map(|b| (b.at, b.span));
        let ranges: Vec<_> = anchors.iter().copied().chain(spans).collect();
        ghosts.push(spill::ghosts(&ranges, &written));
        doubtful_of.push(doubtful);
        old_spills.push(anchors);
        written_of.push(written);
    }
    // Cells an anchor without a value here filled before, with that anchor: they have no value either,
    // and nor has a formula that reads them. Which anchors those are shows only after an evaluation.
    let mut unknown: Vec<HashMap<(u32, u32), (u32, u32)>> = vec![HashMap::new(); sheets.len()];
    // The cells of older arrays whose saved values do not hold, or may not.
    let mut stale: Vec<HashSet<(u32, u32)>> = vec![HashSet::new(); sheets.len()];
    let date1904 = counts_from_1904(wb)?;
    // No array is calculated: whether one still fills its cells would have to be looked at as below.
    let mut rounds = again.rounds.take();
    if !old_spills.iter().all(Vec::is_empty) || !doubtful_of.iter().all(Vec::is_empty) {
        rounds = None;
    }
    let (grids, targets) = loop {
        let mut grids = Vec::with_capacity(sheets.len());
        let mut targets: Vec<Vec<(u32, u32)>> = Vec::with_capacity(sheets.len());
        for (i, s) in cells.iter().enumerate() {
            let mut g = SheetGrid::named(&names[i]);
            g.date1904 = date1904;
            g.set_clock(clock);
            g.names = Some(defined.clone());
            g.hidden_rows
                .extend(s.hidden.iter().map(|r| *r as usize + 1));
            for &(first, last) in &s.filtered {
                g.filter_rows(first as usize + 1, last as usize + 1);
            }
            for (&(r, c), &(r0, c0)) in &unknown[i] {
                let anchor = format!("={}", super::cell_name(r0, c0));
                g.set_formula(r as usize + 1, c as usize + 1, anchor, None);
                g.held.insert((r as usize + 1, c as usize + 1));
            }
            let calculated: HashSet<(u32, u32)> = doubtful_of[i].iter().map(|b| b.at).collect();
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
            for ((r, c), error) in &s.errors {
                if !ghosts[i].contains(&(*r, *c)) {
                    g.set_error(*r as usize + 1, *c as usize + 1, error);
                }
            }
            for &(r, c) in &s.unread {
                if !ghosts[i].contains(&(r, c)) {
                    g.set_unsure_error(r as usize + 1, c as usize + 1, "#VALUE!");
                }
            }
            for &(r, c) in &stale[i] {
                g.set_unsure_error(r as usize + 1, c as usize + 1, "#VALUE!");
            }
            for formula in &s.formulas {
                let ((r, c), f, number, text, array, range) = formula;
                let (r1, c1) = (*r as usize + 1, *c as usize + 1);
                let wanted = open(s, formula) || again.has(i, (*r, *c));
                if stale[i].contains(&(*r, *c)) {
                    continue;
                }
                if calculated.contains(&(*r, *c)) {
                    // To be compared with what is saved, and not written.
                    g.set_formula(r1, c1, format!("={f}"), None);
                    continue;
                }
                if range.is_some() {
                    g.dynamic.insert((r1, c1));
                }
                // An anchor kept as the file has it still spills over its range: `A1#` reads it.
                if let (Some((r0, c0, r2, c2)), false) = (range, wanted) {
                    g.spills
                        .insert((r1, c1), ((r2 - r0 + 1) as usize, (c2 - c0 + 1) as usize));
                }
                if !array && wanted {
                    // Stored plain, a range where one value is needed is its cell in the own row or
                    // column. A formula typed in this edit is stored as what it is calculated as.
                    let typed = typed_of
                        .get(&sheets[i].part)
                        .is_some_and(|t| t.contains(&(*r, *c)));
                    if s.plain.contains(&(*r, *c)) && !typed {
                        g.set_plain_formula(r1, c1, format!("={f}"));
                    } else {
                        g.set_formula(r1, c1, format!("={f}"), None);
                    }
                    t.push((*r, *c));
                    if rounds.is_some() {
                        let bool_of = |n: f64| match s.formula_bools.contains(&(*r, *c)) {
                            true => Val::Bool(n != 0.0),
                            false => Val::Num(n),
                        };
                        let value = text.clone().map(Val::Text).or(number.map(bool_of));
                        if let Some(value) = value {
                            g.hold(r1, c1, value);
                        } else if let Some(e) = s.formula_errors.get(&(*r, *c)) {
                            g.hold_error(r1, c1, e);
                        }
                    }
                } else if let (true, false, Some(e)) =
                    (by_hand, wanted, s.formula_errors.get(&(*r, *c)))
                {
                    g.set_error(r1, c1, e);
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
        if let Some(plan) = rounds.take() {
            match plan.run(&mut grids) {
                Some(done) => {
                    for (t, done) in targets.iter_mut().zip(done) {
                        t.retain(|at| done.contains(at));
                    }
                    break (grids, targets);
                }
                // All of them at once.
                None => continue,
            }
        }
        evaluate_workbook(&mut grids);
        let mut more = false;
        for (i, anchors) in old_spills.iter().enumerate() {
            for a in anchors
                .iter()
                .filter(|a| no_result(&grids[i], a.0, valued[i].contains(&a.0)))
            {
                for cell in spill::ghosts(&[*a], &written_of[i]) {
                    more |= unknown[i].insert(cell, a.0).is_none();
                }
            }
            for b in &doubtful_of[i] {
                if !stale[i].contains(&b.at) && !blocks::holds(&grids[i], b, &saved[i]) {
                    let kept = |at: &(u32, u32)| *at == b.at || !written_of[i].contains(at);
                    stale[i].extend(blocks::cells_of(b.span).filter(kept));
                    more = true;
                }
            }
        }
        if !more {
            break (grids, targets);
        }
        // Out of time: formulas over the cells just found have read them as empty, and another round
        // would end like this one.
        if grids.iter().any(SheetGrid::out_of_time) {
            return Ok(RecalcStats {
                skipped: true,
                out_of_time: true,
                values_wait: by_hand || wb.calculate,
                spilled: cleared,
                ..Default::default()
            });
        }
    };

    let mut stats = RecalcStats::default();
    let mut unsupported = BTreeSet::new();
    let mut in_merges: Vec<String> = Vec::new();
    // No error is sure when a sheet has a circular reference: another one may have taken it from there.
    let circular = grids.iter().any(|g| g.circular);
    let late = grids.iter().any(SheetGrid::out_of_time);
    stats.out_of_time = late;
    for (i, s) in sheets.iter().enumerate() {
        if targets[i].is_empty() {
            continue;
        }
        let written = std::mem::take(&mut written_of[i]);
        let typed = typed_of.remove(&s.part).unwrap_or_default();
        let mut results: HashMap<(u32, u32), Val> = HashMap::new();
        // A formula holding `#REF!` (a deleted reference) that evaluates to it shows it.
        let ref_errors: HashSet<(u32, u32)> = cells[i]
            .formulas
            .iter()
            .filter(|(_, f, ..)| f.to_ascii_uppercase().contains(REF_ERROR))
            .map(|(at, ..)| *at)
            .collect();
        // Formulas calculated over arrays that a spreadsheet reads otherwise when they are stored plain.
        let arrays: HashSet<(u32, u32)> = cells[i]
            .formulas
            .iter()
            .filter(|(at, f, ..)| {
                typed.contains(at) && cells[i].plain.contains(at) && is_other_as_array(f)
            })
            .map(|(at, ..)| *at)
            .collect();
        // Those of this edit that need an array whether they have a value here or not.
        let open_arrays: HashSet<(u32, u32)> = cells[i]
            .formulas
            .iter()
            .filter(|(at, f, ..)| {
                typed.contains(at)
                    && cells[i].plain.contains(at)
                    && stored_form(f) == StoredForm::Array
            })
            .map(|(at, ..)| *at)
            .collect();
        let mut errors: HashMap<(u32, u32), &'static str> = HashMap::new();
        let mut plans: Vec<spill::Plan> = vec![];
        // Formulas that keep the value the file has.
        let mut kept: HashSet<(u32, u32)> = HashSet::new();
        for &(r, c) in &targets[i] {
            stats.evaluated += 1;
            let (r1, c1) = (r as usize + 1, c as usize + 1);
            let old = old_spills[i]
                .iter()
                .find(|(a, _)| *a == (r, c))
                .map(|x| x.1);
            // A dynamic formula with a one-cell result is marked as one (`<f t="array"
            // ref="A1">` + `cm`) when typed now or already an anchor, as Excel 365 stores
            // it, and so is `SUM(A1:A3*2)`; formulas of older files are left as they are.
            let spilled = grids[i]
                .spills
                .get(&(r1, c1))
                .copied()
                .filter(|d| *d != (1, 1) || old.is_some() || typed.contains(&(r, c)));
            let blocked = grids[i].blocked.contains(&(r1, c1));
            let known = grids[i].formula_value(r1, c1).is_some()
                || (!circular && grids[i].sure_error(r1, c1).is_some());
            let one_cell = arrays.contains(&(r, c)) && spilled.is_none() && !blocked && known;
            // An anchor the evaluator could not compute (an unsupported function such as
            // TAKE) keeps the spill and the values the file has: shrinking it to the anchor
            // would drop the spilled values on any edit of the workbook.
            let unknown = no_result(&grids[i], (r, c), valued[i].contains(&(r, c)));
            // One typed now that surely needs an array is one without a value too
            // (`FTEST(IF(A1:A9>2,B1:B9))`): stored plain, a spreadsheet takes one row of it.
            let open = open_arrays.contains(&(r, c))
                && !(spilled.is_some() || blocked || old.is_some() || known);
            let planned =
                ((spilled.is_some() || blocked || old.is_some() || one_cell) && !unknown) || open;
            if planned {
                plans.push(spill::Plan {
                    anchor: (r, c),
                    range: spilled.or((one_cell || open).then_some((1, 1))),
                    blocked,
                    old,
                    open,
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
                errors.insert((r, c), REF_ERROR);
                continue;
            }
            // Written, and named below all the same: it has no number to work with.
            if let Some(e) = grids[i].sure_error(r1, c1).filter(|_| !circular) {
                errors.insert((r, c), e);
            } else if (!planned || open) && !whole {
                kept.insert((r, c));
            }
            if whole || written.contains(&(r, c)) {
                stats.unresolved_total += 1;
                stats.unresolved_errors += usize::from(errors.contains_key(&(r, c)));
                let (r1, c1) = (r as usize + 1, c as usize + 1);
                let at = format!("{}!{}", s.name, super::cell_name(r, c));
                if stats.unresolved.len() < MAX_UNRESOLVED {
                    let why = why_not(&grids[i], (r1, c1), late);
                    stats.unresolved.push(match why {
                        Some(w) => format!("{at} ({w})"),
                        None => at.clone(),
                    });
                }
                if whole && stats.unresolved_cells.len() < MAX_UNRESOLVED_CELLS {
                    let why = why_not(&grids[i], (r1, c1), late)
                        .unwrap_or("not computable here")
                        .to_string();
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
        // New arrays in merged cells; one that the file has already stays.
        let new = |p: &&spill::Plan| p.old.is_none() && typed.contains(&p.anchor);
        if plans.iter().any(|p| new(&p)) {
            let merges = merges(wb, &s.part)?;
            for (r, c) in plans.iter().filter(new).map(|p| p.anchor) {
                let merged = |m: &Span| (m.0..=m.2).contains(&r) && (m.1..=m.3).contains(&c);
                let array = |(at, f, ..): &FormulaCell| {
                    *at == (r, c) && stored_form(f) == StoredForm::Array
                };
                if merges.iter().any(merged) && cells[i].formulas.iter().any(array) {
                    in_merges.push(format!("{}!{}", s.name, cell_name(r, c)));
                }
            }
        }
        unsupported.extend(grids[i].unsupported.iter().cloned());
        let mut updated = write_results(wb, &s.part, &results)?;
        updated += write_errors(wb, &s.part, &errors)?;
        let moved = spill::apply(wb, &s.part, &plans, &grids[i], &written)?;
        updated += moved.len();
        stats
            .spilled
            .extend(moved.into_iter().map(|(r, c)| (s.name.clone(), r, c)));
        stats.updated += updated;
        if !whole || updated > 0 {
            let volatile: HashSet<(u32, u32)> = cells[i]
                .formulas
                .iter()
                .filter(|(_, f, ..)| is_volatile(f))
                .map(|(at, ..)| *at)
                .collect();
            kept.retain(|at| !volatile.contains(at));
            let filled = plans.iter().filter(|p| p.range.is_some() && !p.open);
            let filled: HashSet<(u32, u32)> = filled.map(|p| p.anchor).collect();
            let done = |at: &(u32, u32)| {
                let new =
                    results.contains_key(at) || errors.contains_key(at) || filled.contains(at);
                new && !volatile.contains(at)
            };
            mark_kept(wb, &s.part, &kept, done)?;
        }
        if whole && updated > 0 {
            stats.changed_sheets.push(s.name.clone());
        }
    }
    refuse_merged(&in_merges)?;
    if stats.unresolved_total > 0 {
        stats.unsupported = unsupported.into_iter().collect();
    }
    stats.spilled.extend(cleared);
    // What was not calculated in time still waits.
    stats.values_wait = wait || (wb.calculate && late);
    Ok(stats)
}

/// Why a formula cell (from 1) has no value. `late`: the evaluation of the workbook ran out of time. A
/// reason of the first pass, which sees no other sheet, says nothing about a formula then.
fn why_not(grid: &SheetGrid, at: (usize, usize), late: bool) -> Option<&str> {
    let why = grid.issues.get(&at).map(String::as_str);
    let waits = why.is_none_or(|w| w.starts_with("unknown sheet "));
    match late && waits && !grid.errors.contains_key(&at) {
        true => Some(OUT_OF_TIME),
        false => why,
    }
}

/// The merged ranges of a sheet: first and last cell, 0-based.
fn merges(wb: &mut Workbook, part: &str) -> EResult<Vec<Span>> {
    let doc = wb.doc(part)?;
    let refs = doc
        .root
        .child("mergeCells")
        .into_iter()
        .flat_map(|m| m.els());
    Ok(refs
        .filter_map(|m| parse_range(m.get("ref")?).ok())
        .map(|(a, b)| (a.row, a.col, b.row, b.col))
        .collect())
}

/// The refusal of new array formulas in merged cells: a spreadsheet takes none there when it is typed,
/// and stored plain they would have another value.
fn refuse_merged(cells: &[String]) -> EResult<()> {
    if cells.is_empty() {
        return Ok(());
    }
    let named = cells[..cells.len().min(MAX_REFUSED)].join(", ");
    let more = match cells.len().saturating_sub(MAX_REFUSED) {
        0 => String::new(),
        n => format!(" and {n} more"),
    };
    Err(format!("{named}{more}: an array formula, such as SUM(B2:B9*C2:C9) or FILTER, cannot be in merged cells. Put it in a cell that is not merged, or use SUMPRODUCT, which needs no array. Nothing was changed"))
}

/// Whether the evaluation left a formula cell (0-based) without a value, an error and a spill. An
/// error that may be a value in a spreadsheet is none, and so is any that is not sure for a cell with
/// a saved value (`valued`), as for a formula that is no array.
fn no_result(grid: &SheetGrid, (r, c): (u32, u32), valued: bool) -> bool {
    let (r, c) = (r as usize + 1, c as usize + 1);
    let error = match grid.formula_error(r, c) {
        None => false,
        Some(_) if grid.blocked.contains(&(r, c)) => true,
        Some(_) if valued => grid.sure_error(r, c).is_some(),
        Some(_) => !grid.gap_errors.contains(&(r, c)),
    };
    !grid.spills.contains_key(&(r, c)) && grid.formula_value(r, c).is_none() && !error
}

pub(super) const REF_ERROR: &str = "#REF!";

/// The tables of every sheet, for [`structured_eval::resolve`].
pub(super) fn table_refs(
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

/// Writes the error values (`t="e"`) of `errors` into their cells; marks the part changed when one
/// changed.
pub(super) fn write_errors(
    wb: &mut Workbook,
    part: &str,
    errors: &HashMap<(u32, u32), &'static str>,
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
                let Some(error) = errors.get(&(p.row, p.col)) else {
                    continue;
                };
                if c.get("t") == Some("e")
                    && c.child("v").map(|x| x.text()).as_deref() == Some(*error)
                {
                    continue;
                }
                c.set("t", "e");
                // The picture or record the cell showed before.
                c.remove("vm");
                c.children
                    .retain(|n| !matches!(n, Node::El(e) if e.local() == "v"));
                c.children.push(Node::El(El::new("v").with_text(error)));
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
/// value changed. A logical result is `t="b"`.
pub(super) fn write_results(
    wb: &mut Workbook,
    part: &str,
    results: &HashMap<(u32, u32), Val>,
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
                c.remove("vm");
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

/// Marks the formulas of `kept`, whose saved value stays although it may be out of date, with `ca="1"`:
/// "needs to be calculated the next time". Takes the mark from those that are `done`. In a shared formula
/// it is on the `<f>` of the cell itself, which stays a member. Marks the part changed when one changed.
pub(super) fn mark_kept(
    wb: &mut Workbook,
    part: &str,
    kept: &HashSet<(u32, u32)>,
    done: impl Fn(&(u32, u32)) -> bool,
) -> EResult<()> {
    let mut changed = false;
    if let Some(sd) = wb.doc(part)?.root.child_mut("sheetData") {
        for c in sd.els_mut().flat_map(El::els_mut) {
            let Some(p) = c.get("r").and_then(refs::parse_cell) else {
                continue;
            };
            let at = (p.row, p.col);
            let text = c.get("t") == Some("str");
            let valued = c.child("v").is_some_and(|v| text || !v.text().is_empty());
            let Some(f) = c.child_mut("f") else { continue };
            let marked = matches!(f.get("ca"), Some("1" | "true"));
            if !marked && valued && kept.contains(&at) {
                f.set("ca", "1");
                changed = true;
            } else if marked && done(&at) {
                f.remove("ca");
                changed = true;
            }
        }
    }
    if changed {
        wb.touch(part);
    }
    Ok(())
}

/// Recompute cached values of every worksheet of a package (engine C outputs, ADR-067 §3).
/// Only the sheets where a value was filled or changed are rewritten (and get
/// `fullCalcOnLoad`); `stats.changed_sheets` names them, `stats.unresolved_total` and
/// `stats.unresolved_cells` report every formula left without a value.
pub fn recalc_package(bytes: Vec<u8>) -> EResult<(Vec<u8>, RecalcStats)> {
    let mut wb = Workbook::open(bytes)?;
    let first = !wb.calculates_by_hand()? && scope::never_calculated(&mut wb)?;
    let stats = recalc_with(&mut wb, true, false, false)?;
    if !stats.skipped {
        wb.set_values_wait(false)?;
        if first && stats.updated > 0 && !stats.out_of_time {
            wb.say_calculated()?;
        }
    }
    Ok((wb.save()?, stats))
}

#[path = "recalc_blocks.rs"]
mod blocks;
use blocks::Block;

#[path = "recalc_diff.rs"]
mod diff;
#[path = "recalc_kept_ops.rs"]
mod kept_ops;
pub(crate) use kept_ops::keep_all_values;
#[path = "recalc_scope.rs"]
pub(super) mod scope;

#[cfg(test)]
#[path = "recalc_scope_tests.rs"]
mod scope_tests;

#[cfg(test)]
#[path = "recalc_package_tests.rs"]
mod package_tests;

#[cfg(test)]
#[path = "recalc_large_tests.rs"]
mod large_tests;

#[cfg(test)]
#[path = "recalc_errors_tests.rs"]
mod errors_tests;

#[cfg(test)]
#[path = "recalc_plain_tests.rs"]
mod plain_tests;

#[cfg(test)]
#[path = "recalc_kept_tests.rs"]
mod kept_tests;

#[cfg(test)]
#[path = "recalc_xlookup_tests.rs"]
mod xlookup_tests;

#[cfg(test)]
mod tests {
    use super::{recalc_package, why_not, SheetGrid, OUT_OF_TIME};
    use crate::xlsx::test_support::part_text;

    #[test]
    fn a_formula_that_an_evaluation_did_not_reach_says_so() {
        let mut g = SheetGrid::named("S");
        g.set_formula(1, 1, "=NOSUCH(1)".into(), None);
        for r in 2..=2_000 {
            g.set_formula(r, 1, "=1+1".into(), None);
        }
        // The clock is looked at after a number of steps: the time is over then.
        g.evaluate_all_until(std::time::Instant::now());
        assert!(g.out_of_time());
        let late = g.out_of_time();
        assert_eq!(why_not(&g, (2_000, 1), late), Some(OUT_OF_TIME));
        assert_eq!(
            why_not(&g, (1, 1), late),
            Some("unsupported function NOSUCH")
        );
        assert_eq!(why_not(&g, (2_000, 1), false), None);
    }

    /// The sheet that is read has its turn after the one that reads it, and then the time is over.
    #[test]
    fn a_formula_that_waits_for_another_sheet_when_the_time_is_over_says_so() {
        let mut first = SheetGrid::named("First");
        first.set_formula(1, 1, "=Second!A1+1".into(), None);
        let mut second = SheetGrid::named("Second");
        second.set_formula(1, 1, "=1+1".into(), None);
        let mut grids = [first, second];
        crate::evaluator::evaluate_workbook_until(&mut grids, std::time::Instant::now());
        assert!(grids[0].out_of_time() && !grids[1].out_of_time());
        assert_eq!(why_not(&grids[0], (1, 1), true), Some(OUT_OF_TIME));
    }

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
                { "ref": "D1", "formula": "PROB(A1,Data!A1:A2,Data!B1:B2)" },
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
            sheet.contains("<f>PROB(A1,Data!A1:A2,Data!B1:B2)</f></c>"),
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

#[cfg(test)]
#[path = "tests_time.rs"]
mod time_tests;
