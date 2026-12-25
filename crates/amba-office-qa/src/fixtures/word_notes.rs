//! The `word-notes-docx` QA fixture (`w3-notes-sections`): a one-column
//! opening, a continuous two-column section whose paragraphs hold a footnote and an endnote
//! reference and which ends on a paragraph holding the `w:sectPr` (`cols num=2`), then a
//! continuous one-column section. Made-up text only.

use std::io::Write;
use std::path::Path;

use zip::write::SimpleFileOptions;
use zip::ZipWriter;

const W: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
const PAGE: &str = r#"<w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440" w:header="708" w:footer="708" w:gutter="0"/>"#;

fn run(text: &str) -> String {
    format!(r#"<w:r><w:t xml:space="preserve">{text}</w:t></w:r>"#)
}

fn note_ref(kind: &str) -> String {
    format!(
        r#"<w:r><w:rPr><w:vertAlign w:val="superscript"/></w:rPr><w:{kind}Reference w:id="1"/></w:r>"#
    )
}

fn body() -> String {
    let filler = "Đoạn văn trong cột để hai cột có đủ chữ, viết thêm vài câu cho dài hơn một dòng.";
    format!(
        concat!(
            r#"<w:p><w:pPr><w:sectPr>{page}<w:type w:val="continuous"/></w:sectPr></w:pPr>{intro}</w:p>"#,
            r#"<w:p>{t1}{fn_ref}{t2}</w:p>"#,
            r#"<w:p>{filler}</w:p>"#,
            r#"<w:p>{t3}{en_ref}{t4}</w:p>"#,
            r#"<w:p><w:pPr><w:sectPr>{page}<w:cols w:num="2" w:space="720"/><w:type w:val="continuous"/></w:sectPr></w:pPr>{end}</w:p>"#,
            r#"<w:p>{outro}</w:p>"#,
        ),
        page = PAGE,
        intro = run("Mở đầu một cột."),
        t1 = run("Văn bản có chú thích"),
        fn_ref = note_ref("footnote"),
        t2 = run(" rồi viết tiếp."),
        filler = run(filler),
        t3 = run("Kết luận có chú thích cuối bài"),
        en_ref = note_ref("endnote"),
        t4 = run(" và hết câu."),
        end = run("Cuối phần hai cột."),
        outro = run("Một cột trở lại."),
    )
}

fn notes(root: &str, item: &str, text: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:{root} xmlns:w="{W}"><w:{item} w:type="separator" w:id="-1"><w:p><w:r><w:separator/></w:r></w:p></w:{item}><w:{item} w:type="continuationSeparator" w:id="0"><w:p><w:r><w:continuationSeparator/></w:r></w:p></w:{item}><w:{item} w:id="1"><w:p><w:r><w:rPr><w:vertAlign w:val="superscript"/></w:rPr><w:{item}Ref/></w:r><w:r><w:t xml:space="preserve"> {text}</w:t></w:r></w:p></w:{item}></w:{root}>"#
    )
}

fn package() -> Vec<(&'static str, Vec<u8>)> {
    let ct = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/><Override PartName="/word/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml"/><Override PartName="/word/footnotes.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.footnotes+xml"/><Override PartName="/word/endnotes.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.endnotes+xml"/></Types>"#;
    let rels = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>"#;
    let rt = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
    let doc_rels = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{rt}/styles" Target="styles.xml"/><Relationship Id="rId2" Type="{rt}/footnotes" Target="footnotes.xml"/><Relationship Id="rId3" Type="{rt}/endnotes" Target="endnotes.xml"/></Relationships>"#
    );
    let styles = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:styles xmlns:w="{W}"><w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:ascii="Arial" w:hAnsi="Arial" w:cs="Arial"/><w:sz w:val="22"/></w:rPr></w:rPrDefault><w:pPrDefault><w:pPr><w:spacing w:after="120" w:line="259" w:lineRule="auto"/></w:pPr></w:pPrDefault></w:docDefaults><w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/><w:qFormat/></w:style><w:style w:type="character" w:default="1" w:styleId="DefaultParagraphFont"><w:name w:val="Default Paragraph Font"/></w:style></w:styles>"#
    );
    let document = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="{W}" xmlns:r="{rt}"><w:body>{}<w:sectPr>{PAGE}<w:type w:val="continuous"/></w:sectPr></w:body></w:document>"#,
        body()
    );
    vec![
        ("[Content_Types].xml", ct.as_bytes().to_vec()),
        ("_rels/.rels", rels.as_bytes().to_vec()),
        ("word/_rels/document.xml.rels", doc_rels.into_bytes()),
        ("word/styles.xml", styles.into_bytes()),
        (
            "word/footnotes.xml",
            notes("footnotes", "footnote", "Chú thích cuối trang.").into_bytes(),
        ),
        (
            "word/endnotes.xml",
            notes("endnotes", "endnote", "Chú thích cuối bài.").into_bytes(),
        ),
        ("word/document.xml", document.into_bytes()),
    ]
}

/// The notes and sections fixture at `path`.
pub fn word_notes_docx(path: &Path) -> Result<(), String> {
    let file = std::fs::File::create(path).map_err(|e| e.to_string())?;
    let mut zip = ZipWriter::new(file);
    let opts = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    for (name, body) in package() {
        zip.start_file(name, opts).map_err(|e| e.to_string())?;
        zip.write_all(&body).map_err(|e| e.to_string())?;
    }
    zip.finish().map_err(|e| e.to_string())?;
    Ok(())
}
