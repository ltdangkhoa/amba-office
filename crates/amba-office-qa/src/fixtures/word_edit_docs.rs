//! The document recipes of the Word editing corpus (see `word_edit`): each is a made-up
//! Vietnamese business document that mixes constructs the way real files do.

use super::word_edit::*;
use super::word_sweep::{complex, run, tbl, tc};

fn doc(name: &'static str, body: String, even: bool, cols: u8, title_pg: bool) -> Doc {
    Doc { name, body, even, cols, title_pg }
}

fn title(text: &str) -> String {
    par(r#"<w:pStyle w:val="Title"/>"#, &run(text))
}

/// Notice with a continuous two-column section, footnotes and an endnote.
fn thong_bao() -> Doc {
    let mut b = title("THÔNG BÁO NỘI BỘ SỐ 42/TB-HL");
    b += &par("", &format!("{}{}{}", run("Kính gửi: "), rs("<w:b/>", "Toàn thể cán bộ nhân viên"), run(", các chi nhánh và văn phòng đại diện.")));
    b += &sect_para("Phần mở đầu áp dụng cho tất cả các đơn vị.", &sect("continuous", 1, false, false));
    for i in 0..4 {
        b += &with_note(i, &fnref(1 + (i as u32 % 3)));
    }
    b += &par("", &format!("{}{}{}", run("Chi tiết xem "), link_ext("tại cổng thông tin nội bộ"), run(" hoặc liên hệ phòng Hành chính.")));
    b += &with_note(4, &enref(1));
    b += &sect_para("Hết nội dung hai cột; phần ký tên trở lại một cột.", &sect("continuous", 2, false, false));
    b += &par(r#"<w:jc w:val="right"/>"#, &format!("{}<w:r><w:br/></w:r>{}", rs("<w:b/>", "TỔNG GIÁM ĐỐC"), run("Nguyễn Văn Hoàng")));
    b += &pt(9);
    doc("thong-bao-2cot", b, false, 1, false)
}

/// Financial report: TOC, nested and merged tables, PAGE/REF fields, titlePg + even headers.
fn bao_cao() -> Doc {
    let mut g = G::new();
    let heads = [(1, "Tổng quan"), (2, "Kết quả kinh doanh"), (3, "Bảng cân đối")];
    let mut b = title("BÁO CÁO TÀI CHÍNH QUÝ III/2026");
    b += &toc(&heads);
    b += &heading(1, 1, heads[0].1);
    b += &pt(7);
    b += &par("", &(format!("{}{}{}", run("Xem "), complex(&[" REF _Toc2 \\h "], &["Kết quả kinh doanh"]), run(" bên dưới và số trang ")) + &complex(&[" PAGE "], &["1"])));
    b += &heading(2, 1, heads[1].1);
    b += &merged_table("Doanh thu");
    b += &pt(1);
    b += &nested_table(2, "Bảng lồng chi phí");
    b += &par("", &format!("{}{}", run("Ghi chú số liệu"), fnref(2)));
    b += &heading(3, 1, heads[2].1);
    b += &merged_table("Tài sản");
    b += &par("", &bookmark(&mut g, "tong_tai_san", &run("Tổng tài sản: 12.450 triệu đồng.")));
    b += &pt(2);
    doc("bao-cao-tai-chinh", b, true, 1, true)
}

/// Contract: multi-level legal numbering, tracked changes, comments, bookmarks.
fn hop_dong() -> Doc {
    let mut g = G::new();
    let mut b = title("HỢP ĐỒNG MUA BÁN HÀNG HOÁ");
    b += &pt(5);
    b += &item(3, 0, "Đối tượng của hợp đồng");
    b += &item(3, 1, vn(6));
    b += &item(3, 1, vn(2));
    b += &par("", &format!("{}{}{}{}", run("Giá trị là "), del(&mut g, "100.000.000"), ins(&mut g, "120.000.000"), run(" đồng.")));
    b += &item(3, 0, "Thanh toán");
    b += &par(r#"<w:pStyle w:val="ListParagraph"/><w:numPr><w:ilvl w:val="1"/><w:numId w:val="3"/></w:numPr>"#, &format!("{}{}", comment(0, &run("Thanh toán hai đợt")), run(" bằng chuyển khoản.")));
    b += &item(3, 2, "Đợt một: 50% sau khi ký.");
    b += &item(3, 2, "Đợt hai: 50% sau khi nghiệm thu.");
    b += &par("", &format!("{}{}", rs(r#"<w:b/><w:rPrChange w:id="900" w:author="Phạm Minh Châu" w:date="2026-11-03T09:30:00Z"><w:rPr/></w:rPrChange>"#, "Điều khoản in đậm do đổi định dạng."), run(" Hết.")));
    b += &item(3, 0, "Điều khoản chung");
    b += &par("", &bookmark(&mut g, "dieu_khoan_chung", &run(vn(9))));
    b += &par(r#"<w:jc w:val="center"/><w:pPrChange w:id="901" w:author="Phạm Minh Châu" w:date="2026-11-03T09:30:00Z"><w:pPr/></w:pPrChange>"#, &run("Đoạn căn giữa có đổi định dạng đoạn."));
    b += &pt(3);
    doc("hop-dong", b, false, 1, false)
}

/// Meeting minutes: content controls (run and block), tabs, smart tags, a form table.
fn bien_ban() -> Doc {
    let mut g = G::new();
    let mut b = title("BIÊN BẢN HỌP ĐỊNH KỲ");
    let name = sdt_run(&mut g, "Chủ trì", "<w:text/>", "Trần Quốc Việt");
    b += &par("", &format!("{}{}", run("Chủ trì: "), name));
    let dd = sdt_run(&mut g, "Trạng thái", r#"<w:dropDownList><w:listItem w:displayText="Đạt" w:value="1"/><w:listItem w:displayText="Chưa" w:value="2"/></w:dropDownList>"#, "Đạt");
    b += &par("", &format!("{}{}<w:r><w:tab/></w:r>{}", run("Kết quả: "), dd, run("(chọn trong danh sách)")));
    let blk = sdt_block(&mut g, &format!("{}{}", pt(0), pt(1)));
    b += &blk;
    b += &par("", &format!(r#"<w:smartTag w:uri="urn:schemas-microsoft-com:office:smarttags" w:element="place">{}</w:smartTag>{}"#, run("Hà Nội"), run(", ngày 20 tháng 11 năm 2026.")));
    let cell = |g: &mut G, t: &str| tc(&par("", &format!("{}{}", run(t), sdt_run(g, "Ô", "<w:text/>", "nhập"))), "");
    let row = |g: &mut G, a: &str, c: &str| format!("<w:tr>{}{}</w:tr>", cell(g, a), cell(g, c));
    b += &format!(
        r#"<w:tbl><w:tblPr><w:tblW w:w="0" w:type="auto"/><w:tblBorders><w:top w:val="single" w:sz="4" w:space="0" w:color="auto"/><w:bottom w:val="single" w:sz="4" w:space="0" w:color="auto"/><w:insideH w:val="single" w:sz="4" w:space="0" w:color="auto"/></w:tblBorders></w:tblPr><w:tblGrid><w:gridCol w:w="4500"/><w:gridCol w:w="4500"/></w:tblGrid>{}{}</w:tbl>"#,
        row(&mut g, "Nội dung: ", "Người phụ trách: "),
        row(&mut g, "Hạn: ", "Ghi chú: ")
    );
    b += &par("", &format!("{}<w:r><w:tab/></w:r>{}<w:r><w:tab/></w:r>{}", run("Cột một"), run("Cột hai"), run("Cột ba")));
    b += &pt(4);
    doc("bien-ban-hop", b, false, 1, false)
}

/// Proposal with inline and floating images and text boxes.
fn de_xuat() -> Doc {
    let mut g = G::new();
    let mut b = title("ĐỀ XUẤT CẢI TẠO VĂN PHÒNG");
    b += &par("", &format!("{}{}{}", float_img(g.id()), run(vn(0)), run(vn(1))));
    b += &par("", &format!("{}{}{}", run("Sơ đồ mặt bằng: "), inline_img(g.id()), run(" (xem hình bên).")));
    b += &par("", &format!("{}{}", run(vn(4)), text_box(&mut g, "Lưu ý: hộp chữ nổi")));
    b += &pt(5);
    b += &par("", &format!("{}{}{}", inline_img(g.id()), inline_img(g.id()), run(" hai hình liền nhau.")));
    b += &par(r#"<w:jc w:val="center"/>"#, &format!("{}{}", inline_img(g.id()), "<w:r><w:br/></w:r>"));
    b += &par("", &run("Hình 1. Phương án bố trí chỗ ngồi."));
    b += &par("", &format!("{}{}", text_box(&mut g, "Hộp thứ hai"), run(vn(8))));
    b += &pt(3);
    doc("de-xuat-hinh-anh", b, false, 1, false)
}

/// Technical text: dense footnotes and endnotes, links, fields, soft breaks, CJK.
fn ky_thuat() -> Doc {
    let mut g = G::new();
    let mut b = title("TÀI LIỆU KỸ THUẬT HỆ THỐNG KẾ TOÁN");
    for i in 0..4 {
        b += &with_note(i + 2, &fnref(1 + i as u32));
        b += &with_note(i, &enref(1 + (i as u32 % 3)));
    }
    b += &par("", &(format!("{}{}{}", run("Phiên bản "), complex(&[" DOCPROPERTY Version "], &["2.1"]), run(" cập nhật ngày ")) + &complex(&[r#" DATE \@ "dd/MM/yyyy" "#], &["20/11/2026"])));
    b += &par("", &format!("{}<w:r><w:br/></w:r>{}<w:r><w:br/></w:r>{}", run("Dòng một"), run("Dòng hai sau ngắt mềm"), run("Dòng ba")));
    b += &par("", &(format!("{}{}{}", run("Xem "), link_ext("trang tài liệu"), run(" và ")) + &link_int("muc_cuoi", "mục cuối")));
    for (i, c) in CJK.iter().enumerate() {
        b += &par("", &format!("{}{}", run(vn(i)), run(c)));
    }
    b += &par("", &bookmark(&mut g, "muc_cuoi", &run("Mục cuối của tài liệu kỹ thuật.")));
    doc("tai-lieu-ky-thuat", b, false, 1, false)
}

/// Official letter: header table, ptabs, first-page header.
fn cong_van() -> Doc {
    let mut g = G::new();
    let head = tbl2(
        &par(r#"<w:jc w:val="center"/>"#, &rs("<w:b/>", "CÔNG TY CỔ PHẦN HOÀNG LONG")),
        &par(r#"<w:jc w:val="center"/>"#, &rs("<w:b/>", "CỘNG HOÀ XÃ HỘI CHỦ NGHĨA VIỆT NAM")),
    );
    let mut b = head;
    b += &par("", &format!("{}<w:r><w:ptab w:relativeTo=\"margin\" w:alignment=\"right\" w:leader=\"none\"/></w:r>{}", run("Số: 123/CV-HL"), run("TP. Hồ Chí Minh, ngày 20/11/2026")));
    b += &par(r#"<w:jc w:val="center"/>"#, &rs("<w:b/>", "V/v: đề nghị gia hạn thanh toán"));
    b += &par("", &format!("{}{}", run("Kính gửi: "), sdt_run(&mut g, "Nơi nhận", "<w:text/>", "Ngân hàng TMCP Bốn Mùa")));
    for i in 5..9 {
        b += &pt(i);
    }
    b += &item(2, 0, "Hồ sơ đính kèm: báo cáo tài chính.");
    b += &item(2, 1, "Bản sao giấy phép kinh doanh.");
    b += &par("", &format!("<w:r><w:ptab w:relativeTo=\"margin\" w:alignment=\"center\" w:leader=\"none\"/></w:r>{}<w:r><w:ptab w:relativeTo=\"margin\" w:alignment=\"right\" w:leader=\"none\"/></w:r>{}", run("Người lập"), run("Giám đốc")));
    doc("cong-van", b, false, 1, true)
}

fn tbl2(a: &str, b: &str) -> String {
    format!(r#"<w:tbl><w:tblPr><w:tblW w:w="0" w:type="auto"/></w:tblPr><w:tblGrid><w:gridCol w:w="4500"/><w:gridCol w:w="4500"/></w:tblGrid><w:tr>{}{}</w:tr></w:tbl>"#, tc(a, ""), tc(b, ""))
}

/// Plan with several sections: next page, continuous, three columns, landscape.
fn ke_hoach() -> Doc {
    let mut b = title("KẾ HOẠCH ĐA MỤC TIÊU 2027");
    b += &pt(0);
    b += &sect_para("Hết mục một (sang trang mới).", &sect("nextPage", 1, false, true));
    b += &pt(1);
    b += &pt(2);
    b += &sect_para("Hết mục hai (liên tục, ba cột bắt đầu).", &sect("continuous", 1, false, false));
    for i in 3..7 {
        b += &pt(i);
    }
    b += &sect_para("Hết mục ba cột.", &sect("continuous", 3, false, false));
    b += &pt(7);
    b += &sect_para("Hết mục bốn.", &sect("nextPage", 1, false, false));
    b += &merged_table("Lịch");
    b += &sect_para("Bảng ngang cuối kế hoạch.", &sect("nextPage", 1, true, false));
    b += &pt(9);
    doc("ke-hoach-nhieu-muc", b, false, 2, false)
}

/// Review copy: dense insertions, deletions, moves, format and paragraph changes, comments.
fn review() -> Doc {
    let mut g = G::new();
    let mut b = title("BẢN GÓP Ý QUY CHẾ LÀM VIỆC");
    for i in 0..6 {
        let d = del(&mut g, "từ cũ ");
        let n = ins(&mut g, "từ mới ");
        b += &par("", &format!("{}{}{}{}{}", run("Đoạn "), d, n, comment(1 + (i as u32 % 3), &run("có góp ý")), run(vn(i))));
    }
    b += &par("", &format!(r#"<w:moveFromRangeStart w:id="{a}" w:author="Phạm Minh Châu" w:date="2026-11-03T09:30:00Z" w:name="mv"/><w:moveFrom w:id="{b}" w:author="Phạm Minh Châu" w:date="2026-11-03T09:30:00Z"><w:r><w:t>chuyển đi</w:t></w:r></w:moveFrom><w:moveFromRangeEnd w:id="{a}"/>{}<w:moveToRangeStart w:id="{c}" w:author="Phạm Minh Châu" w:date="2026-11-03T09:30:00Z" w:name="mv"/><w:moveTo w:id="{d}" w:author="Phạm Minh Châu" w:date="2026-11-03T09:30:00Z"><w:r><w:t>chuyển đi</w:t></w:r></w:moveTo><w:moveToRangeEnd w:id="{c}"/>"#, run(" giữa "), a = g.id(), b = g.id(), c = g.id(), d = g.id()));
    b += &par(&format!(r#"<w:rPr><w:ins w:id="{}" w:author="Phạm Minh Châu" w:date="2026-11-03T09:30:00Z"/></w:rPr>"#, g.id()), &ins(&mut g, "Cả đoạn mới chèn."));
    b += &par("", &del(&mut g, "Cả đoạn bị xoá."));
    b += &pt(3);
    doc("ban-gop-y", b, false, 1, false)
}

/// Tracked changes inside sentences (WT1): insertions and deletions mid-line, recorded run
/// and paragraph format changes, a move, plain paragraphs between.
fn tracked() -> Doc {
    const R: &str = r#"w:author="Phạm Minh Châu" w:date="2026-11-03T09:30:00Z""#;
    let mut g = G::new();
    let mut b = title("THAY ĐỔI ĐANG THEO DÕI");
    for i in 0..4 {
        let (d, n) = (del(&mut g, "đã bỏ "), ins(&mut g, "mới thêm "));
        b += &par("", &format!("{}{d}{}{n}{}", run("Câu đầu "), run("rồi tiếp "), run(vn(i))));
    }
    for i in 4..7 {
        let id = g.id();
        b += &par("", &format!(r#"{}<w:r><w:rPr><w:b/><w:rPrChange w:id="{id}" {R}><w:rPr/></w:rPrChange></w:rPr><w:t xml:space="preserve">chữ đậm có ghi lại </w:t></w:r>{}"#, run("Mở đầu "), run(vn(i))));
        let id = g.id();
        b += &par(&format!(r#"<w:jc w:val="center"/><w:pPrChange w:id="{id}" {R}><w:pPr/></w:pPrChange>"#), &run(vn(i + 1)));
        b += &pt(i);
    }
    let (f, t) = (g.id(), g.id());
    b += &par("", &format!(r#"{}<w:moveFrom w:id="{f}" {R}><w:r><w:t xml:space="preserve">đoạn dời </w:t></w:r></w:moveFrom>{}<w:moveTo w:id="{t}" {R}><w:r><w:t xml:space="preserve">đoạn dời </w:t></w:r></w:moveTo>{}"#, run("Trước "), run("giữa "), run("sau.")));
    doc("thay-doi-theo-doi", b, false, 1, false)
}

/// Deeply nested and merged tables with lists, controls and notes in cells.
fn bang_long() -> Doc {
    let mut g = G::new();
    let mut b = title("BẢNG LỒNG NHAU");
    b += &nested_table(3, "Ba cấp bảng lồng");
    b += &pt(0);
    let cell = tc(&format!("{}{}{}", item(1, 0, "Mục một trong ô"), item(1, 1, "Mục con trong ô"), pt(1)), "");
    let sdtc = tc(&par("", &sdt_run(&mut g, "Ô", "<w:text/>", "điều khiển trong ô")), "");
    b += &tbl(2, &[cell + &sdtc]);
    b += &merged_table("Gộp 1");
    b += &merged_table("Gộp 2");
    b += &tbl(1, &[tc(&format!("{}{}", with_note(2, &fnref(3)), merged_table("Gộp trong ô")), "")]);
    b += &pt(4);
    doc("bang-long-nhau", b, false, 1, false)
}

/// Vietnamese mixed with Chinese, Japanese (ruby) and Korean.
fn cjk() -> Doc {
    let mut b = title("TÀI LIỆU ĐA NGỮ / 多语言文档");
    for (i, c) in CJK.iter().enumerate() {
        b += &par("", &format!("{}{}", run(c), run(vn(i))));
        b += &item(2, 0, c);
    }
    b += &par("", r#"<w:r><w:ruby><w:rubyPr><w:rubyAlign w:val="center"/><w:hps w:val="12"/><w:hpsRaise w:val="22"/><w:hpsBaseText w:val="24"/><w:lid w:val="ja-JP"/></w:rubyPr><w:rt><w:r><w:t>かん</w:t></w:r></w:rt><w:rubyBase><w:r><w:t>漢</w:t></w:r></w:rubyBase></w:ruby></w:r><w:r><w:t xml:space="preserve"> chữ Hán có chú âm.</w:t></w:r>"#);
    b += &par("", &format!("{}{}", rs(r#"<w:lang w:eastAsia="zh-CN"/>"#, "中文 trộn Tiếng Việt có dấu: Nguyễn Thị Hương"), fnref(1)));
    b += &pt(6);
    doc("da-ngu-cjk", b, false, 1, false)
}

/// Quotation: SEQ captions, REF fields, list of figures, links and bookmarks.
fn bao_gia() -> Doc {
    let mut g = G::new();
    let mut b = title("BÁO GIÁ THIẾT BỊ VĂN PHÒNG");
    b += &par("", &format!("{}{}{}", run("Bảng "), complex(&[r" SEQ Bảng \* ARABIC "], &["1"]), run(". Danh mục thiết bị.")));
    b += &merged_table("Thiết bị");
    b += &par("", &format!("{}{}{}", run("Như "), complex(&[" REF bang1 \\h "], &["Bảng 1"]), run(" ở trên.")));
    b += &par("", &bookmark(&mut g, "bang1", &run("Bảng 1")));
    b += &par("", &format!("{}{}", run("Tổng: "), complex(&[" =SUM(ABOVE) "], &["1.450.000"])));
    b += &par("", &format!("{}{}{}", link_ext("Liên kết ngoài"), run(" · "), link_int("bang1", "đến Bảng 1")));
    b += &pt(7);
    b += &par("", &format!("{}{}", run("Hình "), complex(&[r" SEQ Hình \* ARABIC "], &["1"])));
    doc("bao-gia-truong", b, false, 1, false)
}

/// Mail-merge invitation mixing fields, controls, a text box, a note and ptabs.
fn thu_moi() -> Doc {
    let mut g = G::new();
    let mut b = title("THƯ MỜI DỰ LỄ KỶ NIỆM");
    b += &par("", &format!("{}{}{}", run("Kính mời ông/bà "), complex(&[" MERGEFIELD HoTen "], &["«HoTen»"]), run(" tới dự.")));
    b += &par("", &format!("{}{}", text_box(&mut g, "Giờ đón khách 08:00"), run(vn(4))));
    b += &with_note(8, &fnref(4));
    b += &par("", &format!("{}{}", run("Ngày: "), sdt_run(&mut g, "Ngày", r#"<w:date><w:dateFormat w:val="dd/MM/yyyy"/></w:date>"#, "30/11/2026")));
    b += &par("", &format!("<w:r><w:rPr><w:vanish/></w:rPr><w:t>chữ ẩn</w:t></w:r>{}", run(" sau chữ ẩn.")));
    b += &par("", &format!("{}<w:r><w:ptab w:relativeTo=\"margin\" w:alignment=\"right\" w:leader=\"dot\"/></w:r>{}", run("Trân trọng"), run("BTC")));
    b += &pt(5);
    doc("thu-moi-mau", b, false, 1, false)
}

/// Long thesis: multi-level headings, notes on most paragraphs, 2 columns, even/odd headers.
fn luan_van() -> Doc {
    let mut b = title("LUẬN VĂN TỐT NGHIỆP: QUẢN TRỊ DOANH NGHIỆP VỪA VÀ NHỎ");
    let heads: Vec<(u32, String)> = (1..=4).map(|k| (k, format!("Chương {k}"))).collect();
    let entries: Vec<(u32, &str)> = heads.iter().map(|(k, t)| (*k, t.as_str())).collect();
    b += &toc(&entries);
    b += &sect_para("Hết mục lục.", &sect("nextPage", 1, false, true));
    for (k, t) in &heads {
        b += &heading(*k, 1, t);
        for i in 0..8usize {
            let r = if i % 3 == 0 { fnref(1 + (i as u32 % 4)) } else if i % 3 == 1 { enref(1 + (i as u32 % 3)) } else { String::new() };
            b += &with_note(i + *k as usize, &r);
        }
        b += &heading(*k + 10, 2, &format!("Mục {k}.1"));
        b += &item(1, 0, vn(*k as usize));
        b += &item(1, 1, vn(*k as usize + 1));
    }
    doc("luan-van-dai", b, true, 2, true)
}

/// Checklist: bullets and numbers over several levels, tabs, soft breaks.
fn danh_sach() -> Doc {
    let mut b = title("DANH MỤC CÔNG VIỆC CUỐI NĂM");
    for n in [2u32, 1] {
        for i in 0..4 {
            b += &item(n, 0, &format!("Công việc cấp một số {}", i + 1));
            b += &item(n, 1, "Việc con cấp hai");
            b += &item(n, 2, "Chi tiết cấp ba");
        }
    }
    b += &par(r#"<w:pStyle w:val="ListParagraph"/><w:numPr><w:ilvl w:val="0"/><w:numId w:val="1"/></w:numPr>"#, &format!("{}<w:r><w:br/></w:r>{}", run("Mục có ngắt dòng mềm"), run("dòng thứ hai trong cùng mục")));
    b += &par("", &format!("{}<w:r><w:tab/></w:r>{}<w:r><w:tab/></w:r>{}", run("Tên"), run("Số lượng"), run("Ghi chú")));
    b += &item(1, 0, "");
    b += &pt(9);
    doc("danh-muc-cong-viec", b, false, 1, false)
}

/// Application form: smart tags, field links, comments, form controls in a table.
fn mau_don() -> Doc {
    let mut g = G::new();
    let mut b = title("ĐƠN XIN NGHỈ PHÉP");
    b += &par("", &format!("{}{}", run("Kính gửi: "), comment(2, &run("Ban Giám đốc công ty"))));
    let chk = sdt_run(&mut g, "Đồng ý", "<w:text/>", "☐");
    b += &par("", &(format!("{}{}{}", run("Tôi là "), complex(&[r#" HYPERLINK "https://example.com/" "#], &["Lê Hoàng Phương"]), run(", làm việc tại ")) + &format!(r#"<w:smartTag w:uri="urn:schemas-microsoft-com:office:smarttags" w:element="place">{}</w:smartTag>"#, run("Đà Nẵng"))));
    b += &par("", &format!("{}{}", run("Đồng ý: "), chk));
    b += &merged_table("Thời gian nghỉ");
    b += &par("", &format!("{}{}", run("Ghi chú cuối đơn"), comment(3, &run(" có người nhận xét"))));
    b += &pt(8);
    doc("don-nghi-phep", b, false, 1, false)
}

/// The corpus, in order.
pub(super) fn docs() -> Vec<Doc> {
    vec![thong_bao(), bao_cao(), hop_dong(), bien_ban(), de_xuat(), ky_thuat(), cong_van(), ke_hoach(), review(), tracked(), bang_long(), cjk(), bao_gia(), thu_moi(), luan_van(), danh_sach(), mau_don()].into_iter().chain(super::word_edit_extra::docs()).collect()
}
