//! The workbooks of the scenarios about how cells look: styles, texts, number formats.

use std::path::Path;

use rust_xlsxwriter::{
    Chart, ChartType, Color, ConditionalFormatCell, ConditionalFormatCellRule, ConditionalFormatDataBar, Format, FormatBorder, FormatPattern,
    FormatUnderline, Formula, Image, Table, TableColumn, TableStyle, Workbook, XlsxError,
};

use super::sheets::{patch_zip, zip_parts};

/// Styles of the grid (`x-grid-styles`). Sheet `Kiểu`:
/// - A1:C5 a table in TableStyleMedium2 (header Tên, Số, Ghi chú; Ghi chú left empty so
///   the fills show without text over them);
/// - E2 a gray125 pattern, F2 a red lightTrellis on yellow;
/// - H1:H3 = 10, 60, 80 under "greater than 50" with a red fill;
/// - J1:J3 = 1, 5, 10 under a data bar.
pub fn grid_styles_xlsx(path: &Path) -> Result<(), XlsxError> {
    let mut wb = Workbook::new();
    let s = wb.add_worksheet().set_name("Kiểu")?;
    for (r, (name, n)) in [("An", 1), ("Bình", 2), ("Chi", 3), ("Dũng", 4)]
        .iter()
        .enumerate()
    {
        s.write_string(r as u32 + 1, 0, *name)?;
        s.write_number(r as u32 + 1, 1, *n)?;
    }
    let columns = ["Tên", "Số", "Ghi chú"].map(|h| TableColumn::new().set_header(h));
    let table = Table::new()
        .set_style(TableStyle::Medium2)
        .set_columns(&columns);
    s.add_table(0, 0, 4, 2, &table)?;
    s.write_blank(1, 4, &Format::new().set_pattern(FormatPattern::Gray125))?;
    let trellis = Format::new()
        .set_pattern(FormatPattern::LightTrellis)
        .set_foreground_color(Color::RGB(0xFF0000))
        .set_background_color(Color::RGB(0xFFFF00));
    s.write_blank(1, 5, &trellis)?;
    for (r, v) in [10, 60, 80].iter().enumerate() {
        s.write_number(r as u32, 7, *v)?;
    }
    let red = ConditionalFormatCell::new()
        .set_rule(ConditionalFormatCellRule::GreaterThan(50))
        .set_format(Format::new().set_background_color(Color::RGB(0xFF0000)));
    s.add_conditional_format(0, 7, 2, 7, &red)?;
    for (r, v) in [1, 5, 10].iter().enumerate() {
        s.write_number(r as u32, 9, *v)?;
    }
    s.add_conditional_format(0, 9, 2, 9, &ConditionalFormatDataBar::new())?;
    s.set_column_width(9, 16)?;
    wb.save(path)
}

/// Texts of the grid (`x-grid-text`). Sheet `Chữ`, columns A:F 16 characters wide:
/// - A1 a long wrapped sentence in a 60-point row;
/// - C1 "Nhãn dọc" rotated 90°;
/// - E1 a long text with shrink to fit;
/// - B4 a red double bottom border, D4 a red dashed bottom border (both empty);
/// - A6 1234.5 with a single accounting underline;
/// - A8 a long text overflowing into the empty B8; A10 the same text clipped by B10 = "x";
/// - A12 "Total debit" in bold.
pub fn grid_text_xlsx(path: &Path) -> Result<(), XlsxError> {
    let mut wb = Workbook::new();
    let s = wb.add_worksheet().set_name("Chữ")?;
    s.set_column_range_width(0, 5, 16)?;
    s.set_row_height(0, 60)?;
    let long = "Một câu rất dài được ngắt dòng trong ô để kiểm tra số dòng hiển thị";
    s.write_string_with_format(0, 0, long, &Format::new().set_text_wrap())?;
    s.write_string_with_format(0, 2, "Nhãn dọc", &Format::new().set_rotation(90))?;
    s.write_string_with_format(0, 4, "Văn bản thu nhỏ cho vừa ô", &Format::new().set_shrink())?;
    let red = Color::RGB(0xFF0000);
    let double = Format::new().set_border_bottom(FormatBorder::Double).set_border_bottom_color(red);
    s.write_blank(3, 1, &double)?;
    let dashed = Format::new().set_border_bottom(FormatBorder::Dashed).set_border_bottom_color(red);
    s.write_blank(3, 3, &dashed)?;
    let acc = Format::new()
        .set_underline(FormatUnderline::SingleAccounting)
        .set_num_format("#,##0.00");
    s.write_number_with_format(5, 0, 1234.5, &acc)?;
    let spill = "Chữ tràn sang ô trống bên phải";
    s.write_string(7, 0, spill)?;
    s.write_string(9, 0, spill)?;
    s.write_string(9, 1, "x")?;
    // Bold text whose glyphs must sit where one `fillText` puts them (no gap inside a word).
    s.write_string_with_format(11, 0, "Total debit", &Format::new().set_bold())?;
    wb.save(path)
}

