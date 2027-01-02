//! The workbooks of the entry and formula scenarios.

use std::io::{Read, Write};
use std::path::Path;

use rust_xlsxwriter::{DataValidation, DataValidationErrorStyle, Format, FormatBorder, Formula, Workbook, XlsxError};
use zip::write::SimpleFileOptions;
use zip::{ZipArchive, ZipWriter};

/// Rows of the synthetic balance sheet: label, code, end of year, start of year. Holds a
/// negative (allowance) and zero amounts for the accounting format.
pub const BCTC_ROWS: &[(&str, u32, f64, f64)] = &[
    ("Tiền và các khoản tương đương tiền", 110, 1_500_000_000.0, 1_200_000_000.0),
    ("Đầu tư tài chính ngắn hạn", 120, 0.0, 250_000_000.0),
    ("Phải thu ngắn hạn của khách hàng", 131, 820_500_000.0, 640_000_000.0),
    ("Dự phòng phải thu ngắn hạn khó đòi", 137, -45_000_000.0, -30_000_000.0),
    ("Hàng tồn kho", 141, 2_310_000_000.0, 1_980_000_000.0),
    ("Tài sản ngắn hạn khác", 150, 125_000_000.0, 0.0),
];

/// `CĐKT`: header row 1, items rows 2–7, total row 8 (`=SUM`), columns A–D, Times New Roman
/// 12 and `#,##0` amounts like a BCTC export. A thin line under the header and above the total
/// are the "existing edges" a border preset must keep.
pub fn bctc_xlsx(path: &Path) -> Result<(), XlsxError> {
    let mut wb = Workbook::new();
    let ws = wb.add_worksheet();
    ws.set_name("CĐKT")?;
    let base = Format::new().set_font_name("Times New Roman").set_font_size(12);
    let header = base.clone().set_border_bottom(FormatBorder::Thin);
    let amount = base.clone().set_num_format("#,##0");
    let total_label = base.clone().set_border_top(FormatBorder::Thin);
    let total = amount.clone().set_border_top(FormatBorder::Thin);
    ws.set_column_width(0, 40)?;
    ws.set_column_width(1, 9)?;
    ws.set_column_width(2, 18)?;
    ws.set_column_width(3, 18)?;
    for (c, h) in ["Chỉ tiêu", "Mã số", "Số cuối năm", "Số đầu năm"].iter().enumerate() {
        ws.write_string_with_format(0, c as u16, *h, &header)?;
    }
    for (i, (label, code, end, start)) in BCTC_ROWS.iter().enumerate() {
        let r = i as u32 + 1;
        ws.write_string_with_format(r, 0, *label, &base)?;
        ws.write_number_with_format(r, 1, f64::from(*code), &base)?;
        ws.write_number_with_format(r, 2, *end, &amount)?;
        ws.write_number_with_format(r, 3, *start, &amount)?;
    }
    let last = BCTC_ROWS.len() as u32 + 1;
    let sum = |col: usize| BCTC_ROWS.iter().map(|r| if col == 2 { r.2 } else { r.3 }).sum::<f64>();
    ws.write_string_with_format(last, 0, "Tổng cộng tài sản ngắn hạn", &total_label)?;
    ws.write_number_with_format(last, 1, 100.0, &total_label)?;
    ws.write_formula_with_format(last, 2, Formula::new(format!("=SUM(C2:C{last})")).set_result(sum(2).to_string()), &total)?;
    ws.write_formula_with_format(last, 3, Formula::new(format!("=SUM(D2:D{last})")).set_result(sum(3).to_string()), &total)?;
    wb.save(path)
}

/// Dynamic arrays across sheets (`x-spill-2`): sheet `Grid` (A1:C20 of `R1A`…) and sheet
/// `Sheet2`, whose A1 holds the dynamic array `=SEQUENCE(4)` already spilled (A1:A4 = 1…4).
pub fn spill2_xlsx(path: &Path) -> Result<(), XlsxError> {
    let mut wb = Workbook::new();
    let grid = wb.add_worksheet().set_name("Grid")?;
    for r in 0..20u32 {
        for (c, l) in ["A", "B", "C"].iter().enumerate() {
            grid.write_string(r, c as u16, format!("R{}{l}", r + 1))?;
        }
    }
    let src = wb.add_worksheet().set_name("Sheet2")?;
    src.write_dynamic_array_formula(0, 0, 3, 0, Formula::new("=SEQUENCE(4)").set_result("1"))?;
    for r in 1..4u32 {
        src.write_number(r, 0, f64::from(r + 1))?;
    }
    wb.save(path)
}

