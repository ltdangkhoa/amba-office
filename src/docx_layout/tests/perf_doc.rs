//! The Word perf document (`perf-docx` of the app's QA fixtures) built in memory: `sections`
//! sections of a heading, six ~90-word paragraphs, a 4-item bullet list, a 5×3 table and every
//! other section a picture, with a header and a footer.

use super::fixture::{p, picture, tiny_png, Fx};

const WORDS: &[&str] = &[
    "doanh",
    "thu",
    "thuần",
    "tăng",
    "so",
    "với",
    "năm",
    "trước",
    "nhờ",
    "mở",
    "rộng",
    "thị",
    "trường",
    "và",
    "kiểm",
    "soát",
    "chi",
    "phí",
    "hoạt",
    "động",
    "báo",
    "cáo",
    "tài",
    "chính",
    "được",
    "lập",
    "theo",
    "chuẩn",
    "mực",
    "kế",
    "toán",
    "hiện",
    "hành",
    "của",
    "công",
    "ty",
];

pub fn words(seed: usize, n: usize) -> String {
    (0..n)
        .map(|i| WORDS[(seed * 7 + i * 13 + i * i) % WORDS.len()])
        .collect::<Vec<_>>()
        .join(" ")
}

fn table(section: usize) -> String {
    let border = r#"w:val="single" w:sz="4" w:space="0" w:color="808080""#;
    let mut t = format!(
        r#"<w:tbl><w:tblPr><w:tblW w:w="9000" w:type="dxa"/><w:tblBorders><w:top {border}/><w:left {border}/><w:bottom {border}/><w:right {border}/><w:insideH {border}/><w:insideV {border}/></w:tblBorders></w:tblPr><w:tblGrid><w:gridCol w:w="3000"/><w:gridCol w:w="3000"/><w:gridCol w:w="3000"/></w:tblGrid>"#
    );
    for r in 0..5 {
        t.push_str("<w:tr>");
        for c in 0..3 {
            let text = if r == 0 {
                ["Chỉ tiêu", "Năm nay", "Năm trước"][c].to_string()
            } else if c == 0 {
                words(section + r, 3)
            } else {
                format!("{}.{:03}", section * 10 + r, (r * 37 + c * 11) % 1000)
            };
            t.push_str(&format!(
                r#"<w:tc><w:tcPr><w:tcW w:w="3000" w:type="dxa"/></w:tcPr>{}</w:tc>"#,
                p(None, "", &text)
            ));
        }
        t.push_str("</w:tr>");
    }
    t.push_str("</w:tbl>");
    t
}

/// The body of `sections` sections.
pub fn body(sections: usize) -> String {
    let bullet = r#"<w:numPr><w:ilvl w:val="0"/><w:numId w:val="1"/></w:numPr>"#;
    let mut body = String::new();
    for s in 1..=sections {
        body.push_str(&p(
            Some("Heading1"),
            "",
            &format!("Mục {s}: {}", words(s, 4)),
        ));
        for k in 1..=6 {
            body.push_str(&p(
                None,
                "",
                &format!("Mục {s}, đoạn {k}: {}.", words(s * 10 + k, 90)),
            ));
            if k == 3 {
                for i in 1..=4 {
                    body.push_str(&p(
                        None,
                        bullet,
                        &format!("Ý {i} của mục {s}: {}", words(s + i, 12)),
                    ));
                }
            }
        }
        body.push_str(&table(s));
        if s % 2 == 0 {
            body.push_str(&format!("<w:p>{}</w:p>", picture(1, 288.0, 216.0)));
        }
    }
    body
}

pub const STYLES: &str = r#"<w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/><w:qFormat/></w:style><w:style w:type="paragraph" w:styleId="Heading1"><w:name w:val="heading 1"/><w:basedOn w:val="Normal"/><w:next w:val="Normal"/><w:qFormat/><w:pPr><w:keepNext/><w:spacing w:before="240" w:after="120"/><w:outlineLvl w:val="0"/></w:pPr><w:rPr><w:b/><w:sz w:val="32"/></w:rPr></w:style>"#;

pub const NUMBERING: &str = r#"<w:abstractNum w:abstractNumId="0"><w:lvl w:ilvl="0"><w:start w:val="1"/><w:numFmt w:val="bullet"/><w:lvlText w:val="•"/><w:lvlJc w:val="left"/><w:pPr><w:ind w:left="720" w:hanging="360"/></w:pPr></w:lvl></w:abstractNum><w:abstractNum w:abstractNumId="1"><w:lvl w:ilvl="0"><w:start w:val="1"/><w:numFmt w:val="decimal"/><w:lvlText w:val="%1."/><w:lvlJc w:val="left"/><w:pPr><w:ind w:left="720" w:hanging="360"/></w:pPr></w:lvl></w:abstractNum><w:num w:numId="1"><w:abstractNumId w:val="0"/></w:num><w:num w:numId="2"><w:abstractNumId w:val="1"/></w:num>"#;

/// The package for `body` with the perf document's styles, numbering, header and footer
/// (`footer` replaces the footer paragraph's runs, e.g. with a `PAGE` field).
pub fn package(body: String, footer: &str) -> Vec<u8> {
    Fx {
        styles: STYLES.into(),
        numbering: NUMBERING.into(),
        body,
        sect: format!(
            r#"<w:headerReference w:type="default" r:id="rIdH1"/><w:footerReference w:type="default" r:id="rIdF1"/>{}"#,
            super::fixture::A4
        ),
        headers: vec![p(None, "", "Báo cáo hiệu năng — đầu trang")],
        footers: vec![format!("<w:p>{footer}</w:p>")],
        images: vec![tiny_png()],
        ..Fx::default()
    }
    .build()
}

/// The ~150-page perf document.
pub fn perf_docx() -> Vec<u8> {
    package(
        body(108),
        r#"<w:r><w:t xml:space="preserve">Tài liệu giả lập — chân trang</w:t></w:r>"#,
    )
}
