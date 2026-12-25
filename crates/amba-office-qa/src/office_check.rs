//! Reads back a file a scenario wrote: what the app's verifier says of the package, then a
//! fresh engine read (not the viewer's cache) of the probed cells' formats, borders and merges.

use std::path::Path;

use amba_office::numfmt::Locale;
use amba_office::xlsx::format::{cell_format, CellFormat};
use amba_office::xlsx::style_table::Border;
use amba_office::xlsx::view::{CellRange, ViewWorkbook};
use serde::{Deserialize, Serialize};

/// A cell to read back, 0-based.
#[derive(Debug, Clone, Deserialize)]
pub struct CellProbe {
    pub sheet: String,
    pub row: u32,
    pub col: u32,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProbedCell {
    pub sheet: String,
    pub row: u32,
    pub col: u32,
    /// The format bar's readout of the cell, from the file on disk.
    pub format: Option<CellFormatOut>,
    pub border: Option<Border>,
    pub error: Option<String>,
}

/// [`CellFormat`] without the style picker's list.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CellFormatOut {
    pub font_name: String,
    pub font_size: f64,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub h_align: amba_office::xlsx::style_table::HAlign,
    pub fill: Option<String>,
    pub font_color: Option<String>,
    pub num_format: String,
    pub number_kind: String,
    pub merged: Option<CellRange>,
    pub cell_style: Option<String>,
}

impl From<CellFormat> for CellFormatOut {
    fn from(f: CellFormat) -> Self {
        Self {
            font_name: f.font_name,
            font_size: f.font_size,
            bold: f.bold,
            italic: f.italic,
            underline: f.underline,
            h_align: f.h_align,
            fill: f.fill,
            font_color: f.font_color,
            num_format: f.num_format,
            number_kind: f.number_kind.to_string(),
            merged: f.merged,
            cell_style: f.cell_style,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OfficeCheck {
    /// Verifier problems (malformed XML, broken relationships, reader failures); empty = valid.
    pub problems: Vec<String>,
    pub notes: Vec<String>,
    pub cells: Vec<ProbedCell>,
    /// Merged ranges per probed sheet.
    pub merges: Vec<(String, Vec<CellRange>)>,
}

/// Checks the file at `path`. `verify` is the app's verifier: the problems and the notes of a
/// package. Cells are read of an `.xlsx` only.
pub fn check(path: &Path, probes: &[CellProbe], verify: impl FnOnce(&[u8]) -> (Vec<String>, Vec<String>)) -> Result<OfficeCheck, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("qa: cannot read {}: {e}", path.display()))?;
    let (problems, notes) = verify(&bytes);
    let mut out = OfficeCheck { problems, notes, cells: vec![], merges: vec![] };
    let xlsx = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("xlsx"));
    if !xlsx || probes.is_empty() {
        return Ok(out);
    }
    let wb = ViewWorkbook::from_bytes(bytes)?;
    let table = wb.style_table(Locale::EnUs)?;
    for p in probes {
        let mut cell = ProbedCell { sheet: p.sheet.clone(), row: p.row, col: p.col, format: None, border: None, error: None };
        match (wb.sheet(&p.sheet), cell_format(&wb, &p.sheet, p.row, p.col, Locale::EnUs)) {
            (Ok(s), Ok(f)) => {
                cell.format = Some(f.into());
                cell.border = Some(table.style(s.cell(p.row, p.col).map(|c| c.style).unwrap_or(0)).border);
                if !out.merges.iter().any(|(n, _)| n == &p.sheet) {
                    out.merges.push((p.sheet.clone(), s.merges().to_vec()));
                }
            }
            (Err(e), _) | (_, Err(e)) => cell.error = Some(e.to_string()),
        }
        out.cells.push(cell);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_book_is_read_back_with_what_the_verifier_says() {
        let dir = std::env::temp_dir().join(format!("amba-qa-readback-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("Book.XLSX");
        crate::fixtures::write("bctc-xlsx", &path).unwrap().unwrap();
        let probe = |sheet: &str| CellProbe { sheet: sheet.into(), row: 1, col: 2 };
        let r = check(&path, &[probe("CĐKT"), probe("none")], |b| (vec![format!("{} bytes", b.len())], vec!["note".into()])).unwrap();
        assert_eq!((r.problems, r.notes), (vec![format!("{} bytes", std::fs::metadata(&path).unwrap().len())], vec!["note".to_string()]));
        assert_eq!(r.cells[0].format.as_ref().unwrap().num_format, "#,##0");
        assert!(r.cells[1].format.is_none() && r.cells[1].error.is_some());
        assert_eq!(r.merges, vec![("CĐKT".to_string(), vec![])]);
        let text = dir.join("a.docx");
        std::fs::write(&text, "x").unwrap();
        assert!(check(&text, &[probe("CĐKT")], |_| (vec![], vec![])).unwrap().cells.is_empty());
        assert!(check(&dir.join("none.xlsx"), &[], |_| (vec![], vec![])).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
