//! A synthetic Vietnamese "thuyết minh báo cáo tài chính" (notes to the financial
//! statements): a title, a table of contents with dot leaders, multi-level numbered headings,
//! a legal-style list, a restarted list, bullets, justified body text, a long table with a
//! repeated header row, merged cells and shading, and headers and footers with page numbers.

use super::fixture::{field, p, r, tc, Fx, A4};

pub const STYLES: &str = r#"
<w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/><w:pPr><w:jc w:val="both"/></w:pPr><w:rPr><w:sz w:val="24"/></w:rPr></w:style>
<w:style w:type="paragraph" w:styleId="Title"><w:name w:val="Title"/><w:basedOn w:val="Normal"/><w:pPr><w:jc w:val="center"/><w:spacing w:after="240"/></w:pPr><w:rPr><w:b/><w:sz w:val="32"/></w:rPr></w:style>
<w:style w:type="paragraph" w:styleId="Heading1"><w:name w:val="heading 1"/><w:basedOn w:val="Normal"/><w:next w:val="Normal"/><w:pPr><w:keepNext/><w:keepLines/><w:numPr><w:numId w:val="1"/></w:numPr><w:spacing w:before="240" w:after="120"/><w:jc w:val="left"/><w:outlineLvl w:val="0"/></w:pPr><w:rPr><w:rFonts w:asciiTheme="majorHAnsi" w:hAnsiTheme="majorHAnsi"/><w:b/><w:color w:val="1F4E79" w:themeColor="accent1"/><w:sz w:val="28"/></w:rPr></w:style>
<w:style w:type="paragraph" w:styleId="Heading2"><w:name w:val="heading 2"/><w:basedOn w:val="Heading1"/><w:pPr><w:numPr><w:ilvl w:val="1"/><w:numId w:val="1"/></w:numPr><w:spacing w:before="120" w:after="60"/><w:outlineLvl w:val="1"/></w:pPr><w:rPr><w:sz w:val="26"/></w:rPr></w:style>
<w:style w:type="paragraph" w:styleId="Heading3"><w:name w:val="heading 3"/><w:basedOn w:val="Heading2"/><w:pPr><w:numPr><w:ilvl w:val="2"/><w:numId w:val="1"/></w:numPr><w:outlineLvl w:val="2"/></w:pPr><w:rPr><w:i/><w:color w:val="000000"/><w:sz w:val="24"/></w:rPr></w:style>
<w:style w:type="paragraph" w:styleId="TOC1"><w:name w:val="toc 1"/><w:basedOn w:val="Normal"/><w:pPr><w:tabs><w:tab w:val="right" w:leader="dot" w:pos="9345"/></w:tabs><w:spacing w:after="60"/><w:jc w:val="left"/></w:pPr></w:style>
<w:style w:type="paragraph" w:styleId="TOC2"><w:name w:val="toc 2"/><w:basedOn w:val="TOC1"/><w:pPr><w:ind w:left="240"/></w:pPr></w:style>
<w:style w:type="paragraph" w:styleId="ListBullet"><w:name w:val="List Bullet"/><w:basedOn w:val="Normal"/><w:pPr><w:numPr><w:numId w:val="2"/></w:numPr><w:spacing w:after="40"/></w:pPr></w:style>
<w:style w:type="paragraph" w:styleId="Header"><w:name w:val="header"/><w:basedOn w:val="Normal"/><w:pPr><w:jc w:val="center"/><w:spacing w:after="0"/></w:pPr><w:rPr><w:sz w:val="18"/></w:rPr></w:style>
<w:style w:type="paragraph" w:styleId="Footer"><w:name w:val="footer"/><w:basedOn w:val="Header"/></w:style>
<w:style w:type="character" w:styleId="Strong"><w:name w:val="Strong"/><w:rPr><w:b/></w:rPr></w:style>
<w:style w:type="table" w:default="1" w:styleId="TableNormal"><w:name w:val="Normal Table"/><w:tblPr><w:tblCellMar><w:left w:w="108" w:type="dxa"/><w:right w:w="108" w:type="dxa"/></w:tblCellMar></w:tblPr></w:style>
<w:style w:type="table" w:styleId="TableGrid"><w:name w:val="Table Grid"/><w:basedOn w:val="TableNormal"/><w:pPr><w:spacing w:after="0"/><w:jc w:val="left"/></w:pPr><w:tblPr><w:tblBorders><w:top w:val="single" w:sz="4"/><w:left w:val="single" w:sz="4"/><w:bottom w:val="single" w:sz="4"/><w:right w:val="single" w:sz="4"/><w:insideH w:val="single" w:sz="4"/><w:insideV w:val="single" w:sz="4"/></w:tblBorders></w:tblPr><w:tblStylePr w:type="firstRow"><w:rPr><w:b/></w:rPr><w:tcPr><w:shd w:val="clear" w:color="auto" w:fill="D9E2F3"/></w:tcPr></w:tblStylePr></w:style>
"#;

