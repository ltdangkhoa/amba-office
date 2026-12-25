//! Synthetic workbooks of the grid scroll perf scenario (`grid-scroll-perf`). Made-up
//! numbers only: a BCTC-like report with formats and merges, a long sheet and a wide sheet.

use std::path::Path;

use rust_xlsxwriter::{Format, FormatAlign, FormatBorder, Workbook, XlsxError};

const LABELS: &[&str] = &[
    "Tiền và các khoản tương đương tiền",
    "Phải thu ngắn hạn của khách hàng",
    "Dự phòng phải thu ngắn hạn khó đòi",
    "Hàng tồn kho",
    "Chi phí trả trước ngắn hạn",
    "Thuế GTGT được khấu trừ",
    "Tài sản cố định hữu hình",
    "Phải trả người bán ngắn hạn",
];

/// A made-up amount for (row, col), with negatives and zeros like a balance sheet.
fn amount(r: u32, c: u32) -> f64 {
    let v = f64::from((r * 7919 + c * 104_729) % 9_000_000) * 1_000.0;
    match (r + c) % 11 {
        0 => 0.0,
        3 => -v,
        _ => v,
    }
}

/// `CĐKT` 300 rows × 20 columns (A–T): a merged title, a bold bordered header, merged group
/// rows every 25 rows, accounting amounts, percentages and dates; two header rows frozen.
pub fn perf_bctc_xlsx(path: &Path) -> Result<(), XlsxError> {
    let mut wb = Workbook::new();
    let ws = wb.add_worksheet().set_name("CĐKT")?;
    let base = Format::new().set_font_name("Times New Roman").set_font_size(11);
    let title = base.clone().set_bold().set_font_size(14).set_align(FormatAlign::Center);
    let header = base.clone().set_bold().set_background_color(0xDDEBF7).set_border(FormatBorder::Thin).set_text_wrap();
    let group = base.clone().set_bold().set_italic().set_background_color(0xFFF2CC).set_border_bottom(FormatBorder::Thin);
    let money = base.clone().set_num_format("#,##0;(#,##0);\"-\"").set_border(FormatBorder::Hair);
    let pct = base.clone().set_num_format("0.0%").set_border(FormatBorder::Hair);
    let date = base.clone().set_num_format("dd/mm/yyyy").set_border(FormatBorder::Hair);
    ws.set_column_width(0, 42)?;
    ws.set_column_width(1, 8)?;
    for c in 2..20u16 {
        ws.set_column_width(c, 16)?;
    }
    ws.merge_range(0, 0, 0, 19, "BẢNG CÂN ĐỐI KẾ TOÁN (số liệu giả lập)", &title)?;
    for c in 0..20u16 {
        let h = match c {
            0 => "Chỉ tiêu".to_string(),
            1 => "Mã số".to_string(),
            18 => "Tỷ lệ".to_string(),
            19 => "Ngày".to_string(),
            _ => format!("Kỳ {}", c - 1),
        };
        ws.write_string_with_format(1, c, h, &header)?;
    }
    ws.set_freeze_panes(2, 0)?;
    for r in 2..300u32 {
        if r % 25 == 2 {
            ws.merge_range(r, 0, r, 19, &format!("Nhóm {} — tài sản và nguồn vốn", r / 25 + 1), &group)?;
            continue;
        }
        ws.write_string_with_format(r, 0, format!("{} ({r})", LABELS[r as usize % LABELS.len()]), &base)?;
        ws.write_number_with_format(r, 1, f64::from(100 + r), &base)?;
        for c in 2..18u16 {
            ws.write_number_with_format(r, c, amount(r, u32::from(c)), &money)?;
        }
        ws.write_number_with_format(r, 18, f64::from(r % 100) / 100.0, &pct)?;
        ws.write_number_with_format(r, 19, 45_000.0 + f64::from(r), &date)?;
    }
    wb.save(path)
}

/// `Dữ liệu` 20,000 rows × 15 columns (A–O): a header, an id, a label, amounts and a date.
pub fn perf_long_xlsx(path: &Path) -> Result<(), XlsxError> {
    let mut wb = Workbook::new();
    let ws = wb.add_worksheet().set_name("Dữ liệu")?;
    let bold = Format::new().set_bold();
    let money = Format::new().set_num_format("#,##0");
    let date = Format::new().set_num_format("dd/mm/yyyy");
    ws.set_column_width(1, 30)?;
    for c in 0..15u16 {
        ws.write_string_with_format(0, c, format!("Cột {}", c + 1), &bold)?;
    }
    ws.set_freeze_panes(1, 0)?;
    for r in 1..20_000u32 {
        ws.write_number(r, 0, f64::from(r))?;
        ws.write_string(r, 1, LABELS[r as usize % LABELS.len()])?;
        for c in 2..14u16 {
            ws.write_number_with_format(r, c, amount(r, u32::from(c)), &money)?;
        }
        ws.write_number_with_format(r, 14, 44_000.0 + f64::from(r % 900), &date)?;
    }
    wb.save(path)
}

/// `Rộng` 300 rows × 200 columns (A–GR): a frozen label column and amounts.
pub fn perf_wide_xlsx(path: &Path) -> Result<(), XlsxError> {
    let mut wb = Workbook::new();
    let ws = wb.add_worksheet().set_name("Rộng")?;
    let bold = Format::new().set_bold();
    let money = Format::new().set_num_format("#,##0");
    ws.set_column_width(0, 28)?;
    for c in 1..200u16 {
        ws.write_string_with_format(0, c, format!("Tháng {c}"), &bold)?;
    }
    ws.set_freeze_panes(1, 1)?;
    for r in 1..300u32 {
        ws.write_string(r, 0, LABELS[r as usize % LABELS.len()])?;
        for c in 1..200u16 {
            ws.write_number_with_format(r, c, amount(r, u32::from(c)), &money)?;
        }
    }
    wb.save(path)
}
