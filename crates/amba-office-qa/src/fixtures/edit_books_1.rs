//! Recipes 1-8 of the editing sweep (see `edit_books`).

use std::path::Path;

use rust_xlsxwriter::{
    Chart, ChartType, ConditionalFormat3ColorScale, ConditionalFormatCell,
    ConditionalFormatCellRule, ConditionalFormatDataBar, ConditionalFormatFormula, DataValidation,
    Format, Formula, Note, Table, TableColumn, Url, Workbook, Worksheet, XlsxError,
};

use super::edit_books::*;

const RED: u32 = 0xFFC7CE;
const GREEN: u32 = 0xC6EFCE;

fn named(name: &str) -> Result<Worksheet, XlsxError> {
    let mut ws = Worksheet::new();
    ws.set_name(name)?;
    Ok(ws)
}

/// Sales ledger: 3,000 order rows, a price list, a summary by product with a chart.
pub(super) fn ban_hang(path: &Path) -> Result<(), XlsxError> {
    let f = Fm::new();
    let mut wb = Workbook::new();
    let mut s = named("Bán hàng")?;
    s.merge_range(0, 0, 0, 7, "SỔ BÁN HÀNG QUÝ IV/2026", &f.title)?;
    heads(
        &mut s,
        2,
        &[
            "Mã đơn",
            "Ngày",
            "Khách hàng",
            "Sản phẩm",
            "SL",
            "Đơn giá",
            "Thành tiền",
            "Thuế GTGT",
        ],
        &f.head,
    )?;
    let mut rng = Rng(11);
    let mut per = [0u64; 8];
    for i in 0..3000u32 {
        let r = 3 + i;
        let (p, q) = (rng.below(8), rng.between(1, 40));
        let total = u64::from(q) * u64::from(GIA[p]);
        per[p] += total;
        s.write_string(r, 0, format!("HD{:04}", i + 1))?;
        s.write_datetime_with_format(r, 1, day(i % 84)?, &f.date)?;
        s.write_string(r, 2, KHACH[rng.below(8)])?;
        s.write_string(r, 3, SP[p])?;
        s.write_number(r, 4, f64::from(q))?;
        fx(
            &mut s,
            r,
            5,
            &format!("VLOOKUP(D{0},'Danh mục'!$A$2:$B$9,2,FALSE)", r + 1),
            GIA[p],
            &f.money,
        )?;
        fx(&mut s, r, 6, &format!("E{0}*F{0}", r + 1), total, &f.money)?;
        fx(
            &mut s,
            r,
            7,
            &format!("G{0}*Thue", r + 1),
            total as f64 * 0.08,
            &f.money,
        )?;
    }
    s.set_freeze_panes(3, 1)?;
    s.autofilter(2, 0, 3002, 7)?;
    s.set_row_hidden(9)?;
    s.set_column_width(2, 30)?
        .set_column_width(3, 24)?
        .set_column_width(6, 16)?;
    s.add_data_validation(
        3,
        3,
        3002,
        3,
        &DataValidation::new().allow_list_formula(Formula::new("='Danh mục'!$A$2:$A$9")),
    )?;
    s.add_conditional_format(3, 6, 3002, 6, &ConditionalFormatDataBar::new())?;
    s.add_conditional_format(
        3,
        4,
        3002,
        4,
        &ConditionalFormatCell::new()
            .set_rule(ConditionalFormatCellRule::GreaterThan(35))
            .set_format(Format::new().set_background_color(GREEN)),
    )?;
    s.insert_note(
        2,
        6,
        &Note::new("Thành tiền = SL x đơn giá").set_author("Kế toán"),
    )?;
    s.write_url(
        0,
        9,
        Url::new("internal:'Tổng hợp'!A1").set_text("Xem tổng hợp"),
    )?;
    let mut d = named("Danh mục")?;
    heads(
        &mut d,
        0,
        &["Sản phẩm", "Đơn giá", "", "", "Thuế suất"],
        &f.head,
    )?;
    for p in 0..8 {
        d.write_string(1 + p as u32, 0, SP[p])?;
        d.write_number_with_format(1 + p as u32, 1, f64::from(GIA[p]), &f.money)?;
    }
    d.write_number_with_format(1, 4, 0.08, &f.pct)?;
    let mut t = named("Tổng hợp")?;
    heads(&mut t, 0, &["Sản phẩm", "Doanh thu", "Tỷ trọng"], &f.head)?;
    let sum: u64 = per.iter().sum();
    for p in 0..8 {
        let r = 1 + p as u32;
        t.write_string(r, 0, SP[p])?;
        fx(
            &mut t,
            r,
            1,
            &format!(
                "SUMIFS('Bán hàng'!$G$4:$G$3003,'Bán hàng'!$D$4:$D$3003,A{})",
                r + 1
            ),
            per[p],
            &f.money,
        )?;
        fx(
            &mut t,
            r,
            2,
            &format!("B{}/$B$10", r + 1),
            per[p] as f64 / sum as f64,
            &f.pct,
        )?;
    }
    t.write_string(9, 0, "Tổng")?;
    fx(&mut t, 9, 1, "SUM(B2:B9)", sum, &f.money_b)?;
    let mut ch = Chart::new(ChartType::Column);
    ch.add_series()
        .set_categories("'Tổng hợp'!$A$2:$A$9")
        .set_values("'Tổng hợp'!$B$2:$B$9");
    t.insert_chart(1, 4, &ch)?;
    t.set_column_width(0, 26)?.set_column_width(1, 18)?;
    wb.push_worksheet(s);
    wb.push_worksheet(d);
    wb.push_worksheet(t);
    wb.define_name("Thue", "='Danh mục'!$E$2")?;
    wb.define_name("DoanhThu", "='Tổng hợp'!$B$2:$B$9")?;
    wb.save(path)?;
    share_column(path, "xl/worksheets/sheet1.xml", "G", 4, 3003, 0, |r| {
        format!("E{r}*F{r}")
    })
}

