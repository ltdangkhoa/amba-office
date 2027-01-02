//! The workbooks of the scenarios about ranges: sort and filter, freeze, replace, the number check, cells that move.

use std::path::Path;

use rust_xlsxwriter::{ConditionalFormatCell, ConditionalFormatCellRule, ConditionalFormatIconSet, ConditionalFormatIconType, ExcelDateTime, Format, Formula, Note, Table, TableColumn, TableFunction, Url, Workbook, XlsxError};

/// Sort and AutoFilter (`x-sort-filter`). Sheet `BCTC`, header A1:F1 (Mã
/// số, Chỉ tiêu, Nhóm, Năm nay, Năm trước, Chênh lệch), rows 2–6 with `Chênh lệch` =
/// `Dn-En`; H1 = `D2` points into the block from outside it.
pub fn sort_filter_xlsx(path: &Path) -> Result<(), XlsxError> {
    let mut wb = Workbook::new();
    let s = wb.add_worksheet().set_name("BCTC")?;
    let bold = Format::new().set_bold();
    let money = Format::new().set_num_format("#,##0");
    for (c, head) in ["Mã số", "Chỉ tiêu", "Nhóm", "Năm nay", "Năm trước", "Chênh lệch"].iter().enumerate() {
        s.write_string_with_format(0, c as u16, *head, &bold)?;
    }
    let rows = [
        ("110", "Tiền", "Tài sản", 500.0, 400.0),
        ("120", "Đầu tư tài chính", "Tài sản", 300.0, 350.0),
        ("130", "Phải thu", "Tài sản", 800.0, 600.0),
        ("310", "Nợ ngắn hạn", "Nguồn vốn", 700.0, 650.0),
        ("410", "Vốn chủ sở hữu", "Nguồn vốn", 900.0, 700.0),
    ];
    for (i, (code, name, group, now, before)) in rows.iter().enumerate() {
        let r = i as u32 + 1;
        s.write_string(r, 0, *code)?;
        s.write_string(r, 1, *name)?;
        s.write_string(r, 2, *group)?;
        s.write_number_with_format(r, 3, *now, &money)?;
        s.write_number_with_format(r, 4, *before, &money)?;
        s.write_formula_with_format(r, 5, Formula::new(format!("=D{0}-E{0}", r + 1)).set_result(format!("{}", now - before)), &money)?;
    }
    s.write_formula(0, 7, Formula::new("=D2").set_result("500"))?;
    s.set_column_width(1, 22)?;
    s.set_column_width(2, 14)?;
    wb.save(path)
}

/// Number filters, the cross-column list and objects that move on sort (`x-sort-filter-2`).
/// Sheet `Sổ chi`, header A1:E1 (Mã, Diễn giải, Số tiền, Ngày, Nhóm), rows 2–7; A3 links to
/// a contract and B3 has a note.
pub fn sort_filter2_xlsx(path: &Path) -> Result<(), XlsxError> {
    let mut wb = Workbook::new();
    let s = wb.add_worksheet().set_name("Sổ chi")?;
    let bold = Format::new().set_bold();
    let money = Format::new().set_num_format("#,##0");
    let day = Format::new().set_num_format("dd/mm/yyyy");
    for (c, head) in ["Mã", "Diễn giải", "Số tiền", "Ngày", "Nhóm"].iter().enumerate() {
        s.write_string_with_format(0, c as u16, *head, &bold)?;
    }
    let rows = [
        ("C01", "Văn phòng phẩm", 500.0, 3, "Chi phí"),
        ("C02", "Thuê nhà", 12000.0, 5, "Chi phí"),
        ("T01", "Bán hàng", 3500.0, 8, "Doanh thu"),
        ("C03", "Điện nước", 800.0, 12, "Chi phí"),
        ("T02", "Dịch vụ", 1500.0, 15, "Doanh thu"),
        ("C04", "Tiếp khách", 1000.0, 20, "Chi phí"),
    ];
    for (i, (code, text, amount, d, group)) in rows.iter().enumerate() {
        let r = i as u32 + 1;
        if *code == "C02" {
            s.write_url(r, 0, Url::new("https://example.com/hop-dong-c02").set_text(*code))?;
        } else {
            s.write_string(r, 0, *code)?;
        }
        s.write_string(r, 1, *text)?;
        s.write_number_with_format(r, 2, *amount, &money)?;
        s.write_datetime_with_format(r, 3, ExcelDateTime::from_ymd(2026, 10, *d)?, &day)?;
        s.write_string(r, 4, *group)?;
    }
    s.insert_note(2, 1, &Note::new("Hợp đồng thuê 2026").set_author("Kế toán"))?;
    s.set_column_width(1, 20)?;
    s.set_column_width(3, 12)?;
    s.set_column_width(4, 12)?;
    wb.save(path)
}

