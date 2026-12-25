//! Recipes 9-15 of the editing sweep (see `edit_books`).

use std::path::Path;

use rust_xlsxwriter::{
    Chart, ChartType, ConditionalFormat2ColorScale, ConditionalFormatDataBar,
    ConditionalFormatFormula, DataValidation, Format, FormatBorder, Formula, Note, Table,
    TableColumn, Url, Workbook, Worksheet, XlsxError,
};

use super::edit_books::*;

fn named(name: &str) -> Result<Worksheet, XlsxError> {
    let mut ws = Worksheet::new();
    ws.set_name(name)?;
    Ok(ws)
}

/// Attendance grid: 31 day columns by 150 rows, weekend shading by expression, hidden rows.
pub(super) fn cham_cong(path: &Path) -> Result<(), XlsxError> {
    let f = Fm::new();
    let mut wb = Workbook::new();
    let mut s = named("Chấm công")?;
    s.merge_range(0, 0, 0, 33, "BẢNG CHẤM CÔNG THÁNG 11/2026", &f.title)?;
    s.write_string_with_format(2, 0, "Họ tên", &f.head)?;
    for d in 1..=30u16 {
        s.write_number_with_format(2, d, f64::from(d), &f.head)?;
    }
    s.write_string_with_format(2, 31, "Có mặt", &f.head)?;
    s.write_string_with_format(2, 32, "Nghỉ phép", &f.head)?;
    s.write_string_with_format(2, 33, "Vắng", &f.head)?;
    let mut rng = Rng(17);
    for i in 0..150u32 {
        let r = 3 + i;
        s.write_string(r, 0, format!("{} {}", NHAN_VIEN[rng.below(8)], i + 1))?;
        let mut cm = 0;
        for d in 1..=30u16 {
            let k = rng.below(12);
            let m = if k < 9 {
                "x"
            } else if k < 11 {
                "P"
            } else {
                "V"
            };
            cm += u32::from(m == "x");
            s.write_string(r, d, m)?;
        }
        fx(
            &mut s,
            r,
            31,
            &format!("COUNTIF(B{0}:AE{0},\"x\")", r + 1),
            cm,
            &Format::new(),
        )?;
        fx(
            &mut s,
            r,
            32,
            &format!("COUNTIF(B{0}:AE{0},\"P\")", r + 1),
            0,
            &Format::new(),
        )?;
        fx(
            &mut s,
            r,
            33,
            &format!("COUNTIF(B{0}:AE{0},\"V\")", r + 1),
            0,
            &Format::new(),
        )?;
    }
    s.add_conditional_format(
        3,
        1,
        152,
        30,
        &ConditionalFormatFormula::new()
            .set_rule("=MOD(COLUMN()-1,7)=0")
            .set_format(Format::new().set_background_color(0xEDEDED)),
    )?;
    s.add_conditional_format(
        3,
        1,
        152,
        30,
        &ConditionalFormatFormula::new()
            .set_rule("=B4=\"V\"")
            .set_format(Format::new().set_font_color(0x9C0006).set_bold()),
    )?;
    s.add_data_validation(
        3,
        1,
        152,
        30,
        &DataValidation::new().allow_list_strings(&["x", "P", "V", "1/2"])?,
    )?;
    s.set_freeze_panes(3, 1)?;
    s.set_row_hidden(20)?.set_row_hidden(21)?;
    s.set_column_width(0, 26)?;
    wb.push_worksheet(s);
    wb.define_name("NgayCong", "='Chấm công'!$AF$4:$AF$153")?;
    wb.save(path)
}