/// Cash book as a table with totals, merged title, comments and links.
pub(super) fn so_quy(path: &Path) -> Result<(), XlsxError> {
    let f = Fm::new();
    let mut wb = Workbook::new();
    let mut s = named("Sổ quỹ")?;
    s.merge_range(0, 0, 1, 5, "SỔ QUỸ TIỀN MẶT THÁNG 11/2026", &f.title)?;
    let cols = ["Ngày", "Diễn giải", "Thu", "Chi", "Tồn quỹ", "Người nhận"];
    let table = Table::new()
        .set_name("SoQuy")
        .set_total_row(true)
        .set_columns(&[
            TableColumn::new()
                .set_header(cols[0])
                .set_total_label("Cộng"),
            TableColumn::new().set_header(cols[1]),
            TableColumn::new()
                .set_header(cols[2])
                .set_total_function(rust_xlsxwriter::TableFunction::Sum),
            TableColumn::new()
                .set_header(cols[3])
                .set_total_function(rust_xlsxwriter::TableFunction::Sum),
            TableColumn::new().set_header(cols[4]),
            TableColumn::new().set_header(cols[5]),
        ]);
    let mut rng = Rng(5);
    let mut bal = 20_000_000u64;
    for i in 0..60u32 {
        let r = 4 + i;
        let (thu, chi) = if i % 3 == 0 {
            (rng.between(1, 30) * 100_000, 0)
        } else {
            (0, rng.between(1, 9) * 100_000)
        };
        bal = bal + u64::from(thu) - u64::from(chi);
        s.write_datetime_with_format(r, 0, day(i / 2)?, &f.date)?;
        s.write_string(
            r,
            1,
            if thu > 0 {
                "Thu tiền bán hàng"
            } else {
                "Chi văn phòng phẩm, điện nước"
            },
        )?;
        s.write_number_with_format(r, 2, f64::from(thu), &f.money)?;
        s.write_number_with_format(r, 3, f64::from(chi), &f.money)?;
        let prev = if i == 0 {
            "20000000".to_string()
        } else {
            format!("E{r}")
        };
        fx(
            &mut s,
            r,
            4,
            &format!("{prev}+C{0}-D{0}", r + 1),
            bal,
            &f.money,
        )?;
        s.write_string(r, 5, NHAN_VIEN[rng.below(8)])?;
    }
    s.add_table(3, 0, 64, 5, &table)?;
    s.set_row_hidden(8)?.set_column_hidden(5)?;
    s.insert_note(
        4,
        1,
        &Note::new("Quỹ đầu kỳ 20.000.000").set_author("Thủ quỹ"),
    )?;
    s.write_url(
        1,
        7,
        Url::new("https://example.com/quy-che-thu-chi").set_text("Quy chế thu chi"),
    )?;
    s.set_column_width(0, 12)?
        .set_column_width(1, 34)?
        .set_column_width(2, 16)?
        .set_column_width(3, 16)?
        .set_column_width(4, 16)?;
    wb.push_worksheet(s);
    wb.save(path)
}

