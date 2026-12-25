//! The plain grid of `x-number-input`.

use std::path::Path;

use rust_xlsxwriter::{Workbook, XlsxError};

/// `Grid`: 20 rows × 3 columns, each cell holds `R<row><col>` (`R11A`, `R3C`).
pub fn grid_xlsx(path: &Path) -> Result<(), XlsxError> {
    let mut wb = Workbook::new();
    let ws = wb.add_worksheet();
    ws.set_name("Grid")?;
    for r in 0..20u32 {
        for (c, l) in ["A", "B", "C"].iter().enumerate() {
            ws.write_string(r, c as u16, format!("R{}{l}", r + 1))?;
        }
    }
    wb.save(path)
}
