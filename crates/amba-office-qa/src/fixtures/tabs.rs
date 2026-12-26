//! The workbooks of the sheet tab bar (`x2d-sheets`) of cut and paste (`x-cut-refs`) and of
//! inserted cells (`x-parity-shift`).

use std::path::Path;

use rust_xlsxwriter::{Chart, ChartType, ConditionalFormatFormula, DataValidation, DataValidationErrorStyle, DataValidationRule, Format, Formula, Note, Table, TableColumn, Url, Workbook, XlsxError};

/// `Sheet1` (values A1:A3, print titles), `Sheet2` (formulas, a list validation, a conditional
/// format and a chart on Sheet1), `Sheet3`; the name `Total` points at Sheet1's values.
pub fn sheets_xlsx(path: &Path) -> Result<(), XlsxError> {
    let mut wb = Workbook::new();
    let s1 = wb.add_worksheet().set_name("Sheet1")?;
    s1.write_string(0, 1, "Doanh thu")?;
    for r in 0..3u32 {
        s1.write_number(r, 0, f64::from(r + 1) * 10.0)?;
    }
    s1.set_repeat_rows(0, 0)?;
    let s2 = wb.add_worksheet().set_name("Sheet2")?;
    s2.write_formula(0, 0, "=Sheet1!A1*2")?;
    s2.write_formula(1, 0, "=SUM(Sheet1!A1:A3)")?;
    s2.add_data_validation(0, 1, 0, 1, &DataValidation::new().allow_list_formula(Formula::new("=Sheet1!$A$1:$A$3")))?;
    s2.add_conditional_format(0, 2, 2, 2, &ConditionalFormatFormula::new().set_rule("=Sheet1!$A$1>0").set_format(Format::new().set_bold()))?;
    let mut chart = Chart::new(ChartType::Column);
    chart.add_series().set_values("Sheet1!$A$1:$A$3");
    s2.insert_chart(4, 3, &chart)?;
    let s3 = wb.add_worksheet().set_name("Sheet3")?;
    s3.write_string(0, 0, "Ghi chú")?;
    wb.define_name("Total", "=Sheet1!$A$1:$A$3")?;
    wb.save(path)
}

/// Fifteen sheets `Tháng 1` … `Tháng 15`, each with enough rows and columns to scroll.
pub fn sheets15_xlsx(path: &Path) -> Result<(), XlsxError> {
    let mut wb = Workbook::new();
    for i in 1..=15u32 {
        let ws = wb.add_worksheet().set_name(format!("Tháng {i}"))?;
        for r in 0..120u32 {
            for c in 0..30u16 {
                ws.write_number(r, c, f64::from(i * 1000 + r) + f64::from(c) / 100.0)?;
            }
        }
    }
    wb.save(path)
}

/// Hidden sheets (`x2d-sheets`): `Sheet1`, `Sheet2`, `Ẩn` (hidden) and `Macro`
/// (very hidden: only code shows it in Excel, so the app neither lists nor unhides it).
pub fn sheets_hidden_xlsx(path: &Path) -> Result<(), XlsxError> {
    let mut wb = Workbook::new();
    wb.add_worksheet().set_name("Sheet1")?.write_string(0, 0, "Trang chính")?;
    wb.add_worksheet().set_name("Sheet2")?.write_number(0, 0, 1.0)?;
    let hidden = wb.add_worksheet().set_name("Ẩn")?;
    hidden.write_string(0, 0, "Ghi chú ẩn")?;
    hidden.set_hidden(true);
    let code = wb.add_worksheet().set_name("Macro")?;
    code.write_string(0, 0, "Dữ liệu macro")?;
    code.set_very_hidden(true);
    wb.save(path)
}

/// Saved on 15 March 2023 (day 45000) and not since: `A1 = TODAY()`, and on another sheet `A1`, the day
/// after it. `B1` of the first sheet is a plain text.
pub fn old_today_xlsx(path: &Path) -> Result<(), XlsxError> {
    let mut wb = Workbook::new();
    let s = wb.add_worksheet().set_name("Day")?;
    s.write_formula(0, 0, Formula::new("=TODAY()").set_result("45000"))?;
    s.write_string(0, 1, "plain")?;
    let t = wb.add_worksheet().set_name("Next")?;
    t.write_formula(0, 0, Formula::new("=Day!A1+1").set_result("45001"))?;
    wb.save(path)
}

