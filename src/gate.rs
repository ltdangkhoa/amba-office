//! Verification gate (ADR-067 §Decision 3) for engine-A xlsx edits: the output must open,
//! every XML part must be well-formed and the package consistent, every formula the batch
//! wrote must parse, and the semantic diff against `original + declared edits` must be
//! empty — any change outside the requested scope rejects the output.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Cursor;

use crate::gate_held;
use crate::verifier::checks;
use crate::verifier::model_xlsx::{self, Cell, Workbook as Model};
use crate::verifier::refs;
use crate::verifier::wellformed;
use crate::xlsx::thin;
use crate::zip_limits::{read_all_limited, LimitError, Limits};
use calamine::{open_workbook_from_rs, Reader, Xlsx};
use serde::Serialize;

use super::xlsx::scope::{EditScope, Obj, Step};

/// A cell the batch changed, for the Doc-Ops revision diff.
#[derive(Debug, Clone, Serialize)]
#[non_exhaustive]
pub struct ChangedCell {
    /// Sheet name.
    pub sheet: String,
    /// 0-based row.
    pub row: u32,
    /// 0-based column.
    pub col: u32,
    /// Value before the edit as text; `None` when empty or absent.
    pub old_value: Option<String>,
    /// Formula before the edit (no leading `=`); `None` when the cell had none.
    pub old_formula: Option<String>,
    /// Value after the edit as text; `None` when empty or absent.
    pub new_value: Option<String>,
    /// Formula after the edit; `None` when the cell has none.
    pub new_formula: Option<String>,
}

/// Result of [`verify_xlsx_edit`].
#[derive(Debug, Clone, Default, Serialize)]
pub struct GateReport {
    /// `true` when `problems` is empty and the output may be written.
    pub ok: bool,
    /// Blocking findings, at most 20 plus a `… N more` line.
    pub problems: Vec<String>,
    /// Findings that do not block the write (pre-existing reader limitations).
    pub warnings: Vec<String>,
    /// Number of parts in the original package.
    pub parts_total: usize,
    /// Original parts whose bytes are unchanged in the output.
    pub parts_identical: usize,
    /// Names of parts present in both packages whose bytes differ.
    pub parts_changed: Vec<String>,
    /// Names of parts only in the output.
    pub parts_added: Vec<String>,
    /// Names of parts only in the original.
    pub parts_removed: Vec<String>,
    /// Declared cells whose value or formula changed (at most 2,000); not serialized.
    #[serde(skip)]
    pub changed_cells: Vec<ChangedCell>,
}

type Parts = BTreeMap<String, Vec<u8>>;

const MAX_PROBLEMS: usize = 20;
const MAX_CHANGED_CELLS: usize = 2_000;

/// Whether calamine's error `message` is about a cached error newer than calamine (`#SPILL!`
/// of a blocked dynamic array, `#CALC!`, …): a valid value Excel itself writes, not damage.
pub fn is_newer_error(message: &str) -> bool {
    [
        "#SPILL!",
        "#CALC!",
        "#BLOCKED!",
        "#UNKNOWN!",
        "#FIELD!",
        "#CONNECT!",
    ]
    .iter()
    .any(|k| message.contains(&format!("'{k}'")))
}

/// What calamine cannot read per sheet: `(sheet, problem)`; `Err` when the package does not open.
///
/// Sheets in `same` are not read: with the same cells, texts and styles as before, they read as before.
fn calamine_failures(
    bytes: &[u8],
    same: &BTreeSet<String>,
) -> Result<Vec<(String, String)>, String> {
    let mut wb = open_workbook_from_rs::<Xlsx<_>, _>(Cursor::new(bytes.to_vec()))
        .map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    let newer = |e: &calamine::XlsxError| is_newer_error(&e.to_string());
    for name in wb.sheet_names().to_vec() {
        if same.contains(&name) {
            continue;
        }
        if let Err(e) = wb.worksheet_range(&name) {
            if !newer(&e) {
                out.push((name.clone(), format!("sheet '{name}' cannot be read: {e}")));
            }
        }
        if let Err(e) = wb.worksheet_formula(&name) {
            if !newer(&e) {
                out.push((
                    name.clone(),
                    format!("formulas of '{name}' cannot be read: {e}"),
                ));
            }
        }
    }
    Ok(out)
}

