//! Synthetic workbook of the `x-hide-lines` scenario: a short list with a visible sum, and a sheet whose
//! first rows are hidden. Made-up names and numbers only.

use std::path::Path;

use rust_xlsxwriter::{Formula, Workbook, XlsxError};

/// `Bảng` has twelve rows, the numbers 1 to 11 in column B, row 5 of 30 points, column B of 20
/// characters, and the visible sum of B in D1. `Đầu ẩn` has five rows, of which the first two are hidden.
pub fn hide_lines_xlsx(path: &Path) -> Result<(), XlsxError> {
    let mut book = Workbook::new();
    let s = book.add_worksheet().set_name("Bảng")?;
    for (c, t) in ["Tên", "Số", "Ghi chú"].iter().enumerate() {
        s.write(0, c as u16, *t)?;
    }
    for r in 1..=11u32 {
        s.write(r, 0, format!("Dòng {}", r + 1))?;
        s.write(r, 1, r)?;
        s.write(r, 2, "x")?;
    }
    s.set_row_height(4, 30)?;
    s.set_column_width(1, 20)?;
    let sum = Formula::new("SUBTOTAL(109,B2:B12)").set_result("66");
    s.write(0, 3, sum)?;
    let s = book.add_worksheet().set_name("Đầu ẩn")?;
    for r in 0..5u32 {
        s.write(r, 0, format!("Hàng {}", r + 1))?;
    }
    s.set_row_hidden(0)?;
    s.set_row_hidden(1)?;
    book.save(path)
}