/// Cut and paste re-points references (`x-cut-refs`). Sheet `Data`: amounts 100–500 in B2:B6
/// (row 4 hidden by hand), `C2 = B2*2`, `C7 = SUM(B2:B6)`; sheet `Tổng`: `A1 = SUM(Data!B2:B3)`,
/// `A2 = Data!B2`; the name `Tien` points at `Data!$B$2:$B$3`. Objects that move with a cut
///, on `Data`: J6:J8 = 1..3 with a format rule on J6:J10 (`J6>1`), a validation on
/// J6:J8, a note on J7 and a link on J8; a table on G1:H3; the array `{=J6:J7*2}` on E6:E7.
/// The mixed rule `$A10>B$9` on B10:C13 (see below).
pub fn cut_refs_xlsx(path: &Path) -> Result<(), XlsxError> {
    let mut wb = Workbook::new();
    let s = wb.add_worksheet().set_name("Data")?;
    s.write_string(0, 0, "Mã")?;
    s.write_string(0, 1, "Số tiền")?;
    for r in 1..6u32 {
        s.write_string(r, 0, format!("M{r}"))?;
        s.write_number(r, 1, f64::from(r) * 100.0)?;
    }
    s.write_formula(1, 2, Formula::new("=B2*2").set_result("200"))?;
    s.write_formula(6, 2, Formula::new("=SUM(B2:B6)").set_result("1500"))?;
    s.set_row_hidden(3)?;
    s.write_string(0, 9, "Điểm")?;
    let rule = ConditionalFormatFormula::new().set_rule("=J6>1").set_format(Format::new().set_bold());
    s.add_conditional_format(5, 9, 9, 9, &rule)?;
    s.add_data_validation(5, 9, 7, 9, &DataValidation::new().allow_whole_number(DataValidationRule::GreaterThan(0)))?;
    s.insert_note(6, 9, &Note::new("Kiểm tra lại").set_author("Kế toán"))?;
    s.write_url(7, 9, Url::new("https://example.com/diem").set_text("3"))?;
    s.write_number(5, 9, 1.0)?;
    s.write_number(6, 9, 2.0)?;
    s.write_number(7, 9, 3.0)?;
    s.write_string(0, 6, "Khóa")?;
    s.write_string(0, 7, "Giá trị")?;
    for (r, k) in [(1u32, "A"), (2, "B")] {
        s.write_string(r, 6, k)?;
        s.write_number(r, 7, f64::from(r))?;
    }
    s.add_table(0, 6, 2, 7, &Table::new())?;
    s.write_array_formula(5, 4, 6, 4, "=J6:J7*2")?;
    // A mixed-reference rule `$A10>B$9` (bold) on B10:C13 (zeros), A10:A13 = 1, 5,
    // 2, 6, B9 = 3, C9 = 4: B11:C11 and B13:C13 are bold.
    s.write_number(8, 1, 3.0)?;
    s.write_number(8, 2, 4.0)?;
    for (r, v) in [(9u32, 1.0), (10, 5.0), (11, 2.0), (12, 6.0)] {
        s.write_number(r, 0, v)?;
        s.write_number(r, 1, 0.0)?;
        s.write_number(r, 2, 0.0)?;
    }
    let mixed = ConditionalFormatFormula::new().set_rule("=$A10>B$9").set_format(Format::new().set_bold());
    s.add_conditional_format(9, 1, 12, 2, &mixed)?;
    let t = wb.add_worksheet().set_name("Tổng")?;
    t.write_formula(0, 0, Formula::new("=SUM(Data!B2:B3)").set_result("300"))?;
    t.write_formula(1, 0, Formula::new("=Data!B2").set_result("100"))?;
    wb.define_name("Tien", "=Data!$B$2:$B$3")?;
    wb.save(path)
}

/// For `x-parity-shift`: sheet `Dữ liệu`, one region per Insert / Delete cells
/// case, each in its own columns so a step's shift never cuts another region: the table
/// `Table1` on A1:B3 (header Tên, Số) with D1 `=SUM(Table1[Số])`; E2 bold `Đậm` over E3 plain
/// `Thường`; a column chart anchored F3:G6 (values in K10:K12); H3 `Ghi chú` (the scenario adds
/// a thread there); I1 a list rule `x,y` with the in-cell arrow hidden (`showDropDown="1"`) that
/// refuses other values (`stop`, own message).
pub fn parity4_xlsx(path: &Path) -> Result<(), XlsxError> {
    let mut wb = Workbook::new();
    let s = wb.add_worksheet().set_name("Dữ liệu")?;
    s.write_string(0, 0, "Tên")?;
    s.write_string(0, 1, "Số")?;
    for r in 1..3u32 {
        s.write_string(r, 0, format!("Mục {r}").as_str())?;
        s.write_number(r, 1, f64::from(r))?;
    }
    let columns = ["Tên", "Số"].map(|h| TableColumn::new().set_header(h));
    s.add_table(0, 0, 2, 1, &Table::new().set_columns(&columns))?;
    s.write_formula(0, 3, Formula::new("=SUM(Table1[Số])").set_result("3"))?;
    s.write_string_with_format(1, 4, "Đậm", &Format::new().set_bold())?;
    s.write_string(2, 4, "Thường")?;
    for r in 0..3u32 {
        s.write_number(9 + r, 10, f64::from(r + 1))?;
    }
    let mut chart = Chart::new(ChartType::Column);
    chart.add_series().set_values("='Dữ liệu'!$K$10:$K$12");
    // 120 × 72 px from F3 over 64 × 20 px cells: the anchor ends inside G6.
    chart.set_width(120).set_height(72);
    s.insert_chart(2, 5, &chart)?;
    s.write_string(2, 7, "Ghi chú")?;
    let hidden = DataValidation::new()
        .allow_list_strings(&["x", "y"])?
        .show_dropdown(false)
        .show_error_message(true)
        .set_error_style(DataValidationErrorStyle::Stop)
        .set_error_message("Chỉ nhập x hoặc y")?;
    s.add_data_validation(0, 8, 0, 8, &hidden)?;
    wb.save(path)
}