/// The edited workbook must open in an independent reader (calamine). A sheet calamine
/// already could not read in the original is a reader limitation, not something the edit
/// did (calamine 0.26 fails to expand a shared formula whose master holds a
/// non-ASCII string such as `"TRÙNG"`), so it is a warning and never blocks the write;
/// only a failure the edit introduced is a problem.
fn opens_in_calamine(
    orig_bytes: &[u8],
    after: Result<Vec<(String, String)>, String>,
    problems: &mut Vec<String>,
    warnings: &mut Vec<String>,
) {
    let after = match after {
        Ok(f) => f,
        Err(e) => {
            problems.push(format!("the edited workbook does not open: {e}"));
            return;
        }
    };
    if after.is_empty() {
        return;
    }
    let before = calamine_failures(orig_bytes, &BTreeSet::new()).unwrap_or_default();
    for (sheet, msg) in after {
        if before.iter().any(|(s, m)| *s == sheet && *m == msg) {
            warnings.push(format!("{msg} (already so before this change)"));
        } else {
            problems.push(msg);
        }
    }
}

fn cell_text(c: Option<&Cell>) -> (Option<String>, Option<String>) {
    match c {
        None => (None, None),
        Some(c) => (
            (!c.value.is_empty()).then(|| c.value.clone()),
            c.formula.clone(),
        ),
    }
}

/// The expected model: original + declared structural edits, then the declared cells and
/// object families taken from the output.
fn expected_model(o: Model, a: &Model, scope: &EditScope, changed: &mut Vec<ChangedCell>) -> Model {
    let mut ex = o;
    for s in &scope.steps {
        if let Step::Edit(e) = s {
            ex.apply_edit(e);
        }
    }
    for (sheet, cells) in &scope.cells {
        if scope.new_sheets.contains(sheet) {
            continue;
        }
        let actual = a.sheet(sheet);
        let Some(es) = ex.sheet_mut(sheet) else {
            continue;
        };
        for pos in cells {
            let got = actual.and_then(|s| s.cells.get(pos)).cloned();
            let before = es.cells.get(pos).cloned();
            if before.as_ref().map(|c| (&c.value, &c.formula))
                != got.as_ref().map(|c| (&c.value, &c.formula))
                && changed.len() < MAX_CHANGED_CELLS
            {
                let (ov, of) = cell_text(before.as_ref());
                let (nv, nf) = cell_text(got.as_ref());
                changed.push(ChangedCell {
                    sheet: sheet.clone(),
                    row: pos.0,
                    col: pos.1,
                    old_value: ov,
                    old_formula: of,
                    new_value: nv,
                    new_formula: nf,
                });
            }
            match got {
                Some(c) => {
                    es.cells.insert(*pos, c);
                }
                None => {
                    es.cells.remove(pos);
                }
            }
        }
    }
    for (sheet, obj) in &scope.objects {
        let (Some(es), Some(asheet)) = (
            ex.sheets.iter_mut().find(|s| &s.name == sheet),
            a.sheet(sheet),
        ) else {
            continue;
        };
        match obj {
            Obj::CondFormats => {
                es.cond_formats = asheet.cond_formats.clone();
                es.ext_refs = asheet.ext_refs.clone();
            }
            Obj::Validations => es.validations = asheet.validations.clone(),
            Obj::Merges => es.merges = asheet.merges.clone(),
            Obj::ColWidths | Obj::AxisFormats => es.col_widths = asheet.col_widths.clone(),
            Obj::Charts => {
                es.charts = asheet.charts.clone();
                es.anchors = asheet.anchors.clone();
            }
            Obj::Tables => es.tables = asheet.tables.clone(),
            Obj::PageSetup => es.page_setup = asheet.page_setup.clone(),
            Obj::Comments => es.comments = asheet.comments.clone(),
            Obj::FreezePane => es.pane = asheet.pane.clone(),
            Obj::Pivots => es.pivots = asheet.pivots.clone(),
            Obj::IgnoredErrors => {}
        }
    }
    for k in &scope.names {
        match a.defined_names.get(k) {
            Some(v) => {
                ex.defined_names.insert(k.clone(), v.clone());
            }
            None => {
                ex.defined_names.remove(k);
            }
        }
    }
    if scope.pivot_caches {
        ex.pivot_caches = a.pivot_caches.clone();
    }
    if scope.sheets_moved {
        // Moved tabs: the expected sheets take the output's order (unknown names last).
        let pos = |n: &str| {
            a.sheets
                .iter()
                .position(|s| s.name == n)
                .unwrap_or(usize::MAX)
        };
        ex.sheets.sort_by_key(|s| pos(&s.name));
    }
    ex
}