/// List validation (`x-dropdown`). Sheet `Nhập`, row 2 empty: A2 an inline list
/// `Đỏ,Xanh,Vàng` that refuses other values (`stop`, own message); B2 a range on `Danh mục`;
/// C2 a range on this sheet (H2:H4); D2 the defined name `Kho`; E2 the inline list `Có,Không`
/// that only warns (`warning`). F2 has no rule.
pub fn dropdown_xlsx(path: &Path) -> Result<(), XlsxError> {
    let mut wb = Workbook::new();
    let input = wb.add_worksheet().set_name("Nhập")?;
    for (c, head) in ["Màu", "Loại", "Mã", "Kho", "Duyệt", "Ghi chú"].iter().enumerate() {
        input.write_string(0, c as u16, *head)?;
    }
    input.set_column_width(0, 18)?;
    let stop = DataValidation::new()
        .allow_list_strings(&["Đỏ", "Xanh", "Vàng"])?
        .show_error_message(true)
        .set_error_style(DataValidationErrorStyle::Stop)
        .set_error_title("Giá trị không hợp lệ")?
        .set_error_message("Chỉ chọn Đỏ, Xanh hoặc Vàng")?;
    input.add_data_validation(1, 0, 20, 0, &stop)?;
    let other_sheet = DataValidation::new().allow_list_formula(Formula::new("='Danh mục'!$A$2:$A$4")).show_error_message(true);
    input.add_data_validation(1, 1, 20, 1, &other_sheet)?;
    let same_sheet = DataValidation::new().allow_list_formula(Formula::new("=$H$2:$H$4")).show_error_message(true);
    input.add_data_validation(1, 2, 20, 2, &same_sheet)?;
    let named = DataValidation::new().allow_list_formula(Formula::new("=Kho")).show_error_message(true);
    input.add_data_validation(1, 3, 20, 3, &named)?;
    let warn = DataValidation::new()
        .allow_list_strings(&["Có", "Không"])?
        .show_error_message(true)
        .set_error_style(DataValidationErrorStyle::Warning)
        .set_error_message("Nên chọn Có hoặc Không")?;
    input.add_data_validation(1, 4, 20, 4, &warn)?;
    for (r, v) in ["M-01", "M-02", "M-03"].iter().enumerate() {
        input.write_string(1 + r as u32, 7, *v)?;
    }
    let date = Format::new().set_num_format("dd/mm/yyyy");
    input.write_string(0, 6, "Ngày")?;
    input.write_blank(1, 6, &date)?;
    let dates = DataValidation::new().allow_list_formula(Formula::new("='Danh mục'!$E$2:$E$3")).show_error_message(true);
    input.add_data_validation(1, 6, 1, 6, &dates)?;
    let catalog = wb.add_worksheet().set_name("Danh mục")?;
    catalog.write_string(0, 0, "Loại")?;
    for (r, v) in ["Cam", "Táo", "Lê"].iter().enumerate() {
        catalog.write_string(1 + r as u32, 0, *v)?;
    }
    for (r, v) in ["Kho Hà Nội", "Kho Đà Nẵng"].iter().enumerate() {
        catalog.write_string(1 + r as u32, 2, *v)?;
    }
    // A list of dates: shown as dd/mm/yyyy in the dropdown, picking writes the date's number
    // into G2, which is formatted the same way (number format of the list).
    let date = Format::new().set_num_format("dd/mm/yyyy");
    catalog.write_number_with_format(1, 4, 46027.0, &date)?;
    catalog.write_number_with_format(2, 4, 46028.0, &date)?;
    wb.define_name("Kho", "='Danh mục'!$C$2:$C$3")?;
    wb.save(path)
}

