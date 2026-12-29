//! In-memory flow of a workbook edit: apply ops → recompute cached values → (autofit) →
//! save. Verification ([`crate::gate`]) and writing the file are the caller's part.
//!
//! The functions that end in `_at` take the moment of the edit. With one, every formula that calls
//! `TODAY` or `NOW` is calculated again, on whichever sheet, with all that depends on it, whatever
//! the operations are. Without one (`None`, and in all other functions) such formulas keep the
//! value the file has. The crate reads no clock itself.

use super::clock::LocalTime;
use super::xlsx::cell_patch::CellPatch;
use super::xlsx::ops::{apply_ops, Op};
use super::xlsx::recalc::{keep_all_values, recalc, RecalcStats};
use super::xlsx::scope::EditScope;
use super::xlsx::style_patch::{edit_styles_fast_at, FastStyled, Why};
use super::xlsx::thin::Thin;
use super::xlsx::{EResult, Workbook};
use super::zip_limits::Limits;

/// The result of an in-memory edit, ready for [`crate::gate::verify_xlsx_edit`].
pub struct Edited {
    /// The saved xlsx package.
    pub bytes: Vec<u8>,
    /// What the ops declared they change (input to the gate).
    pub scope: EditScope,
    /// One summary line per applied op, in batch order.
    pub applied: Vec<String>,
    /// What cached-value recalculation did.
    pub recalc: RecalcStats,
}

/// Applies `ops` to an xlsx package in memory (no verification).
pub fn edit_xlsx_bytes(input: &[u8], ops: &[Op]) -> EResult<Edited> {
    edit_with(input, ops, false, |_| Ok(()))
}

/// [`edit_xlsx_bytes`] with a hook that runs after the ops, before saving. Tests use it to
/// make undeclared changes and prove the gate rejects them. `autofit` sizes the written
/// columns after recalculation, so formula results count.
pub fn edit_with(
    input: &[u8],
    ops: &[Op],
    autofit: bool,
    hook: impl FnOnce(&mut Workbook) -> EResult<()>,
) -> EResult<Edited> {
    edit_at(input, ops, autofit, None, hook)
}

/// [`edit_with`] at the moment `clock`. Operations that read values, such as a sort, find those of
/// that moment. No operations at all just bring the values of the workbook up to it.
pub fn edit_at(
    input: &[u8],
    ops: &[Op],
    autofit: bool,
    clock: Option<LocalTime>,
    hook: impl FnOnce(&mut Workbook) -> EResult<()>,
) -> EResult<Edited> {
    edit_limited(input, ops, autofit, clock, hook, &Limits::default())
}

/// [`edit_at`] within `limits`. A worksheet past the per-part cap is edited without the blank
/// cells of its format, which are put back after ([`Thin`]).
fn edit_limited(
    input: &[u8],
    ops: &[Op],
    autofit: bool,
    clock: Option<LocalTime>,
    hook: impl FnOnce(&mut Workbook) -> EResult<()>,
    limits: &Limits,
) -> EResult<Edited> {
    let open = |bytes: Vec<u8>| -> EResult<Workbook> {
        let mut wb = Workbook::open_with_limits(bytes, limits)?;
        wb.set_clock(clock);
        Ok(wb)
    };
    let Some(mut thin) = Thin::of_edit(input, ops, limits)? else {
        return edit_in(open(input.to_vec())?, ops, autofit, hook);
    };
    let wb = open(std::mem::take(&mut thin.bytes))?;
    let mut edited = edit_in(wb, ops, autofit, hook)?;
    edited.bytes = thin.fill(input, edited.bytes, limits)?;
    Ok(edited)
}

/// Whether `op` works with the values the cells have, so they are to be those of the moment before
/// it runs.
fn reads_values(op: &Op) -> bool {
    matches!(
        op,
        Op::SortRange { .. }
            | Op::RefreshPivot { .. }
            | Op::CreatePivot(_)
            | Op::AddChart { .. }
            | Op::SetChartSeriesRange { .. }
    )
}

/// [`edit_xlsx_bytes`] within `limits` (tests lower the per-part cap).
#[cfg(test)]
pub(crate) fn edit_xlsx_bytes_with(input: &[u8], ops: &[Op], limits: &Limits) -> EResult<Edited> {
    edit_limited(input, ops, false, None, |_| Ok(()), limits)
}