/// Project plan: dates, percent complete with data bars, a table, a gantt-style expression format.
pub(super) fn du_an(path: &Path) -> Result<(), XlsxError> {
    let f = Fm::new();
    let mut wb = Workbook::new();
    let mut s = named("Kế hoạch")?;
    let table = Table::new().set_name("CongViec").set_columns(
        &[
            "Việc",
            "Phụ trách",
            "Bắt đầu",
            "Kết thúc",
            "Tiến độ",
            "Số ngày",
        ]
        .map(|h| TableColumn::new().set_header(h)),
    );
    let mut rng = Rng(9);
    for i in 0..40u32 {
        let r = 1 + i;
        let (a, len) = (i * 2, rng.between(3, 20));
        s.write_string(
            r,
            0,
            format!(
                "Hạng mục {} - {}",
                i + 1,
                ["Khảo sát", "Thiết kế", "Thi công", "Nghiệm thu"][(i % 4) as usize]
            ),
        )?;
        s.write_string(r, 1, NHAN_VIEN[rng.below(8)])?;
        s.write_datetime_with_format(r, 2, day(a)?, &f.date)?;
        s.write_datetime_with_format(r, 3, day(a + len)?, &f.date)?;
        s.write_number_with_format(r, 4, f64::from(rng.between(0, 100)) / 100.0, &f.pct)?;
        fx(
            &mut s,
            r,
            5,
            &format!("D{0}-C{0}", r + 1),
            len,
            &Format::new(),
        )?;
    }
    s.add_table(0, 0, 40, 5, &table)?;
    s.add_conditional_format(1, 4, 40, 4, &ConditionalFormatDataBar::new())?;
    for c in 7..30u16 {
        s.write_string_with_format(0, c, format!("T{}", c - 6), &f.head)?;
        s.set_column_width(c, 4)?;
    }
    s.add_conditional_format(
        1,
        7,
        40,
        29,
        &ConditionalFormatFormula::new()
            .set_rule("=AND(COLUMN()-7>=ROW()/2-1,COLUMN()-7<=ROW()/2+4)")
            .set_format(Format::new().set_background_color(0x9DC3E6)),
    )?;
    s.insert_note(0, 4, &Note::new("Tiến độ cập nhật mỗi thứ Sáu"))?;
    s.write_url(
        0,
        31,
        Url::new("https://example.com/du-an-kho-lanh").set_text("Hồ sơ dự án"),
    )?;
    s.set_freeze_panes(1, 1)?;
    s.set_column_width(0, 30)?
        .set_column_width(1, 22)?
        .set_column_width(2, 12)?
        .set_column_width(3, 12)?;
    wb.push_worksheet(s);
    let mut t = named("Tổng quan")?;
    t.write_string(0, 0, "Tiến độ trung bình")?;
    fx(&mut t, 0, 1, "AVERAGE(CongViec[Tiến độ])", 0.5, &f.pct)?;
    t.write_string(1, 0, "Việc dài nhất (ngày)")?;
    fx(&mut t, 1, 1, "MAX('Kế hoạch'!F2:F41)", 20, &Format::new())?;
    t.set_column_width(0, 26)?;
    wb.push_worksheet(t);
    wb.save(path)
}