pub const NUMBERING: &str = r#"
<w:abstractNum w:abstractNumId="0"><w:lvl w:ilvl="0"><w:start w:val="1"/><w:numFmt w:val="decimal"/><w:lvlText w:val="%1."/><w:pPr><w:ind w:left="432" w:hanging="432"/></w:pPr></w:lvl><w:lvl w:ilvl="1"><w:start w:val="1"/><w:numFmt w:val="decimal"/><w:lvlText w:val="%1.%2."/><w:pPr><w:ind w:left="576" w:hanging="576"/></w:pPr></w:lvl><w:lvl w:ilvl="2"><w:start w:val="1"/><w:numFmt w:val="lowerLetter"/><w:lvlText w:val="%3)"/><w:pPr><w:ind w:left="720" w:hanging="360"/></w:pPr></w:lvl><w:lvl w:ilvl="3"><w:start w:val="1"/><w:numFmt w:val="lowerRoman"/><w:lvlText w:val="%4."/></w:lvl></w:abstractNum>
<w:abstractNum w:abstractNumId="1"><w:lvl w:ilvl="0"><w:start w:val="1"/><w:numFmt w:val="upperRoman"/><w:lvlText w:val="%1."/><w:pPr><w:ind w:left="720" w:hanging="720"/></w:pPr></w:lvl><w:lvl w:ilvl="1"><w:start w:val="1"/><w:isLgl/><w:numFmt w:val="decimal"/><w:lvlText w:val="%1.%2."/><w:pPr><w:ind w:left="720" w:hanging="720"/></w:pPr></w:lvl></w:abstractNum>
<w:abstractNum w:abstractNumId="2"><w:lvl w:ilvl="0"><w:start w:val="1"/><w:numFmt w:val="bullet"/><w:lvlText w:val="BULLET"/><w:pPr><w:ind w:left="720" w:hanging="360"/></w:pPr><w:rPr><w:rFonts w:ascii="Symbol" w:hAnsi="Symbol"/></w:rPr></w:lvl></w:abstractNum>
<w:num w:numId="1"><w:abstractNumId w:val="0"/></w:num>
<w:num w:numId="2"><w:abstractNumId w:val="2"/></w:num>
<w:num w:numId="3"><w:abstractNumId w:val="1"/></w:num>
<w:num w:numId="4"><w:abstractNumId w:val="0"/><w:lvlOverride w:ilvl="0"><w:startOverride w:val="5"/></w:lvlOverride></w:num>
"#;

pub const BODY_TEXT: &str = "Công ty Cổ phần ABC được thành lập theo Giấy chứng nhận đăng ký doanh nghiệp số 0301234567 \
do Sở Kế hoạch và Đầu tư Thành phố Hồ Chí Minh cấp lần đầu ngày 15 tháng 3 năm 2010. Hoạt động chính của Công ty là \
sản xuất và kinh doanh thiết bị điện, cung cấp dịch vụ lắp đặt, bảo trì và tư vấn kỹ thuật cho các dự án công nghiệp.";

/// Rows of the long table.
pub const TABLE_ROWS: usize = 45;