/// Accounting numbers in columns that fit them tightly (`x-accounting-fit`, `x-acc-pads`). Sheet
/// `Pivot`, Calibri 11, every number in `_(* #,##0_);_(* \(#,##0\);_(* "-"??_);_(@_)`:
/// - row 1 (index 0) and 2: B 872,505 / 607,013, C 100,198 / 807,952, D 600,391, E 1,008,948,
///   F 1,429,012, G 1,318,657, H 196,864, I 1,008,948 (I 71 px, the tightest);
/// - J1 = 0 and K1 = `IF(L1<>"Vietnam",1,0)` (0, L1 = "Vietnam") in `#,##0.00` accounting,
///   both 7.453125 characters wide: they show "-".
///
/// Column widths are written as a spreadsheet program saves them (`bestFit="1" customWidth="1"`).
pub fn accounting_fit_xlsx(path: &Path) -> Result<(), String> {
    let e = |e: XlsxError| e.to_string();
    let mut wb = Workbook::new();
    let s = wb.add_worksheet().set_name("Pivot").map_err(e)?;
    let acc = Format::new().set_num_format(r#"_(* #,##0_);_(* \(#,##0\);_(* "-"??_);_(@_)"#);
    let acc2 = Format::new().set_num_format(r#"_(* #,##0.00_);_(* \(#,##0.00\);_(* "-"??_);_(@_)"#);
    let rows: [&[(u16, f64)]; 2] = [
        &[(1, 872_504.97), (2, 100_197.615), (3, 600_390.78), (4, 1_008_948.13), (5, 1_429_011.98), (6, 1_318_656.54), (7, 196_864.11), (8, 1_008_948.13)],
        &[(1, 607_013.17), (2, 807_952.4), (3, 431_238.49)],
    ];
    for (r, cells) in rows.iter().enumerate() {
        s.write_string(r as u32, 0, format!("Kênh {}", r + 1).as_str()).map_err(e)?;
        for &(c, v) in cells.iter() {
            s.write_number_with_format(r as u32, c, v, &acc).map_err(e)?;
        }
    }
    s.write_number_with_format(0, 9, 0.0, &acc2).map_err(e)?;
    s.write_formula_with_format(0, 10, Formula::new(r#"IF(L1<>"Vietnam",1,0)"#).set_result("0"), &acc2).map_err(e)?;
    s.write_string(0, 11, "Vietnam").map_err(e)?;
    wb.save(path).map_err(e)?;
    let widths = [
        (1, 1, "26.36328125"),
        (2, 2, "15.26953125"),
        (3, 3, "9.00390625"),
        (4, 4, "8.7109375"),
        (5, 7, "10.1796875"),
        (8, 8, "8.6328125"),
        (9, 9, "10.140625"),
        (10, 11, "7.453125"),
    ];
    let cols: String = widths
        .iter()
        .map(|(a, b, w)| format!(r#"<col min="{a}" max="{b}" width="{w}" bestFit="1" customWidth="1"/>"#))
        .collect();
    patch_zip(path, |name, xml| {
        if name == "xl/worksheets/sheet1.xml" {
            xml.replacen("<sheetData", &format!("<cols>{cols}</cols><sheetData"), 1)
        } else {
            xml
        }
    })
}

/// A workbook whose styles.xml defines its own "Good" (builtinId 26) with a fill that is not
/// the usual one, so reuse is visible: applying Good must link to it, not add a second one.
pub const OWN_GOOD_FILL: &str = "99CCFF";

pub fn own_good_xlsx(path: &Path) -> Result<(), String> {
    let ct = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/><Override PartName="/xl/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml"/></Types>"#;
    let rels = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/></Relationships>"#;
    let wb = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets><sheet name="Data" sheetId="1" r:id="rId1"/></sheets></workbook>"#;
    let wb_rels = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/></Relationships>"#;
    let styles = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><fonts count="2"><font><sz val="11"/><name val="Calibri"/><family val="2"/></font><font><sz val="11"/><color rgb="FF003366"/><name val="Calibri"/><family val="2"/></font></fonts><fills count="3"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill><fill><patternFill patternType="solid"><fgColor rgb="FF{OWN_GOOD_FILL}"/><bgColor indexed="64"/></patternFill></fill></fills><borders count="1"><border><left/><right/><top/><bottom/><diagonal/></border></borders><cellStyleXfs count="2"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/><xf numFmtId="0" fontId="1" fillId="2" borderId="0" applyNumberFormat="0" applyBorder="0" applyAlignment="0" applyProtection="0"/></cellStyleXfs><cellXfs count="2"><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/><xf numFmtId="0" fontId="1" fillId="2" borderId="0" xfId="1"/></cellXfs><cellStyles count="2"><cellStyle name="Good" xfId="1" builtinId="26"/><cellStyle name="Normal" xfId="0" builtinId="0"/></cellStyles></styleSheet>"#
    );
    let mut rows = String::new();
    for r in 1..=6u32 {
        let style = if r == 6 { r#" s="1""# } else { "" };
        rows.push_str(&format!(r#"<row r="{r}"><c r="A{r}" t="inlineStr"><is><t>Mục {r}</t></is></c><c r="B{r}"{style}><v>{}</v></c></row>"#, r * 100));
    }
    let sheet = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><dimension ref="A1:B6"/><sheetData>{rows}</sheetData></worksheet>"#
    );
    zip_parts(
        path,
        &[
            ("[Content_Types].xml", ct.to_string()),
            ("_rels/.rels", rels.to_string()),
            ("xl/workbook.xml", wb.to_string()),
            ("xl/_rels/workbook.xml.rels", wb_rels.to_string()),
            ("xl/styles.xml", styles),
            ("xl/worksheets/sheet1.xml", sheet),
        ],
    )
}

/// Whole-column, whole-row and whole-sheet formats, and clearing a sheet (`x-parity-axis`):
/// - `Fmt`: values in A1:D20 (text in A, numbers in B:D), B1 italic (the painter's source);
/// - `Data`: the table `ClearTbl` on A1:C11 (Tên, Số, Giá), a red picture at E2, a column chart
///   of B2:B11 at E12, column D 20 characters wide;
/// - `Refs`: A1 `=Data!A2` (turns #REF! when `Data` is cleared).
pub fn parity8_xlsx(path: &Path) -> Result<(), XlsxError> {
    let mut wb = Workbook::new();
    let f = wb.add_worksheet().set_name("Fmt")?;
    for r in 0..20u32 {
        f.write_string(r, 0, format!("Mục {}", r + 1).as_str())?;
        for c in 1..4u16 {
            f.write_number(r, c, f64::from(r * 10 + u32::from(c)))?;
        }
    }
    f.write_number_with_format(0, 1, 1.0, &Format::new().set_italic())?;
    let d = wb.add_worksheet().set_name("Data")?;
    for r in 1..11u32 {
        d.write_string(r, 0, format!("Hàng {r}").as_str())?;
        d.write_number(r, 1, f64::from(r))?;
        d.write_number(r, 2, f64::from(r) * 1000.0)?;
    }
    let columns = ["Tên", "Số", "Giá"].map(|h| TableColumn::new().set_header(h));
    d.add_table(0, 0, 10, 2, &Table::new().set_name("ClearTbl").set_columns(&columns))?;
    d.set_column_width(3, 20)?;
    let mut img = tiny_skia::Pixmap::new(8, 8).expect("pixmap");
    img.fill(tiny_skia::Color::from_rgba8(0xE0, 0x20, 0x20, 0xFF));
    let png = img.encode_png().expect("png");
    d.insert_image(1, 4, &Image::new_from_buffer(&png)?.set_scale_to_size(120, 60, false))?;
    let mut chart = Chart::new(ChartType::Column);
    chart.add_series().set_values("Data!$B$2:$B$11");
    d.insert_chart(11, 4, &chart)?;
    let refs = wb.add_worksheet().set_name("Refs")?;
    refs.write_formula(0, 0, Formula::new("=Data!A2").set_result("Hàng 1"))?;
    wb.save(path)
}
