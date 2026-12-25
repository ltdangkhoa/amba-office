//! The deck recipes of the Slides editing corpus (see `deck_edit`): each is a made-up
//! Vietnamese SME deck that mixes constructs the way real files do. Made-up text only.

use super::deck_edit::*;

const VN: [&str; 8] = [
    "Doanh thu quý bốn dự kiến tăng 12,5% so với cùng kỳ năm trước",
    "Cửa hàng Hoàng Long mở thêm hai chi nhánh tại Quận 7 và Thủ Đức",
    "Nguyễn Thị Thuỳ Dương phụ trách kế hoạch bán hàng khu vực miền Nam",
    "Chi phí vận chuyển giảm nhờ tối ưu tuyến giao hàng nội thành",
    "Khách hàng thân thiết nhận ưu đãi giảm giá 8% cho đơn từ 2 triệu đồng",
    "Đề nghị các phòng ban gửi báo cáo tiến độ trước ngày 25 tháng 11",
    "Tồn kho cuối tháng được kiểm kê và đối chiếu với sổ kế toán",
    "Kế hoạch tuyển dụng 15 nhân viên bán hàng và 3 nhân viên kho",
];
const CJK: [&str; 3] = [
    "这是一份中英越三语混排的测试幻灯片，包含中文段落。",
    "日本語の文章です。ルビや句読点を含みます。",
    "한국어 문장 테스트입니다. 베트남어와 함께 쓰입니다.",
];

fn vn(i: usize) -> &'static str {
    VN[i % VN.len()]
}

fn deck(name: &'static str, slides: Vec<Slide>, styled: bool) -> Deck {
    Deck {
        name,
        slides,
        styled,
    }
}

