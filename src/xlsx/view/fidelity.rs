//! Synthetic corpus of the fidelity harness (`pnpm run fidelity`): one small
//! workbook per rendering feature, written with `rust_xlsxwriter`, so the harness can render
//! each file with a reference renderer (print layout to PDF) and with the canvas grid and
//! compare them cell region by cell region.
//!
//! Every sheet has the same page setup, so a known cell range lands on page 1 at a known
//! place: print area `A1:<last>`, A3 landscape, 100 % scale, 0.5" margins, no header or
//! footer, gridlines neither printed nor shown on screen (the `Case::gridlines` case turns
//! both on). Values only; no customer data.

use rust_xlsxwriter::{
    Color, ConditionalFormatCell, ConditionalFormatCellRule, Format, FormatAlign, FormatBorder,
    FormatPattern, FormatUnderline, Workbook as Writer, Worksheet, XlsxError,
};

use crate::numfmt::Locale;

/// One corpus workbook.
pub struct Case {
    /// File stem, e.g. `numfmt-en`.
    pub name: &'static str,
    /// Feature compared, for the report.
    pub title: &'static str,
    /// Locale the canvas grid renders the file with.
    pub locale: Locale,
    /// Compared range, 0-based inclusive (`A1` to here).
    pub last_row: u32,
    pub last_col: u16,
    /// Whether gridlines are drawn on both sides.
    pub gridlines: bool,
    pub xlsx: Vec<u8>,
    /// The same sheet with printed gridlines: the harness reads the reference renderer's
    /// row and column edges from it.
    pub calibration_xlsx: Vec<u8>,
}

/// Page margins, inches (left, right, top, bottom).
pub const MARGIN_IN: f64 = 0.5;

fn page_setup(
    ws: &mut Worksheet,
    last_row: u32,
    last_col: u16,
    gridlines: bool,
) -> Result<(), XlsxError> {
    ws.set_print_area(0, 0, last_row, last_col)?;
    ws.set_landscape();
    ws.set_paper_size(8); // A3
    ws.set_print_scale(100);
    ws.set_margins(MARGIN_IN, MARGIN_IN, MARGIN_IN, MARGIN_IN, 0.0, 0.0);
    ws.set_screen_gridlines(gridlines);
    Ok(())
}

type Build = fn(&mut Worksheet) -> Result<(), XlsxError>;

fn book(last: (u32, u16), gridlines: bool, print_gridlines: bool, build: Build) -> Vec<u8> {
    let mut wb = Writer::new();
    let ws = wb.add_worksheet();
    build(ws).expect("corpus sheet");
    page_setup(ws, last.0, last.1, gridlines).expect("page setup");
    ws.set_print_gridlines(print_gridlines);
    wb.save_to_buffer().expect("corpus xlsx")
}

fn case(
    name: &'static str,
    title: &'static str,
    locale: Locale,
    last: (u32, u16),
    gridlines: bool,
    build: Build,
) -> Case {
    Case {
        name,
        title,
        locale,
        last_row: last.0,
        last_col: last.1,
        gridlines,
        xlsx: book(last, gridlines, gridlines, build),
        calibration_xlsx: book(last, gridlines, true, build),
    }
}

/// Values and format codes of the number-format cases: (value, code, label).
pub type FormatProbe = (f64, &'static str, &'static str);

/// en-US formats; built-in ids are written as `#<id>` and stored by index.
pub const EN_FORMATS: &[FormatProbe] = &[
    (1234567.891, "General", "General"),
    (-1234.5, "#,##0.00", "thousands, 2 dp"),
    (0.4567, "0.0%", "percent"),
    (1234.5, "#5", "built-in 5 (currency)"),
    (-1234.5, "#6", "built-in 6 (currency red)"),
    (1234.5, "#7", "built-in 7"),
    (-1234.5, "#8", "built-in 8"),
    (-1234.5, "#42", "built-in 42 (accounting)"),
    (1234.5, "#44", "built-in 44 (accounting)"),
    (0.0, "#44", "built-in 44 zero"),
    (46000.0, "#14", "built-in 14 (short date)"),
    (46000.0, "d-mmm-yy", "d-mmm-yy"),
    (46000.0, "dddd, mmmm d, yyyy", "long date"),
    (46000.75, "h:mm AM/PM", "time AM/PM"),
    (12345.678, "0.00E+00", "scientific"),
    (1.25, "# ?/?", "fraction"),
    (-42.0, "0;[Red]-0", "negative red"),
];

