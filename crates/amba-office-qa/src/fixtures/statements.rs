//! The financial statements of the round trip (`x-bctc-roundtrip`): sheets
//! "CĐKT", "KQKD", "LCTT" and "Data", VN number formats, merged titles, borders, cross-sheet
//! SUMIFS / COUNTIFS / VLOOKUP / SUMPRODUCT / EOMONTH / TEXT / ROUND / IFERROR formulas with
//! correct cached values, an autofilter on "Data" and frozen panes. The scenario rebuilds the
//! same journal (`web/scenarios/x-bctc-roundtrip.ts`, `journal()`), so keep both in step.

use std::path::Path;

use rust_xlsxwriter::{Format, FormatAlign, FormatBorder, Formula, Workbook, XlsxError};

const DEBIT: [&str; 5] = ["111", "112", "131", "156", "211"];
const CREDIT: [&str; 3] = ["511", "632", "331"];
const NAMES: [&str; 5] = ["Tiền mặt", "Tiền gửi ngân hàng", "Phải thu khách hàng", "Hàng tồn kho", "Tài sản cố định"];
const OPENING: [f64; 5] = [500_000.0, 1_500_000.0, 800_000.0, 2_000_000.0, 3_000_000.0];
/// 01/12/2025 as a date serial.
const DEC_1: f64 = 45_992.0;

/// One journal line: (debit account, credit account, amount, description).
fn journal() -> Vec<(&'static str, &'static str, f64, &'static str)> {
    (0..20)
        .map(|i| {
            let credit = CREDIT[i % 3];
            let what = match credit {
                "511" => "Bán hàng",
                "632" => "Giá vốn",
                _ => "Mua chịu",
            };
            (DEBIT[i % 5], credit, (i as f64 + 1.0) * 125_000.0, what)
        })
        .collect()
}