/// Financial statements: cross-sheet formulas, merged headers, negatives in red, percentages.
pub(super) fn bctc(path: &Path) -> Result<(), XlsxError> {
    let f = Fm::new();
    let mut wb = Workbook::new();
    let mut a = named("CĐKT")?;
    a.merge_range(0, 0, 0, 3, "BẢNG CÂN ĐỐI KẾ TOÁN", &f.title)?;
    heads(
        &mut a,
        1,
        &["Chỉ tiêu", "Mã số", "Cuối năm", "Đầu năm"],
        &f.head,
    )?;
    let rows = [
        ("Tiền", 110, 1_500_000_000i64, 1_200_000_000i64),
        ("Phải thu khách hàng", 131, 820_500_000, 640_000_000),
        ("Dự phòng phải thu", 137, -45_000_000, -30_000_000),
        ("Hàng tồn kho", 141, 2_310_000_000, 1_980_000_000),
        ("Nợ phải trả", 300, 2_100_000_000, 1_900_000_000),
        ("Vốn chủ sở hữu", 400, 2_485_500_000, 1_890_000_000),
    ];
    for (i, (n, m, a1, a0)) in rows.iter().enumerate() {
        let r = 2 + i as u32;
        a.write_string(r, 0, *n)?;
        a.write_number(r, 1, f64::from(*m))?;
        a.write_number_with_format(r, 2, *a1 as f64, &f.int)?;
        a.write_number_with_format(r, 3, *a0 as f64, &f.int)?;
    }
    a.write_string(8, 0, "Tổng tài sản")?;
    fx(&mut a, 8, 2, "SUM(C3:C6)", 4_586_000_000i64, &f.money_b)?;
    fx(&mut a, 8, 3, "SUM(D3:D6)", 3_790_000_000i64, &f.money_b)?;
    a.add_conditional_format(
        2,
        2,
        7,
        3,
        &ConditionalFormatCell::new()
            .set_rule(ConditionalFormatCellRule::LessThan(0))
            .set_format(
                Format::new()
                    .set_font_color(0x9C0006)
                    .set_background_color(RED),
            ),
    )?;
    a.set_column_width(0, 28)?
        .set_column_width(2, 18)?
        .set_column_width(3, 18)?;
    a.set_freeze_panes(2, 0)?;
    let mut k = named("KQKD")?;
    heads(
        &mut k,
        0,
        &["Chỉ tiêu", "Năm nay", "Năm trước", "Tăng trưởng"],
        &f.head,
    )?;
    let kq = [
        ("Doanh thu thuần", 9_800_000_000i64, 8_400_000_000i64),
        ("Giá vốn hàng bán", 7_100_000_000, 6_300_000_000),
        ("Chi phí bán hàng", 900_000_000, 800_000_000),
    ];
    for (i, (n, y1, y0)) in kq.iter().enumerate() {
        let r = 1 + i as u32;
        k.write_string(r, 0, *n)?;
        k.write_number_with_format(r, 1, *y1 as f64, &f.int)?;
        k.write_number_with_format(r, 2, *y0 as f64, &f.int)?;
        fx(
            &mut k,
            r,
            3,
            &format!("B{0}/C{0}-1", r + 1),
            *y1 as f64 / *y0 as f64 - 1.0,
            &f.pct,
        )?;
    }
    k.write_string(4, 0, "Lợi nhuận gộp")?;
    fx(&mut k, 4, 1, "B2-B3", 2_700_000_000i64, &f.int)?;
    fx(&mut k, 4, 2, "C2-C3", 2_100_000_000i64, &f.int)?;
    fx(
        &mut k,
        4,
        3,
        "B5/C5-1",
        2_700_000_000f64 / 2_100_000_000f64 - 1.0,
        &f.pct,
    )?;
    k.write_string(6, 0, "Tiền / Tổng tài sản")?;
    fx(
        &mut k,
        6,
        1,
        "'CĐKT'!C3/'CĐKT'!C9",
        1_500_000_000f64 / 4_586_000_000f64,
        &f.pct,
    )?;
    k.set_column_width(0, 26)?;
    wb.push_worksheet(a);
    wb.push_worksheet(k);
    wb.define_name("TongTaiSan", "='CĐKT'!$C$9")?;
    wb.save(path)
}