fn table() -> String {
    let grid = r#"<w:tblGrid><w:gridCol w:w="700"/><w:gridCol w:w="4655"/><w:gridCol w:w="2000"/><w:gridCol w:w="2000"/></w:tblGrid>"#;
    let header = format!(
        r#"<w:tr><w:trPr><w:tblHeader/></w:trPr>{}{}{}{}</w:tr>"#,
        tc(r#"<w:tcW w:w="700" w:type="dxa"/>"#, &["STT"]),
        tc(r#"<w:tcW w:w="4655" w:type="dxa"/>"#, &["Chỉ tiêu"]),
        tc(r#"<w:tcW w:w="2000" w:type="dxa"/>"#, &["Số cuối năm"]),
        tc(r#"<w:tcW w:w="2000" w:type="dxa"/>"#, &["Số đầu năm"]),
    );
    let mut rows = header;
    for i in 1..=TABLE_ROWS {
        let first = match i {
            3 => tc(
                r#"<w:vMerge w:val="restart"/><w:vAlign w:val="center"/>"#,
                &["3–4"],
            ),
            4 => tc("<w:vMerge/>", &[]),
            _ => tc("", &[&i.to_string()]),
        };
        let name = if i % 7 == 0 {
            format!("Phải thu ngắn hạn khác của khách hàng và các bên liên quan, nhóm {i}, gồm nhiều khoản nhỏ")
        } else {
            format!("Khoản mục số {i}")
        };
        let shade = if i % 10 == 0 {
            r#"<w:shd w:val="clear" w:color="auto" w:fill="FFF2CC"/>"#
        } else {
            ""
        };
        rows.push_str(&format!(
            "<w:tr>{first}{}{}{}</w:tr>",
            tc(shade, &[&name]),
            tc("", &[&format!("{}.{:03}.000", i * 13, i * 7 % 1000)]),
            tc("", &[&format!("{}.{:03}.500", i * 11, i * 3 % 1000)]),
        ));
    }
    rows.push_str(&format!(
        "<w:tr>{}{}{}</w:tr>",
        tc(r#"<w:gridSpan w:val="2"/>"#, &["Cộng"]),
        tc("", &["999.999.000"]),
        tc("", &["888.888.500"]),
    ));
    format!(
        r#"<w:tbl><w:tblPr><w:tblStyle w:val="TableGrid"/><w:tblW w:w="0" w:type="auto"/><w:tblLook w:val="04A0"/></w:tblPr>{grid}{rows}</w:tbl>"#
    )
}

/// The document.
pub fn document() -> Vec<u8> {
    let mut body = String::new();
    body.push_str(&p(Some("Title"), "", "BẢN THUYẾT MINH BÁO CÁO TÀI CHÍNH"));
    body.push_str(&p(None, r#"<w:jc w:val="center"/>"#, "MỤC LỤC"));
    body.push_str(&p(
        Some("TOC1"),
        "",
        "1. Đặc điểm hoạt động của doanh nghiệp\t2",
    ));
    body.push_str(&p(Some("TOC2"), "", "1.1. Hình thức sở hữu vốn\t2"));
    body.push_str(&p(Some("TOC1"), "", "2. Chính sách kế toán áp dụng\t3"));
    body.push_str(r#"<w:p><w:r><w:br w:type="page"/></w:r></w:p>"#);
    body.push_str(&p(
        Some("Heading1"),
        "",
        "Đặc điểm hoạt động của doanh nghiệp",
    ));
    body.push_str(&p(Some("Heading2"), "", "Hình thức sở hữu vốn"));
    for _ in 0..3 {
        body.push_str(&p(None, "", BODY_TEXT));
    }
    body.push_str(&p(Some("Heading2"), "", "Lĩnh vực kinh doanh"));
    body.push_str(&p(Some("Heading3"), "", "Sản xuất"));
    body.push_str(&p(Some("Heading3"), "", "Thương mại"));
    for item in ["Thiết bị điện hạ thế", "Dịch vụ lắp đặt", "Tư vấn kỹ thuật"]
    {
        body.push_str(&p(Some("ListBullet"), "", item));
    }
    body.push_str(&format!(
        r#"<w:p>{}{}{}</w:p>"#,
        r("", "Đơn vị tiền tệ sử dụng trong kế toán là "),
        r(r#"<w:rStyle w:val="Strong"/>"#, "đồng Việt Nam"),
        r(r#"<w:sz w:val="20"/><w:i/>"#, " (VND)."),
    ));
    body.push_str(&p(Some("Heading1"), "", "Chính sách kế toán áp dụng"));
    body.push_str(&p(
        Some("Heading2"),
        "",
        "Tiền và các khoản tương đương tiền",
    ));
    body.push_str(&p(
        None,
        r#"<w:keepNext/>"#,
        "Bảng 1. Chi tiết các khoản phải thu",
    ));
    body.push_str(&table());
    body.push_str(&p(
        None,
        r#"<w:numPr><w:ilvl w:val="0"/><w:numId w:val="3"/></w:numPr>"#,
        "Phần một",
    ));
    body.push_str(&p(
        None,
        r#"<w:numPr><w:ilvl w:val="1"/><w:numId w:val="3"/></w:numPr>"#,
        "Mục theo kiểu pháp lý",
    ));
    body.push_str(&p(
        None,
        r#"<w:numPr><w:ilvl w:val="0"/><w:numId w:val="4"/></w:numPr>"#,
        "Danh sách bắt đầu lại từ năm",
    ));
    body.push_str(&p(None, r#"<w:pageBreakBefore/>"#, "Phụ lục"));
    for _ in 0..3 {
        body.push_str(&p(None, "", BODY_TEXT));
    }
    // Longer than a page: it must break, with at least two lines on each side.
    body.push_str(&p(None, "", &[BODY_TEXT; 12].join(" ")));
    let sect = format!(
        r#"<w:headerReference w:type="default" r:id="rIdH1"/><w:headerReference w:type="first" r:id="rIdH2"/><w:footerReference w:type="default" r:id="rIdF1"/>{A4}<w:titlePg/>"#
    );
    let footer = format!(
        r#"<w:p><w:pPr><w:pStyle w:val="Footer"/></w:pPr>{}{}{}{}</w:p>"#,
        r("", "Trang "),
        field("PAGE", "1"),
        r("", " / "),
        field("NUMPAGES", "1"),
    );
    Fx {
        styles: STYLES.into(),
        numbering: NUMBERING.replace("BULLET", "\u{F0B7}"),
        body,
        sect,
        headers: vec![
            p(
                Some("Header"),
                "",
                "Công ty Cổ phần ABC – Thuyết minh báo cáo tài chính năm 2025",
            ),
            p(Some("Header"), "", "TRANG BÌA"),
        ],
        footers: vec![footer],
        ..Fx::default()
    }
    .build()
}