/// Checks an edited xlsx (`out_bytes`) against the original and the batch's declared
/// `scope`: well-formed changed parts, package structure, opens in calamine, no semantic
/// difference outside the scope, and valid formulas in written cells. Failures are
/// reported in [`GateReport::problems`], not as an error.
///
/// A worksheet part too large to read whole that the edit copied raw (untouched) is not
/// inflated: it is left out when nothing compared could read it differently (no structural
/// step, same styles, shared strings the same or only appended, nothing declared on its
/// sheet, related parts unchanged). Otherwise both packages are compared without the cells of
/// that sheet that are only a format, and these cells byte by byte on their own; a sheet too
/// large even so is refused (`package_too_large`).
pub fn verify_xlsx_edit(orig_bytes: &[u8], out_bytes: &[u8], scope: &EditScope) -> GateReport {
    verify_xlsx_edit_with(orig_bytes, out_bytes, scope, &Limits::default())
}

/// [`verify_xlsx_edit`] within `limits` (tests lower the per-part cap).
pub(crate) fn verify_xlsx_edit_with(
    orig_bytes: &[u8],
    out_bytes: &[u8],
    scope: &EditScope,
    limits: &Limits,
) -> GateReport {
    verify_by(orig_bytes, out_bytes, scope, limits, true)
}

/// [`verify_xlsx_edit`] of the in-memory xlsx twin of a `.ods` edit, which is never written:
/// every check but the independent reader's pass (calamine opening the twin). The saved
/// `.ods` is read back by its own gate instead ([`crate::ods::verify_save`]), which proves
/// what the reader's pass proves here, that the file written opens and shows every cell.
pub(crate) fn verify_twin_edit(
    orig_bytes: &[u8],
    out_bytes: &[u8],
    scope: &EditScope,
) -> GateReport {
    verify_by(orig_bytes, out_bytes, scope, &Limits::default(), false)
}

fn verify_by(
    orig_bytes: &[u8],
    out_bytes: &[u8],
    scope: &EditScope,
    limits: &Limits,
    reader: bool,
) -> GateReport {
    let held = gate_held::held_out(orig_bytes, out_bytes, limits).unwrap_or_default();
    let large = thin::large_parts(out_bytes, limits);
    if large.is_empty() && held.is_empty() {
        return verify_inner(
            orig_bytes, out_bytes, orig_bytes, scope, limits, &held, reader,
        );
    }
    // Copied raw, a large sheet need not be read for most edits.
    if large.iter().all(|p| held.contains(p)) {
        let r = verify_held(orig_bytes, out_bytes, scope, limits, &held, reader);
        let unread = |p: &String| p.starts_with(LimitError::TOO_LARGE);
        if !r.problems.iter().any(unread) {
            return r;
        }
    }
    match thin::checked_pair(orig_bytes, out_bytes, scope, limits) {
        Ok(Some((_, _, problems))) if !problems.is_empty() => GateReport {
            problems: problems.into_iter().take(MAX_PROBLEMS).collect(),
            ..Default::default()
        },
        Ok(Some((o, a, _))) => {
            verify_inner(&o, &a, orig_bytes, scope, limits, &BTreeSet::new(), reader)
        }
        // Too large even without its blank cells.
        _ => verify_held(orig_bytes, out_bytes, scope, limits, &held, reader),
    }
}

