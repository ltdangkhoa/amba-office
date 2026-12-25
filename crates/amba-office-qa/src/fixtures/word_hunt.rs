//! QA fixtures of the whole-task journeys (`w-hunt*` scenarios).
//!
//! - `hunt-blank-docx`: one empty paragraph and no numbering part, as a new document.
//! - `hunt-contract-docx`: a hợp đồng with clauses in a three-level decimal list (1. / 1.1. /
//!   1.1.1.), a payment table with a horizontally and a vertically merged cell, and plain text.
//! - `hunt-long-docx`: six pages or more of numbered paragraphs (`Đoạn 001 …`), A4.
//! - `hunt-hf-docx`: three pages of text, a header line and a footer with a 2 × 2 table.
//! - `hunt-pic-docx`: an inline picture between two runs of one paragraph.
//! - `hunt-table-docx`: a 4 × 4 table with a shaded header row, and a 2 × 40 table across a page.
//! - `hunt-30-docx`: about thirty pages of numbered paragraphs, for typing speed.

use std::io::Write;
use std::path::Path;

use zip::write::SimpleFileOptions;
use zip::ZipWriter;

const W: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
const RT: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

/// Clauses of the contract: (list level or None for a plain paragraph, text).
const CONTRACT: &[(Option<u32>, &str)] = &[
    (None, "HỢP ĐỒNG CUNG CẤP DỊCH VỤ"),
    (
        None,
        "Hôm nay, các bên gồm Bên A và Bên B thỏa thuận như sau.",
    ),
    (Some(0), "Phạm vi công việc"),
    (
        Some(1),
        "Bên B cung cấp dịch vụ kế toán hằng tháng cho Bên A.",
    ),
    (Some(2), "Lập sổ sách và báo cáo thuế theo quy định."),
    (Some(2), "Tư vấn chế độ kế toán khi Bên A yêu cầu."),
    (
        Some(1),
        "Thời hạn thực hiện là mười hai tháng kể từ ngày ký.",
    ),
    (Some(0), "Giá trị hợp đồng"),
    (Some(1), "Tổng giá trị là 120.000.000 đồng, chưa gồm thuế."),
    (Some(1), "Thanh toán theo bảng dưới đây."),
    (Some(0), "Điều khoản chung"),
    (Some(1), "Hai bên cam kết thực hiện đúng các điều khoản."),
    (None, "Hợp đồng lập thành hai bản có giá trị như nhau."),
];

/// Parts a fixture adds to the base package: section children (header/footer references),
/// document relationships, content-type overrides and the part files themselves.
#[derive(Default)]
struct Extra {
    sect: String,
    rels: String,
    types: String,
    parts: Vec<(String, Vec<u8>)>,
}

fn package(document_body: &str, numbering: Option<String>) -> Result<Vec<u8>, String> {
    package_with(document_body, numbering, Extra::default())
}