/// Payroll: 40 columns by 200 rows, hidden columns, colour scale, list validation.
pub(super) fn luong(path: &Path) -> Result<(), XlsxError> {
    let f = Fm::new();
    let mut wb = Workbook::new();
    let mut s = named("Bảng lương")?;
    let mut names = vec!["STT", "Họ tên", "Phòng", "Lương cơ bản", "Phụ cấp"];
    let days: Vec<String> = (1..=31).map(|d| format!("Ngày {d}")).collect();
    names.extend(days.iter().map(String::as_str));
    names.extend(["Công", "Thực lĩnh", "Ghi chú"]);
    heads(&mut s, 0, &names, &f.head)?;
    let mut rng = Rng(3);
    for i in 0..200u32 {
        let r = 1 + i;
        s.write_number(r, 0, f64::from(i + 1))?;
        s.write_string(r, 1, format!("{} {}", NHAN_VIEN[rng.below(8)], i + 1))?;
        s.write_string(r, 2, PHONG[rng.below(4)])?;
        let base = rng.between(8, 30) * 1_000_000;
        s.write_number_with_format(r, 3, f64::from(base), &f.money)?;
        s.write_number_with_format(r, 4, 500_000.0, &f.money)?;
        let mut cong = 0;
        for d in 0..31u16 {
            let x = rng.below(10) < 8;
            cong += u32::from(x);
            s.write_number(r, 5 + d, f64::from(u8::from(x)))?;
        }
        fx(
            &mut s,
            r,
            36,
            &format!("SUM(F{0}:AJ{0})", r + 1),
            cong,
            &Format::new(),
        )?;
        let pay = f64::from(base + 500_000) * f64::from(cong) / 26.0;
        fx(
            &mut s,
            r,
            37,
            &format!("(D{0}+E{0})*AK{0}/26", r + 1),
            pay,
            &f.money,
        )?;
    }
    s.set_freeze_panes(1, 2)?;
    s.set_column_hidden(4)?.set_column_hidden(5)?;
    s.set_column_width(1, 26)?
        .set_column_width(3, 16)?
        .set_column_width(37, 18)?;
    s.add_data_validation(
        1,
        2,
        200,
        2,
        &DataValidation::new().allow_list_strings(&PHONG)?,
    )?;
    s.add_conditional_format(1, 37, 200, 37, &ConditionalFormat3ColorScale::new())?;
    s.autofilter(0, 0, 200, 38)?;
    s.insert_note(0, 36, &Note::new("Công = số ngày có mặt"))?;
    wb.push_worksheet(s);
    let mut t = named("Tổng hợp")?;
    heads(&mut t, 0, &["Phòng", "Số NV", "Tổng thực lĩnh"], &f.head)?;
    for (i, p) in PHONG.iter().enumerate() {
        let r = 1 + i as u32;
        t.write_string(r, 0, *p)?;
        fx(
            &mut t,
            r,
            1,
            &format!("COUNTIF('Bảng lương'!$C$2:$C$201,A{})", r + 1),
            50,
            &f.int,
        )?;
        fx(
            &mut t,
            r,
            2,
            &format!(
                "SUMIF('Bảng lương'!$C$2:$C$201,A{},'Bảng lương'!$AL$2:$AL$201)",
                r + 1
            ),
            0,
            &f.money,
        )?;
    }
    wb.push_worksheet(t);
    wb.define_name("DanhSachNV", "='Bảng lương'!$B$2:$B$201")?;
    wb.save(path)
}

