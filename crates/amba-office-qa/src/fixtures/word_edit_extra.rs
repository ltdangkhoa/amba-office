//! More recipes of the Word editing corpus (see `word_edit`), for the gaps of
//! the first sixteen: every list kind, lists in table cells, mixed Vietnamese / CJK / emoji text,
//! fields, hyperlinks and bookmarks, section / page / column breaks, merged-cell tables, and
//! paragraph and character styles. Each document is small (under 30 paragraphs).

use super::word_edit::*;
use super::word_sweep::{complex, run, tbl, tc};

fn doc(name: &'static str, body: String, even: bool, cols: u8, title_pg: bool) -> Doc {
    Doc { name, body, even, cols, title_pg }
}

fn title(text: &str) -> String {
    par(r#"<w:pStyle w:val="Title"/>"#, &run(text))
}

/// A paragraph of the style-linked list (`MucCap1` / `MucCap2`): its list comes from the style alone.
fn styled_item(style: &str, text: &str) -> String {
    par(&format!(r#"<w:pStyle w:val="{style}"/>"#), &run(text))
}

/// Every list kind: bullets, decimal, letters and roman over three levels, a restart and a
/// continuation of the same list after plain text, a list that starts at III, style-linked
/// numbering, an empty item, an item with a soft break, mixed bold and a tab.
fn lists() -> Doc {
    let mut b = title("DANH SÁCH ĐỦ KIỂU");
    b += &pt(0);
    b += &item(1, 0, "Mục đánh số thứ nhất");
    b += &item(1, 1, "Mục con chữ cái");
    b += &item(1, 2, "Mục cháu chữ số La Mã");
    b += &item(1, 1, "Mục con thứ hai");
    b += &item(1, 0, "Mục đánh số thứ hai");
    b += &pt(1);
    b += &item(1, 0, "Tiếp tục danh sách sau đoạn văn thường (số 3)");
    b += &item(1, 0, "Số 4 của cùng danh sách");
    b += &pt(2);
    b += &item(4, 0, "Danh sách bắt đầu lại từ 1");
    b += &item(4, 1, "Mục con của danh sách bắt đầu lại");
    b += &item(4, 0, "Mục thứ hai sau khi bắt đầu lại");
    b += &item(2, 0, "Gạch đầu dòng cấp một");
    b += &item(2, 1, "Gạch đầu dòng cấp hai");
    b += &item(2, 2, "Gạch đầu dòng cấp ba");
    b += &item(2, 0, "Gạch đầu dòng cấp một khác");
    b += &pt(3);
    b += &item(6, 0, "Bắt đầu từ chữ số La Mã III");
    b += &item(6, 1, "Mục con chữ hoa");
    b += &item(6, 2, "Mục cháu chữ số");
    b += &item(6, 0, "Mục IV");
    b += &styled_item("MucCap1", "Mục theo kiểu đoạn văn thứ nhất");
    b += &styled_item("MucCap2", "Mục con theo kiểu đoạn văn");
    b += &styled_item("MucCap2", "Mục con theo kiểu đoạn văn thứ hai");
    b += &styled_item("MucCap1", "Mục theo kiểu đoạn văn thứ hai");
    b += &item(3, 0, "Điều khoản pháp lý");
    b += &item(3, 1, vn(5));
    b += &item(3, 2, "Điểm a");
    b += &item(1, 0, "");
    b += &par(r#"<w:pStyle w:val="ListParagraph"/><w:numPr><w:ilvl w:val="0"/><w:numId w:val="1"/></w:numPr>"#, &format!("{}{}<w:r><w:br/></w:r>{}", run("Mục có "), rs("<w:b/>", "chữ đậm"), run("ngắt dòng mềm")));
    b += &par(r#"<w:pStyle w:val="ListParagraph"/><w:numPr><w:ilvl w:val="0"/><w:numId w:val="2"/></w:numPr>"#, &format!("{}<w:r><w:tab/></w:r>{}", run("Mục gạch đầu"), run("sau dấu tab")));
    b += &pt(4);
    doc("danh-sach-moi-kieu", b, false, 1, false)
}

/// Lists in table cells: numbered and bulleted, multi-level, one list running across cells, a
/// list in a merged cell and in a nested table.
fn bang_danh_sach() -> Doc {
    let mut b = title("BẢNG CÓ DANH SÁCH TRONG Ô");
    let cell = |inner: String| tc(&inner, "");
    let r1 = cell(format!("{}{}{}", item(1, 0, "Bước một trong ô"), item(1, 1, "Chi tiết bước một"), item(1, 0, "Bước hai trong ô"))) + &cell(format!("{}{}", item(2, 0, "Gạch đầu dòng trong ô"), item(2, 1, "Gạch đầu cấp hai")));
    let r2 = cell(format!("{}{}", item(1, 0, "Bước ba, cùng danh sách ở ô khác"), pt(2))) + &cell(par("", &run("Ô chỉ có chữ thường.")));
    let merged = tc(&format!("{}{}", item(3, 0, "Điều trong ô gộp ngang"), item(3, 1, "Khoản trong ô gộp ngang")), r#"<w:gridSpan w:val="2"/>"#);
    b += &tbl(2, &[r1, r2, merged]);
    b += &pt(1);
    let inner = tbl(1, &[tc(&format!("{}{}", item(4, 0, "Danh sách trong bảng lồng"), item(4, 0, "Mục hai trong bảng lồng")), "")]);
    b += &tbl(2, &[tc(&format!("{inner}<w:p/>"), "") + &tc(&item(2, 0, "Gạch đầu bên cạnh bảng lồng"), "")]);
    b += &item(1, 0, "Mục ngoài bảng sau các danh sách trong ô");
    b += &pt(3);
    doc("bang-co-danh-sach", b, false, 1, false)
}

/// Vietnamese, Chinese, Japanese and Korean in one paragraph, decomposed (NFD) Vietnamese, emoji
/// and characters outside the BMP (surrogate pairs), full-width punctuation and Latin numerals.
fn viet_han() -> Doc {
    let mut b = title("VIỆT – HÁN – NHẬT – HÀN – BIỂU TƯỢNG");
    b += &par("", &format!("{}{}{}", run("Nguyễn Thị Thuỳ Dương 阮氏垂杨 "), rs(r#"<w:lang w:eastAsia="zh-CN"/>"#, "是越南人。"), run(" Cô ấy làm việc ở 東京, Nhật Bản.")));
    // NFD: base letters followed by combining marks (the engine and the layout both read them as scalar values).
    b += &par("", &run("Việt Nam: Vie\u{0323}\u{0302}t Nam, Thu\u{0309} do\u{0302}, đường Le\u{0302} Lo\u{031B}\u{0323}i."));
    b += &par("", &run("Biểu tượng 😀 và 🎉 giữa câu; chữ cổ 𠀀𠀁 ngoài mặt phẳng cơ bản."));
    b += &par("", &run("Dấu câu toàn chiều rộng：「Xin chào」、（ghi chú）。Số １２３ và 123."));
    b += &par("", &format!("{}{}{}", rs(r#"<w:rFonts w:eastAsia="MS Mincho"/><w:b/>"#, "日本語"), run(" trộn "), rs(r#"<w:rFonts w:eastAsia="Malgun Gothic"/><w:i/>"#, "한국어 이탤릭")));
    b += &item(1, 0, "Mục danh sách 中文 trộn tiếng Việt");
    b += &item(2, 0, "気泡 bong bóng 🫧 trong danh sách");
    b += &par("", &format!("{}{}", run(CJK[0]), run(" — dòng Hán dài để kiểm tra ngắt dòng khi chữ Hán và chữ Việt đi liền nhau mà không có khoảng trắng.")));
    b += &par("", &run("Tab giữa các ngôn ngữ:\t中文\t한국어\tTiếng Việt"));
    b += &par("", &run(vn(3)));
    doc("viet-han-bieu-tuong", b, false, 1, false)
}

/// Fields, hyperlinks and bookmarks: nested, split over runs, overlapping, spanning paragraphs.
fn truong_lien_ket() -> Doc {
    let mut g = G::new();
    let mut b = title("TRƯỜNG, LIÊN KẾT VÀ ĐÁNH DẤU");
    b += &par("", &(format!("{}{}{}", run("Trang "), complex(&[" PAGE "], &["1"]), run(" trên ")) + &complex(&[" NUMPAGES "], &["3"]) + &run(" trang.")));
    b += &par("", &format!(r#"{}<w:fldSimple w:instr=" DATE \@ &quot;dd/MM/yyyy&quot; ">{}</w:fldSimple>{}"#, run("Ngày in: "), run("21/11/2026"), run(" theo giờ máy.")));
    b += &par("", &(run("Trường lồng: ") + &complex(&[" IF ", r#" "1" = "1" "Đúng" "Sai" "#], &["Đúng"]) + &run(" kết thúc.")));
    b += &par("", &format!("{}{}{}{}", run("Hai liên kết: "), link_ext("trang một"), run(" và "), link_ext("trang hai")));
    b += &par("", &format!("{}{}", link_ext("Liên kết"), rs("<w:b/>", " đậm sau liên kết")));
    b += &par("", &format!(r#"<w:hyperlink r:id="rIdLink" w:history="1">{}{}</w:hyperlink>{}"#, rs(r#"<w:rStyle w:val="Hyperlink"/>"#, "Liên kết có "), rs(r#"<w:rStyle w:val="Hyperlink"/><w:b/>"#, "hai kiểu chữ"), run(" rồi chữ thường.")));
    b += &par("", &bookmark(&mut g, "muc_mot", &run("Đoạn có dấu trang bao trọn.")));
    b += &par("", &format!(r#"{}<w:bookmarkStart w:id="2001" w:name="giua_doan"/>{}<w:bookmarkEnd w:id="2001"/>{}"#, run("Dấu trang "), run("ở giữa"), run(" đoạn.")));
    b += &par("", &format!(r#"<w:bookmarkStart w:id="2002" w:name="trai_doan"/>{}"#, run("Dấu trang bắt đầu ở đoạn này")));
    b += &par("", &format!(r#"{}<w:bookmarkEnd w:id="2002"/>{}"#, run("và kết thúc ở đoạn sau."), run(" Hết dấu trang.")));
    b += &par("", &format!(r#"<w:bookmarkStart w:id="2003" w:name="diem"/><w:bookmarkEnd w:id="2003"/>{}"#, run("Dấu trang rỗng ở đầu đoạn.")));
    b += &par("", &format!("{}{}{}", run("Nhảy tới "), link_int("giua_doan", "dấu trang giữa đoạn"), run(" hoặc ") + &link_int("muc_mot", "dấu trang đầu")));
    b += &par("", &(run("Tham chiếu: ") + &complex(&[" REF muc_mot \\h "], &["Đoạn có dấu trang bao trọn."]) + &run(" ở trên.")));
    b += &par("", &(run("Công thức: ") + &complex(&[" =2+3 "], &["5"]) + &run(" và ") + &complex(&[" AUTHOR "], &["Nguyễn Văn Hoàng"])));
    b += &pt(6);
    doc("truong-lien-ket-dau-trang", b, false, 1, false)
}

/// Section, page and column breaks, a column separator, a page-break-before paragraph, a
/// landscape section, and first and even headers.
fn ngat_trang() -> Doc {
    let mut b = title("NGẮT TRANG, NGẮT PHẦN VÀ CỘT");
    b += &pt(0);
    b += &par("", &format!("{}<w:r><w:br w:type=\"page\"/></w:r>{}", run("Chữ trước ngắt trang."), run("Chữ sau ngắt trang.")));
    b += &par("", &format!("{}<w:r><w:br w:type=\"column\"/></w:r>{}", run("Chữ trước ngắt cột."), run("Chữ sau ngắt cột.")));
    b += &par(r#"<w:pageBreakBefore/>"#, &run("Đoạn luôn bắt đầu trang mới."));
    b += &sect_para("Hết phần một (sang trang mới, có đầu trang).", &sect("nextPage", 1, false, true));
    b += &pt(1);
    b += &pt(2);
    b += &sect_para("Hết phần hai (liên tục).", &sect("continuous", 2, false, false));
    for i in 3..7 {
        b += &pt(i);
    }
    b += &par("", &format!("<w:r><w:br w:type=\"column\"/></w:r>{}", run("Đoạn mở đầu bằng ngắt cột.")));
    b += &sect_para("Hết phần hai cột.", &sect("continuous", 3, false, false));
    b += &pt(7);
    b += &sect_para("Hết phần ba (nằm ngang).", &sect("nextPage", 1, true, true));
    b += &pt(8);
    b += &par("", "<w:r><w:br w:type=\"page\"/></w:r>");
    b += &pt(9);
    doc("ngat-trang-phan-cot", b, true, 2, true)
}

/// Tables with wide merges: a header row repeated on every page, a three-column span, vertical
/// merges of three rows, shading, several paragraphs and empty cells.
fn bang_gop() -> Doc {
    let mut b = title("BẢNG GỘP Ô PHỨC TẠP");
    let cell = |t: &str| tc(&par("", &run(t)), "");
    let shade = |t: &str| tc(&par("", &rs("<w:b/>", t)), r#"<w:shd w:val="clear" w:color="auto" w:fill="D9E2F3"/>"#);
    let head = format!(r#"<w:trPr><w:tblHeader/></w:trPr>{}{}{}"#, shade("Hạng mục"), shade("Số lượng"), shade("Thành tiền"));
    let span3 = tc(&par("", &rs("<w:b/>", "Tiêu đề gộp ba cột")), r#"<w:gridSpan w:val="3"/>"#);
    let v1 = tc(&par("", &run("Nhóm gộp dọc ba hàng")), r#"<w:vMerge w:val="restart"/>"#) + &cell("Mục 1") + &cell("1.000.000");
    let v2 = tc("<w:p/>", "<w:vMerge/>") + &cell("Mục 2") + &cell("2.000.000");
    let v3 = tc("<w:p/>", "<w:vMerge/>") + &cell("Mục 3") + &tc("<w:p/>", "");
    let multi = tc(&format!("{}{}{}", pt(0), pt(1), par("", &rs("<w:i/>", "Đoạn nghiêng cuối ô."))), r#"<w:gridSpan w:val="2"/>"#) + &cell("Ghi chú");
    let both = tc(&par("", &run("Gộp dọc hai hàng")), r#"<w:vMerge w:val="restart"/>"#) + &tc(&par("", &run("Gộp ngang hai cột")), r#"<w:gridSpan w:val="2"/><w:vMerge w:val="restart"/>"#);
    let both2 = tc("<w:p/>", "<w:vMerge/>") + &tc("<w:p/>", r#"<w:gridSpan w:val="2"/><w:vMerge/>"#);
    b += &tbl(3, &[head, span3, v1, v2, v3, multi, both, both2]);
    b += &pt(2);
    b += &tbl(3, &(0..14).map(|i| cell(&format!("Dòng {}", i + 1)) + &cell(vn(i)) + &cell(&format!("{}", (i + 1) * 100_000))).collect::<Vec<_>>());
    b += &pt(3);
    doc("bang-gop-o-phuc-tap", b, false, 1, false)
}

/// Paragraph and character styles: headings, quote and caption (based-on chain), `Strong` and
/// `Emphasis`, direct formatting over a style, and several runs inside one word.
fn kieu_chu() -> Doc {
    let mut b = title("KIỂU ĐOẠN VÀ KIỂU CHỮ");
    b += &heading(1, 1, "Chương một");
    b += &pt(0);
    b += &heading(2, 2, "Mục 1.1");
    b += &par(r#"<w:pStyle w:val="Quote"/>"#, &run("Câu trích dẫn thụt lề hai bên, chữ nghiêng, màu xám."));
    b += &par(r#"<w:pStyle w:val="Caption"/>"#, &run("Hình 1. Chú thích căn giữa dựa trên kiểu trích dẫn."));
    b += &par("", &format!("{}{}{}{}{}", run("Chữ "), rs(r#"<w:rStyle w:val="Strong"/>"#, "đậm theo kiểu"), run(", chữ "), rs(r#"<w:rStyle w:val="Emphasis"/>"#, "nghiêng theo kiểu"), run(" và chữ thường.")));
    b += &par("", &format!("{}{}", rs(r#"<w:rStyle w:val="Strong"/><w:color w:val="C00000"/>"#, "Kiểu đậm kèm màu đỏ trực tiếp"), run(" rồi chữ thường.")));
    b += &par(r#"<w:pStyle w:val="Heading2"/><w:jc w:val="center"/>"#, &run("Tiêu đề cấp hai căn giữa trực tiếp"));
    b += &par("", &format!("{}{}{}{}", run("Từ"), rs("<w:b/>", "ghép"), rs("<w:i/>", "nhiều"), run("kiểu trong một từ liền.")));
    b += &par(r#"<w:spacing w:before="240" w:after="240"/><w:ind w:firstLine="567"/>"#, &run(vn(4)));
    b += &par(r#"<w:pStyle w:val="Quote"/><w:numPr><w:ilvl w:val="0"/><w:numId w:val="2"/></w:numPr>"#, &run("Mục gạch đầu trong kiểu trích dẫn."));
    b += &heading(3, 1, "Chương hai");
    b += &pt(5);
    doc("kieu-doan-kieu-chu", b, false, 1, false)
}

/// The extra recipes, in order.
pub(super) fn docs() -> Vec<Doc> {
    vec![lists(), bang_danh_sach(), viet_han(), truong_lien_ket(), ngat_trang(), bang_gop(), kieu_chu()]
}
