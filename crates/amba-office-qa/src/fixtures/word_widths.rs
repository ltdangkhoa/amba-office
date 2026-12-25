//! The `word-widths-docx` QA fixture: the same words in the common fonts, sizes and styles, one paragraph for
//! each. A scenario compares how wide the browser measures a word with how wide the layout has it.

const FONTS: [&str; 10] = [
    "Arial",
    "Times New Roman",
    "Calibri",
    "Cambria",
    "Courier New",
    "Georgia",
    "Verdana",
    "Tahoma",
    "Trebuchet MS",
    "Segoe UI",
];
/// Half points.
const SIZES: [u32; 8] = [20, 22, 24, 26, 28, 32, 48, 72];
/// The sizes that are bold and italic, too.
const STYLED: [u32; 2] = [24, 48];
const STYLES: [&str; 3] = ["<w:b/>", "<w:i/>", "<w:b/><w:i/>"];
/// Every mark of Vietnamese, letters that stand closer in pairs or are drawn as one, capitals and digits.
const WORDS: &str = "Nghiêng nghiêng những quyển sổ được chuyển đến trường, khuỷu tay ướt đẫm; \
    Tưởng Vượng thưởng thức ngoằn ngoèo khúc khuỷu, giặt giũ kỹ lưỡng rồi nghỉ. \
    ĐƯỜNG THƯỢNG NGUYỆT ẤM ÁP ỔN ĐỊNH, Ỷ LẠI; ẵm ẳng ẹp ẻo ẽo ễnh ọp ẹp ỵ ỹ. \
    AVATAR Tomorrow Year Wave LTAV office fluffy affinity butter different infrastructure, \
    responsibilities. 1.234.567,89 0471 31/12 100% (2.026) \u{201c}Từ điển\u{201d}\u{2026} một\u{2013}hai";

/// The paragraphs of the document.
pub(super) fn body() -> String {
    let paragraph = |font: &str, size: u32, style: &str| {
        format!(
            r#"<w:p><w:r><w:rPr><w:rFonts w:ascii="{font}" w:hAnsi="{font}" w:cs="{font}"/>{style}<w:sz w:val="{size}"/></w:rPr><w:t>{WORDS}</w:t></w:r></w:p>"#
        )
    };
    let mut out = String::new();
    for font in FONTS {
        for size in SIZES {
            out += &paragraph(font, size, "");
        }
        for size in STYLED {
            for style in STYLES {
                out += &paragraph(font, size, style);
            }
        }
    }
    out
}