/// Colours in a filter column (`x-filter-colors`). Sheet `Công nợ`, header A1:B1 (Khách, Nợ), rows
/// 2-7: yellow in the rows 2 and 4, over 50 yellow by a conditional format (row 3), a red text in row
/// 5, plain in the rows 6 and 7.
pub fn filter_colors_xlsx(path: &Path) -> Result<(), XlsxError> {
    let mut wb = Workbook::new();
    let s = wb.add_worksheet().set_name("Công nợ")?;
    let bold = Format::new().set_bold();
    let plain = Format::new();
    let yellow = Format::new().set_background_color(0xFFFF00);
    let red = Format::new().set_font_color(0xFF0000);
    s.write_string_with_format(0, 0, "Khách", &bold)?;
    s.write_string_with_format(0, 1, "Nợ", &bold)?;
    let rows = [(10.0, &yellow), (60.0, &plain), (20.0, &yellow), (30.0, &red), (40.0, &plain), (45.0, &plain)];
    for (i, (amount, format)) in rows.into_iter().enumerate() {
        let r = i as u32 + 1;
        s.write_string(r, 0, format!("K{r}"))?;
        s.write_number_with_format(r, 1, amount, format)?;
    }
    let over = ConditionalFormatCell::new()
        .set_rule(ConditionalFormatCellRule::GreaterThan(50))
        .set_format(&yellow);
    s.add_conditional_format(1, 1, 6, 1, &over)?;
    wb.save(path)
}

/// Icons in a filter column (`x-filter-colors`). Sheet `Điểm`, header A1:B1 (Khách, Điểm), rows 2-7 with a
/// traffic light by each Điểm: green in the rows 4 and 7, under a filter.
pub fn filter_icons_xlsx(path: &Path) -> Result<(), XlsxError> {
    let mut wb = Workbook::new();
    let s = wb.add_worksheet().set_name("Điểm")?;
    let bold = Format::new().set_bold();
    s.write_string_with_format(0, 0, "Khách", &bold)?;
    s.write_string_with_format(0, 1, "Điểm", &bold)?;
    for (r, score) in (1..).zip([10.0, 50.0, 90.0, 20.0, 60.0, 95.0]) {
        s.write_string(r, 0, format!("K{r}"))?;
        s.write_number(r, 1, score)?;
    }
    let lights = ConditionalFormatIconSet::new().set_icon_type(ConditionalFormatIconType::ThreeTrafficLights);
    s.add_conditional_format(1, 1, 6, 1, &lights)?;
    s.autofilter(0, 0, 6, 1)?;
    wb.save(path)
}

/// Dates of two years in a filter column (`x-filter-dates`). Sheet `Nhật ký`, header A1:B1
/// (Ngày, Việc), rows 2-7: 30/12/2025, 05/01, 20/01, 03/10 and 03/10 14:30 of 2026, and the
/// text "chưa rõ".
pub fn filter_dates_xlsx(path: &Path) -> Result<(), XlsxError> {
    let mut wb = Workbook::new();
    let s = wb.add_worksheet().set_name("Nhật ký")?;
    let bold = Format::new().set_bold();
    let day = Format::new().set_num_format("dd/mm/yyyy");
    s.write_string_with_format(0, 0, "Ngày", &bold)?;
    s.write_string_with_format(0, 1, "Việc", &bold)?;
    let days = [(2025, 12, 30), (2026, 1, 5), (2026, 1, 20), (2026, 10, 3), (2026, 10, 3)];
    for (i, (y, m, d)) in days.into_iter().enumerate() {
        let r = i as u32 + 1;
        let mut at = ExcelDateTime::from_ymd(y, m, d)?;
        if r == 5 {
            at = at.and_hms(14, 30, 0)?;
        }
        s.write_datetime_with_format(r, 0, at, &day)?;
        s.write_string(r, 1, format!("v{r}"))?;
    }
    s.write_string(6, 0, "chưa rõ")?;
    s.write_string(6, 1, "v6")?;
    s.set_column_width(0, 14)?;
    wb.save(path)
}