/// vi-VN formats: explicit `[$-42A]` codes (the file states the locale) and the built-ins
/// whose code depends on the locale (5–8, 14, 22, 42, 44).
pub const VI_FORMATS: &[FormatProbe] = &[
    (1234567.891, "#,##0.00", "thousands, 2 dp"),
    (0.4567, "0.0%", "percent"),
    (46000.0, "[$-42A]dd mmmm yyyy", "month name (Tháng …)"),
    (45292.0, "[$-42A]mmmm", "month 1"),
    (45658.0, "[$-42A]mmm", "short month"),
    (46005.0, "[$-42A]dddd", "weekday Sunday (Chủ Nhật)"),
    (46000.0, "[$-42A]ddd", "short weekday"),
    (46000.375, "[$-42A]h:mm AM/PM", "morning (SA)"),
    (46000.75, "[$-42A]h:mm AM/PM", "afternoon (CH)"),
    (1234567.0, "#,##0 [$₫-42A]", "dong suffix"),
    (1234.5, "#5", "built-in 5"),
    (-1234.5, "#6", "built-in 6"),
    (1234.5, "#7", "built-in 7"),
    (-1234.5, "#8", "built-in 8"),
    (-1234.5, "#42", "built-in 42"),
    (1234.5, "#44", "built-in 44"),
    (46000.0, "#14", "built-in 14"),
    (46000.5, "#22", "built-in 22"),
];

fn probe_format(code: &str) -> Format {
    match code.strip_prefix('#').and_then(|id| id.parse::<u8>().ok()) {
        Some(id) => Format::new().set_num_format_index(id),
        None => Format::new().set_num_format(code),
    }
}

fn formats_sheet(ws: &mut Worksheet, probes: &[FormatProbe]) -> Result<(), XlsxError> {
    ws.set_column_width(0, 26)?;
    ws.set_column_width(1, 34)?;
    for (i, (value, code, label)) in probes.iter().enumerate() {
        ws.write_string(i as u32, 0, *label)?;
        ws.write_number_with_format(i as u32, 1, *value, &probe_format(code))?;
    }
    Ok(())
}

fn numfmt_en(ws: &mut Worksheet) -> Result<(), XlsxError> {
    formats_sheet(ws, EN_FORMATS)
}

fn numfmt_vi(ws: &mut Worksheet) -> Result<(), XlsxError> {
    formats_sheet(ws, VI_FORMATS)
}

fn fonts(ws: &mut Worksheet) -> Result<(), XlsxError> {
    ws.set_column_width(0, 30)?;
    ws.set_column_width(1, 30)?;
    let rows: [(&str, Format); 10] = [
        ("Calibri 11 regular", Format::new()),
        ("Bold text", Format::new().set_bold()),
        ("Italic text", Format::new().set_italic()),
        ("Bold italic", Format::new().set_bold().set_italic()),
        ("Size 8", Format::new().set_font_size(8)),
        ("Size 16", Format::new().set_font_size(16)),
        (
            "Red font",
            Format::new().set_font_color(Color::RGB(0xC00000)),
        ),
        (
            "Blue bold",
            Format::new()
                .set_bold()
                .set_font_color(Color::RGB(0x1F4E79)),
        ),
        (
            "Underlined",
            Format::new().set_underline(FormatUnderline::Single),
        ),
        (
            "Arial 12",
            Format::new().set_font_name("Arial").set_font_size(12),
        ),
    ];
    for (i, (text, f)) in rows.iter().enumerate() {
        ws.write_string_with_format(i as u32, 0, *text, f)?;
        ws.write_number_with_format(
            i as u32,
            1,
            1234.5 * (i as f64 + 1.0),
            &f.clone().set_num_format("#,##0.00"),
        )?;
    }
    Ok(())
}