/// The gate with the parts in `held` left out whole.
fn verify_held(
    orig_bytes: &[u8],
    out_bytes: &[u8],
    scope: &EditScope,
    limits: &Limits,
    held: &BTreeSet<String>,
    reader: bool,
) -> GateReport {
    if held.is_empty() {
        return verify_inner(
            orig_bytes, out_bytes, orig_bytes, scope, limits, held, reader,
        );
    }
    match (
        gate_held::slim(orig_bytes, held),
        gate_held::slim(out_bytes, held),
    ) {
        (Ok(o), Ok(a)) => verify_inner(&o, &a, orig_bytes, scope, limits, held, reader),
        (Err(e), _) | (_, Err(e)) => GateReport {
            problems: vec![format!("package: {e}")],
            ..Default::default()
        },
    }
}

fn read_parts(bytes: &[u8], limits: &Limits) -> Result<Parts, LimitError> {
    Ok(read_all_limited(bytes, limits)?.into_iter().collect())
}

/// The gate on `orig_bytes` and `out_bytes` (the slim copies when `held` is not empty);
/// `full_orig` is the original package; `reader`: run the independent reader's pass.
fn verify_inner(
    orig_bytes: &[u8],
    out_bytes: &[u8],
    full_orig: &[u8],
    scope: &EditScope,
    limits: &Limits,
    held: &BTreeSet<String>,
    reader: bool,
) -> GateReport {
    let mut r = GateReport::default();
    let (orig, out) = match (
        read_parts(orig_bytes, limits),
        read_parts(out_bytes, limits),
    ) {
        (Ok(o), Ok(a)) => (o, a),
        (Err(e), _) => {
            r.problems
                .push(format!("original is not a zip package: {e}"));
            return r;
        }
        (_, Err(e)) => {
            r.problems.push(format!("output is not a zip package: {e}"));
            return r;
        }
    };
    // Byte comparison only: every changed or added part is checked below.
    r.parts_total = orig.len();
    r.parts_identical = orig.iter().filter(|(k, v)| out.get(*k) == Some(*v)).count();
    r.parts_changed = orig
        .iter()
        .filter(|(k, v)| out.get(*k).is_some_and(|o| o != *v))
        .map(|(k, _)| k.clone())
        .collect();
    r.parts_added = out
        .keys()
        .filter(|k| !orig.contains_key(*k))
        .cloned()
        .collect();
    r.parts_removed = orig
        .keys()
        .filter(|k| !out.contains_key(*k))
        .cloned()
        .collect();

    // Parts left out whole must be ones the gate can vouch for; nothing else is checked when
    // one is not.
    r.problems
        .extend(gate_held::problems(&orig, &out, full_orig, scope, held));
    if !r.problems.is_empty() {
        return r;
    }

    // Well-formedness of every part the edit wrote (unchanged parts are the original bytes);
    // content types and relationships of the whole package.
    for name in r.parts_changed.iter().chain(&r.parts_added) {
        if !wellformed::is_xml_part(name) {
            continue;
        }
        if let Err(e) = wellformed::check_written(name, &out[name], &orig) {
            let pre_existing = orig.get(name).is_some_and(|b| {
                wellformed::structure(b).is_err()
                    && wellformed::no_new_characters(&out[name], Some(b)).is_ok()
            });
            if !pre_existing {
                r.problems
                    .push(format!("package: ill-formed XML in {name}: {e}"));
            }
        }
    }
    // The original's issues matter only when the output has some: with none, nothing is new.
    let issues = checks::structure_issues(&out);
    if !issues.is_empty() {
        let before = checks::structure_issues(&orig);
        r.problems.extend(
            issues
                .into_iter()
                .filter(|i| !before.contains(i))
                .map(|i| format!("package: {i}")),
        );
    }
    // The reader's pass, then the two workbook models, one after the other: run at once, their
    // memory added up. Each package is dropped once its model is built.
    let skip = cells_alike(&orig, &out, scope);
    if reader {
        let skip = cells_unchanged(&orig, &out, scope);
        let sheets = model_xlsx::sheet_parts(&out).unwrap_or_default();
        let same = sheets.into_iter().filter(|(_, part)| skip.contains(part));
        opens_in_calamine(
            orig_bytes,
            calamine_failures(out_bytes, &same.map(|s| s.0).collect()),
            &mut r.problems,
            &mut r.warnings,
        );
    }
    if stopped(&mut r) {
        return r;
    }
    let model_o = model_xlsx::load_skipping(&orig, &skip).map(packed);
    drop(orig);
    let model_a = model_xlsx::load_skipping(&out, &skip);
    drop(out);

    if stopped(&mut r) {
        return r;
    }
    match (model_o, model_a) {
        (Ok(o), Ok(a)) => {
            let ex = expected_model(o, &a, scope, &mut r.changed_cells);
            let ignore: Vec<String> = scope.new_sheets.iter().cloned().collect();
            r.problems.extend(
                model_xlsx::diff(&ex, &a, &ignore, &[])
                    .into_iter()
                    .map(|d| format!("outside the requested change: {d}")),
            );
            check_formulas(&a, scope, &mut r.problems);
        }
        (Err(e), _) => r.problems.push(format!("original workbook model: {e}")),
        (_, Err(e)) => r.problems.push(format!("edited workbook model: {e}")),
    }
    if r.problems.len() > MAX_PROBLEMS {
        let n = r.problems.len() - MAX_PROBLEMS;
        r.problems.truncate(MAX_PROBLEMS);
        r.problems.push(format!("… {n} more"));
    }
    r.ok = r.problems.is_empty();
    r
}