/// Case and space variants in a filter column (`x-sort-filter2-5`). Sheet
/// `Hãng`, header A1:B1 (Hãng, Mã), rows 2-8: Hãng holds "Cola", "Cola ", "COLA", "3STAR",
/// "3Star", an empty cell and "   " (blanks); Mã holds m1..m7.
pub fn filter_variants_xlsx(path: &Path) -> Result<(), XlsxError> {
    let mut wb = Workbook::new();
    let s = wb.add_worksheet().set_name("Hãng")?;
    let bold = Format::new().set_bold();
    s.write_string_with_format(0, 0, "Hãng", &bold)?;
    s.write_string_with_format(0, 1, "Mã", &bold)?;
    for (i, brand) in ["Cola", "Cola ", "COLA", "3STAR", "3Star", "", "   "].iter().enumerate() {
        let r = i as u32 + 1;
        if !brand.is_empty() {
            s.write_string(r, 0, *brand)?;
        }
        s.write_string(r, 1, format!("m{}", i + 1))?;
    }
    wb.save(path)
}

/// Freeze panes and zoom (`x-freeze-zoom`, `x-zoom-anchor`). Sheet `Lưới`, 120 rows × 40
/// columns (A–AN), nothing frozen; every cell reads `R<row>C<column letters>` so a check can
/// tell which cell is under a screen position.
pub fn freeze_xlsx(path: &Path) -> Result<(), XlsxError> {
    let mut wb = Workbook::new();
    let s = wb.add_worksheet().set_name("Lưới")?;
    for r in 0..120u32 {
        for c in 0..40u16 {
            let col = if c < 26 { ((b'A' + c as u8) as char).to_string() } else { format!("A{}", (b'A' + (c - 26) as u8) as char) };
            s.write_string(r, c, format!("R{}C{}", r + 1, col))?;
        }
    }
    wb.save(path)
}

/// Find and replace (`x-replace`). Sheet `Bảng`, header A1:C1 (Mã, Tên, Số dư), rows 2-6:
/// Tên holds "Tiền mặt", "Tiền gửi", "Phải thu", "Tiền vay", "Hàng tồn", Số dư 100..500;
/// D2 = `SUM(C2:C6)` (1500) and E2 = `C2*2` (200).
pub fn replace_xlsx(path: &Path) -> Result<(), XlsxError> {
    let mut wb = Workbook::new();
    let s = wb.add_worksheet().set_name("Bảng")?;
    let bold = Format::new().set_bold();
    let money = Format::new().set_num_format("#,##0");
    for (c, head) in ["Mã", "Tên", "Số dư", "Tổng", "Gấp đôi"]
        .iter()
        .enumerate()
    {
        s.write_string_with_format(0, c as u16, *head, &bold)?;
    }
    let rows = [
        ("111", "Tiền mặt"),
        ("112", "Tiền gửi"),
        ("131", "Phải thu"),
        ("341", "Tiền vay"),
        ("156", "Hàng tồn"),
    ];
    for (i, (code, name)) in rows.iter().enumerate() {
        let r = i as u32 + 1;
        s.write_string(r, 0, *code)?;
        s.write_string(r, 1, *name)?;
        s.write_number_with_format(r, 2, f64::from(i as u32 + 1) * 100.0, &money)?;
    }
    s.write_formula_with_format(1, 3, Formula::new("=SUM(C2:C6)").set_result("1500"), &money)?;
    s.write_formula_with_format(1, 4, Formula::new("=C2*2").set_result("200"), &money)?;
    s.set_column_width(1, 18)?;
    wb.save(path)
}

