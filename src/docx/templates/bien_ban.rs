//! Biên bản họp: meeting minutes.

use super::pack::{
    body_p, bold, empty, heading, national_header, para, pj, plain, signatures, Fields,
};

fn labelled(label: &str, value: &str) -> String {
    para(
        None,
        "<w:spacing w:after=\"60\"/>",
        &format!("{}{}", bold(label), plain(value)),
    )
}

pub(super) fn body(f: &Fields) -> String {
    let mut s = national_header();
    s.push_str(&pj("center", &bold(&f.org.to_uppercase())));
    s.push_str(&para(Some("Title"), "", &plain("BIÊN BẢN HỌP")));
    s.push_str(&pj("center", &plain(&format!("V/v: {}", f.subject))));
    s.push_str(&pj("center", &plain(&format!("Số: {}", f.number))));
    s.push_str(&empty());
    s.push_str(&labelled(
        "Thời gian: ",
        &format!("[Giờ phút], {}", f.date_line()),
    ));
    s.push_str(&labelled("Địa điểm: ", &f.place));
    s.push_str(&labelled("Chủ trì: ", "[Họ và tên, chức vụ]"));
    s.push_str(&labelled("Thư ký: ", "[Họ và tên, chức vụ]"));
    s.push_str(&labelled("Thành phần tham dự: ", &f.recipient));
    s.push_str(&heading(1, "I. Nội dung cuộc họp"));
    s.push_str(&body_p("[Mục 1: nội dung, ý kiến phát biểu.]"));
    s.push_str(&body_p("[Mục 2: nội dung, ý kiến phát biểu.]"));
    s.push_str(&heading(1, "II. Kết luận"));
    s.push_str(&body_p(
        "[Các quyết định, người phụ trách và thời hạn thực hiện.]",
    ));
    s.push_str(&heading(1, "III. Kết thúc"));
    s.push_str(&body_p("Cuộc họp kết thúc lúc [giờ phút] cùng ngày. Biên bản được lập thành [số] bản và đã được các thành viên thông qua."));
    s.push_str(&empty());
    s.push_str(&signatures(
        ("THƯ KÝ", "(Ký, ghi rõ họ tên)", "[Họ và tên]"),
        ("CHỦ TRÌ", "(Ký, ghi rõ họ tên)", "[Họ và tên]"),
    ));
    s.push_str(&empty());
    s
}