/// KPI dashboard: array formulas, SUMPRODUCT, spill formulas, a line chart, hidden helper rows.
pub(super) fn kpi(path: &Path) -> Result<(), XlsxError> {
    let f = Fm::new();
    let mut wb = Workbook::new();
    let mut d = named("Dữ liệu")?;
    heads(
        &mut d,
        0,
        &["Tháng", "Doanh thu", "Chi phí", "Lợi nhuận", "Biên LN"],
        &f.head,
    )?;
    let mut rng = Rng(31);
    for m in 0..12u32 {
        let r = 1 + m;
        let (rev, cost) = (
            rng.between(700, 1500) * 1_000_000,
            rng.between(400, 1100) * 1_000_000,
        );
        d.write_string(r, 0, format!("Tháng {}", m + 1))?;
        d.write_number_with_format(r, 1, f64::from(rev), &f.money)?;
        d.write_number_with_format(r, 2, f64::from(cost), &f.money)?;
        fx(
            &mut d,
            r,
            3,
            &format!("B{0}-C{0}", r + 1),
            i64::from(rev) - i64::from(cost),
            &f.money,
        )?;
        fx(
            &mut d,
            r,
            4,
            &format!("D{0}/B{0}", r + 1),
            (f64::from(rev) - f64::from(cost)) / f64::from(rev),
            &f.pct,
        )?;
    }
    d.set_row_hidden(5)?;
    d.set_column_width(1, 18)?
        .set_column_width(2, 18)?
        .set_column_width(3, 18)?;
    let mut k = named("KPI")?;
    k.write_string(0, 0, "Tổng doanh thu")?;
    fx(&mut k, 0, 1, "SUM('Dữ liệu'!B2:B13)", 0, &f.money)?;
    k.write_string(1, 0, "Lợi nhuận (SUMPRODUCT)")?;
    fx(
        &mut k,
        1,
        1,
        "SUMPRODUCT('Dữ liệu'!B2:B13-'Dữ liệu'!C2:C13)",
        0,
        &f.money,
    )?;
    k.write_string(2, 0, "Tháng cao nhất (mảng)")?;
    k.write_array_formula(
        2,
        1,
        2,
        1,
        Formula::new("=INDEX('Dữ liệu'!A2:A13,MATCH(MAX('Dữ liệu'!B2:B13),'Dữ liệu'!B2:B13,0))")
            .set_result("Tháng 1"),
    )?;
    k.write_string(4, 0, "Top 3 tháng (spill)")?;
    k.write_dynamic_array_formula(
        4,
        1,
        6,
        1,
        Formula::new("=TAKE(SORT('Dữ liệu'!B2:B13,,-1),3)").set_result("0"),
    )?;
    k.write_number(5, 1, 0.0)?;
    k.write_number(6, 1, 0.0)?;
    let mut ch = Chart::new(ChartType::Line);
    ch.add_series()
        .set_categories("'Dữ liệu'!$A$2:$A$13")
        .set_values("'Dữ liệu'!$B$2:$B$13")
        .set_name("Doanh thu");
    ch.add_series()
        .set_categories("'Dữ liệu'!$A$2:$A$13")
        .set_values("'Dữ liệu'!$D$2:$D$13")
        .set_name("Lợi nhuận");
    k.insert_chart(8, 0, &ch)?;
    k.set_column_width(0, 28)?.set_column_width(1, 20)?;
    k.add_conditional_format(0, 1, 1, 1, &ConditionalFormat2ColorScale::new())?;
    wb.push_worksheet(d);
    wb.push_worksheet(k);
    wb.define_name("DoanhThuThang", "='Dữ liệu'!$B$2:$B$13")?;
    wb.save(path)
}

