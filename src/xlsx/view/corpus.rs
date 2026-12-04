//! Synthetic workbooks for the view reader's tests, its bench and the app's viewport parity
//! test. Generated in memory; no files.

use rust_xlsxwriter::{Format, Formula, Workbook as Writer};

/// Synthetic corpus: offset data, gaps, Unicode strings, booleans, formulas with cached
/// numeric results, merges, a hidden sheet.
pub fn parity_corpus() -> Vec<Vec<u8>> {
    let mut books = Vec::new();

    let mut wb = Writer::new();
    let ws = wb.add_worksheet().set_name("Dữ liệu").unwrap();
    for (c, h) in [
        "Mã KH",
        "Tên",
        "Số lượng",
        "Đơn giá",
        "Thành tiền",
        "Đã trả",
    ]
    .iter()
    .enumerate()
    {
        ws.write_string(2, c as u16 + 1, *h).unwrap();
    }
    for i in 0..60u32 {
        let r = i + 3;
        if i % 7 == 3 {
            continue; // an empty row inside the range
        }
        ws.write_string(r, 1, format!("KH-{i:04}")).unwrap();
        ws.write_string(r, 2, ["Ánh", "Bình", "Chí", "Đạt"][i as usize % 4])
            .unwrap();
        ws.write_number(r, 3, (i * 3) as f64).unwrap();
        ws.write_number(r, 4, 1250.5 + i as f64).unwrap();
        let result = ((i * 3) as f64 * (1250.5 + i as f64)).to_string();
        ws.write_formula(
            r,
            5,
            Formula::new(format!("=D{0}*E{0}", r + 1)).set_result(result),
        )
        .unwrap();
        ws.write_boolean(r, 6, i % 2 == 0).unwrap();
    }
    ws.merge_range(70, 1, 70, 4, "Ghi chú: số liệu tạm tính", &Format::new())
        .unwrap();
    let h = wb.add_worksheet().set_name("Ẩn").unwrap();
    h.set_hidden(true);
    h.write_string(0, 0, "bí mật").unwrap();
    books.push(wb.save_to_buffer().unwrap());

    let mut wb = Writer::new();
    let ws = wb.add_worksheet();
    for r in 0..300u32 {
        for c in 0..12u16 {
            if (r + c as u32).is_multiple_of(5) {
                continue;
            }
            if c % 3 == 0 {
                ws.write_string(r, c, format!("r{r}c{c} ổ")).unwrap();
            } else {
                ws.write_number(r, c, r as f64 * 0.5 - c as f64).unwrap();
            }
        }
    }
    books.push(wb.save_to_buffer().unwrap());
    books
}

pub fn big_book(rows: u32) -> Vec<u8> {
    let mut wb = Writer::new();
    let date = Format::new().set_num_format("dd/mm/yyyy");
    let ws = wb.add_worksheet().set_name("Sổ cái").unwrap();
    let headers = [
        "Mã",
        "Khách hàng",
        "Nhóm",
        "SL",
        "Đơn giá",
        "Thành tiền",
        "Thuế",
        "Ngày",
        "Ghi chú",
        "Kỳ",
    ];
    for (c, h) in headers.iter().enumerate() {
        ws.write_string(0, c as u16, *h).unwrap();
    }
    ws.set_freeze_panes(1, 0).unwrap();
    for i in 1..=rows {
        let qty = (i % 97) as f64;
        let price = 1000.0 + (i % 13) as f64 * 250.5;
        ws.write_string(i, 0, format!("HD-{i:06}")).unwrap();
        ws.write_string(i, 1, format!("Khách {}", i % 5000))
            .unwrap();
        ws.write_string(
            i,
            2,
            ["Bán lẻ", "Bán sỉ", "Đại lý", "Nội bộ"][i as usize % 4],
        )
        .unwrap();
        ws.write_number(i, 3, qty).unwrap();
        ws.write_number(i, 4, price).unwrap();
        let f = Formula::new(format!("=D{0}*E{0}", i + 1)).set_result((qty * price).to_string());
        ws.write_formula(i, 5, f).unwrap();
        ws.write_number(i, 6, qty * price * 0.1).unwrap();
        ws.write_number_with_format(i, 7, 45000.0 + (i % 365) as f64, &date)
            .unwrap();
        if i % 3 == 0 {
            ws.write_string(i, 8, "đã đối chiếu").unwrap();
        }
        ws.write_number(i, 9, (2024 + i % 3) as f64).unwrap();
    }
    wb.save_to_buffer().unwrap()
}