fn fills(ws: &mut Worksheet) -> Result<(), XlsxError> {
    let colors = [
        0xFFF2CC, 0xDDEBF7, 0xE2EFDA, 0xFCE4D6, 0x1F4E79, 0xC00000, 0x7F7F7F, 0xFFFF00,
    ];
    for (i, rgb) in colors.iter().enumerate() {
        let r = i as u32 * 2;
        let dark = matches!(rgb, 0x1F4E79 | 0xC00000 | 0x7F7F7F);
        let mut f = Format::new()
            .set_background_color(Color::RGB(*rgb))
            .set_pattern(FormatPattern::Solid);
        if dark {
            f = f.set_font_color(Color::White);
        }
        ws.write_string_with_format(r, 0, format!("#{rgb:06X}"), &f)?;
        ws.write_blank(r, 1, &f)?;
        ws.write_number_with_format(r, 2, i as f64 * 100.0, &f)?;
    }
    Ok(())
}

fn borders(ws: &mut Worksheet) -> Result<(), XlsxError> {
    ws.set_column_width(1, 14)?;
    ws.set_column_width(3, 14)?;
    let kinds = [
        ("thin", FormatBorder::Thin),
        ("medium", FormatBorder::Medium),
        ("thick", FormatBorder::Thick),
        ("double", FormatBorder::Double),
        ("dashed", FormatBorder::Dashed),
        ("dotted", FormatBorder::Dotted),
        ("hair", FormatBorder::Hair),
    ];
    for (i, (label, b)) in kinds.iter().enumerate() {
        let r = 1 + i as u32 * 2;
        ws.write_string(r, 0, *label)?;
        ws.write_string_with_format(r, 1, "box", &Format::new().set_border(*b))?;
        let colored = Format::new()
            .set_border_bottom(*b)
            .set_border_bottom_color(Color::RGB(0xC00000));
        ws.write_string_with_format(r, 3, "bottom red", &colored)?;
    }
    Ok(())
}

fn alignment(ws: &mut Worksheet) -> Result<(), XlsxError> {
    ws.set_column_width(0, 16)?;
    ws.set_column_width(1, 16)?;
    ws.set_column_width(2, 16)?;
    ws.set_row_height(0, 40)?;
    ws.set_row_height(1, 40)?;
    ws.set_row_height(2, 60)?;
    let h = [FormatAlign::Left, FormatAlign::Center, FormatAlign::Right];
    let v = [
        FormatAlign::Top,
        FormatAlign::VerticalCenter,
        FormatAlign::Bottom,
    ];
    for (r, va) in v.iter().enumerate().take(2) {
        for (c, ha) in h.iter().enumerate() {
            let f = Format::new()
                .set_align(*ha)
                .set_align(*va)
                .set_border(FormatBorder::Thin);
            ws.write_string_with_format(r as u32, c as u16, "Căn lề", &f)?;
        }
    }
    let wrap = Format::new()
        .set_text_wrap()
        .set_align(FormatAlign::Top)
        .set_border(FormatBorder::Thin);
    ws.write_string_with_format(2, 0, "Dòng chữ dài được xuống dòng trong ô", &wrap)?;
    ws.write_string_with_format(
        2,
        1,
        "Wrapped English text across lines",
        &wrap.clone().set_align(FormatAlign::Center),
    )?;
    ws.write_string_with_format(
        2,
        2,
        "Indent",
        &Format::new().set_indent(2).set_border(FormatBorder::Thin),
    )?;
    ws.write_number_with_format(3, 0, 42.0, &Format::new().set_align(FormatAlign::Left))?;
    ws.write_string_with_format(3, 1, "right", &Format::new().set_align(FormatAlign::Right))?;
    ws.write_number(3, 2, 3.25)?;
    Ok(())
}

fn merges(ws: &mut Worksheet) -> Result<(), XlsxError> {
    let center = Format::new()
        .set_align(FormatAlign::Center)
        .set_align(FormatAlign::VerticalCenter)
        .set_border(FormatBorder::Thin);
    ws.merge_range(
        0,
        0,
        0,
        3,
        "Tiêu đề gộp bốn cột",
        &center.clone().set_bold(),
    )?;
    ws.merge_range(1, 0, 3, 0, "Gộp dọc", &center)?;
    ws.merge_range(
        1,
        1,
        2,
        2,
        "Khối 2×2",
        &center.clone().set_background_color(Color::RGB(0xDDEBF7)),
    )?;
    ws.write_string(1, 3, "lẻ")?;
    ws.write_number(3, 1, 10.0)?;
    ws.write_number(3, 2, 20.0)?;
    ws.write_number(3, 3, 30.0)?;
    Ok(())
}