/// A workbook whose list validation lives in the worksheet `extLst` (`x14:dataValidations`, what
/// Excel writes for a list on another sheet): sheet `Nhập` (A1 `Loại`, B1 `Màu`; B2:B20 take the
/// values of `Lists!$A$1:$A$5`, a second ext holds an x14 data bar and a
/// rule that makes what equals `Lists!$A$2` green), sheet `Lists`.
pub fn dropdown_x14_xlsx(path: &Path) -> Result<(), String> {
    let e = |e: XlsxError| e.to_string();
    let mut wb = Workbook::new();
    let input = wb.add_worksheet().set_name("Nhập").map_err(e)?;
    input.write_string(0, 0, "Loại").map_err(e)?;
    input.write_string(0, 1, "Màu").map_err(e)?;
    let lists = wb.add_worksheet().set_name("Lists").map_err(e)?;
    for (r, v) in ["Đỏ", "Xanh", "Vàng", "Tím", "Cam"].iter().enumerate() {
        lists.write_string(r as u32, 0, *v).map_err(e)?;
    }
    wb.save(path).map_err(e)?;
    let ext = concat!(
        r#"<extLst><ext uri="{CCE6A557-97BC-4b89-ADB6-D9C93CAAB3DF}" xmlns:x14="http://schemas.microsoft.com/office/spreadsheetml/2009/9/main">"#,
        r#"<x14:dataValidations xmlns:xm="http://schemas.microsoft.com/office/excel/2006/main" count="1">"#,
        r#"<x14:dataValidation type="list" allowBlank="1" showInputMessage="1" showErrorMessage="1" errorTitle="Giá trị không hợp lệ" error="Chỉ chọn màu trong danh sách">"#,
        r#"<x14:formula1><xm:f>Lists!$A$1:$A$5</xm:f></x14:formula1><xm:sqref>B2:B20</xm:sqref></x14:dataValidation></x14:dataValidations></ext>"#,
        r#"<ext uri="{78C0D931-6437-407d-A8EE-F0AAD7539E65}" xmlns:x14="http://schemas.microsoft.com/office/spreadsheetml/2009/9/main"><x14:conditionalFormattings xmlns:xm="http://schemas.microsoft.com/office/excel/2006/main">"#,
        r#"<x14:conditionalFormatting><x14:cfRule type="dataBar" id="{00000000-0000-0000-0000-000000000001}"><x14:dataBar/></x14:cfRule><xm:sqref>D1:D5</xm:sqref></x14:conditionalFormatting>"#,
        r#"<x14:conditionalFormatting><x14:cfRule type="expression" priority="1" id="{00000000-0000-0000-0000-000000000002}"><xm:f>$B2=Lists!$A$2</xm:f><x14:dxf><fill><patternFill><bgColor rgb="FF92D050"/></patternFill></fill></x14:dxf></x14:cfRule><xm:sqref>B2:B20</xm:sqref></x14:conditionalFormatting></x14:conditionalFormattings></ext></extLst>"#
    );
    patch_zip(path, |name, xml| {
        if name == "xl/worksheets/sheet1.xml" {
            xml.replace("</worksheet>", &format!("{ext}</worksheet>"))
        } else {
            xml
        }
    })
}

/// List validation alerts (Excel parity 1, `x-parity-list`). Sheet `Sheet1`, the inline list
/// `Đỏ,Xanh,Vàng` in three styles: B2 `stop` with "Ignore blank" off, its own title and text
/// (B2 holds Đỏ); C2 `warning` with its own text and no title; D2 `information`.
pub fn parity_list_xlsx(path: &Path) -> Result<(), XlsxError> {
    let mut wb = Workbook::new();
    let s = wb.add_worksheet().set_name("Sheet1")?;
    for (c, head) in ["Mục", "Dừng", "Cảnh báo", "Thông tin"].iter().enumerate() {
        s.write_string(0, c as u16, *head)?;
    }
    let items = ["Đỏ", "Xanh", "Vàng"];
    let stop = DataValidation::new()
        .allow_list_strings(&items)?
        .ignore_blank(false)
        .show_error_message(true)
        .set_error_style(DataValidationErrorStyle::Stop)
        .set_error_title("Màu không hợp lệ")?
        .set_error_message("Chỉ chọn Đỏ, Xanh hoặc Vàng")?;
    s.add_data_validation(1, 1, 1, 1, &stop)?;
    let warn = DataValidation::new()
        .allow_list_strings(&items)?
        .show_error_message(true)
        .set_error_style(DataValidationErrorStyle::Warning)
        .set_error_message("Nên chọn Đỏ, Xanh hoặc Vàng")?;
    s.add_data_validation(1, 2, 1, 2, &warn)?;
    let info = DataValidation::new()
        .allow_list_strings(&items)?
        .show_error_message(true)
        .set_error_style(DataValidationErrorStyle::Information)
        .set_error_message("Giá trị này không có trong danh sách")?;
    s.add_data_validation(1, 3, 1, 3, &info)?;
    s.write_string(1, 0, "Màu")?;
    s.write_string(1, 1, "Đỏ")?;
    for c in 1..=3u16 {
        s.set_column_width(c, 14)?;
    }
    wb.save(path)
}

