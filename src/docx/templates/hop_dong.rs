//! Hợp đồng dịch vụ: a generic service contract skeleton.

use super::pack::{
    body_p, bold, empty, heading, national_header, para, pj, plain, signatures, table, Fields,
    TEXT_W,
};

fn party(label: &str, name: &str) -> String {
    let w0 = 2600;
    let rows: Vec<Vec<String>> = [
        ("Tên đơn vị", name),
        ("Địa chỉ", "[Địa chỉ]"),
        ("Mã số thuế", "[Mã số thuế]"),
        ("Đại diện", "[Họ và tên]"),
        ("Chức vụ", "[Chức vụ]"),
        ("Điện thoại", "[Số điện thoại]"),
        ("Tài khoản", "[Số tài khoản, ngân hàng]"),
    ]
    .iter()
    .map(|(k, v)| vec![pj("left", &plain(k)), pj("left", &plain(v))])
    .collect();
    let mut s = para(
        None,
        "<w:keepNext/><w:spacing w:before=\"160\" w:after=\"80\"/>",
        &bold(label),
    );
    s.push_str(&table(&[w0, TEXT_W - w0], &rows, true));
    s
}

pub(super) fn body(f: &Fields) -> String {
    let mut s = national_header();
    s.push_str(&para(Some("Title"), "", &plain("HỢP ĐỒNG DỊCH VỤ")));
    s.push_str(&pj("center", &plain(&format!("Số: {}", f.number))));
    for l in [
        "- Căn cứ Bộ luật Dân sự số 91/2015/QH13;",
        "- Căn cứ Luật Thương mại số 36/2005/QH11;",
        "- Căn cứ nhu cầu và khả năng của hai bên.",
    ] {
        s.push_str(&para(
            None,
            "<w:spacing w:after=\"40\"/><w:jc w:val=\"both\"/>",
            &plain(l),
        ));
    }
    s.push_str(&body_p(&format!(
        "Hôm nay, {}, tại {}, chúng tôi gồm:",
        f.date_line(),
        f.place
    )));
    s.push_str(&party("BÊN A (Bên sử dụng dịch vụ)", &f.recipient));
    s.push_str(&party("BÊN B (Bên cung cấp dịch vụ)", &f.org));
    s.push_str(&empty());
    s.push_str(&body_p(
        "Hai bên thỏa thuận ký hợp đồng với các điều khoản sau:",
    ));

    let clauses: [(&str, String); 9] = [
        (
            "Điều 1. Nội dung dịch vụ",
            format!("Bên B cung cấp cho Bên A dịch vụ: {}.", f.subject),
        ),
        (
            "Điều 2. Thời gian và địa điểm thực hiện",
            "[Thời gian bắt đầu, thời hạn hoàn thành, địa điểm thực hiện.]".into(),
        ),
        (
            "Điều 3. Giá trị hợp đồng và thanh toán",
            "[Giá trị hợp đồng (đã hoặc chưa gồm thuế GTGT), tiến độ và hình thức thanh toán.]".into(),
        ),
        (
            "Điều 4. Quyền và nghĩa vụ của Bên A",
            "[Cung cấp thông tin, thanh toán đúng hạn, nghiệm thu dịch vụ.]".into(),
        ),
        (
            "Điều 5. Quyền và nghĩa vụ của Bên B",
            "[Thực hiện đúng chất lượng và thời hạn, báo cáo tiến độ, bảo hành.]".into(),
        ),
        (
            "Điều 6. Bảo mật thông tin",
            "[Hai bên giữ bí mật thông tin của nhau trong và sau thời hạn hợp đồng.]".into(),
        ),
        (
            "Điều 7. Vi phạm và chấm dứt hợp đồng",
            "[Phạt vi phạm, bồi thường thiệt hại, điều kiện chấm dứt trước hạn.]".into(),
        ),
        (
            "Điều 8. Giải quyết tranh chấp",
            "[Thương lượng trước; nếu không được thì đưa ra Tòa án có thẩm quyền.]".into(),
        ),
        (
            "Điều 9. Điều khoản chung",
            "Hợp đồng có hiệu lực kể từ ngày ký, được lập thành 02 bản có giá trị như nhau, mỗi bên giữ 01 bản."
                .into(),
        ),
    ];
    for (h, t) in &clauses {
        s.push_str(&heading(1, h));
        s.push_str(&body_p(t));
    }
    s.push_str(&empty());
    s.push_str(&signatures(
        (
            "ĐẠI DIỆN BÊN A",
            "(Ký, ghi rõ họ tên, đóng dấu)",
            "[Họ và tên]",
        ),
        (
            "ĐẠI DIỆN BÊN B",
            "(Ký, ghi rõ họ tên, đóng dấu)",
            "[Họ và tên]",
        ),
    ));
    s.push_str(&empty());
    s
}
