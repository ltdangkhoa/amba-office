//! Synthetic sample documents of the W1b features, written by `write_fixtures` for viewing
//! in Word or LibreOffice and for the fidelity harness (`pnpm run fidelity:docx`).

use super::fixture::{
    anchor, note, note_ref, p, pic_graphic, position, r, tc, tiny_png, txbx_graphic, Fx, A4,
};

const STYLES: &str = r#"<w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/><w:pPr><w:jc w:val="both"/></w:pPr></w:style><w:style w:type="paragraph" w:styleId="Heading1"><w:name w:val="heading 1"/><w:basedOn w:val="Normal"/><w:pPr><w:keepNext/><w:spacing w:before="240" w:after="120"/><w:outlineLvl w:val="0"/></w:pPr><w:rPr><w:b/><w:sz w:val="28"/></w:rPr></w:style>"#;

const PROSE: &str = "Doanh thu thuần về bán hàng và cung cấp dịch vụ năm nay tăng so với năm trước nhờ mở rộng thị trường và kiểm soát chi phí tốt hơn trong toàn bộ chuỗi cung ứng.";

fn prose(n: usize) -> String {
    (0..n)
        .map(|i| p(None, "", &format!("{} {PROSE}", i + 1)))
        .collect()
}

/// Two balanced columns with a separator between full-width sections.
pub fn columns() -> Vec<u8> {
    let two = format!(
        r#"<w:sectPr><w:type w:val="continuous"/>{A4}<w:cols w:num="2" w:space="567" w:sep="1"/></w:sectPr>"#
    );
    let one = format!(r#"<w:sectPr><w:type w:val="continuous"/>{A4}</w:sectPr>"#);
    let body = [
        p(Some("Heading1"), "", "Bản tin nội bộ"),
        format!(
            r#"<w:p><w:pPr>{one}</w:pPr>{}</w:p>"#,
            r("", "Phần mở đầu một cột.")
        ),
        prose(9),
        format!(
            r#"<w:p><w:pPr>{two}</w:pPr>{}</w:p>"#,
            r("", "Hết phần hai cột.")
        ),
        p(Some("Heading1"), "", "Phần sau"),
        prose(3),
    ]
    .concat();
    Fx {
        styles: STYLES.into(),
        body,
        sect: format!(r#"<w:type w:val="continuous"/>{A4}"#),
        ..Fx::default()
    }
    .build()
}

/// Footnotes (one long enough to continue on the next page) and endnotes.
pub fn notes() -> Vec<u8> {
    let mut body = p(Some("Heading1"), "", "Thuyết minh có chú thích");
    for i in 0..30u32 {
        let refs = match i {
            3 => note_ref("footnote", 1),
            10 => note_ref("footnote", 2),
            26 => note_ref("footnote", 3),
            12 => note_ref("endnote", 1),
            _ => String::new(),
        };
        body.push_str(&format!(
            "<w:p>{}{refs}</w:p>",
            r("", &format!("Đoạn {i}: số liệu theo báo cáo kiểm toán."))
        ));
    }
    let long: Vec<String> = (0..24)
        .map(|i| format!("Dòng chú thích dài số {i} giải thích chi tiết."))
        .collect();
    let long: Vec<&str> = long.iter().map(String::as_str).collect();
    let footnotes = [
        note("footnote", 1, &["Theo Thông tư 200/2014/TT-BTC."]),
        note("footnote", 2, &["Số liệu đã được điều chỉnh hồi tố."]),
        note("footnote", 3, &long),
    ]
    .concat();
    Fx {
        styles: STYLES.into(),
        body,
        footnotes,
        endnotes: note("endnote", 1, &["Nguồn: sổ cái tổng hợp."]),
        ..Fx::default()
    }
    .build()
}

/// A picture with square wrapping, a text box, a nested table and inline pictures.
pub fn objects() -> Vec<u8> {
    let square = anchor(
        &format!(
            r#"{}<wp:wrapSquare wrapText="bothSides"/>"#,
            position("margin", 0.0, "paragraph", 0.0)
        ),
        120.0,
        90.0,
        &pic_graphic(1),
    );
    let tb = anchor(
        &format!(
            r#"{}<wp:wrapSquare wrapText="bothSides"/>"#,
            position("margin", 300.0, "paragraph", 0.0)
        ),
        160.0,
        70.0,
        &txbx_graphic(&p(None, "", "Hộp văn bản: ghi chú bên lề.")),
    );
    let inner = format!(
        r#"<w:tbl><w:tblPr><w:tblBorders><w:top w:val="single" w:sz="4"/><w:bottom w:val="single" w:sz="4"/><w:insideH w:val="single" w:sz="4"/><w:insideV w:val="single" w:sz="4"/><w:left w:val="single" w:sz="4"/><w:right w:val="single" w:sz="4"/></w:tblBorders></w:tblPr><w:tblGrid><w:gridCol w:w="2000"/><w:gridCol w:w="2000"/></w:tblGrid><w:tr>{}{}</w:tr><w:tr>{}{}</w:tr></w:tbl>"#,
        tc("", &["Chỉ tiêu"]),
        tc("", &["Số tiền"]),
        tc("", &["Tiền mặt"]),
        tc("", &["1.234.567"])
    );
    let outer = format!(
        r#"<w:tbl><w:tblPr><w:tblBorders><w:top w:val="single" w:sz="8"/><w:bottom w:val="single" w:sz="8"/><w:left w:val="single" w:sz="8"/><w:right w:val="single" w:sz="8"/><w:insideV w:val="single" w:sz="8"/></w:tblBorders></w:tblPr><w:tblGrid><w:gridCol w:w="5000"/><w:gridCol w:w="4000"/></w:tblGrid><w:tr><w:tc><w:tcPr/>{}{inner}</w:tc>{}</w:tr></w:tbl>"#,
        p(None, "", "Bảng lồng:"),
        tc("", &["Ô bên cạnh"])
    );
    let body = [
        format!("<w:p>{square}{}</w:p>", r("", &PROSE.repeat(4))),
        format!("<w:p>{tb}{}</w:p>", r("", &PROSE.repeat(3))),
        outer,
        format!(
            "<w:p>{}{}{}</w:p>",
            r("", "Biểu tượng "),
            super::fixture::picture(1, 24.0, 24.0),
            r("", " nằm trong dòng chữ.")
        ),
    ]
    .concat();
    Fx {
        styles: STYLES.into(),
        body,
        images: vec![tiny_png()],
        ..Fx::default()
    }
    .build()
}

#[test]
fn samples_lay_out() {
    for (name, bytes) in [
        ("columns", columns()),
        ("notes", notes()),
        ("objects", objects()),
    ] {
        let d = super::layout(&bytes);
        assert!(!d.pages.is_empty() && !d.truncated, "{name}");
        for p in &d.pages {
            p.list.validate().unwrap();
        }
    }
}