/// Inventory: 5,000 rows as a table, expression format, an array formula and a spill formula.
pub(super) fn ton_kho(path: &Path) -> Result<(), XlsxError> {
    let f = Fm::new();
    let mut wb = Workbook::new();
    let mut s = named("Tồn kho")?;
    let heads_ = [
        "Mã hàng",
        "Tên hàng",
        "Tồn",
        "Tối thiểu",
        "Giá vốn",
        "Giá trị tồn",
    ];
    let table = Table::new()
        .set_name("TonKho")
        .set_columns(&heads_.map(|h| TableColumn::new().set_header(h)));
    let mut rng = Rng(21);
    let mut total = 0u64;
    for i in 0..5000u32 {
        let r = 1 + i;
        let (q, min, cost) = (
            rng.between(0, 500),
            rng.between(20, 80),
            rng.between(2, 200) * 1000,
        );
        total += u64::from(q) * u64::from(cost);
        s.write_string(r, 0, format!("MH{:05}", i + 1))?;
        s.write_string(r, 1, format!("{} loại {}", SP[rng.below(8)], i % 7 + 1))?;
        s.write_number(r, 2, f64::from(q))?;
        s.write_number(r, 3, f64::from(min))?;
        s.write_number_with_format(r, 4, f64::from(cost), &f.money)?;
        fx(
            &mut s,
            r,
            5,
            &format!("C{0}*E{0}", r + 1),
            u64::from(q) * u64::from(cost),
            &f.money,
        )?;
    }
    s.add_table(0, 0, 5000, 5, &table)?;
    s.add_conditional_format(
        1,
        2,
        5000,
        2,
        &ConditionalFormatFormula::new()
            .set_rule("=$C2<$D2")
            .set_format(Format::new().set_background_color(RED)),
    )?;
    s.set_freeze_panes(1, 2)?;
    s.set_column_width(1, 34)?.set_column_width(5, 18)?;
    wb.push_worksheet(s);
    let mut t = named("Tổng hợp")?;
    t.write_string(0, 0, "Tổng giá trị tồn")?;
    fx(&mut t, 0, 1, "SUM('Tồn kho'!F2:F5001)", total, &f.money)?;
    t.write_string(1, 0, "Tổng tồn (mảng)")?;
    t.write_array_formula(
        1,
        1,
        1,
        1,
        Formula::new("=SUM('Tồn kho'!C2:C5001*('Tồn kho'!C2:C5001>0))").set_result("1250000"),
    )?;
    t.write_string(3, 0, "Số thứ tự (spill)")?;
    t.write_dynamic_array_formula(3, 1, 7, 1, Formula::new("=SEQUENCE(5)").set_result("1"))?;
    for r in 4..8u32 {
        t.write_number(r, 1, f64::from(r - 2))?;
    }
    t.set_column_width(0, 24)?.set_column_width(1, 20)?;
    wb.push_worksheet(t);
    wb.save(path)
}

/// Receivables: dates, ageing buckets, links to cells, comments, a colour scale.
pub(super) fn cong_no(path: &Path) -> Result<(), XlsxError> {
    let f = Fm::new();
    let mut wb = Workbook::new();
    let mut s = named("Công nợ")?;
    s.merge_range(0, 0, 0, 6, "CÔNG NỢ PHẢI THU ĐẾN 20/11/2026", &f.title)?;
    heads(
        &mut s,
        1,
        &[
            "Khách hàng",
            "Hoá đơn",
            "Ngày HĐ",
            "Hạn TT",
            "Số tiền",
            "Quá hạn (ngày)",
            "Nhóm",
        ],
        &f.head,
    )?;
    let mut rng = Rng(8);
    for i in 0..120u32 {
        let r = 2 + i;
        let amount = rng.between(1, 200) * 1_000_000;
        let over = rng.between(0, 120);
        s.write_string(r, 0, KHACH[rng.below(8)])?;
        s.write_string(r, 1, format!("HD{:04}", i + 1))?;
        s.write_datetime_with_format(r, 2, day(i % 40)?, &f.date)?;
        s.write_datetime_with_format(r, 3, day(i % 40 + 30)?, &f.date)?;
        s.write_number_with_format(r, 4, f64::from(amount), &f.money)?;
        fx(
            &mut s,
            r,
            5,
            &format!("MAX(0,DATE(2026,11,20)-D{})", r + 1),
            over,
            &Format::new(),
        )?;
        let g = if over > 90 {
            "Trên 90"
        } else if over > 30 {
            "31-90"
        } else {
            "Trong hạn"
        };
        fx(
            &mut s,
            r,
            6,
            &format!(
                "IF(F{0}>90,\"Trên 90\",IF(F{0}>30,\"31-90\",\"Trong hạn\"))",
                r + 1
            ),
            g,
            &Format::new(),
        )?;
    }
    s.write_url(2, 8, Url::new("internal:'Tóm tắt'!A1").set_text("Tóm tắt"))?;
    s.insert_note(
        1,
        5,
        &Note::new("Tính đến ngày 20/11/2026").set_author("Kế toán công nợ"),
    )?;
    s.add_conditional_format(2, 5, 121, 5, &ConditionalFormat3ColorScale::new())?;
    s.set_freeze_panes(2, 1)?;
    s.autofilter(1, 0, 121, 6)?;
    s.set_column_width(0, 32)?.set_column_width(4, 18)?;
    wb.push_worksheet(s);
    let mut t = named("Tóm tắt")?;
    heads(&mut t, 0, &["Nhóm", "Số tiền", "Tỷ lệ"], &f.head)?;
    for (i, g) in ["Trong hạn", "31-90", "Trên 90"].iter().enumerate() {
        let r = 1 + i as u32;
        t.write_string(r, 0, *g)?;
        fx(
            &mut t,
            r,
            1,
            &format!(
                "SUMIF('Công nợ'!$G$3:$G$122,A{},'Công nợ'!$E$3:$E$122)",
                r + 1
            ),
            0,
            &f.money,
        )?;
        fx(
            &mut t,
            r,
            2,
            &format!("B{}/SUM($B$2:$B$4)", r + 1),
            0.33,
            &f.pct,
        )?;
    }
    wb.push_worksheet(t);
    wb.save(path)
}

