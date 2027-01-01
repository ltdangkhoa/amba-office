//! Synthetic workbook of the `x-number-text` scenario: numbers that are stored as text, a sum that leaves
//! them out, and one that the file says to ignore. Made-up codes only.

use std::path::Path;

use rust_xlsxwriter::{Format, Formula, IgnoreError, Workbook, XlsxError};

/// `Mã` has a header in A1, the texts `0042`, `15` and `x` and the number 7 in A2:A5, of which A2 has the
/// format of texts, their sum in B1, and in C2 the text `99`, which the file ignores.
pub fn number_text_xlsx(path: &Path) -> Result<(), XlsxError> {
    let mut book = Workbook::new();
    let s = book.add_worksheet().set_name("Mã")?;
    s.write(0, 0, "Mã số")?;
    s.write_with_format(1, 0, "0042", &Format::new().set_num_format("@"))?;
    s.write(2, 0, "15")?;
    s.write(3, 0, "x")?;
    s.write(4, 0, 7)?;
    s.write(0, 1, Formula::new("SUM(A2:A5)").set_result("7"))?;
    s.write(1, 2, "99")?;
    s.ignore_error(1, 2, IgnoreError::NumberStoredAsText)?;
    book.save(path)
}