fn frozen(ws: &mut Worksheet) -> Result<(), XlsxError> {
    let head = Format::new()
        .set_bold()
        .set_background_color(Color::RGB(0xDDEBF7));
    for c in 0..5u16 {
        ws.write_string_with_format(0, c, format!("Cột {}", c + 1), &head)?;
    }
    for r in 1..12u32 {
        ws.write_string(r, 0, format!("Dòng {r}"))?;
        for c in 1..5u16 {
            ws.write_number(r, c, (r * 10 + c as u32) as f64)?;
        }
    }
    ws.set_freeze_panes(1, 1)?;
    Ok(())
}

fn cond_format(ws: &mut Worksheet) -> Result<(), XlsxError> {
    let values = [5.0, 55.0, 120.0, -3.0, 50.0, 75.0, 0.0, 99.0];
    for (i, v) in values.iter().enumerate() {
        ws.write_string(i as u32, 0, format!("Giá trị {}", i + 1))?;
        ws.write_number(i as u32, 1, *v)?;
    }
    let high = Format::new()
        .set_background_color(Color::RGB(0xC6EFCE))
        .set_font_color(Color::RGB(0x006100));
    let low = Format::new()
        .set_background_color(Color::RGB(0xFFC7CE))
        .set_font_color(Color::RGB(0x9C0006));
    let gt = ConditionalFormatCell::new()
        .set_rule(ConditionalFormatCellRule::GreaterThan(50))
        .set_format(high);
    let lt = ConditionalFormatCell::new()
        .set_rule(ConditionalFormatCellRule::LessThan(10))
        .set_format(low);
    ws.add_conditional_format(0, 1, values.len() as u32 - 1, 1, &gt)?;
    ws.add_conditional_format(0, 1, values.len() as u32 - 1, 1, &lt)?;
    Ok(())
}

fn sizes(ws: &mut Worksheet) -> Result<(), XlsxError> {
    let widths = [4.0, 8.43, 15.0, 25.0];
    let heights = [10.0, 15.0, 30.0, 45.0];
    let box_ = Format::new().set_border(FormatBorder::Thin);
    for (c, w) in widths.iter().enumerate() {
        ws.set_column_width(c as u16, *w)?;
    }
    for (r, h) in heights.iter().enumerate() {
        ws.set_row_height(r as u32, *h)?;
        for c in 0..widths.len() as u16 {
            ws.write_string_with_format(
                r as u32,
                c,
                format!("{}×{}", widths[c as usize], h),
                &box_,
            )?;
        }
    }
    Ok(())
}

fn hidden(ws: &mut Worksheet) -> Result<(), XlsxError> {
    let box_ = Format::new().set_border(FormatBorder::Thin);
    for r in 0..8u32 {
        for c in 0..6u16 {
            ws.write_string_with_format(r, c, format!("R{}C{}", r + 1, c + 1), &box_)?;
        }
    }
    ws.set_row_hidden(2)?;
    ws.set_row_hidden(5)?;
    ws.set_column_hidden(1)?;
    ws.set_column_hidden(4)?;
    Ok(())
}

fn vietnamese(ws: &mut Worksheet) -> Result<(), XlsxError> {
    ws.set_column_width(0, 44)?;
    let lines = [
        "Báo cáo kết quả hoạt động kinh doanh",
        "Thuế thu nhập doanh nghiệp hiện hành",
        "Người lập biểu · Kế toán trưởng · Giám đốc",
        "Ổn định, ưu đãi, Ứng trước, Ễnh ương",
        "Quỹ đầu tư phát triển; Lợi nhuận chưa phân phối",
        "ặ ẳ ẵ ằ ắ ậ ẩ ẫ ầ ấ ệ ể ễ ề ế ộ ổ ỗ ồ ố",
        "ợ ở ỡ ờ ớ ự ử ữ ừ ứ ỵ ỷ ỹ ỳ ý đĐ",
    ];
    let bold = Format::new().set_bold().set_font_size(13);
    for (i, s) in lines.iter().enumerate() {
        let f = if i == 0 { bold.clone() } else { Format::new() };
        ws.write_string_with_format(i as u32, 0, *s, &f)?;
    }
    ws.write_string_with_format(
        lines.len() as u32,
        0,
        "CHỮ HOA CÓ DẤU: ẤN ĐỘ, HỒ CHÍ MINH, ỦY BAN",
        &Format::new().set_font_size(14),
    )?;
    Ok(())
}