fn bold(t: &str) -> String {
    rf(r#"b="1""#, "", t)
}

/// Title slide, then title + content slides with plain bullets and an empty-paragraph gap.
fn tieu_de_noi_dung() -> Deck {
    let s1 = tieu_de_slide(
        "Kế hoạch kinh doanh quý bốn 2026",
        &(pt("Công ty Hoàng Long") + &pt("Phòng Kinh doanh")),
    );
    let s2 = Slide::new(2).add(title(2, "Mục tiêu doanh thu")).add(body(
        3,
        &(pt(vn(0)) + &pt(vn(1)) + &pt(vn(2)) + &p("", "", "") + &pt(vn(3))),
    ));
    let s3 = Slide::new(2)
        .add(title(2, "Ngắn"))
        .add(body(3, &pt("Một dòng")));
    let s4 = Slide::new(5).add(title(2, "Tiêu đề không có nội dung đi kèm trên slide này"));
    deck("tieu-de-noi-dung", vec![s1, s2, s3, s4], false)
}

fn tieu_de_slide(t: &str, sub: &str) -> Slide {
    Slide::new(1)
        .add(ph(2, "Title", r#"type="ctrTitle""#, "<a:bodyPr/>", &pt(t)))
        .add(ph(
            3,
            "Subtitle",
            r#"type="subTitle" idx="1""#,
            "<a:bodyPr/>",
            sub,
        ))
}

/// Five bullet levels, custom bullets, numbering, and paragraphs without a bullet.
fn da_cap_bullet() -> Deck {
    let mut b = String::new();
    for (i, lvl) in [0u8, 1, 2, 3, 4, 2, 1, 0].into_iter().enumerate() {
        b += &pl(lvl, vn(i));
    }
    let numbered: String = (0..4)
        .map(|i| {
            p(
                r#"marL="457200" indent="-457200""#,
                r#"<a:buFont typeface="+mj-lt"/><a:buAutoNum type="arabicPeriod"/>"#,
                &r(vn(i + 2)),
            )
        })
        .collect();
    let custom = p(
        r#"marL="342900" indent="-342900""#,
        r#"<a:buFont typeface="Wingdings"/><a:buChar char="§"/>"#,
        &r("Gạch đầu dòng riêng của người dùng"),
    ) + &p(
        r#"marL="0" indent="0""#,
        "<a:buNone/>",
        &r("Đoạn không có dấu đầu dòng"),
    ) + &p(
        r#"lvl="1" marL="800100" indent="-342900""#,
        r#"<a:buClr><a:srgbClr val="C00000"/></a:buClr><a:buChar char="–"/>"#,
        &r("Cấp hai có màu dấu riêng"),
    );
    deck(
        "da-cap-bullet",
        vec![
            Slide::new(2)
                .add(title(2, "Kế hoạch nhiều cấp"))
                .add(body(3, &b)),
            Slide::new(2)
                .add(title(2, "Các bước triển khai"))
                .add(body(3, &numbered)),
            Slide::new(2)
                .add(title(2, "Dấu đầu dòng riêng"))
                .add(body(3, &custom)),
        ],
        false,
    )
}

/// Free text boxes: rotated, centred, no-wrap, anchored bottom, in columns, with insets.
fn hop_chu_nhat() -> Deck {
    let s1 = Slide::new(5)
        .add(title(2, "Thông báo tuyển dụng"))
        .add(textbox(
            3,
            "Ghi chú 1",
            "",
            (838_200, 1_700_000, 4_500_000, 1_200_000),
            r#"<a:bodyPr wrap="square" rtlCol="0"/>"#,
            &(pt(vn(7)) + &pt("Liên hệ phòng Nhân sự")),
        ))
        .add(textbox(
            4,
            "Căn giữa",
            "",
            (6_000_000, 1_700_000, 5_000_000, 900_000),
            r#"<a:bodyPr wrap="square" anchor="ctr"/>"#,
            &p(
                r#"algn="ctr""#,
                "",
                &rf(r#"b="1" sz="2800""#, "", "ƯU ĐÃI THÁNG MƯỜI MỘT"),
            ),
        ))
        .add(textbox(
            5,
            "Xoay",
            r#" rot="900000""#,
            (1_000_000, 4_200_000, 4_000_000, 700_000),
            r#"<a:bodyPr wrap="square"/>"#,
            &pt("Nhãn nghiêng 15 độ"),
        ))
        .add(textbox(
            6,
            "Không ngắt dòng",
            "",
            (6_000_000, 4_200_000, 5_000_000, 500_000),
            r#"<a:bodyPr wrap="none"/>"#,
            &pt("Một dòng dài không ngắt dòng nằm trong hộp văn bản này"),
        ))
        .add(textbox(
            7,
            "Hai cột",
            "",
            (838_200, 5_200_000, 10_000_000, 1_000_000),
            r#"<a:bodyPr numCol="2" spcCol="180000"><a:noAutofit/></a:bodyPr>"#,
            &(pt(vn(4)) + &pt(vn(5)) + &pt(vn(6))),
        ));
    let s2 = Slide::new(6)
        .add(textbox(
            2,
            "Đáy",
            "",
            (838_200, 4_800_000, 6_000_000, 1_500_000),
            r#"<a:bodyPr wrap="square" lIns="180000" tIns="90000" anchor="b"/>"#,
            &(pt("Dòng một neo dưới") + &pt("Dòng hai neo dưới")),
        ))
        .add(textbox(
            3,
            "Rỗng",
            "",
            (7_000_000, 1_000_000, 3_000_000, 600_000),
            r#"<a:bodyPr wrap="square"/>"#,
            &p("", "", ""),
        ))
        .add(textbox(
            4,
            "Chỉ ngắt dòng",
            "",
            (7_000_000, 2_000_000, 3_000_000, 800_000),
            r#"<a:bodyPr wrap="square"/>"#,
            &p("", "", &(r("Trên") + br() + &r("Dưới"))),
        ));
    deck("hop-chu-nhat", vec![s1, s2], false)
}

/// Shapes with text, a group, a group inside a group.
fn hinh_nhom() -> Deck {
    let inner = group(
        10,
        "Nhóm con",
        (6_200_000, 3_300_000, 4_400_000, 1_200_000),
        &(shape(
            11,
            "Hộp A",
            (6_200_000, 3_300_000, 2_100_000, 1_200_000),
            "DDEBF7",
            &pt("Kho hàng"),
        ) + &shape(
            12,
            "Hộp B",
            (8_500_000, 3_300_000, 2_100_000, 1_200_000),
            "FCE4D6",
            &(pt("Vận chuyển") + &pt("Giao nhanh")),
        )),
    );
    let outer = group(
        8,
        "Nhóm ngoài",
        (838_200, 1_700_000, 9_800_000, 3_000_000),
        &(shape(
            9,
            "Hộp đầu",
            (838_200, 1_700_000, 4_000_000, 1_200_000),
            "E2EFDA",
            &pt("Nhận đơn hàng"),
        ) + &inner),
    );
    let s1 = Slide::new(5).add(title(2, "Quy trình bán hàng")).add(outer);
    let s2 = Slide::new(5)
        .add(title(2, "Ba bước"))
        .add(shape(
            3,
            "Bước 1",
            (838_200, 2_000_000, 3_200_000, 1_400_000),
            "DDEBF7",
            &pt("Tư vấn"),
        ))
        .add(shape(
            4,
            "Bước 2",
            (4_500_000, 2_000_000, 3_200_000, 1_400_000),
            "FFF2CC",
            &p("", "", &bold("Báo giá")),
        ))
        .add(group(
            5,
            "Nhóm đơn",
            (8_000_000, 2_000_000, 3_200_000, 1_400_000),
            &shape(
                6,
                "Bước 3",
                (8_000_000, 2_000_000, 3_200_000, 1_400_000),
                "FCE4D6",
                &pt("Chốt đơn"),
            ),
        ));
    deck("hinh-nhom", vec![s1, s2], false)
}

/// Tables: a header row, merged cells across and down, multi-paragraph cells.
fn bang_so_lieu() -> Deck {
    let head = |t: &str| tc("", &p("", "", &bold(t)));
    let cell = |t: &str| tc("", &pt(t));
    let t1 = table(
        3,
        "Doanh thu",
        (838_200, 1_800_000, 10_000_000),
        4,
        &[
            vec![head("Khu vực"), head("Quý 2"), head("Quý 3"), head("Quý 4")],
            vec![
                cell("Hồ Chí Minh"),
                cell("4.200"),
                cell("4.650"),
                cell("5.100"),
            ],
            vec![cell("Hà Nội"), cell("2.900"), cell("3.050"), cell("3.400")],
            vec![cell("Đà Nẵng"), cell("1.100"), cell("1.250"), cell("1.300")],
        ],
    );
    let t2 = table(
        3,
        "Gộp ô",
        (838_200, 1_800_000, 10_000_000),
        3,
        &[
            vec![
                tc(
                    r#" gridSpan="3""#,
                    &p(r#"algn="ctr""#, "", &bold("Báo cáo tồn kho tháng mười một")),
                ),
                tc_merged(r#" hMerge="1""#),
                tc_merged(r#" hMerge="1""#),
            ],
            vec![
                tc(r#" rowSpan="2""#, &pt("Nhóm hàng điện tử")),
                cell("Laptop"),
                cell("120"),
            ],
            vec![tc_merged(r#" vMerge="1""#), cell("Điện thoại"), cell("340")],
            vec![
                cell("Ghi chú"),
                tc(
                    r#" gridSpan="2""#,
                    &(pt(vn(6)) + &pt("Cập nhật ngày 20/11/2026")),
                ),
                tc_merged(r#" hMerge="1""#),
            ],
        ],
    );
    deck(
        "bang-so-lieu",
        vec![
            Slide::new(5)
                .add(title(2, "Doanh thu theo khu vực (triệu đồng)"))
                .add(t1),
            Slide::new(5).add(title(2, "Tồn kho")).add(t2).add(textbox(
                4,
                "Chú thích",
                "",
                (838_200, 5_600_000, 8_000_000, 500_000),
                "<a:bodyPr/>",
                &pt("Số liệu chưa kiểm toán"),
            )),
        ],
        false,
    )
}

/// Slides with speaker notes.
fn ghi_chu_dien_gia() -> Deck {
    let a = Slide::new(2)
        .add(title(2, "Giới thiệu sản phẩm"))
        .add(body(3, &(pt(vn(1)) + &pt(vn(4)))))
        .notes("Nhấn mạnh chương trình ưu đãi trước khi sang slide sau");
    let b = Slide::new(2)
        .add(title(2, "Kênh phân phối"))
        .add(body(3, &(pl(0, vn(2)) + &pl(1, vn(5)))))
        .notes(&format!("{}. {}", vn(0), vn(3)));
    let c = Slide::new(5)
        .add(title(2, "Hỏi đáp"))
        .notes("Dành mười phút cho câu hỏi của khách hàng");
    deck("ghi-chu-dien-gia", vec![a, b, c], false)
}

/// Hyperlinks: to a web page, to another slide, over a whole run and inside a longer sentence.
fn lien_ket() -> Deck {
    let mut a = Slide::new(2);
    let web = a.link(true, "https://hoanglong.example.vn/bao-gia");
    let mail = a.link(true, "mailto:kinhdoanh@hoanglong.example.vn");
    let jump = a.link(false, "slide2.xml");
    let link = |id: &str, t: &str| rf("", &format!(r#"<a:hlinkClick r:id="{id}"/>"#), t);
    let a = a.add(title(2, "Tài liệu tham khảo")).add(body(
        3,
        &(p(
            "",
            "",
            &(r("Xem bảng giá tại ") + &link(&web, "trang báo giá") + &r(" của công ty.")),
        ) + &p("", "", &link(&mail, "kinhdoanh@hoanglong.example.vn"))
            + &p(
                "",
                "",
                &(link(&jump, "Chuyển tới slide hai") + &r(" để xem kế hoạch.")),
            )
            + &pt(vn(5))),
    ));
    let b = Slide::new(2)
        .add(title(2, "Kế hoạch"))
        .add(body(3, &pt(vn(7))));
    deck("lien-ket", vec![a, b], false)
}

/// Fields: slide number and date placeholders, and fields inside body text.
fn truong_so_trang() -> Deck {
    let dt = |id| {
        ph(
            id,
            "Date",
            r#"type="dt" sz="half" idx="10""#,
            "<a:bodyPr/>",
            &p("", "", &fld("datetime1", "20/11/2026")),
        )
    };
    let ftr = |id| {
        ph(
            id,
            "Footer",
            r#"type="ftr" sz="quarter" idx="11""#,
            "<a:bodyPr/>",
            &pt("Công ty Hoàng Long - Lưu hành nội bộ"),
        )
    };
    let mk = |n: u32| {
        Slide::new(2)
            .add(title(2, &format!("Báo cáo tuần {n}")))
            .add(body(
                3,
                &(p(
                    "",
                    "",
                    &(r("Trang hiện tại: ")
                        + &fld("slidenum", &n.to_string())
                        + &r(" trên tổng số slide.")),
                ) + &p(
                    "",
                    "",
                    &(r("Ngày lập báo cáo: ") + &fld("datetime1", "20/11/2026")),
                ) + &pt(vn(n as usize))),
            ))
            .add(dt(4))
            .add(ftr(5))
            .add(sld_num(6, n))
    };
    deck("truong-so-trang", vec![mk(1), mk(2), mk(3)], false)
}

/// Mixed run formatting: bold, italic, underline, colour, size, strike, super/subscript, line breaks.
fn dinh_dang_tron() -> Deck {
    let mixed = p(
        "",
        "",
        &(r("Doanh thu ")
            + &bold("tăng mạnh")
            + &r(" trong ")
            + &rf(r#"i="1" u="sng""#, "", "quý bốn")
            + &r(", đạt ")
            + &rf(r#"sz="2800""#, &color("C00000"), "12,5%")
            + &r(" so với kế hoạch.")),
    );
    let scripts = p(
        "",
        "",
        &(r("Diện tích 120 m")
            + &rf(r#"baseline="30000""#, "", "2")
            + &r(" và công thức H")
            + &rf(r#"baseline="-25000""#, "", "2")
            + &r("O ")
            + &rf(r#"strike="sngStrike""#, "", "giá cũ")
            + &r(" giá mới")),
    );
    let lines = p(
        "",
        "",
        &(bold("Địa chỉ:")
            + br()
            + &r("12 Nguyễn Huệ, Quận 1")
            + br()
            + &r("Thành phố Hồ Chí Minh")),
    );
    let fonts = p(
        "",
        "",
        &(rf(
            "",
            r#"<a:latin typeface="Times New Roman"/>"#,
            "Chữ có phông Times, ",
        ) + &rf(
            r#"sz="1400""#,
            r#"<a:latin typeface="Courier New"/>"#,
            "chữ mã nhỏ, ",
        ) + &rf(r#"cap="all""#, "", "chữ in hoa tự động")),
    );
    let many: String = (0..9)
        .map(|i| {
            if i % 2 == 0 {
                bold(&format!("đoạn{i} "))
            } else {
                r(&format!("đoạn{i} "))
            }
        })
        .collect();
    let sign = p(r#"algn="r""#, "", &(bold("Ký tên: ") + &r("Giám đốc")));
    deck(
        "dinh-dang-tron",
        vec![
            Slide::new(2)
                .add(title(2, "Kết quả kinh doanh"))
                .add(body(3, &(mixed + &scripts))),
            Slide::new(2)
                .add(title(2, "Địa chỉ và chữ"))
                .add(body(3, &(lines + &fonts + &p("", "", &many)))),
            Slide::new(5)
                .add(title(2, "Tiêu đề có chữ đậm riêng"))
                .add(textbox(
                    3,
                    "Hộp",
                    "",
                    (838_200, 2_000_000, 9_000_000, 800_000),
                    "<a:bodyPr/>",
                    &sign,
                )),
        ],
        false,
    )
}

/// Autofit: shrink on overflow (with and without a stored scale), resize shape, none; long text.
fn tu_dong_co_chu() -> Deck {
    let long: String = (0..8)
        .map(|i| pt(&format!("{} {}", vn(i), vn(i + 3))))
        .collect();
    let s1 = Slide::new(2).add(title(2, "Tóm tắt dài")).add(ph(
        3,
        "Nội dung",
        r#"idx="1""#,
        r#"<a:bodyPr><a:normAutofit fontScale="62500" lnSpcReduction="20000"/></a:bodyPr>"#,
        &long,
    ));
    let s2 = Slide::new(2).add(title(2, "Không tự co")).add(ph(
        3,
        "Nội dung",
        r#"idx="1""#,
        "<a:bodyPr><a:noAutofit/></a:bodyPr>",
        &long,
    ));
    let s3 = Slide::new(5)
        .add(title(2, "Hộp tự giãn"))
        .add(textbox(
            3,
            "Tự giãn",
            "",
            (838_200, 1_800_000, 5_000_000, 600_000),
            r#"<a:bodyPr wrap="square"><a:spAutoFit/></a:bodyPr>"#,
            &(pt(vn(0)) + &pt(vn(1))),
        ))
        .add(textbox(
            4,
            "Co khi tràn",
            "",
            (6_200_000, 1_800_000, 4_500_000, 900_000),
            r#"<a:bodyPr wrap="square"><a:normAutofit/></a:bodyPr>"#,
            &(pt(vn(2)) + &pt(vn(3)) + &pt(vn(4))),
        ));
    deck("tu-dong-co-chu", vec![s1, s2, s3], false)
}

/// Vertical text and CJK mixed with Vietnamese.
fn chu_doc_cjk() -> Deck {
    let mixed = p(
        "",
        "",
        &(r("Xin chào ")
            + &rf(r#"lang="ja-JP" altLang="vi-VN""#, "", "こんにちは")
            + &r(" và ")
            + &rf(r#"lang="zh-CN""#, "", "你好")
            + &r(" nhé")),
    );
    let s1 = Slide::new(5)
        .add(title(2, "Thông báo ba thứ tiếng"))
        .add(textbox(
            3,
            "Chữ dọc",
            "",
            (900_000, 1_700_000, 1_200_000, 4_000_000),
            r#"<a:bodyPr vert="vert" wrap="square"/>"#,
            &pt("Văn bản xoay dọc"),
        ))
        .add(textbox(
            4,
            "Chữ dọc 270",
            "",
            (2_500_000, 1_700_000, 1_200_000, 4_000_000),
            r#"<a:bodyPr vert="vert270" wrap="square"/>"#,
            &pt("Văn bản xoay ngược"),
        ))
        .add(textbox(
            5,
            "Đông Á",
            "",
            (4_200_000, 1_700_000, 1_200_000, 4_000_000),
            r#"<a:bodyPr vert="eaVert" wrap="square"/>"#,
            &pt(CJK[0]),
        ))
        .add(textbox(
            6,
            "Ngang",
            "",
            (6_000_000, 1_700_000, 5_200_000, 3_000_000),
            r#"<a:bodyPr wrap="square"/>"#,
            &(pt(CJK[1]) + &pt(CJK[2]) + &mixed),
        ));
    let s2 = Slide::new(2).add(title(2, "Danh sách đa ngữ")).add(body(
        3,
        &(pl(0, CJK[0])
            + &pl(1, vn(1))
            + &pl(1, CJK[2])
            + &pl(0, "Tên: Nguyễn Văn Ánh / 阮文英 / グエン・ヴァン・アイン")),
    ));
    deck("chu-doc-cjk", vec![s1, s2], false)
}

/// Text styles from the master and layout: the body inherits size, bullet and margin; text boxes take the defaults.
fn master_ke_thua() -> Deck {
    let s1 = Slide::new(2).add(title(2, "Chính sách bảo hành")).add(body(
        3,
        &(pl(0, vn(4)) + &pl(1, vn(6)) + &pl(2, vn(3)) + &pl(0, vn(5))),
    ));
    let s2 = Slide::new(3)
        .add(title(2, "So sánh hai gói"))
        .add(ph(
            3,
            "Trái",
            r#"sz="half" idx="1""#,
            "<a:bodyPr/>",
            &(pt("Gói cơ bản") + &pl(1, "Hỗ trợ giờ hành chính")),
        ))
        .add(ph(
            4,
            "Phải",
            r#"sz="half" idx="2""#,
            "<a:bodyPr/>",
            &(pt("Gói nâng cao") + &pl(1, "Hỗ trợ cả ngày nghỉ")),
        ));
    let s3 = Slide::new(4).add(title(2, "Phần hai")).add(ph(
        3,
        "Chú thích",
        r#"type="body" idx="1""#,
        "<a:bodyPr/>",
        &pt("Kết quả và đề xuất"),
    ));
    let s4 = Slide::new(6).add(textbox(
        2,
        "Hộp mặc định",
        "",
        (838_200, 1_500_000, 8_000_000, 1_000_000),
        "<a:bodyPr/>",
        &(pt("Hộp văn bản lấy kiểu chữ mặc định của bản trình bày") + &pt(vn(2))),
    ));
    deck("master-ke-thua", vec![s1, s2, s3, s4], true)
}

/// A mixed SME report deck: the constructs of the others on a few slides.
fn bao_cao_tong_hop() -> Deck {
    let mut s2 = Slide::new(2);
    let web = s2.link(true, "https://hoanglong.example.vn");
    let s2 = s2
        .add(title(2, "Kết quả quý ba"))
        .add(body(
            3,
            &(p(
                "",
                "",
                &(r("Doanh thu đạt ")
                    + &bold("42,6 tỷ đồng")
                    + &r(", chi tiết tại ")
                    + &rf(
                        "",
                        &format!(r#"<a:hlinkClick r:id="{web}"/>"#),
                        "cổng báo cáo",
                    )),
            ) + &pl(1, vn(3))
                + &pl(1, vn(0))
                + &pl(0, vn(7))),
        ))
        .add(sld_num(4, 2))
        .notes("Đọc số liệu doanh thu rồi chuyển sang bảng");
    let s3 = Slide::new(5).add(title(2, "Tỷ trọng theo kênh")).add(table(
        3,
        "Kênh",
        (838_200, 1_800_000, 8_000_000),
        2,
        &[
            vec![
                tc("", &p("", "", &bold("Kênh bán"))),
                tc("", &p("", "", &bold("Tỷ trọng"))),
            ],
            vec![tc("", &pt("Cửa hàng")), tc("", &pt("58%"))],
            vec![tc("", &pt("Trực tuyến")), tc("", &pt("42%"))],
        ],
    ));
    let s4 = Slide::new(6)
        .add(group(
            2,
            "Nhóm KPI",
            (838_200, 1_500_000, 7_000_000, 1_500_000),
            &(shape(
                3,
                "KPI 1",
                (838_200, 1_500_000, 3_300_000, 1_500_000),
                "DDEBF7",
                &pt("Doanh thu 42,6 tỷ"),
            ) + &shape(
                4,
                "KPI 2",
                (4_500_000, 1_500_000, 3_300_000, 1_500_000),
                "E2EFDA",
                &pt("Lợi nhuận 6,1 tỷ"),
            )),
        ))
        .add(textbox(
            5,
            "Kết luận",
            "",
            (838_200, 3_600_000, 9_000_000, 1_200_000),
            r#"<a:bodyPr wrap="square"><a:normAutofit/></a:bodyPr>"#,
            &(pt(vn(5)) + &pt(CJK[0])),
        ));
    deck(
        "bao-cao-tong-hop",
        vec![
            tieu_de_slide("Báo cáo kết quả kinh doanh", &pt("Quý ba năm 2026")),
            s2,
            s3,
            s4,
        ],
        false,
    )
}

/// Every corpus deck, in order.
pub(super) fn decks() -> Vec<Deck> {
    vec![
        tieu_de_noi_dung(),
        da_cap_bullet(),
        hop_chu_nhat(),
        hinh_nhom(),
        bang_so_lieu(),
        ghi_chu_dien_gia(),
        lien_ket(),
        truong_so_trang(),
        dinh_dang_tron(),
        tu_dong_co_chu(),
        chu_doc_cjk(),
        master_ke_thua(),
        bao_cao_tong_hop(),
    ]
}
