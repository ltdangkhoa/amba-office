//! The `word-comments-docx` QA fixture: three body paragraphs, comment 0 on "tiền thuê"
//! of the first with reply 1 (a thread in `commentsExtended.xml`), and comment 2 on "ngày 5" of
//! the third, as Word writes them. Made-up text only.

use std::io::Write;
use std::path::Path;

use zip::write::SimpleFileOptions;
use zip::ZipWriter;

const W: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
const W14: &str = "http://schemas.microsoft.com/office/word/2010/wordml";
const W15: &str = "http://schemas.microsoft.com/office/word/2012/wordml";
const RT: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const CT: &str = "application/vnd.openxmlformats-officedocument.wordprocessingml";
const PAGE: &str = r#"<w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440" w:header="708" w:footer="708" w:gutter="0"/>"#;

fn run(text: &str) -> String {
    format!(r#"<w:r><w:t xml:space="preserve">{text}</w:t></w:r>"#)
}

fn reference(id: u32) -> String {
    format!(
        r#"<w:r><w:rPr><w:rStyle w:val="CommentReference"/></w:rPr><w:commentReference w:id="{id}"/></w:r>"#
    )
}

fn body() -> String {
    format!(
        concat!(
            r#"<w:p>{a}<w:commentRangeStart w:id="0"/><w:commentRangeStart w:id="1"/>{b}<w:commentRangeEnd w:id="0"/>{r0}<w:commentRangeEnd w:id="1"/>{r1}{c}</w:p>"#,
            r#"<w:p>{d}</w:p>"#,
            r#"<w:p>{e}<w:commentRangeStart w:id="2"/>{f}<w:commentRangeEnd w:id="2"/>{r2}{g}</w:p>"#,
            r#"<w:p>{h}</w:p>"#,
        ),
        a = run("Điều 1. Bên A trả "),
        b = run("tiền thuê"),
        r0 = reference(0),
        r1 = reference(1),
        c = run(" cho Bên B mỗi tháng."),
        d = run("Điều 2. Hai bên giữ nhà sạch sẽ."),
        e = run("Điều 3. Hạn trả là "),
        f = run("ngày 5"),
        r2 = reference(2),
        g = run(" hằng tháng."),
        h = run("Điều 4. Hợp đồng có hiệu lực từ ngày ký."),
    )
}

fn comment(id: u32, author: &str, initials: &str, para: &str, text: &str) -> String {
    format!(
        r#"<w:comment w:id="{id}" w:author="{author}" w:date="2026-11-20T09:0{id}:00Z" w:initials="{initials}"><w:p w14:paraId="{para}" w14:textId="77777777"><w:pPr><w:pStyle w:val="CommentText"/></w:pPr><w:r><w:rPr><w:rStyle w:val="CommentReference"/></w:rPr><w:annotationRef/></w:r><w:r><w:t xml:space="preserve">{text}</w:t></w:r></w:p></w:comment>"#
    )
}

fn package() -> Vec<(&'static str, String)> {
    let ct = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/word/document.xml" ContentType="{CT}.document.main+xml"/><Override PartName="/word/styles.xml" ContentType="{CT}.styles+xml"/><Override PartName="/word/comments.xml" ContentType="{CT}.comments+xml"/><Override PartName="/word/commentsExtended.xml" ContentType="{CT}.commentsExtended+xml"/><Override PartName="/docProps/core.xml" ContentType="application/vnd.openxmlformats-package.core-properties+xml"/></Types>"#
    );
    let rels = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{RT}/officeDocument" Target="word/document.xml"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties" Target="docProps/core.xml"/></Relationships>"#
    );
    let doc_rels = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{RT}/styles" Target="styles.xml"/><Relationship Id="rId2" Type="{RT}/comments" Target="comments.xml"/><Relationship Id="rId3" Type="http://schemas.microsoft.com/office/2011/relationships/commentsExtended" Target="commentsExtended.xml"/></Relationships>"#
    );
    let styles = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:styles xmlns:w="{W}"><w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:ascii="Arial" w:hAnsi="Arial" w:cs="Arial"/><w:sz w:val="22"/></w:rPr></w:rPrDefault></w:docDefaults><w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/></w:style><w:style w:type="character" w:default="1" w:styleId="DefaultParagraphFont"><w:name w:val="Default Paragraph Font"/></w:style><w:style w:type="character" w:styleId="CommentReference"><w:name w:val="annotation reference"/><w:rPr><w:sz w:val="16"/></w:rPr></w:style><w:style w:type="paragraph" w:styleId="CommentText"><w:name w:val="annotation text"/><w:rPr><w:sz w:val="20"/></w:rPr></w:style></w:styles>"#
    );
    let comments = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:comments xmlns:w="{W}" xmlns:w14="{W14}">{}{}{}</w:comments>"#,
        comment(0, "Lan Anh", "LA", "1C2B3A01", "Ghi rõ số tiền."),
        comment(1, "Minh", "M", "1C2B3A02", "Đã thêm ở phụ lục."),
        comment(2, "Lan Anh", "LA", "1C2B3A03", "Đổi thành ngày 10?"),
    );
    // Word ends the declaration with CRLF, as the engine's serializer does.
    let ex = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\r\n<w15:commentsEx xmlns:w15=\"{W15}\"><w15:commentEx w15:paraId=\"1C2B3A01\" w15:done=\"0\"/><w15:commentEx w15:paraId=\"1C2B3A02\" w15:paraIdParent=\"1C2B3A01\" w15:done=\"0\"/><w15:commentEx w15:paraId=\"1C2B3A03\" w15:done=\"0\"/></w15:commentsEx>"
    );
    let document = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="{W}" xmlns:r="{RT}"><w:body>{}<w:sectPr>{PAGE}</w:sectPr></w:body></w:document>"#,
        body()
    );
    let core = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<cp:coreProperties xmlns:cp="http://schemas.openxmlformats.org/package/2006/metadata/core-properties" xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:dcterms="http://purl.org/dc/terms/" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance"><dc:creator>Lan Anh</dc:creator><cp:lastModifiedBy>Minh</cp:lastModifiedBy><dcterms:created xsi:type="dcterms:W3CDTF">2026-11-20T09:00:00Z</dcterms:created></cp:coreProperties>"#
        .to_string();
    vec![
        ("[Content_Types].xml", ct),
        ("_rels/.rels", rels),
        ("word/_rels/document.xml.rels", doc_rels),
        ("word/styles.xml", styles),
        ("word/comments.xml", comments),
        ("word/commentsExtended.xml", ex),
        ("word/document.xml", document),
        ("docProps/core.xml", core),
    ]
}

/// The comments fixture at `path`.
pub fn word_comments_docx(path: &Path) -> Result<(), String> {
    let file = std::fs::File::create(path).map_err(|e| e.to_string())?;
    let mut zip = ZipWriter::new(file);
    let opts = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    for (name, body) in package() {
        zip.start_file(name, opts).map_err(|e| e.to_string())?;
        zip.write_all(body.as_bytes()).map_err(|e| e.to_string())?;
    }
    zip.finish().map_err(|e| e.to_string())?;
    Ok(())
}