/// General ledger: twelve monthly sheets summed by a year sheet, one defined name per month.
pub(super) fn so_cai(path: &Path) -> Result<(), XlsxError> {
    let f = Fm::new();
    let mut wb = Workbook::new();
    let mut rng = Rng(77);
    let mut y = named("Cả năm")?;
    heads(
        &mut y,
        0,
        &["Tháng", "Tổng thu", "Tổng chi", "Chênh lệch"],
        &f.head,
    )?;
    for m in 1..=12u32 {
        let mut s = named(&format!("T{m}"))?;
        heads(&mut s, 0, &["Ngày", "Diễn giải", "Thu", "Chi"], &f.head)?;
        let (mut thu, mut chi) = (0u64, 0u64);
        for i in 0..30u32 {
            let r = 1 + i;
            let (a, b) = (
                u64::from(rng.between(0, 20)) * 1_000_000,
                u64::from(rng.between(0, 15)) * 1_000_000,
            );
            thu += a;
            chi += b;
            s.write_string(r, 0, format!("{:02}/{:02}/2026", i % 28 + 1, m))?;
            s.write_string(r, 1, format!("Nghiệp vụ {} tháng {}", i + 1, m))?;
            s.write_number_with_format(r, 2, a as f64, &f.money)?;
            s.write_number_with_format(r, 3, b as f64, &f.money)?;
        }
        s.write_string(31, 1, "Cộng")?;
        fx(&mut s, 31, 2, "SUM(C2:C31)", thu, &f.money_b)?;
        fx(&mut s, 31, 3, "SUM(D2:D31)", chi, &f.money_b)?;
        s.set_freeze_panes(1, 0)?
            .set_column_width(1, 28)?
            .set_column_width(2, 16)?
            .set_column_width(3, 16)?;
        if m == 12 {
            s.set_hidden(true);
        }
        let r = m;
        y.write_string(r, 0, format!("Tháng {m}"))?;
        fx(&mut y, r, 1, &format!("T{m}!C32"), thu, &f.money)?;
        fx(&mut y, r, 2, &format!("T{m}!D32"), chi, &f.money)?;
        fx(
            &mut y,
            r,
            3,
            &format!("B{0}-C{0}", r + 1),
            thu as i64 - chi as i64,
            &f.money,
        )?;
        wb.define_name(format!("Thu_T{m}"), &format!("=T{m}!$C$2:$C$31"))?;
        wb.push_worksheet(s);
    }
    y.write_string(13, 0, "Cả năm")?;
    fx(&mut y, 13, 1, "SUM(B2:B13)", 0, &f.money_b)?;
    fx(&mut y, 13, 2, "SUM(C2:C13)", 0, &f.money_b)?;
    fx(&mut y, 13, 3, "SUM(D2:D13)", 0, &f.money_b)?;
    y.add_conditional_format(1, 3, 12, 3, &ConditionalFormatDataBar::new())?;
    y.set_column_width(1, 18)?
        .set_column_width(2, 18)?
        .set_column_width(3, 18)?;
    wb.push_worksheet(y);
    wb.save(path)
}

/// Invoice template: merged blocks, borders, list validation, formulas that read another sheet.
pub(super) fn hoa_don(path: &Path) -> Result<(), XlsxError> {
    let f = Fm::new();
    let boxed = Format::new().set_border(FormatBorder::Thin);
    let mut wb = Workbook::new();
    let mut s = named("Hoá đơn")?;
    s.merge_range(
        0,
        0,
        0,
        5,
        "CÔNG TY CP THƯƠNG MẠI DỊCH VỤ HOÀNG LONG",
        &f.title,
    )?;
    s.merge_range(
        1,
        0,
        1,
        5,
        "12 Nguyễn Huệ, Quận 1, TP. Hồ Chí Minh - MST 0312345678",
        &f.wrap,
    )?;
    s.merge_range(3, 0, 3, 5, "HOÁ ĐƠN BÁN HÀNG", &f.title)?;
    s.write_string(5, 0, "Khách hàng:")?;
    s.merge_range(5, 1, 5, 4, KHACH[0], &boxed)?;
    s.write_datetime_with_format(5, 5, day(40)?, &f.date)?;
    heads(
        &mut s,
        7,
        &["STT", "Mặt hàng", "ĐVT", "SL", "Đơn giá", "Thành tiền"],
        &f.head,
    )?;
    let mut tot = 0u64;
    for i in 0..6u32 {
        let r = 8 + i;
        let (q, p) = (i + 2, GIA[i as usize]);
        tot += u64::from(q) * u64::from(p);
        s.write_number_with_format(r, 0, f64::from(i + 1), &boxed)?;
        s.write_string_with_format(r, 1, SP[i as usize], &boxed)?;
        s.write_string_with_format(r, 2, "Thùng", &boxed)?;
        s.write_number_with_format(r, 3, f64::from(q), &boxed)?;
        fx(
            &mut s,
            r,
            4,
            &format!("VLOOKUP(B{},'Danh mục'!$A$2:$B$9,2,FALSE)", r + 1),
            p,
            &f.money,
        )?;
        fx(
            &mut s,
            r,
            5,
            &format!("D{0}*E{0}", r + 1),
            u64::from(q) * u64::from(p),
            &f.money,
        )?;
    }
    s.merge_range(14, 0, 14, 4, "Cộng tiền hàng", &f.bold)?;
    fx(&mut s, 14, 5, "SUM(F9:F14)", tot, &f.money_b)?;
    s.merge_range(15, 0, 15, 4, "Thuế GTGT 8%", &f.bold)?;
    fx(&mut s, 15, 5, "F15*8%", tot as f64 * 0.08, &f.money)?;
    s.merge_range(16, 0, 16, 4, "Tổng thanh toán", &f.bold)?;
    fx(&mut s, 16, 5, "F15+F16", tot as f64 * 1.08, &f.money_b)?;
    s.add_data_validation(
        8,
        1,
        13,
        1,
        &DataValidation::new().allow_list_formula(Formula::new("='Danh mục'!$A$2:$A$9")),
    )?;
    s.set_column_width(1, 30)?
        .set_column_width(4, 16)?
        .set_column_width(5, 18)?;
    s.set_print_area(0, 0, 16, 5)?;
    let mut d = named("Danh mục")?;
    heads(&mut d, 0, &["Mặt hàng", "Đơn giá"], &f.head)?;
    for p in 0..8usize {
        d.write_string(1 + p as u32, 0, SP[p])?;
        d.write_number_with_format(1 + p as u32, 1, f64::from(GIA[p]), &f.money)?;
    }
    d.set_column_width(0, 28)?;
    wb.push_worksheet(s);
    wb.push_worksheet(d);
    wb.save(path)
}