fn package_with(
    document_body: &str,
    numbering: Option<String>,
    extra: Extra,
) -> Result<Vec<u8>, String> {
    let Extra {
        sect,
        rels,
        types,
        parts,
    } = extra;
    let num_ct = if numbering.is_some() {
        r#"<Override PartName="/word/numbering.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.numbering+xml"/>"#
    } else {
        ""
    };
    let num_rel = if numbering.is_some() {
        format!(r#"<Relationship Id="rId2" Type="{RT}/numbering" Target="numbering.xml"/>"#)
    } else {
        String::new()
    };
    let mut files: Vec<(&str, String)> = vec![
        (
            "[Content_Types].xml",
            format!(
                r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Default Extension="png" ContentType="image/png"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/><Override PartName="/word/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml"/>{num_ct}{types}</Types>"#
            ),
        ),
        (
            "_rels/.rels",
            format!(
                r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{RT}/officeDocument" Target="word/document.xml"/></Relationships>"#
            ),
        ),
        (
            "word/_rels/document.xml.rels",
            format!(
                r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{RT}/styles" Target="styles.xml"/>{num_rel}{rels}</Relationships>"#
            ),
        ),
        (
            "word/styles.xml",
            format!(
                r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:styles xmlns:w="{W}"><w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:ascii="Times New Roman" w:hAnsi="Times New Roman" w:cs="Times New Roman"/><w:sz w:val="26"/></w:rPr></w:rPrDefault><w:pPrDefault><w:pPr><w:spacing w:after="120" w:line="276" w:lineRule="auto"/></w:pPr></w:pPrDefault></w:docDefaults><w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/></w:style><w:style w:type="character" w:default="1" w:styleId="DefaultParagraphFont"><w:name w:val="Default Paragraph Font"/></w:style><w:style w:type="table" w:default="1" w:styleId="TableNormal"><w:name w:val="Normal Table"/></w:style></w:styles>"#
            ),
        ),
        (
            "word/document.xml",
            format!(
                r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:document xmlns:w="{W}" xmlns:r="{RT}"><w:body>{document_body}<w:sectPr>{sect}<w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1134" w:right="1134" w:bottom="1134" w:left="1701" w:header="708" w:footer="708" w:gutter="0"/></w:sectPr></w:body></w:document>"#
            ),
        ),
    ];
    if let Some(n) = numbering {
        files.push(("word/numbering.xml", n));
    }
    let mut out = ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let opts = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    for (name, xml) in files {
        out.start_file(name, opts).map_err(|e| e.to_string())?;
        out.write_all(xml.as_bytes()).map_err(|e| e.to_string())?;
    }
    for (name, bytes) in parts {
        out.start_file(name, opts).map_err(|e| e.to_string())?;
        out.write_all(&bytes).map_err(|e| e.to_string())?;
    }
    Ok(out.finish().map_err(|e| e.to_string())?.into_inner())
}

fn para(ppr: &str, text: &str) -> String {
    format!(r#"<w:p>{ppr}<w:r><w:t xml:space="preserve">{text}</w:t></w:r></w:p>"#)
}

fn decimal_numbering() -> String {
    let lvl = |i: u32, text: &str| {
        format!(
            r#"<w:lvl w:ilvl="{i}"><w:start w:val="1"/><w:numFmt w:val="decimal"/><w:lvlText w:val="{text}"/><w:lvlJc w:val="left"/><w:pPr><w:ind w:left="{}" w:hanging="{}"/></w:pPr></w:lvl>"#,
            567 * (i + 1),
            567
        )
    };
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:numbering xmlns:w="{W}"><w:abstractNum w:abstractNumId="0">{}{}{}</w:abstractNum><w:num w:numId="1"><w:abstractNumId w:val="0"/></w:num></w:numbering>"#,
        lvl(0, "%1."),
        lvl(1, "%1.%2."),
        lvl(2, "%1.%2.%3.")
    )
}

fn cell(width: u32, extra: &str, text: &str) -> String {
    format!(
        r#"<w:tc><w:tcPr><w:tcW w:w="{width}" w:type="dxa"/>{extra}</w:tcPr>{}</w:tc>"#,
        para("", text)
    )
}

/// Payment table: header row, a "Đợt 1" row whose last two columns are one merged cell, and
/// "Đợt 2/3" rows sharing a vertically merged first column.
fn payment_table() -> String {
    let borders = r#"<w:tblBorders><w:top w:val="single" w:sz="4" w:space="0" w:color="000000"/><w:left w:val="single" w:sz="4" w:space="0" w:color="000000"/><w:bottom w:val="single" w:sz="4" w:space="0" w:color="000000"/><w:right w:val="single" w:sz="4" w:space="0" w:color="000000"/><w:insideH w:val="single" w:sz="4" w:space="0" w:color="000000"/><w:insideV w:val="single" w:sz="4" w:space="0" w:color="000000"/></w:tblBorders>"#;
    let row = |cells: String| format!("<w:tr>{cells}</w:tr>");
    let mut t = format!(
        r#"<w:tbl><w:tblPr><w:tblW w:w="9000" w:type="dxa"/>{borders}</w:tblPr><w:tblGrid><w:gridCol w:w="3000"/><w:gridCol w:w="3000"/><w:gridCol w:w="3000"/></w:tblGrid>"#
    );
    t += &row(cell(3000, "", "Đợt") + &cell(3000, "", "Tỷ lệ") + &cell(3000, "", "Số tiền"));
    t +=
        &row(cell(3000, "", "Đợt 1") + &cell(6000, r#"<w:gridSpan w:val="2"/>"#, "Tạm ứng khi ký"));
    t += &row(cell(3000, r#"<w:vMerge w:val="restart"/>"#, "Đợt 2 và 3")
        + &cell(3000, "", "40%")
        + &cell(3000, "", "48.000.000"));
    t += &row(cell(3000, "<w:vMerge/>", "")
        + &cell(3000, "", "30%")
        + &cell(3000, "", "36.000.000"));
    t + "</w:tbl>"
}

fn contract_docx() -> Result<Vec<u8>, String> {
    let mut body = String::new();
    for (i, (level, text)) in CONTRACT.iter().enumerate() {
        let ppr = match level {
            Some(l) => format!(
                r#"<w:pPr><w:numPr><w:ilvl w:val="{l}"/><w:numId w:val="1"/></w:numPr></w:pPr>"#
            ),
            None if i == 0 => r#"<w:pPr><w:jc w:val="center"/></w:pPr>"#.to_string(),
            None => String::new(),
        };
        body += &para(&ppr, text);
        if text.starts_with("Thanh toán") {
            body += &payment_table();
        }
    }
    package(&body, Some(decimal_numbering()))
}

const FILLER: &str =
    "Nội dung kiểm tra bố cục trang dài, có đủ chữ để ngắt dòng hai lần trên khổ A4.";

fn filler(prefix: &str, n: usize) -> String {
    (1..=n)
        .map(|i| para("", &format!("{prefix} {i:03} {FILLER}")))
        .collect()
}

fn grid_table(widths: &[u32], rows: &[Vec<&str>], shade_first: bool) -> String {
    let b =
        |side: &str| format!(r#"<w:{side} w:val="single" w:sz="4" w:space="0" w:color="000000"/>"#);
    let borders = ["top", "left", "bottom", "right", "insideH", "insideV"]
        .map(b)
        .concat();
    let total: u32 = widths.iter().sum();
    let grid: String = widths
        .iter()
        .map(|w| format!(r#"<w:gridCol w:w="{w}"/>"#))
        .collect();
    let mut t = format!(
        r#"<w:tbl><w:tblPr><w:tblW w:w="{total}" w:type="dxa"/><w:tblBorders>{borders}</w:tblBorders></w:tblPr><w:tblGrid>{grid}</w:tblGrid>"#
    );
    for (r, row) in rows.iter().enumerate() {
        let shade = if shade_first && r == 0 {
            r#"<w:shd w:val="clear" w:color="auto" w:fill="D9D9D9"/>"#
        } else {
            ""
        };
        t += "<w:tr>";
        for (c, text) in row.iter().enumerate() {
            t += &cell(widths[c], shade, text);
        }
        t += "</w:tr>";
    }
    t + "</w:tbl>"
}

/// Overrides and a relationship for a header or footer part `name` (`header1`, `footer1`).
fn hf_part(name: &str, id: &str, xml: String) -> (String, String, (String, Vec<u8>)) {
    let kind = if name.starts_with("header") {
        "header"
    } else {
        "footer"
    };
    (
        format!(
            r#"<Override PartName="/word/{name}.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.{kind}+xml"/>"#
        ),
        format!(r#"<Relationship Id="{id}" Type="{RT}/{kind}" Target="{name}.xml"/>"#),
        (format!("word/{name}.xml"), xml.into_bytes()),
    )
}

/// Three pages of body text, a one-line header and a footer with a 2 × 2 table and a line.
fn hf_docx() -> Result<Vec<u8>, String> {
    let hdr = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:hdr xmlns:w="{W}">{}</w:hdr>"#,
        para("", "Công ty Cổ phần Mẫu")
    );
    let ftr = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:ftr xmlns:w="{W}">{}{}</w:ftr>"#,
        grid_table(
            &[2000, 2000],
            &[vec!["Mã hiệu", "BM-07"], vec!["Ngày", "20/11"]],
            false
        ),
        para("", "Chân trang")
    );
    let (t1, r1, p1) = hf_part("header1", "rIdH1", hdr);
    let (t2, r2, p2) = hf_part("footer1", "rIdF1", ftr);
    let extra = Extra {
        sect: r#"<w:headerReference w:type="default" r:id="rIdH1"/><w:footerReference w:type="default" r:id="rIdF1"/>"#.into(),
        rels: r1 + &r2,
        types: t1 + &t2,
        parts: vec![p1, p2],
    };
    package_with(&filler("Thân", 50), None, extra)
}

/// A paragraph with an inline picture between two runs of text (1.5 × 1 inch).
fn pic_docx() -> Result<Vec<u8>, String> {
    let (cx, cy) = (1_371_600, 914_400);
    let pic = format!(
        r#"<w:r><w:drawing><wp:inline xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing" distT="0" distB="0" distL="0" distR="0"><wp:extent cx="{cx}" cy="{cy}"/><wp:docPr id="1" name="Ảnh 1"/><a:graphic xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/picture"><pic:pic xmlns:pic="http://schemas.openxmlformats.org/drawingml/2006/picture"><pic:nvPicPr><pic:cNvPr id="1" name="Ảnh 1"/><pic:cNvPicPr/></pic:nvPicPr><pic:blipFill><a:blip r:embed="rIdImg"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill><pic:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="{cx}" cy="{cy}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></pic:spPr></pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing></w:r>"#
    );
    let body = para("", "Mở đầu tài liệu có ảnh.")
        + &format!(
            r#"<w:p><w:r><w:t xml:space="preserve">Trước ảnh </w:t></w:r>{pic}<w:r><w:t xml:space="preserve"> sau ảnh.</w:t></w:r></w:p>"#
        )
        + &para("", "Đoạn cuối sau ảnh.");
    let png = super::pictures::solid_png([30, 90, 200])?;
    let extra = Extra {
        rels: format!(r#"<Relationship Id="rIdImg" Type="{RT}/image" Target="media/image1.png"/>"#),
        parts: vec![("word/media/image1.png".into(), png)],
        ..Extra::default()
    };
    package_with(&body, None, extra)
}

/// Table A (4 × 4, shaded header row), then text and table B (2 × 40) that crosses a page.
fn table_docx() -> Result<Vec<u8>, String> {
    let a: Vec<Vec<&str>> = vec![
        vec!["Mục", "Mô tả", "SL", "Giá"],
        vec!["A1", "Bút bi", "10", "5.000"],
        vec!["A2", "Giấy in", "5", "60.000"],
        vec!["A3", "Kẹp giấy", "20", "2.000"],
    ];
    let b_rows: Vec<(String, String)> = (1..=40)
        .map(|i| (format!("Hàng {i:02}"), format!("Giá trị {i:02}")))
        .collect();
    let b: Vec<Vec<&str>> = b_rows
        .iter()
        .map(|(x, y)| vec![x.as_str(), y.as_str()])
        .collect();
    let body = para("", "Bảng A:")
        + &grid_table(&[1500, 3500, 1500, 2000], &a, true)
        + &para("", "Giữa hai bảng.")
        + &filler("Chèn", 22)
        + &para("", "Bảng B:")
        + &grid_table(&[4000, 4000], &b, false)
        + &para("", "Hết bảng.");
    package_with(&body, None, Extra::default())
}

/// The `hunt-` fixture `kind`, or None for any other kind.
pub fn write(kind: &str, path: &Path) -> Option<Result<(), String>> {
    let bytes = match kind {
        "hunt-blank-docx" => package("<w:p/>", None),
        "hunt-contract-docx" => contract_docx(),
        "hunt-long-docx" => package(&filler("Đoạn", 120), None),
        "hunt-hf-docx" => hf_docx(),
        "hunt-pic-docx" => pic_docx(),
        "hunt-table-docx" => table_docx(),
        "hunt-30-docx" => package(&filler("Trang dài", 540), None),
        _ => return None,
    };
    Some(bytes.and_then(|b| std::fs::write(path, b).map_err(|e| e.to_string())))
}