/// Budget: percentages, a colour scale, a column chart and a pie on a dashboard sheet.
pub(super) fn ngan_sach(path: &Path) -> Result<(), XlsxError> {
    let f = Fm::new();
    let mut wb = Workbook::new();
    let mut s = named("Ngân sách")?;
    heads(
        &mut s,
        0,
        &[
            "Khoản mục",
            "Kế hoạch",
            "Thực hiện",
            "Chênh lệch",
            "% thực hiện",
        ],
        &f.head,
    )?;
    let items = [
        "Lương",
        "Thuê văn phòng",
        "Marketing",
        "Điện nước",
        "Vận chuyển",
        "Khấu hao",
        "Tiếp khách",
        "Khác",
    ];
    let mut rng = Rng(14);
    for (i, n) in items.iter().enumerate() {
        let r = 1 + i as u32;
        let (plan, act) = (
            rng.between(20, 300) * 1_000_000,
            rng.between(20, 300) * 1_000_000,
        );
        s.write_string(r, 0, *n)?;
        s.write_number_with_format(r, 1, f64::from(plan), &f.money)?;
        s.write_number_with_format(r, 2, f64::from(act), &f.money)?;
        fx(
            &mut s,
            r,
            3,
            &format!("C{0}-B{0}", r + 1),
            i64::from(act) - i64::from(plan),
            &f.money,
        )?;
        fx(
            &mut s,
            r,
            4,
            &format!("IF(B{0}=0,0,C{0}/B{0})", r + 1),
            f64::from(act) / f64::from(plan),
            &f.pct,
        )?;
    }
    s.add_conditional_format(1, 4, 8, 4, &ConditionalFormat3ColorScale::new())?;
    s.add_conditional_format(
        1,
        3,
        8,
        3,
        &ConditionalFormatCell::new()
            .set_rule(ConditionalFormatCellRule::GreaterThan(0))
            .set_format(Format::new().set_font_color(0x9C0006)),
    )?;
    s.set_column_width(0, 22)?
        .set_column_width(1, 18)?
        .set_column_width(2, 18)?
        .set_column_width(3, 18)?;
    let mut d = named("Dashboard")?;
    d.write_string(0, 0, "Tổng kế hoạch")?;
    fx(&mut d, 0, 1, "SUM('Ngân sách'!B2:B9)", 0, &f.money)?;
    d.write_string(1, 0, "Tổng thực hiện")?;
    fx(&mut d, 1, 1, "SUM('Ngân sách'!C2:C9)", 0, &f.money)?;
    d.write_string(2, 0, "Tỷ lệ")?;
    fx(&mut d, 2, 1, "B2/B1", 1.0, &f.pct)?;
    let mut col_chart = Chart::new(ChartType::Column);
    col_chart
        .add_series()
        .set_categories("'Ngân sách'!$A$2:$A$9")
        .set_values("'Ngân sách'!$B$2:$B$9")
        .set_name("Kế hoạch");
    col_chart
        .add_series()
        .set_categories("'Ngân sách'!$A$2:$A$9")
        .set_values("'Ngân sách'!$C$2:$C$9")
        .set_name("Thực hiện");
    d.insert_chart(4, 0, &col_chart)?;
    let mut pie = Chart::new(ChartType::Pie);
    pie.add_series()
        .set_categories("'Ngân sách'!$A$2:$A$9")
        .set_values("'Ngân sách'!$C$2:$C$9");
    d.insert_chart(4, 8, &pie)?;
    d.set_column_width(0, 20)?.set_column_width(1, 20)?;
    wb.push_worksheet(s);
    wb.push_worksheet(d);
    wb.define_name("KeHoach", "='Ngân sách'!$B$2:$B$9")?;
    wb.save(path)
}

