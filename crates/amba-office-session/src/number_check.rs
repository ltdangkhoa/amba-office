//! The check of a workbook's stored numbers: every formula's saved value against a fresh
//! recalculation. The check reads only. Taking the recalculated values over is a write like any
//! other.

use std::path::Path;

use amba_office::xlsx::number_check::{accept, check, NumberCheck};

use crate::write::read_stable;
use crate::{
    EditStep, Precondition, Session, SessionError, Stage, Target, Version, WriteMeta, WriteOutcome,
};

/// The check of a file as it was at `version`.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct CheckedNumbers {
    /// The version that was checked: take values over on this one.
    pub version: Version,
    /// What differs.
    pub check: NumberCheck,
}

/// Whether the numbers of the file at `path` can be checked: `.xlsx` or `.xlsm`.
pub fn check_numbers_of(path: &Path) -> Result<(), SessionError> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if !matches!(ext.as_str(), "xlsx" | "xlsm") {
        return Err(SessionError::invalid(
            "file_type",
            format!("only .xlsx and .xlsm files can be checked, not .{ext}"),
        ));
    }
    Ok(())
}

/// Recalculated values go into the text of a package; older formats have none.
fn check_accepting(path: &Path) -> Result<(), SessionError> {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
    let (code, ext) = match ext.to_ascii_lowercase().as_str() {
        "xls" => ("xls_edit_unsupported", "xls"),
        "xlsb" => ("xlsb_edit_unsupported", "xlsb"),
        _ => return Ok(()),
    };
    Err(SessionError::invalid(
        code,
        format!("{code}: recalculated values are not saved to .{ext} yet"),
    ))
}

impl Session {
    /// Compares the saved value of every formula with a recalculation of a copy. Nothing is
    /// written, and no lock is taken: a writer replaces a file in one step.
    pub fn check_numbers(&self, path: &Path) -> Result<CheckedNumbers, SessionError> {
        check_numbers_of(path)?;
        self.check_size(path)?;
        let (bytes, version) =
            read_stable(path, self.limits().owner_wait)?.ok_or(SessionError::NotFound)?;
        let check = check(&bytes).map_err(|e| SessionError::failed(Stage::Read, e))?;
        Ok(CheckedNumbers { version, check })
    }

    /// Writes the recalculated values of the differing `cells` (`Sheet!A1`; empty: of all) as
    /// one write. No other cell changes.
    pub fn accept_recalculated(
        &self,
        t: &Target,
        cells: &[String],
        base: &Version,
        m: &WriteMeta<'_>,
    ) -> Result<WriteOutcome, SessionError> {
        check_accepting(&t.path)?;
        let refused = |text: String| SessionError::invalid("edit", text);
        self.edit_by(t, &Precondition::Version(base.clone()), m, |input| {
            let edited = accept(input, cells).map_err(refused)?;
            if edited.recalc.updated == 0 {
                return Err(SessionError::invalid(
                    "nothing_to_accept",
                    "no differing cell to accept: the values already match a recalculation",
                ));
            }
            Ok(EditStep::Package(Box::new(edited)))
        })
    }
}

#[cfg(test)]
#[path = "number_check_tests.rs"]
mod tests;
