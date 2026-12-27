//! Older and binary spreadsheets (`.xls` BIFF8, `.xlsb` BIFF12, `.ods` OpenDocument) converted
//! to an xlsx package in memory, so every reader opens them like any xlsx. The file on disk is
//! never changed here. Without the feature `legacy` only `.ods` is; the others are refused with the code
//! `legacy_not_in_build`.

use std::path::Path;

use amba_office::xlsx::read::Workbook;

use crate::older::{xls, xlsb};
use crate::OpenError;

/// Extensions the converter handles (lower case, no dot).
pub fn is_legacy(ext: &str) -> bool {
    ext.eq_ignore_ascii_case("xls")
        || ext.eq_ignore_ascii_case("xlsb")
        || ext.eq_ignore_ascii_case("ods")
}

/// The xlsx package of a legacy file. A password-protected `.xls` or `.xlsb` opens with the key of
/// [`crate::unlock`].
pub fn to_xlsx(ext: &str, bytes: &[u8]) -> Result<Vec<u8>, OpenError> {
    convert(ext, bytes).map(|c| c.0)
}

/// The xlsx package and whether the conversion lost macros (`.xls`, `.xlsb`).
pub fn convert(ext: &str, bytes: &[u8]) -> Result<(Vec<u8>, bool), OpenError> {
    let package = crate::unlock::package_in(bytes)?;
    let bytes = package.as_ref();
    if ext.eq_ignore_ascii_case("xlsb") {
        let c = xlsb::convert(bytes).map_err(|e| OpenError::refused(e.code(), &e))?;
        Ok((c.xlsx, c.report.macros_dropped))
    } else if ext.eq_ignore_ascii_case("ods") {
        let c = amba_office::ods::convert(bytes).map_err(|e| OpenError::refused(e.code(), &e))?;
        whole(&c.report)?;
        Ok((c.xlsx, false))
    } else {
        let plain = crate::unlock::plain(bytes)?;
        let c = xls::convert(&plain).map_err(|e| OpenError::refused(e.code(), &e))?;
        Ok((c.xlsx, c.report.macros_dropped))
    }
}

/// A converted `.ods` without its last cells or sheets is not opened: nobody would see what is missing.
fn whole(report: &amba_office::ods::Report) -> Result<(), OpenError> {
    match report.truncated {
        true => Err(OpenError::refused(
            "ods_too_large",
            "the spreadsheet has more cells than can be opened",
        )),
        false => Ok(()),
    }
}

/// A legacy file read from disk and converted.
pub fn read_xlsx(path: &Path) -> Result<Vec<u8>, OpenError> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default();
    let bytes = crate::seen::read(path).map_err(|e| OpenError::Unreadable(e.to_string()))?;
    to_xlsx(ext, &bytes)
}

/// A legacy file opened as a workbook of the xlsx reader.
pub fn open(path: &Path) -> Result<Workbook, OpenError> {
    Workbook::from_bytes(read_xlsx(path)?).map_err(|e| OpenError::Unreadable(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::whole;

    #[test]
    fn a_file_with_cells_left_out_is_not_opened() {
        let mut report = amba_office::ods::Report::default();
        assert!(whole(&report).is_ok());
        report.truncated = true;
        assert_eq!(whole(&report).unwrap_err().code(), Some("ods_too_large"));
    }
}