pub fn bctc_roundtrip_xlsx(path: &Path) -> Result<(), XlsxError> {
    let lines = journal();
    let by_debit = |a: &str| lines.iter().filter(|l| l.0 == a).map(|l| l.2).sum::<f64>();
    let by_credit = |a: &str| lines.iter().filter(|l| l.1 == a).map(|l| l.2).sum::<f64>();
    let now: Vec<f64> = DEBIT.iter().map(|a| by_debit(a)).collect();
    let total: f64 = now.iter().sum();
    let revenue = by_credit("511");
    let cogs = by_credit("632");
    let gross = revenue - cogs;
    let ratio = (gross / total * 10_000.0).round() / 10_000.0;

    let mut wb = Workbook::new();
    let title = Format::new().set_bold().set_font_size(14).set_align(FormatAlign::Center).set_border(FormatBorder::Thin);
    let head = Format::new().set_bold().set_align(FormatAlign::Center).set_border(FormatBorder::Thin).set_background_color("D9E1F2");
    let text = Format::new().set_border(FormatBorder::Thin);
    let vnd = Format::new().set_num_format("#,##0;(#,##0);\"-\"").set_border(FormatBorder::Thin);
    let total_text = text.clone().set_bold();
    let total_vnd = vnd.clone().set_bold();
    let pct = Format::new().set_num_format("0.00%");
    let date = Format::new().set_num_format("dd/mm/yyyy");
    let money = Format::new().set_num_format("#,##0");
    let f = |t: &str, cached: String| Formula::new(t).set_result(cached);

    // CĐKT: balance sheet, SUMIFS over the journal by debit account.
    let s = wb.add_worksheet().set_name("CĐKT")?;
    s.merge_range(0, 0, 0, 3, "BẢNG CÂN ĐỐI KẾ TOÁN", &title)?;
    for (c, h) in ["Mã số", "Chỉ tiêu", "Số cuối năm", "Số đầu năm"].iter().enumerate() {
        s.write_string_with_format(1, c as u16, *h, &head)?;
    }
    for i in 0..5 {
        let r = i as u32 + 2;
        s.write_string_with_format(r, 0, DEBIT[i], &text)?;
        s.write_string_with_format(r, 1, NAMES[i], &text)?;
        let sumifs = format!("=SUMIFS(Data!$D$2:$D$21,Data!$B$2:$B$21,A{})", r + 1);
        s.write_formula_with_format(r, 2, f(&sumifs, now[i].to_string()), &vnd)?;
        s.write_number_with_format(r, 3, OPENING[i], &vnd)?;
    }
    s.write_string_with_format(7, 0, "", &total_text)?;
    s.write_string_with_format(7, 1, "Tổng cộng tài sản", &total_text)?;
    s.write_formula_with_format(7, 2, f("=SUM(C3:C7)", total.to_string()), &total_vnd)?;
    s.write_formula_with_format(7, 3, f("=SUM(D3:D7)", OPENING.iter().sum::<f64>().to_string()), &total_vnd)?;
    s.set_column_width(1, 26)?;
    s.set_column_width(2, 16)?;
    s.set_column_width(3, 16)?;
    s.set_freeze_panes(2, 0)?;

    // KQKD: income statement, SUMIFS / COUNTIFS by credit account and a cross-sheet ROUND.
    let s = wb.add_worksheet().set_name("KQKD")?;
    s.merge_range(0, 0, 0, 2, "BÁO CÁO KẾT QUẢ KINH DOANH", &title)?;
    for (c, h) in ["Chỉ tiêu", "Năm nay", "Kiểm tra"].iter().enumerate() {
        s.write_string_with_format(1, c as u16, *h, &head)?;
    }
    let rows: [(&str, &str, String, &Format); 5] = [
        ("Doanh thu", "=SUMIFS(Data!$D$2:$D$21,Data!$C$2:$C$21,\"511\")", revenue.to_string(), &vnd),
        ("Giá vốn hàng bán", "=SUMIFS(Data!$D$2:$D$21,Data!$C$2:$C$21,\"632\")", cogs.to_string(), &vnd),
        ("Lợi nhuận gộp", "=B3-B4", gross.to_string(), &vnd),
        ("Tỷ suất LN gộp / tổng tài sản", "=ROUND(B5/'CĐKT'!C8,4)", ratio.to_string(), &pct),
        ("Số bút toán doanh thu", "=COUNTIFS(Data!$C$2:$C$21,\"511\")", lines.iter().filter(|l| l.1 == "511").count().to_string(), &text),
    ];
    for (i, (label, formula, cached, fmt)) in rows.iter().enumerate() {
        let r = i as u32 + 2;
        s.write_string_with_format(r, 0, *label, &text)?;
        s.write_formula_with_format(r, 1, f(formula, cached.clone()), fmt)?;
    }
    s.set_column_width(0, 30)?;
    s.set_column_width(1, 16)?;
    s.set_column_width(3, 16)?;

    // LCTT: cash flow, VLOOKUP into CĐKT, a link to KQKD, dates and SUMPRODUCT.
    let s = wb.add_worksheet().set_name("LCTT")?;
    s.merge_range(0, 0, 0, 2, "BÁO CÁO LƯU CHUYỂN TIỀN TỆ", &title)?;
    s.write_string_with_format(1, 0, "Chỉ tiêu", &head)?;
    s.write_string_with_format(1, 1, "Số tiền", &head)?;
    s.write_string_with_format(1, 2, "Ghi chú", &head)?;
    let eom = DEC_1 + 30.0;
    let lcrows: [(&str, &str, String, &Format); 6] = [
        ("Tiền mặt cuối kỳ", "=VLOOKUP(\"111\",'CĐKT'!$A$3:$C$7,3,FALSE)", now[0].to_string(), &money),
        ("Lợi nhuận gộp", "=KQKD!B5", gross.to_string(), &money),
        ("Cộng", "=SUM(B3:B4)", (now[0] + gross).to_string(), &money),
        ("Ngày lập", "=EOMONTH(DATE(2025,12,1),0)", eom.to_string(), &date),
        ("Tài khoản không có", "=IFERROR(VLOOKUP(\"999\",'CĐKT'!$A$3:$C$7,3,FALSE),0)", "0".to_string(), &money),
        ("Doanh thu (SUMPRODUCT)", "=SUMPRODUCT((Data!$C$2:$C$21=\"511\")*Data!$D$2:$D$21)", revenue.to_string(), &money),
    ];
    for (i, (label, formula, cached, fmt)) in lcrows.iter().enumerate() {
        let r = i as u32 + 2;
        s.write_string(r, 0, *label)?;
        s.write_formula_with_format(r, 1, f(formula, cached.clone()), fmt)?;
    }
    s.write_formula(5, 2, f("=TEXT(B6,\"dd/mm/yyyy\")", "31/12/2025".to_string()))?;
    s.set_column_width(0, 26)?;
    s.set_column_width(1, 16)?;
    s.set_column_width(2, 16)?;

    // Data: the journal, with an autofilter and a frozen header row.
    let s = wb.add_worksheet().set_name("Data")?;
    for (c, h) in ["Ngày", "TK Nợ", "TK Có", "Số tiền", "Diễn giải"].iter().enumerate() {
        s.write_string_with_format(0, c as u16, *h, &head)?;
    }
    for (i, (debit, credit, amount, what)) in lines.iter().enumerate() {
        let r = i as u32 + 1;
        s.write_number_with_format(r, 0, DEC_1 + i as f64, &date)?;
        s.write_string(r, 1, *debit)?;
        s.write_string(r, 2, *credit)?;
        s.write_number_with_format(r, 3, *amount, &money)?;
        s.write_string(r, 4, *what)?;
    }
    s.autofilter(0, 0, 20, 4)?;
    s.set_freeze_panes(1, 0)?;
    s.set_column_width(0, 12)?;
    s.set_column_width(3, 14)?;
    s.set_column_width(4, 20)?;
    wb.save(path)
}