fn edit_in(
    mut wb: Workbook,
    ops: &[Op],
    autofit: bool,
    hook: impl FnOnce(&mut Workbook) -> EResult<()>,
) -> EResult<Edited> {
    // Cells that arrays fill or leave free with the values of the moment, before the operations.
    let spilled = match wb.clock.is_some() && ops.iter().any(reads_values) {
        true => recalc(&mut wb)?.spilled,
        false => Vec::new(),
    };
    let kept = keep_all_values(&mut wb, ops)?;
    let (mut scope, applied) = apply_ops(&mut wb, ops)?;
    hook(&mut wb)?;
    let recalc = match kept {
        true => RecalcStats::default(),
        false => recalc(&mut wb)?,
    };
    for (sheet, row, col) in spilled.iter().chain(&recalc.spilled) {
        scope.cell(sheet, *row, *col);
    }
    if autofit {
        wb.autofit_written(&mut scope)?;
    }
    Ok(Edited {
        bytes: wb.save()?,
        scope,
        applied,
        recalc,
    })
}

/// The result of [`edit_styles_bytes`]: an edit that is already verified.
#[non_exhaustive]
pub struct Styled {
    /// The edit, as [`edit_xlsx_bytes`] gives it. Nothing was recalculated.
    pub edited: Edited,
    /// The report of [`crate::gate_styles::verify_style_patch`], which let it through.
    pub gate: crate::gate::GateReport,
    /// What changed in the worksheet, for an open view.
    pub patch: CellPatch,
    /// The merged ranges changed: an open view has to read the sheet again.
    pub merges_changed: bool,
}

/// Why [`edit_styles_bytes`] gives no result after its gate said no.
pub const STYLES_REFUSED: Why = "the check refused the result";

/// Applies a batch of cell formats and merges to an xlsx package by splicing them into the
/// sheet ([`crate::xlsx::style_patch`]), and verifies the result with
/// [`crate::gate_styles::verify_style_patch`].
///
/// `Err` is the reason to leave the batch to [`edit_xlsx_bytes`] and the full gate: it is of a
/// kind the splice does not take, or the gate refused the result, of which nothing is used
/// then. A refusal is a fault of the splice, so the log says what the gate found (never the
/// content of a cell).
pub fn edit_styles_bytes(input: &[u8], ops: &[Op]) -> Result<Styled, Why> {
    edit_styles_at(input, ops, None)
}

/// [`edit_styles_bytes`] at the moment `clock`: a workbook that asks for it is left to
/// [`edit_at`].
pub fn edit_styles_at(input: &[u8], ops: &[Op], clock: Option<LocalTime>) -> Result<Styled, Why> {
    edit_styles_with(input, ops, clock, |_| {})
}

/// [`edit_styles_at`] with a hook that changes the spliced result before its gate.
pub(crate) fn edit_styles_with(
    input: &[u8],
    ops: &[Op],
    clock: Option<LocalTime>,
    tamper: impl FnOnce(&mut FastStyled),
) -> Result<Styled, Why> {
    let mut out = edit_styles_fast_at(input, ops, clock)?;
    tamper(&mut out);
    let p = &out.patch;
    let mut gate = crate::gate_styles::verify_style_patch(
        input,
        &out.bytes,
        &p.part,
        &p.orig_xml,
        &p.xml,
        ops,
    );
    if !gate.ok {
        tracing::debug!(
            problems = %gate.problems.join("; "),
            "a spliced format edit was refused; the engine makes the edit"
        );
        return Err(STYLES_REFUSED);
    }
    // The ops may write the sheet's name in another case than the workbook.
    for c in &mut gate.changed_cells {
        c.sheet.clone_from(&p.sheet);
    }
    Ok(Styled {
        edited: Edited {
            bytes: out.bytes,
            scope: out.scope,
            applied: out.applied,
            recalc: RecalcStats::default(),
        },
        gate,
        patch: out.patch,
        merges_changed: out.merges_changed,
    })
}

/// The result of an edit saved back into a `.xls`.
#[cfg(feature = "legacy")]
#[non_exhaustive]
pub struct EditedXls {
    /// The saved `.xls` bytes, verified by both gates.
    pub bytes: Vec<u8>,
    /// The edit as it ran on the xlsx twin.
    pub twin: Edited,
    /// What the binary save re-encoded.
    pub report: crate::xls::SaveReport,
    /// The OOXML gate's report on the twin (its changed cells feed the revision diff).
    pub gate: crate::gate::GateReport,
}

