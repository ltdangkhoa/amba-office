//! The `word-lists-docx` QA fixture: every kind of list label a text edit must
//! keep. Bullets on three levels (numId 1), multi-level decimal numbering (2), a `ListNumber`
//! style that numbers with list 2 (no `w:numPr` on its paragraphs), a list of the same
//! definition with a start override at 5 (3) and one that restarts at 1 (4).

use std::io::Write;
use std::path::Path;

use zip::write::SimpleFileOptions;
use zip::ZipWriter;

const W: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";

/// (list, level, text) of the body paragraphs; list 0 is a plain paragraph, list `S` the style.
const S: u32 = 99;
const LIST_PARAS: &[(u32, u32, &str)] = &[
    (0, 0, "Danh sách kiểm tra"),
    (1, 0, "Mục chấm một"),
    (1, 1, "Mục chấm cấp hai"),
    (1, 2, "Mục chấm cấp ba"),
    (2, 0, "Bước một của quy trình"),
    (2, 1, "Bước con"),
    (2, 0, "Bước hai"),
    (S, 0, "Kiểu một"),
    (S, 0, "Kiểu hai"),
    (3, 0, "Ghi đè một"),
    (3, 0, "Ghi đè hai"),
    (4, 0, "Bắt đầu lại"),
    (0, 0, "Đoạn cuối."),
];

fn lvl(i: u32, fmt: &str, text: &str) -> String {
    format!(
        r#"<w:lvl w:ilvl="{i}"><w:start w:val="1"/><w:numFmt w:val="{fmt}"/><w:lvlText w:val="{text}"/><w:lvlJc w:val="left"/><w:pPr><w:ind w:left="{}" w:hanging="360"/></w:pPr></w:lvl>"#,
        720 * (i + 1)
    )
}

fn numbering() -> String {
    let bullets = lvl(0, "bullet", "•") + &lvl(1, "bullet", "o") + &lvl(2, "bullet", "▪");
    let decimal =
        lvl(0, "decimal", "%1.") + &lvl(1, "decimal", "%1.%2.") + &lvl(2, "decimal", "%1.%2.%3.");
    let over = |id: u32, start: u32| {
        format!(
            r#"<w:num w:numId="{id}"><w:abstractNumId w:val="1"/><w:lvlOverride w:ilvl="0"><w:startOverride w:val="{start}"/></w:lvlOverride></w:num>"#
        )
    };
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:numbering xmlns:w="{W}"><w:abstractNum w:abstractNumId="0">{bullets}</w:abstractNum><w:abstractNum w:abstractNumId="1">{decimal}</w:abstractNum><w:num w:numId="1"><w:abstractNumId w:val="0"/></w:num><w:num w:numId="2"><w:abstractNumId w:val="1"/></w:num>{}{}</w:numbering>"#,
        over(3, 5),
        over(4, 1)
    )
}

fn paragraph(list: u32, level: u32, text: &str) -> String {
    let ppr = match list {
        0 => String::new(),
        S => r#"<w:pPr><w:pStyle w:val="ListNumber"/></w:pPr>"#.into(),
        n => format!(
            r#"<w:pPr><w:numPr><w:ilvl w:val="{level}"/><w:numId w:val="{n}"/></w:numPr></w:pPr>"#
        ),
    };
    format!(r#"<w:p>{ppr}<w:r><w:t xml:space="preserve">{text}</w:t></w:r></w:p>"#)
}

pub fn word_lists_docx(path: &Path) -> Result<(), String> {
    let rt = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
    let body: String = LIST_PARAS
        .iter()
        .map(|(l, v, t)| paragraph(*l, *v, t))
        .collect();
    let files: [(&str, String); 6] = [
        ("[Content_Types].xml", r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/><Override PartName="/word/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml"/><Override PartName="/word/numbering.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.numbering+xml"/></Types>"#.into()),
        ("_rels/.rels", format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{rt}/officeDocument" Target="word/document.xml"/></Relationships>"#)),
        ("word/_rels/document.xml.rels", format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{rt}/styles" Target="styles.xml"/><Relationship Id="rId2" Type="{rt}/numbering" Target="numbering.xml"/></Relationships>"#)),
        ("word/styles.xml", format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:styles xmlns:w="{W}"><w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:ascii="Arial" w:hAnsi="Arial" w:cs="Arial"/><w:sz w:val="24"/></w:rPr></w:rPrDefault><w:pPrDefault><w:pPr><w:spacing w:after="160" w:line="259" w:lineRule="auto"/></w:pPr></w:pPrDefault></w:docDefaults><w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/></w:style><w:style w:type="paragraph" w:styleId="ListNumber"><w:name w:val="List Number"/><w:basedOn w:val="Normal"/><w:pPr><w:numPr><w:numId w:val="2"/></w:numPr></w:pPr></w:style><w:style w:type="character" w:default="1" w:styleId="DefaultParagraphFont"><w:name w:val="Default Paragraph Font"/></w:style></w:styles>"#)),
        ("word/numbering.xml", numbering()),
        ("word/document.xml", format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:document xmlns:w="{W}"><w:body>{body}<w:sectPr><w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440" w:header="708" w:footer="708" w:gutter="0"/></w:sectPr></w:body></w:document>"#)),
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
