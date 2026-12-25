//! The `word-footer-frame-docx` QA fixture: a footer as Word 97 writes page numbers,
//! a framed paragraph holding the PAGE field followed by an empty paragraph the frame floats
//! over. A4 portrait, footer 708 twips (35.4 pt) above the page's bottom edge.
//!
//! Also `word-header-frames-docx`: a header as an old Word 97 template writes it,
//! three frames without a width on one line (right, centred, left), then an empty paragraph.

use std::io::Write;
use std::path::Path;

use zip::write::SimpleFileOptions;
use zip::ZipWriter;

const W: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
const R: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

const FRAME: &str =
    r#"<w:framePr w:xAlign="center" w:vAnchor="text" w:y="1" w:hAnchor="margin" w:wrap="around"/>"#;

const PAGE: &str = r#"<w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve"> PAGE </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:t>1</w:t></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r>"#;

fn para(ppr: &str, runs: &str) -> String {
    format!("<w:p><w:pPr>{ppr}</w:pPr>{runs}</w:p>")
}

fn text(t: &str) -> String {
    format!(r#"<w:r><w:t xml:space="preserve">{t}</w:t></w:r>"#)
}

pub fn word_footer_frame_docx(path: &Path) -> Result<(), String> {
    let footer = para(FRAME, PAGE) + &para("", "");
    let body = [
        "Chân trang có khung số trang",
        "Số trang nằm sát mép dưới, chân trang cao một dòng.",
    ];
    write_docx(path, "footer", &footer, &body)
}

pub fn word_header_frames_docx(path: &Path) -> Result<(), String> {
    let frame = |align: &str| {
        format!(r#"<w:framePr {align} w:vAnchor="text" w:y="1" w:hAnchor="margin"/>"#)
    };
    let header = para(&frame(r#"w:xAlign="right""#), &text("SPEC 10.100"))
        + &para(&frame(r#"w:xAlign="center""#), PAGE)
        + &para(&frame(""), &text("Version 12"))
        + &para("", "");
    let body = [
        "Đầu trang có ba khung",
        "Số hiệu ở lề phải, số trang ở giữa, phiên bản ở lề trái.",
    ];
    write_docx(path, "header", &header, &body)
}

/// A one-section A4 docx whose `header` or `footer` part holds `story`.
fn write_docx(path: &Path, part: &str, story: &str, body: &[&str]) -> Result<(), String> {
    let body: String = body.iter().map(|t| para("", &text(t))).collect();
    let root = if part == "header" { "w:hdr" } else { "w:ftr" };
    let files: [(String, String); 6] = [
        (
            "[Content_Types].xml".into(),
            format!(
                r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/><Override PartName="/word/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml"/><Override PartName="/word/{part}1.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.{part}+xml"/></Types>"#
            ),
        ),
        (
            "_rels/.rels".into(),
            format!(
                r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{R}/officeDocument" Target="word/document.xml"/></Relationships>"#
            ),
        ),
        (
            "word/_rels/document.xml.rels".into(),
            format!(
                r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{R}/styles" Target="styles.xml"/><Relationship Id="rId2" Type="{R}/{part}" Target="{part}1.xml"/></Relationships>"#
            ),
        ),
        (
            "word/styles.xml".into(),
            format!(
                r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:styles xmlns:w="{W}"><w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:ascii="Arial" w:hAnsi="Arial" w:cs="Arial"/><w:sz w:val="24"/></w:rPr></w:rPrDefault></w:docDefaults><w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/></w:style></w:styles>"#
            ),
        ),
        (
            format!("word/{part}1.xml"),
            format!(
                r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><{root} xmlns:w="{W}">{story}</{root}>"#
            ),
        ),
        (
            "word/document.xml".into(),
            format!(
                r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:document xmlns:w="{W}" xmlns:r="{R}"><w:body>{body}<w:sectPr><w:{part}Reference w:type="default" r:id="rId2"/><w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440" w:header="708" w:footer="708" w:gutter="0"/></w:sectPr></w:body></w:document>"#
            ),
        ),
    ];
    let mut out = ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let opts = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    for (name, xml) in files {
        out.start_file(name, opts).map_err(|e| e.to_string())?;
        out.write_all(xml.as_bytes()).map_err(|e| e.to_string())?;
    }
    let bytes = out.finish().map_err(|e| e.to_string())?.into_inner();
    std::fs::write(path, bytes).map_err(|e| e.to_string())
}
