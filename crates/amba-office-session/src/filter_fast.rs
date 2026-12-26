//! [`Session::filter_large_sheet`]: the filter of a sheet too large for the engine.
//!
//! A filter changes the filter element of a sheet and which of its rows are hidden, and nothing
//! else. In a sheet of 32 MB of text or more, just those places are written while the text of
//! the sheet streams by, every other part of the package is copied as it is, and a check of just
//! the filter and the hidden rows says that nothing else changed. The engine, which parses the
//! whole sheet, refuses the largest of these sheets and takes long for the others. So `TODAY()` and
//! `NOW()` keep the values the file has here; the view shows those of the moment of the write.

use std::slice::from_ref;

use amba_office::activity::intent_xlsx;
use amba_office::edit::Edited;
use amba_office::gate::GateReport;
use amba_office::gate_filter::verify_filter_patch;
use amba_office::xlsx::filter_patch::{edit_filter_fast, FilterPatch};
use amba_office::xlsx::ops::Op;
use amba_office::xlsx::recalc::RecalcStats;
use amba_office::xlsx::view::SheetRefresh;

use crate::cells::keep;
use crate::edit::{refused, Format};
use crate::write::Made;
use crate::{Precondition, Session, SessionError, Target, Version, WriteMeta, WriteOutcome};

/// A filter, written into the text of its sheet.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct FilterOutcome {
    /// The write.
    pub write: WriteOutcome,
    /// What became of the open view of the file: carried over to the written version, or to be
    /// read again and why. `None` when the file was not open or its view could not be kept.
    pub view: Option<SheetRefresh>,
}

fn verified(gate: GateReport) -> Result<GateReport, SessionError> {
    if gate.ok {
        return Ok(gate);
    }
    Err(SessionError::invalid(
        "verification",
        format!(
            "verification failed, nothing was written: {}",
            gate.problems.join("; ")
        ),
    ))
}

/// `op` applied to the package `input`; `None` leaves it to the engine.
fn splice(input: &[u8], op: &Op) -> Result<Option<(Made, FilterPatch)>, SessionError> {
    let Some(out) = edit_filter_fast(input, from_ref(op)).map_err(refused)? else {
        return Ok(None);
    };
    let gate = verify_filter_patch(input, &out.bytes, from_ref(op), &out.patch);
    let gate = verified(gate)?;
    let edited = Edited {
        bytes: out.bytes,
        scope: out.scope,
        applied: out.applied,
        recalc: RecalcStats::default(),
    };
    let mut made = Made::edited(edited, gate);
    made.report.fast = true;
    Ok(Some((made, out.patch)))
}

impl Session {
    /// Writes the filter operation `op` ([`filter_op`](crate::plan_filter::filter_op)) when its
    /// sheet is too large for the engine, as one step to undo.
    ///
    /// `Ok(None)` for every other sheet, format and operation: nothing was written and nobody
    /// was told of a write. Use [`apply_ops`](Session::apply_ops) then, on the same version.
    pub fn filter_large_sheet(
        &self,
        t: &Target,
        op: &Op,
        base: &Version,
        m: &WriteMeta<'_>,
    ) -> Result<Option<FilterOutcome>, SessionError> {
        if Format::of(&t.path)? != Format::Xlsx {
            return Ok(None);
        }
        self.check_size(&t.path)?;
        let mut w = self.begin(t, &Precondition::Version(base.clone()), m)?;
        let (now, _) = w.now.as_ref().ok_or(SessionError::NotFound)?;
        let Some((made, patch)) = splice(now, op)? else {
            return Ok(None);
        };
        // The open view, if there is one, and its sheet, read before the file changes: a write
        // opens none.
        let open = w.views().cached(&t.path);
        let held = open.as_ref().and_then(|wb| wb.sheet_at(patch.index).ok());
        w.intent(intent_xlsx(from_ref(op)));
        let mut view = None;
        let clock = w.clock();
        let write = w.finish(made, |views, file, version, _| {
            let Some(wb) = open else { return };
            // A view that cannot be patched is read again on its next use.
            if let Ok((next, how)) = wb.with_sheet_filter_patched(file, &patch, held.as_ref()) {
                keep(views, t, file, next.with_clock(clock), version);
                view = Some(how);
            }
        })?;
        Ok(Some(FilterOutcome { write, view }))
    }
}

#[cfg(test)]
#[path = "filter_fast_tests.rs"]
mod tests;