/// Cells that move, and formulas (`x-parity-2`): sheet `Dữ liệu` with A1:A6 = 1..6, B1:B6 = 10..60,
/// C1 `=SUM(A1:A6)`, C2 `=A3*2`, D1 `=A4`, the merge E2:F2 (two columns, so a shift of E1 alone
/// cuts it), J1:J6 = 1..6 (K and L stay empty), and a table on H10:I12 (header Tên, Số), below
/// the data rows so the shifts of rows 1–6 leave it alone.
pub fn parity2_xlsx(path: &Path) -> Result<(), XlsxError> {
    let mut wb = Workbook::new();
    let s = wb.add_worksheet().set_name("Dữ liệu")?;
    for r in 0..6u32 {
        let n = f64::from(r + 1);
        s.write_number(r, 0, n)?;
        s.write_number(r, 1, n * 10.0)?;
        s.write_number(r, 9, n)?;
    }
    s.write_formula(0, 2, "=SUM(A1:A6)")?;
    s.write_formula(1, 2, "=A3*2")?;
    s.write_formula(0, 3, "=A4")?;
    s.merge_range(1, 4, 1, 5, "Gộp", &Format::new())?;
    s.write_string(9, 7, "Tên")?;
    s.write_string(9, 8, "Số")?;
    for r in 1..3u32 {
        s.write_string(9 + r, 7, format!("Mục {r}").as_str())?;
        s.write_number(9 + r, 8, f64::from(r))?;
    }
    s.add_table(9, 7, 11, 8, &Table::new())?;
    wb.save(path)
}

/// A table with totals (`x-parity-shift-table`, `x-parity-whole`), shaped like the office crate's `sales_ledger.xlsx`:
/// sheet `Ledger`, the table `SalesTbl` on A1:F202 (Date, Region, Product, Qty, Unit price,
/// Amount; rows 2–201 data, row 202 its totals row: `Total` under Product, sums under Qty and
/// Amount; Amount the calculated column `SalesTbl[[#This Row],[Qty]]*SalesTbl[[#This Row],[Unit price]]`); sheet `Analysis`, B1
/// `=SUM(SalesTbl[Amount])`. The used extent ends with the table (F202): a selection of its whole
/// height or width is still cells, not entire columns or rows. Sheet `Bare`
/// (step `p6-ref-qty`): the table `BareTbl` on A1:C4 (Qty, Unit price, Amount), Amount
/// the calculated column `[@Qty]*[@[Unit price]]`, which rust_xlsxwriter writes as
/// `[[#This Row],Qty]*[[#This Row],[Unit price]]`.
pub fn parity5_xlsx(path: &Path) -> Result<(), XlsxError> {
    let mut wb = Workbook::new();
    let s = wb.add_worksheet().set_name("Ledger")?;
    let date = Format::new().set_num_format("dd/mm/yyyy");
    let regions = ["Bắc", "Trung", "Nam"];
    let products = ["Cam", "Táo", "Lê", "Nho"];
    let mut total = 0.0;
    for r in 1..=200u32 {
        let (qty, price) = (f64::from(r % 7 + 1), f64::from(r % 5 + 1) * 10.0);
        total += qty * price;
        s.write_number_with_format(r, 0, 46000.0 + f64::from(r), &date)?;
        s.write_string(r, 1, regions[r as usize % 3])?;
        s.write_string(r, 2, products[r as usize % 4])?;
        s.write_number(r, 3, qty)?;
        s.write_number(r, 4, price)?;
    }
    let columns = [
        TableColumn::new().set_header("Date"),
        TableColumn::new().set_header("Region"),
        TableColumn::new().set_header("Product").set_total_label("Total"),
        TableColumn::new().set_header("Qty").set_total_function(TableFunction::Sum),
        TableColumn::new().set_header("Unit price"),
        TableColumn::new()
            .set_header("Amount")
            // Qualified, as spreadsheet programs write it (and the crate's corpus has it): rust_xlsxwriter turns
            // `[@Qty]` into `[[#This Row],Qty]`, which a deleted Qty column leaves unchanged.
            .set_formula(Formula::new("SalesTbl[[#This Row],[Qty]]*SalesTbl[[#This Row],[Unit price]]"))
            .set_total_function(TableFunction::Sum),
    ];
    let table = Table::new().set_name("SalesTbl").set_total_row(true).set_columns(&columns);
    s.add_table(0, 0, 201, 5, &table)?;
    let a = wb.add_worksheet().set_name("Analysis")?;
    a.write_string(0, 0, "Doanh thu")?;
    a.write_formula(0, 1, Formula::new("=SUM(SalesTbl[Amount])").set_result(total.to_string()))?;
    let b = wb.add_worksheet().set_name("Bare")?;
    for r in 1..=3u32 {
        b.write_number(r, 0, f64::from(r))?;
        b.write_number(r, 1, 10.0)?;
    }
    let bare = [
        TableColumn::new().set_header("Qty"),
        TableColumn::new().set_header("Unit price"),
        TableColumn::new().set_header("Amount").set_formula(Formula::new("[@Qty]*[@[Unit price]]")),
    ];
    b.add_table(0, 0, 3, 2, &Table::new().set_name("BareTbl").set_columns(&bare))?;
    wb.save(path)
}

