//! The older binary formats: `.xls`, `.xlsb`, `.doc` and `.ppt`, and their passwords.

pub use amba_office::edit::{edit_locked_xls_at, edit_xls_at, edit_xlsb_at, EditedXls};
pub use amba_office::edit_pptx::{edit_locked_ppt_with, edit_ppt_with};
pub use amba_office::{doc, gate_bin, offcrypto, ppt, xls, xlsb};

use crate::OpenError;

/// Refuses `bytes` when they are of a format this build does not read.
pub fn readable(_: &[u8]) -> Result<(), OpenError> {
    Ok(())
}
