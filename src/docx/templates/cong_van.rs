//! Công văn: the administrative letter of Nghị định 30/2020/NĐ-CP.

use super::pack::{body_p, bold, empty, italic, pj, plain, rule, sized, table, Fields, TEXT_W};

pub(super) fn body(f: &Fields) -> String {
    let left_w = 4200;
    let mut left = pj("center", &sized("[TÊN CƠ QUAN CHỦ QUẢN]", 26, ""));
    left.push_str(&pj(
        "center",
        &sized(&f.org.to_uppercase(), 26, "<w:b/><w:bCs/>"),
    ));
    left.push_str(&rule(1100));
    left.push_str(&pj("center", &sized(&format!("Số: {}", f.number), 26, "")));

    let mut right = pj(
        "center",
        &sized("CỘNG HÒA XÃ HỘI CHỦ NGHĨA VIỆT NAM", 26, "<w:b/><w:bCs/>"),
    );
    right.push_str(&pj(
        "center",
        &sized("Độc lập - Tự do - Hạnh phúc", 28, "<w:b/><w:bCs/>"),
    ));
    right.push_str(&rule(1100));
    right.push_str(&pj(
        "center",
        &sized(
            &format!("{}, {}", f.place, f.date_line()),
            28,
            "<w:i/><w:iCs/>",
        ),
    ));

    let mut s = table(&[left_w, TEXT_W - left_w], &[vec![left, right]], false);
    s.push_str(&pj("left", &sized(&format!("V/v {}", f.subject), 26, "")));
    s.push_str(&empty());
    s.push_str(&pj(
        "center",
        &format!("{}{}", bold("Kính gửi: "), plain(&f.recipient)),
    ));
    s.push_str(&empty());
    s.push_str(&body_p(
        "[Nội dung công văn: nêu căn cứ, đề nghị hoặc thông báo của cơ quan.]",
    ));
    s.push_str(&body_p(
        "[Đoạn tiếp theo: nêu rõ thời hạn, đầu mối liên hệ và nội dung cần phối hợp.]",
    ));
    s.push_str(&body_p("Trân trọng./."));
    s.push_str(&empty());

    let mut recv = pj(
        "left",
        &sized("Nơi nhận:", 24, "<w:b/><w:bCs/><w:i/><w:iCs/>"),
    );
    for line in [
        "- Như trên;",
        "- [Đơn vị liên quan];",
        "- Lưu: VT, [Đơn vị soạn thảo].",
    ] {
        recv.push_str(&pj("left", &sized(line, 22, "")));
    }
    let mut sign = pj("center", &bold("[CHỨC VỤ NGƯỜI KÝ]"));
    sign.push_str(&pj("center", &italic("(Chữ ký, dấu)")));
    for _ in 0..3 {
        sign.push_str(&empty());
    }
    sign.push_str(&pj("center", &bold("[Họ và tên]")));
    s.push_str(&table(
        &[TEXT_W / 2, TEXT_W - TEXT_W / 2],
        &[vec![recv, sign]],
        false,
    ));
    s.push_str(&empty());
    s
}