/// One replace of 100,000 cells (`x-replace-all-100k`): sheet `Bảng`, A1:A100000 all read `QA`
/// (about 0.9 MB; under the cap `MAX_REPLACE_CELLS`, 1,000,000).
pub fn replace_100k_xlsx(path: &Path) -> Result<(), XlsxError> {
    let mut wb = Workbook::new();
    let s = wb.add_worksheet().set_name("Bảng")?;
    for r in 0..100_000u32 {
        s.write_string(r, 0, "QA")?;
    }
    wb.save(path)
}

/// The number check (`x-kiemso`): sheet "BCĐKT" with amounts in C2:D6 and formulas whose saved
/// results were typed by hand: three stale (C7 total, E3 difference, F2 label text), E4 within
/// 0.005 of its value, F3 an unsupported function (`FTEST`) the check cannot compute.
pub fn kiemso_xlsx(path: &Path) -> Result<(), XlsxError> {
    let mut wb = Workbook::new();
    let s = wb.add_worksheet().set_name("BCĐKT")?;
    let bold = Format::new().set_bold();
    let money = Format::new().set_num_format("#,##0");
    for (c, head) in ["Mã", "Chỉ tiêu", "Năm nay", "Năm trước", "Chênh lệch", "Ghi chú"].iter().enumerate() {
        s.write_string_with_format(0, c as u16, *head, &bold)?;
    }
    let rows = [
        ("111", "Tiền mặt", 1_200_000.0, 1_000_000.0),
        ("112", "Tiền gửi", 350_000.0, 300_000.0),
        ("131", "Phải thu", 800_000.0, 750_000.0),
        ("156", "Hàng tồn", 450_000.0, 500_000.0),
        ("211", "Tài sản cố định", 200_000.0, 250_000.0),
    ];
    for (i, (code, name, now, before)) in rows.iter().enumerate() {
        let r = i as u32 + 1;
        s.write_string(r, 0, *code)?;
        s.write_string(r, 1, *name)?;
        s.write_number_with_format(r, 2, *now, &money)?;
        s.write_number_with_format(r, 3, *before, &money)?;
    }
    s.write_string_with_format(6, 1, "Tổng tài sản", &bold)?;
    let f = |text: &str, cached: &str| Formula::new(text).set_result(cached);
    s.write_formula_with_format(6, 2, f("=SUM(C2:C6)", "2900000"), &money)?;
    s.write_formula_with_format(6, 3, f("=SUM(D2:D6)", "2800000"), &money)?;
    s.write_formula_with_format(1, 4, f("=C2-D2", "200000"), &money)?;
    s.write_formula_with_format(2, 4, f("=C3-D3", "0"), &money)?;
    s.write_formula(3, 4, f("=C4/D4", "1.07"))?;
    s.write_formula(1, 5, f("=B2&\" (\"&A2&\")\"", "Tiền"))?;
    s.write_formula(2, 5, f("=FTEST(A3,A2:A6,B2:B6)", "Tiền gửi"))?;
    s.set_column_width(1, 18)?;
    s.set_column_width(5, 18)?;
    wb.save(path)
}