/// [`edit_xlsx_bytes`] for a `.xls`: converts it, applies `ops` to the xlsx twin, checks the
/// twin with [`crate::gate::verify_xlsx_edit`], saves the declared cells back into the
/// original binary ([`crate::xls::save`]) and checks that with
/// [`crate::gate_bin::verify_xls_save`]. Any refusal leaves nothing written.
///
/// A workbook protected with Excel's default password is opened and locked again without
/// asking; any other password goes through [`edit_locked_xls_with`].
#[cfg(feature = "legacy")]
pub fn edit_xls_bytes(input: &[u8], ops: &[Op]) -> Result<EditedXls, crate::xls::SaveError> {
    match crate::offcrypto::unlock_default(input) {
        Some(u) => edit_locked_xls_with(input, &u.key, ops, |_| Ok(())),
        None => edit_xls_with(input, ops, |_| Ok(()), |_| {}),
    }
}

/// [`edit_xls_with`] for a password-protected `.xls` opened with `key`: the edit runs on the
/// plain workbook through both gates, the saved workbook is locked again with the same
/// password and method, and [`crate::gate_bin::verify_relock`] checks that the locked output
/// opens with the key back to exactly the saved workbook.
#[cfg(feature = "legacy")]
pub fn edit_locked_xls_with(
    input: &[u8],
    key: &crate::offcrypto::Key,
    ops: &[Op],
    hook: impl FnOnce(&mut Workbook) -> EResult<()>,
) -> Result<EditedXls, crate::xls::SaveError> {
    edit_locked_xls_at(input, key, ops, None, hook)
}

/// [`edit_locked_xls_with`] at the moment `clock`.
#[cfg(feature = "legacy")]
pub fn edit_locked_xls_at(
    input: &[u8],
    key: &crate::offcrypto::Key,
    ops: &[Op],
    clock: Option<LocalTime>,
    hook: impl FnOnce(&mut Workbook) -> EResult<()>,
) -> Result<EditedXls, crate::xls::SaveError> {
    use crate::xls::SaveError;
    let fail = |e: crate::offcrypto::CryptoError| SaveError {
        code: e.code(),
        reason: e.to_string(),
    };
    let plain = crate::offcrypto::unlock_with(input, key).map_err(fail)?;
    let mut edited = edit_xls_at(&plain, ops, clock, hook, |_| {})?;
    let locked = crate::offcrypto::relock(&edited.bytes, key).map_err(fail)?;
    let check = crate::gate_bin::verify_relock(&edited.bytes, &locked, key);
    if !check.ok {
        return Err(SaveError {
            code: "gate_bin_rejected",
            reason: check.problems.join("; "),
        });
    }
    edited.bytes = locked;
    Ok(edited)
}

/// [`edit_xlsx_bytes`] for a `.xlsb`: converts it, applies `ops` to the xlsx twin, checks
/// the twin with [`crate::gate::verify_xlsx_edit`], saves the declared cells back into the
/// original package ([`crate::xlsb::save`]) and checks that with
/// [`crate::gate_bin::verify_xlsb_save`]. Any refusal leaves nothing written.
#[cfg(feature = "legacy")]
pub fn edit_xlsb_bytes(input: &[u8], ops: &[Op]) -> Result<EditedXls, crate::xls::SaveError> {
    edit_xlsb_with(input, ops, |_| Ok(()), |_| {})
}

/// [`edit_xlsb_bytes`] with hooks for gate tests: `hook` changes the twin after the ops,
/// `tamper` changes the saved package before the binary gate.
#[cfg(feature = "legacy")]
pub fn edit_xlsb_with(
    input: &[u8],
    ops: &[Op],
    hook: impl FnOnce(&mut Workbook) -> EResult<()>,
    tamper: impl FnOnce(&mut Vec<u8>),
) -> Result<EditedXls, crate::xls::SaveError> {
    edit_xlsb_at(input, ops, None, hook, tamper)
}