/// Whether the check runs in a [`Stop`](crate::stop::Stop) that says to stop: it says no then.
fn stopped(r: &mut GateReport) -> bool {
    let why = crate::stop::stopped().err();
    r.problems.extend(why.map(|w| w.to_string()));
    why.is_some()
}

/// `m` with each cell map rebuilt from its entries: the same contents in full tree nodes.
/// Cells arrive in order, which leaves the nodes about half full; the original model is held
/// while the output's is read, so packing it lowers the gate's peak (by about a quarter of
/// the model).
fn packed(mut m: Model) -> Model {
    for s in &mut m.sheets {
        s.cells = std::mem::take(&mut s.cells).into_iter().collect();
    }
    m
}

/// Worksheet parts whose cells both models may leave out, because comparing them could not
/// find a difference.
///
/// The cells [`model_xlsx::load`] reads for a sheet depend only on the worksheet part, the
/// shared strings (`xl/sharedStrings.xml`) and the styles (`xl/styles.xml`). A part is left
/// out when all of these hold:
/// - the batch made no structural edit, since one may rewrite formulas on any sheet;
/// - the styles are byte-identical in both packages;
/// - each shared string of the original has the same text at the same place, new ones behind them;
/// - the same sheet names point to the part in both packages;
/// - none of those sheets is declared by the batch (cells, rewritten formulas, new sheet);
/// - the part itself is byte-identical.
///
/// Then the original and the output have the same cells there, and the expected model keeps
/// the original's cells for an undeclared sheet, so the diff of those cells is empty by
/// construction. Everything else about the sheet (merges, formats, objects, …) is still read
/// and compared, and any doubt keeps the cells in.
fn cells_unchanged(orig: &Parts, out: &Parts, scope: &EditScope) -> BTreeSet<String> {
    sheets_where(orig, out, scope, |a, b| a == b)
}