/// One long plain sheet: 8,000 journal rows with an autofilter, a few formulas and a total.
pub(super) fn nhat_ky_dai(path: &Path) -> Result<(), XlsxError> {
    let f = Fm::new();
    let mut wb = Workbook::new();
    let mut s = named("Nhật ký")?;
    heads(
        &mut s,
        0,
        &[
            "Số CT",
            "Ngày",
            "Diễn giải",
            "TK Nợ",
            "TK Có",
            "Số tiền",
            "Lũy kế",
        ],
        &f.head,
    )?;
    let mut rng = Rng(101);
    let mut run = 0u64;
    for i in 0..8000u32 {
        let r = 1 + i;
        let amount = u64::from(rng.between(1, 500)) * 10_000;
        run += amount;
        s.write_string(r, 0, format!("PT{:05}", i + 1))?;
        s.write_datetime_with_format(r, 1, day(i % 84)?, &f.date)?;
        s.write_string(r, 2, format!("Thu tiền khách hàng {}", KHACH[rng.below(8)]))?;
        s.write_number(r, 3, 111.0)?;
        s.write_number(r, 4, 131.0)?;
        s.write_number_with_format(r, 5, amount as f64, &f.money)?;
        fx(
            &mut s,
            r,
            6,
            &if i == 0 {
                "F2".to_string()
            } else {
                format!("G{}+F{}", r, r + 1)
            },
            run,
            &f.money,
        )?;
    }
    s.autofilter(0, 0, 8000, 6)?.set_freeze_panes(1, 0)?;
    s.set_column_width(2, 44)?
        .set_column_width(5, 16)?
        .set_column_width(6, 18)?;
    s.write_string(0, 8, "Tổng")?;
    fx(&mut s, 0, 9, "SUM(F2:F8001)", run, &f.money_b)?;
    wb.push_worksheet(s);
    wb.save(path)
}

/// As a file is after years of copying: bloated styles and styled empty cells out to the
/// last column, frozen columns, a zoom.
pub(super) fn excel_bloat(path: &Path) -> Result<(), XlsxError> {
    use super::bloated::{bloated_workbook, Bloat};
    let b = Bloat {
        rows: 300,
        data_cols: 12,
        empty_per_row: 200,
        named_styles: 2_500,
        cell_xfs: 300,
    };
    std::fs::write(path, bloated_workbook(b)).map_err(XlsxError::IoError)
}
