//! Workbooks for the PDF export.

use std::path::Path;

use rust_xlsxwriter::{Format, Workbook, XlsxError};

/// `Rows`: one column, a title in A1 and 300 data rows (301 rows in all).
pub fn rows_xlsx(path: &Path) -> Result<(), XlsxError> {
    let mut wb = Workbook::new();
    let ws = wb.add_worksheet();
    ws.set_name("Rows")?;
    ws.set_column_width(0, 30)?;
    ws.write_string_with_format(0, 0, "Tiêu đề QA lặp lại", &Format::new().set_bold())?;
    for r in 1..=300u32 {
        ws.write_string(r, 0, format!("Dòng số {r:03}"))?;
    }
    wb.save(path)
}

/// `BCTC`: landscape A4 with the footer `Trang &P/&N`, an accounting negative and 90 rows
/// (three landscape pages at 100 %).
pub fn bctc_print_xlsx(path: &Path) -> Result<(), XlsxError> {
    let mut wb = Workbook::new();
    let ws = wb.add_worksheet();
    ws.set_name("BCTC")?;
    ws.set_landscape();
    ws.set_paper_size(9);
    ws.set_footer("&CTrang &P/&N");
    ws.set_column_width(0, 40)?;
    ws.set_column_width(1, 20)?;
    let acc = Format::new().set_num_format("#,##0;(#,##0);\"-\"");
    ws.write_string(0, 0, "Tiền và tương đương tiền")?;
    ws.write_number_with_format(0, 1, -1_234_567.0, &acc)?;
    for r in 1..90u32 {
        ws.write_string(r, 0, format!("Khoản mục {r}"))?;
        ws.write_number_with_format(r, 1, f64::from(r) * 1000.0, &acc)?;
    }
    wb.save(path)
}