/// A list longer than the 10,000 values the dropdown offers (Excel parity 3, `x-parity-list` 6–8):
/// sheet `Input` (first, so it opens) with list rules over `=Codes!$A$1:$A$10500`: B2 `stop`
/// with the text "Not a code", C2 `warning`, D2 `information`; sheet `Codes` with A1:A10500
/// `SKU-0001` … `SKU-10500`.
pub fn parity_list_long_xlsx(path: &Path) -> Result<(), XlsxError> {
    let mut wb = Workbook::new();
    let input = wb.add_worksheet().set_name("Input")?;
    for (c, head) in ["Mục", "Stop", "Warning", "Information"].iter().enumerate() {
        input.write_string(0, c as u16, *head)?;
    }
    let source = || DataValidation::new().allow_list_formula(Formula::new("=Codes!$A$1:$A$10500")).show_error_message(true);
    input.add_data_validation(1, 1, 1, 1, &source().set_error_style(DataValidationErrorStyle::Stop).set_error_message("Not a code")?)?;
    input.add_data_validation(1, 2, 1, 2, &source().set_error_style(DataValidationErrorStyle::Warning).set_error_message("Not in the code list")?)?;
    input.add_data_validation(1, 3, 1, 3, &source().set_error_style(DataValidationErrorStyle::Information).set_error_message("Not in the code list")?)?;
    input.write_string(1, 0, "Mã")?;
    for c in 1..=3u16 {
        input.set_column_width(c, 14)?;
    }
    let codes = wb.add_worksheet().set_name("Codes")?;
    for r in 0..10_500u32 {
        codes.write_string(r, 0, format!("SKU-{:04}", r + 1).as_str())?;
    }
    wb.save(path)
}

/// Rewrites the XML parts of the package at `path` through `edit(name, xml)`.
pub fn patch_zip(path: &Path, mut edit: impl FnMut(&str, String) -> String) -> Result<(), String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let mut src = ZipArchive::new(std::io::Cursor::new(bytes)).map_err(|e| e.to_string())?;
    let mut out = ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let opts = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    for i in 0..src.len() {
        let mut entry = src.by_index(i).map_err(|e| e.to_string())?;
        let name = entry.name().map_err(|e| e.to_string())?.to_string();
        let mut data = Vec::new();
        entry.read_to_end(&mut data).map_err(|e| e.to_string())?;
        if name.ends_with(".xml") || name.ends_with(".rels") {
            let text = String::from_utf8(data).map_err(|e| e.to_string())?;
            data = edit(&name, text).into_bytes();
        }
        out.start_file(name, opts).map_err(|e| e.to_string())?;
        out.write_all(&data).map_err(|e| e.to_string())?;
    }
    let bytes = out.finish().map_err(|e| e.to_string())?.into_inner();
    std::fs::write(path, bytes).map_err(|e| e.to_string())
}

/// Writes an Office file with these parts, in this order.
pub fn zip_parts<B: AsRef<[u8]>>(path: &Path, parts: &[(&str, B)]) -> Result<(), String> {
    let file = std::fs::File::create(path).map_err(|e| e.to_string())?;
    let mut zip = ZipWriter::new(file);
    let opts = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    for (name, body) in parts {
        zip.start_file(*name, opts).map_err(|e| e.to_string())?;
        zip.write_all(body.as_ref()).map_err(|e| e.to_string())?;
    }
    zip.finish().map_err(|e| e.to_string())?;
    Ok(())
}