/// [`edit_xlsb_with`] at the moment `clock`.
#[cfg(feature = "legacy")]
pub fn edit_xlsb_at(
    input: &[u8],
    ops: &[Op],
    clock: Option<LocalTime>,
    hook: impl FnOnce(&mut Workbook) -> EResult<()>,
    tamper: impl FnOnce(&mut Vec<u8>),
) -> Result<EditedXls, crate::xls::SaveError> {
    use crate::xls::SaveError;
    let fail = |code: &'static str, reason: String| SaveError { code, reason };
    let original = crate::xlsb::convert(input)?.xlsx;
    let twin =
        edit_at(&original, ops, false, clock, hook).map_err(|e| fail("xlsb_edit_failed", e))?;
    let links = ops
        .iter()
        .any(|o| matches!(o, Op::SetHyperlink { .. } | Op::DeleteHyperlink { .. }));
    if links && crate::xlsb::is_structural(&twin.scope) {
        return Err(fail(
            "xlsb_edit_unsupported",
            "save the hyperlink edit apart from row, column or sheet edits in .xlsb".into(),
        ));
    }
    let gate = crate::gate::verify_xlsx_edit(&original, &twin.bytes, &twin.scope);
    if !gate.ok {
        return Err(fail("gate_rejected", gate.problems.join("; ")));
    }
    let mut saved = crate::xlsb::save_with_base(input, &original, &twin.bytes, &twin.scope)?;
    tamper(&mut saved.bytes);
    let bin = crate::gate_bin::verify_xlsb_save(input, &twin.bytes, &saved.bytes, &twin.scope);
    if !bin.ok {
        return Err(fail("gate_bin_rejected", bin.problems.join("; ")));
    }
    Ok(EditedXls {
        bytes: saved.bytes,
        twin,
        report: saved.report,
        gate,
    })
}

/// [`edit_xls_bytes`] with hooks for gate tests: `hook` changes the twin after the ops,
/// `tamper` changes the saved binary before the binary gate.
#[cfg(feature = "legacy")]
pub fn edit_xls_with(
    input: &[u8],
    ops: &[Op],
    hook: impl FnOnce(&mut Workbook) -> EResult<()>,
    tamper: impl FnOnce(&mut Vec<u8>),
) -> Result<EditedXls, crate::xls::SaveError> {
    edit_xls_at(input, ops, None, hook, tamper)
}

/// [`edit_xls_with`] at the moment `clock`.
#[cfg(feature = "legacy")]
pub fn edit_xls_at(
    input: &[u8],
    ops: &[Op],
    clock: Option<LocalTime>,
    hook: impl FnOnce(&mut Workbook) -> EResult<()>,
    tamper: impl FnOnce(&mut Vec<u8>),
) -> Result<EditedXls, crate::xls::SaveError> {
    use crate::xls::SaveError;
    let fail = |code: &'static str, reason: String| SaveError { code, reason };
    let original = crate::xls::convert(input)?.xlsx;
    let twin =
        edit_at(&original, ops, false, clock, hook).map_err(|e| fail("xls_edit_failed", e))?;
    let gate = crate::gate::verify_xlsx_edit(&original, &twin.bytes, &twin.scope);
    if !gate.ok {
        return Err(fail("gate_rejected", gate.problems.join("; ")));
    }
    let mut saved = crate::xls::save_with_base(input, &original, &twin.bytes, &twin.scope)?;
    tamper(&mut saved.bytes);
    let bin = crate::gate_bin::verify_xls_save(input, &twin.bytes, &saved.bytes, &twin.scope);
    if !bin.ok {
        return Err(fail("gate_bin_rejected", bin.problems.join("; ")));
    }
    Ok(EditedXls {
        bytes: saved.bytes,
        twin,
        report: saved.report,
        gate,
    })
}