/// [`cells_unchanged`], and the parts where only results saved with formulas changed: no model holds
/// those results. The reader's pass still reads these sheets, since what it reads did change.
fn cells_alike(orig: &Parts, out: &Parts, scope: &EditScope) -> BTreeSet<String> {
    sheets_where(orig, out, scope, |a, b| {
        a == b
            || match (std::str::from_utf8(a), std::str::from_utf8(b)) {
                (Ok(a), Ok(b)) => results::only_results_differ(a, b),
                _ => false,
            }
    })
}

/// The worksheet parts for which the first four conditions of [`cells_unchanged`] hold and `alike` says
/// yes to both versions.
fn sheets_where(
    orig: &Parts,
    out: &Parts,
    scope: &EditScope,
    alike: impl Fn(&[u8], &[u8]) -> bool,
) -> BTreeSet<String> {
    let mut skip = BTreeSet::new();
    if scope.steps.iter().any(|s| matches!(s, Step::Edit(_))) {
        return skip;
    }
    if orig.get("xl/styles.xml") != out.get("xl/styles.xml") || !model_xlsx::keeps_texts(orig, out)
    {
        return skip;
    }
    let (Ok(so), Ok(sa)) = (model_xlsx::sheet_parts(orig), model_xlsx::sheet_parts(out)) else {
        return skip;
    };
    let names = |list: &[(String, String)], part: &str| -> Vec<String> {
        list.iter()
            .filter(|(_, p)| p == part)
            .map(|(n, _)| n.clone())
            .collect()
    };
    let declared = |n: &String| {
        scope.cells.contains_key(n)
            || scope.rewritten.contains_key(n)
            || scope.new_sheets.contains(n)
    };
    for (_, part) in &so {
        let here = names(&so, part);
        let same = !part.is_empty()
            && here == names(&sa, part)
            && !here.iter().any(declared)
            && matches!((orig.get(part), out.get(part)), (Some(a), Some(b)) if alike(a, b));
        if same {
            skip.insert(part.clone());
        }
    }
    skip
}

/// Formulas the batch wrote (declared cells, new sheets) must parse and reference
/// existing sheets.
fn check_formulas(a: &Model, scope: &EditScope, problems: &mut Vec<String>) {
    let mut check = |sheet: &str, pos: &(u32, u32), f: &str| {
        let at = format!(
            "{sheet}!{}",
            refs::fmt_cell(&refs::CellRef {
                row: pos.0,
                col: pos.1,
                abs_col: false,
                abs_row: false
            })
        );
        if let Err(e) = refs::formula_looks_valid(f) {
            problems.push(format!("{at}: formula ={f} is invalid ({e})"));
        }
        for sn in refs::referenced_sheets(f) {
            if a.sheet(&sn).is_none() {
                problems.push(format!(
                    "{at}: formula ={f} references a missing sheet '{sn}'"
                ));
            }
        }
    };
    for s in &a.sheets {
        let new = scope.new_sheets.contains(&s.name);
        let declared = scope.cells.get(&s.name);
        let rewritten = scope.rewritten.get(&s.name);
        for (pos, c) in &s.cells {
            let Some(f) = &c.formula else { continue };
            if rewritten.is_some_and(|d| d.contains(pos)) {
                continue;
            }
            if new || declared.is_some_and(|d| d.contains(pos)) {
                // Array formulas carry their range as a `{array,REF}` suffix in the model.
                let f = f.split("{array,").next().unwrap_or(f);
                check(&s.name, pos, f);
            }
        }
    }
}

#[path = "gate_results.rs"]
mod results;

#[cfg(test)]
#[path = "gate_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "gate_skip_tests.rs"]
mod skip_tests;
