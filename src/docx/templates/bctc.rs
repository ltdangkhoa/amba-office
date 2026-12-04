//! Thuyết minh báo cáo tài chính: the notes skeleton with a table of contents and a sample
//! amount table.

use super::pack::{
    body_p, bold, empty, heading, italic, para, pj, plain, run, sized, table, toc_field, Fields,
    TEXT_W,
};

fn amount_table() -> String {
    let widths = [TEXT_W - 2 * 2200, 2200, 2200];
    let head = |t: &str, a: &str| pj(a, &bold(t));
    let mut rows = vec![vec![
        head("Chỉ tiêu", "left"),
        head("Số cuối năm", "right"),
        head("Số đầu năm", "right"),
    ]];
    for (k, a, b) in [
        ("Tiền mặt", "125,000,000", "98,500,000"),
        ("Tiền gửi ngân hàng", "1,250,000,000", "980,250,000"),
        ("Các khoản tương đương tiền", "500,000,000", "0"),
    ] {
        rows.push(vec![
            pj("left", &plain(k)),
            pj("right", &plain(a)),
            pj("right", &plain(b)),
        ]);
    }
    rows.push(vec![
        pj("left", &bold("Cộng")),
        pj("right", &bold("1,875,000,000")),
        pj("right", &bold("1,078,750,000")),
    ]);
    table(&widths, &rows, true)
}

pub(super) fn body(f: &Fields) -> String {
    let w = TEXT_W / 2;
    let mut left = para(None, "", &bold(&f.org));
    left.push_str(&pj("left", &sized("Địa chỉ: [Địa chỉ]", 24, "")));
    let mut right = pj("center", &run("Mẫu số B 09-DN", "<w:b/><w:bCs/>"));
    right.push_str(&pj(
        "center",
        &sized(
            "(Ban hành theo Thông tư số 200/2014/TT-BTC)",
            22,
            "<w:i/><w:iCs/>",
        ),
    ));
    let mut s = table(&[w, TEXT_W - w], &[vec![left, right]], false);
    s.push_str(&para(
        Some("Title"),
        "",
        &plain("THUYẾT MINH BÁO CÁO TÀI CHÍNH"),
    ));
    s.push_str(&pj(
        "center",
        &italic(&format!(
            "Năm tài chính kết thúc ngày 31 tháng 12 năm {}",
            f.year()
        )),
    ));
    s.push_str(&pj("center", &bold("Mục lục")));
    s.push_str(&toc_field());

    s.push_str(&heading(1, "I. Đặc điểm hoạt động của doanh nghiệp"));
    s.push_str(&heading(2, "1. Hình thức sở hữu vốn"));
    s.push_str(&body_p(&format!(
        "{} là [loại hình doanh nghiệp], vốn điều lệ [số tiền] đồng.",
        f.org
    )));
    s.push_str(&heading(2, "2. Lĩnh vực kinh doanh và ngành nghề"));
    s.push_str(&body_p(&format!(
        "[Ngành nghề kinh doanh chính. {}]",
        f.subject
    )));
    s.push_str(&heading(
        1,
        "II. Kỳ kế toán, đơn vị tiền tệ sử dụng trong kế toán",
    ));
    s.push_str(&body_p("Kỳ kế toán năm bắt đầu từ ngày 01/01 và kết thúc vào ngày 31/12. Đơn vị tiền tệ sử dụng trong kế toán là đồng Việt Nam (VND)."));
    s.push_str(&heading(1, "III. Chuẩn mực và chế độ kế toán áp dụng"));
    s.push_str(&body_p(
        "[Chế độ kế toán doanh nghiệp, tuyên bố về việc tuân thủ chuẩn mực kế toán.]",
    ));
    s.push_str(&heading(1, "IV. Các chính sách kế toán áp dụng"));
    s.push_str(&heading(
        2,
        "1. Nguyên tắc ghi nhận tiền và các khoản tương đương tiền",
    ));
    s.push_str(&body_p("[Mô tả chính sách.]"));
    s.push_str(&heading(
        2,
        "2. Nguyên tắc ghi nhận hàng tồn kho và tài sản cố định",
    ));
    s.push_str(&body_p("[Mô tả chính sách.]"));
    s.push_str(&heading(
        1,
        "V. Thông tin bổ sung cho các khoản mục trình bày trong Bảng cân đối kế toán",
    ));
    s.push_str(&heading(2, "1. Tiền và các khoản tương đương tiền"));
    s.push_str(&para(
        Some("Caption"),
        "",
        &plain("Bảng 1. Tiền và các khoản tương đương tiền (đơn vị: VND)"),
    ));
    s.push_str(&amount_table());
    s.push_str(&empty());
    s.push_str(&heading(1, "VI. Thông tin bổ sung cho các khoản mục trình bày trong Báo cáo kết quả hoạt động kinh doanh"));
    s.push_str(&body_p(
        "[Doanh thu, giá vốn, chi phí, lợi nhuận theo từng khoản mục.]",
    ));
    s.push_str(&heading(1, "VII. Những thông tin khác"));
    s.push_str(&body_p(
        "[Các sự kiện sau ngày kết thúc kỳ kế toán, bên liên quan, thông tin so sánh.]",
    ));
    s.push_str(&empty());
    s
}