/// The result of an edit saved back into a `.ods`.
#[non_exhaustive]
pub struct EditedOds {
    /// The saved `.ods` bytes, verified by both gates.
    pub bytes: Vec<u8>,
    /// The edit as it ran on the xlsx twin.
    pub twin: Edited,
    /// What the save wrote.
    pub report: crate::ods::SaveReport,
    /// The OOXML gate's report on the twin (its changed cells feed the revision diff).
    pub gate: crate::gate::GateReport,
    /// The `.ods` gate's report, with the list of changes.
    pub check: crate::ods::SaveCheck,
    /// Milliseconds per phase: `convert`, `edit twin`, `xlsx gate`, `read package` (run
    /// beside the first three), `ods save`, `ods gate`.
    pub timings: Vec<(&'static str, f64)>,
}

/// [`edit_xlsx_bytes`] for a `.ods`: converts it ([`crate::ods::convert`]), applies `ops` to
/// the xlsx twin, checks the twin with the OOXML gate, saves the declared cells, structure
/// and layout back into the original package ([`crate::ods::save`]) and checks that with
/// [`crate::ods::verify_save`]. Any refusal leaves nothing written; an op the `.ods` save
/// does not carry is refused before anything runs ([`crate::ods::check_ops`]).
///
/// A batch of typed cells on one sheet runs on the twin by the cell splice
/// ([`crate::xlsx::cell_patch::edit_cells_fast`]) and is checked by its scoped gate
/// ([`crate::gate_cells::verify_cell_patch`]) when the splice takes it; any other batch runs
/// on the engine and the full gate ([`crate::gate::verify_xlsx_edit`]).
pub fn edit_ods_bytes(input: &[u8], ops: &[Op]) -> Result<EditedOds, crate::ods::SaveError> {
    edit_ods_at(input, ops, None)
}

/// [`edit_ods_bytes`] at the moment `clock`.
pub fn edit_ods_at(
    input: &[u8],
    ops: &[Op],
    clock: Option<LocalTime>,
) -> Result<EditedOds, crate::ods::SaveError> {
    let hook = None::<fn(&mut Workbook) -> EResult<()>>;
    edit_ods_in(input, ops, clock, hook, |_| {})
}

/// [`edit_ods_bytes`] with hooks for gate tests: `hook` changes the twin after the ops,
/// `tamper` changes the saved package before the `.ods` gate. The hook needs the engine, so
/// this always runs the engine and the full OOXML gate.
pub fn edit_ods_with(
    input: &[u8],
    ops: &[Op],
    hook: impl FnOnce(&mut Workbook) -> EResult<()>,
    tamper: impl FnOnce(&mut Vec<u8>),
) -> Result<EditedOds, crate::ods::SaveError> {
    edit_ods_in(input, ops, None, Some(hook), tamper)
}

/// [`edit_ods_bytes`] with `tamper` (tests of the `.ods` gate after the cell splice).
#[cfg(test)]
pub(crate) fn edit_ods_tampered(
    input: &[u8],
    ops: &[Op],
    tamper: impl FnOnce(&mut Vec<u8>),
) -> Result<EditedOds, crate::ods::SaveError> {
    let hook = None::<fn(&mut Workbook) -> EResult<()>>;
    edit_ods_in(input, ops, None, hook, tamper)
}

fn edit_ods_in(
    input: &[u8],
    ops: &[Op],
    clock: Option<LocalTime>,
    hook: Option<impl FnOnce(&mut Workbook) -> EResult<()>>,
    tamper: impl FnOnce(&mut Vec<u8>),
) -> Result<EditedOds, crate::ods::SaveError> {
    use crate::ods::SaveError;
    let fail = |code: &'static str, reason: String| SaveError { code, reason };
    crate::ods::check_ops(ops)?;
    // The original package is read for the save beside the conversion and the edit.
    let ms = |t: std::time::Instant| t.elapsed().as_secs_f64() * 1000.0;
    let (prepared, edited) = std::thread::scope(|s| {
        let prepared = s.spawn(|| {
            let t = std::time::Instant::now();
            crate::ods::prepare(input).map(|p| (p, ms(t)))
        });
        let edited = edit_ods_twin(input, ops, clock, hook);
        let prepared = prepared
            .join()
            .unwrap_or_else(|_| Err(fail("ods_corrupt", "reading the package panicked".into())));
        (prepared, edited)
    });
    let OdsTwin {
        twin,
        gate,
        unchanged,
        recalculated,
        mut timings,
    } = edited?;
    let (prepared, read) = prepared?;
    timings.push(("read package", read));
    let t = std::time::Instant::now();
    let mut view =
        crate::ods::TwinView::open(&twin.bytes).map_err(|e| fail("ods_edit_failed", e))?;
    view.unchanged = unchanged;
    let recache = match (twin.recalc.updated > 0, &recalculated) {
        (false, _) => crate::ods::Recache::No,
        (true, None) => crate::ods::Recache::All,
        (true, Some(cells)) => crate::ods::Recache::Only(cells),
    };
    let mut saved = crate::ods::save_prepared(prepared, &view, &twin.scope, ops, recache)?;
    timings.push(("ods save", ms(t)));
    tamper(&mut saved.bytes);
    let t = std::time::Instant::now();
    let check = crate::ods::verify_save_twin(input, &view, &saved.bytes, &twin.scope);
    timings.push(("ods gate", ms(t)));
    drop(view);
    if !check.ok {
        return Err(fail("gate_ods_rejected", check.problems.join("; ")));
    }
    Ok(EditedOds {
        bytes: saved.bytes,
        twin,
        report: saved.report,
        gate,
        check,
        timings,
    })
}

/// The twin edited and passed by the OOXML gate.
struct OdsTwin {
    twin: Edited,
    gate: crate::gate::GateReport,
    /// Sheets the gate proves the twin left as converted (empty when the conversion cut
    /// cells: the `.ods` gate then reads every sheet).
    unchanged: std::collections::BTreeSet<String>,
    /// The formulas the cell splice recalculated, by sheet; `None` after the engine.
    recalculated:
        Option<std::collections::BTreeMap<String, std::collections::BTreeSet<(u32, u32)>>>,
    /// Milliseconds of the conversion, the edit and the gate.
    timings: Vec<(&'static str, f64)>,
}

/// Converts `input`, edits the twin (by the cell splice when it takes the batch and no
/// `hook` is given) and checks it with the OOXML gate.
fn edit_ods_twin(
    input: &[u8],
    ops: &[Op],
    clock: Option<LocalTime>,
    hook: Option<impl FnOnce(&mut Workbook) -> EResult<()>>,
) -> Result<OdsTwin, crate::ods::SaveError> {
    use crate::ods::SaveError;
    let fail = |code: &'static str, reason: String| SaveError { code, reason };
    let ms = |t: std::time::Instant| t.elapsed().as_secs_f64() * 1000.0;
    let t = std::time::Instant::now();
    let (converted, formats_cut) = crate::ods::convert_stored(input)?;
    if converted.report.truncated {
        // Formulas that refer to the cells left out would be saved with a wrong value.
        return Err(fail(
            "ods_too_large",
            "the spreadsheet has too many cells".into(),
        ));
    }
    let original = converted.xlsx;
    let mut timings = vec![("convert", ms(t))];
    let t = std::time::Instant::now();
    let fast = match hook {
        Some(_) => None,
        None => crate::xlsx::cell_patch::edit_cells_fast_at(&original, ops, clock)
            .map_err(|e| fail("ods_edit_failed", e))?,
    };
    let out = match fast {
        Some(f) => {
            timings.push(("edit twin", ms(t)));
            let t = std::time::Instant::now();
            let gate = crate::gate_cells::verify_cell_patch(
                &original,
                &f.bytes,
                &f.patch.part,
                &f.patch.orig_xml,
                &f.patch.xml,
                ops,
                &f.patch.recalculated,
            );
            timings.push(("xlsx gate", ms(t)));
            // The scoped gate proves every other entry byte-identical and the shared
            // strings and formats only appended to.
            let unchanged = crate::ods::sheet_names(&f.bytes)
                .into_iter()
                .filter(|n| *n != f.patch.sheet)
                .collect();
            let recalculated = std::collections::BTreeMap::from([(
                f.patch.sheet.clone(),
                f.patch.recalculated.iter().copied().collect(),
            )]);
            OdsTwin {
                twin: Edited {
                    bytes: f.bytes,
                    scope: f.scope,
                    applied: f.applied,
                    recalc: f.recalc,
                },
                gate,
                unchanged,
                recalculated: Some(recalculated),
                timings,
            }
        }
        None => {
            let hook = |wb: &mut Workbook| hook.map_or(Ok(()), |h| h(wb));
            let twin = edit_at(&original, ops, false, clock, hook)
                .map_err(|e| fail("ods_edit_failed", e))?;
            timings.push(("edit twin", ms(t)));
            let t = std::time::Instant::now();
            let gate = crate::gate::verify_twin_edit(&original, &twin.bytes, &twin.scope);
            timings.push(("xlsx gate", ms(t)));
            let unchanged = if gate.ok {
                crate::ods::unchanged_sheets(&original, &twin.bytes)
            } else {
                Default::default()
            };
            OdsTwin {
                twin,
                gate,
                unchanged,
                recalculated: None,
                timings,
            }
        }
    };
    if !out.gate.ok {
        return Err(fail("gate_rejected", out.gate.problems.join("; ")));
    }
    Ok(if formats_cut {
        // Without some sheets others would be left out: the check reads all of them.
        OdsTwin {
            unchanged: Default::default(),
            ..out
        }
    } else {
        out
    })
}