/// Price list: heavy merged cells, wrapped text, lookups across sheets, a list from a name.
pub(super) fn bang_gia(path: &Path) -> Result<(), XlsxError> {
    let f = Fm::new();
    let mut wb = Workbook::new();
    let mut s = named("Bảng giá")?;
    s.merge_range(
        0,
        0,
        1,
        5,
        "BẢNG GIÁ SỈ THÁNG 12/2026 (đã gồm VAT)",
        &f.title,
    )?;
    heads(
        &mut s,
        3,
        &["Nhóm", "Mã", "Tên hàng", "Quy cách", "Giá sỉ", "Giá lẻ"],
        &f.head,
    )?;
    let groups = ["Lương thực", "Gia vị", "Đồ uống"];
    for (g, name) in groups.iter().enumerate() {
        let r0 = 4 + g as u32 * 3;
        s.merge_range(r0, 0, r0 + 2, 0, name, &f.wrap)?;
        for k in 0..3u32 {
            let i = (g * 3 + k as usize) % 8;
            s.write_string(r0 + k, 1, format!("M{:03}", i + 1))?;
            s.write_string(r0 + k, 2, SP[i])?;
            s.write_string_with_format(
                r0 + k,
                3,
                "Thùng 12 gói, giao tận kho trong nội thành, đổi trả trong 7 ngày",
                &f.wrap,
            )?;
            s.write_number_with_format(r0 + k, 4, f64::from(GIA[i]), &f.money)?;
            fx(
                &mut s,
                r0 + k,
                5,
                &format!("E{}*1.15", r0 + k + 1),
                f64::from(GIA[i]) * 1.15,
                &f.money,
            )?;
        }
    }
    s.set_column_width(2, 28)?
        .set_column_width(3, 30)?
        .set_column_width(4, 14)?
        .set_column_width(5, 14)?;
    let mut q = named("Báo giá")?;
    heads(&mut q, 0, &["Mã", "Tên hàng", "SL", "Thành tiền"], &f.head)?;
    for r in 1..=8u32 {
        q.write_string(r, 0, format!("M{:03}", (r - 1) % 8 + 1))?;
        fx(
            &mut q,
            r,
            1,
            &format!(
                "IFERROR(INDEX('Bảng giá'!$C$5:$C$13,MATCH(A{},'Bảng giá'!$B$5:$B$13,0)),\"\")",
                r + 1
            ),
            SP[(r as usize - 1) % 8],
            &Format::new(),
        )?;
        q.write_number(r, 2, f64::from(r * 3))?;
        fx(
            &mut q,
            r,
            3,
            &format!(
                "IFERROR(C{0}*VLOOKUP(A{0},'Bảng giá'!$B$5:$F$13,4,FALSE),0)",
                r + 1
            ),
            0,
            &f.money,
        )?;
    }
    q.add_data_validation(
        1,
        0,
        8,
        0,
        &DataValidation::new().allow_list_formula(Formula::new("=MaHang")),
    )?;
    q.set_column_width(1, 30)?.set_column_width(3, 18)?;
    wb.push_worksheet(s);
    wb.push_worksheet(q);
    wb.define_name("MaHang", "='Bảng giá'!$B$5:$B$13")?;
    wb.save(path)
}