fn overflow(ws: &mut Worksheet) -> Result<(), XlsxError> {
    ws.write_string(0, 0, "Văn bản dài tràn sang các ô trống bên phải")?;
    ws.write_string(1, 0, "Bị cắt vì ô bên cạnh có giá trị")?;
    ws.write_number(1, 1, 7.0)?;
    ws.write_string_with_format(
        2,
        3,
        "Căn phải tràn sang trái",
        &Format::new().set_align(FormatAlign::Right),
    )?;
    ws.write_string_with_format(
        3,
        2,
        "Căn giữa tràn hai bên",
        &Format::new().set_align(FormatAlign::Center),
    )?;
    ws.write_number_with_format(4, 0, 123456789012.0, &Format::new().set_num_format("#,##0"))?;
    ws.write_string(5, 0, "Số quá rộng hiện ####")?;
    Ok(())
}

fn gridlines(ws: &mut Worksheet) -> Result<(), XlsxError> {
    for r in 0..6u32 {
        for c in 0..5u16 {
            if !(r + c as u32).is_multiple_of(3) {
                ws.write_number(r, c, (r * 5 + c as u32) as f64)?;
            }
        }
    }
    Ok(())
}

/// The whole corpus, in report order.
pub fn fidelity_corpus() -> Vec<Case> {
    #[allow(non_upper_case_globals)]
    const EnUs: Locale = Locale::EnUs;
    #[allow(non_upper_case_globals)]
    const ViVn: Locale = Locale::ViVn;
    vec![
        case(
            "numfmt-en",
            "Number formats (en-US)",
            EnUs,
            (EN_FORMATS.len() as u32 - 1, 1),
            false,
            numfmt_en,
        ),
        case(
            "numfmt-vi",
            "Number formats (vi-VN)",
            ViVn,
            (VI_FORMATS.len() as u32 - 1, 1),
            false,
            numfmt_vi,
        ),
        case(
            "fonts",
            "Fonts (bold, italic, size, colour)",
            EnUs,
            (9, 1),
            false,
            fonts,
        ),
        case("fills", "Fills", EnUs, (14, 2), false, fills),
        case("borders", "Borders", EnUs, (13, 3), false, borders),
        case(
            "alignment",
            "Alignment and wrap",
            ViVn,
            (3, 2),
            false,
            alignment,
        ),
        case("merges", "Merged cells", ViVn, (3, 3), false, merges),
        case("frozen", "Frozen panes", ViVn, (11, 4), false, frozen),
        case(
            "cond-format",
            "Conditional formats (cellIs)",
            ViVn,
            (7, 1),
            false,
            cond_format,
        ),
        case(
            "sizes",
            "Column widths and row heights",
            EnUs,
            (3, 3),
            false,
            sizes,
        ),
        case(
            "hidden",
            "Hidden rows and columns",
            EnUs,
            (7, 5),
            false,
            hidden,
        ),
        case(
            "vietnamese",
            "Vietnamese text (stacked diacritics)",
            ViVn,
            (7, 0),
            false,
            vietnamese,
        ),
        case(
            "overflow",
            "Overflow into empty neighbours",
            ViVn,
            (5, 5),
            false,
            overflow,
        ),
        case(
            "gridlines",
            "Gridlines (printed vs on screen)",
            EnUs,
            (5, 4),
            true,
            gridlines,
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::xlsx::view::ViewWorkbook;

    #[test]
    fn every_case_is_small_and_has_content_in_its_range() {
        let cases = fidelity_corpus();
        assert_eq!(cases.len(), 14);
        for c in cases {
            for bytes in [&c.xlsx, &c.calibration_xlsx] {
                assert!(bytes.len() < 64 * 1024, "{} is small", c.name);
                let wb = ViewWorkbook::from_bytes(bytes.clone()).unwrap();
                let sheet = wb.sheet_at(0).unwrap();
                assert!(
                    sheet
                        .cells_in(0..c.last_row + 1, 0..c.last_col as u32 + 1)
                        .next()
                        .is_some(),
                    "{} has cells",
                    c.name
                );
                assert_eq!(sheet.show_grid_lines(), c.gridlines, "{}", c.name);
            }
        }
    }
}
