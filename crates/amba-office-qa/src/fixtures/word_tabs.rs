//! The `word-tabs-docx` QA fixture: tabs and indents as the user types them. A plain
//! paragraph on the default stops (0.5"), a paragraph with custom left, centre, right and
//! decimal stops, one with only a centre and a right stop, a hanging-indent numbered list
//! (`1.` / `1.1.` / `1.1.1.`, levels 0–2) and a bullet list.

use std::io::Write;
use std::path::Path;

use zip::write::SimpleFileOptions;
use zip::ZipWriter;

const W: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";

/// Custom stops of the stops paragraph: left 1", centre 3", right 5", decimal 5.75".
const STOPS: &str = r#"<w:tabs><w:tab w:val="left" w:pos="1440"/><w:tab w:val="center" w:pos="4320"/><w:tab w:val="right" w:pos="7200"/><w:tab w:val="decimal" w:pos="8280"/></w:tabs>"#;
/// The column paragraph: a centre stop at 3" and a right stop at 6".
const COLUMN: &str =
    r#"<w:tabs><w:tab w:val="center" w:pos="4320"/><w:tab w:val="right" w:pos="8640"/></w:tabs>"#;

/// (list, level, tabs, text); list 0 is a plain paragraph, 1 numbered, 2 bullets.
const PARAS: &[(u32, u32, &str, &str)] = &[
    (0, 0, "", "Tab và thụt lề"),
    (0, 0, "", "Đoạn thường để gõ tab"),
    (0, 0, STOPS, "A\tTrái\tGiữa\tPhải\t12.50"),
    (0, 0, COLUMN, "Cột"),
    (1, 0, "", "Mục số một"),
    (1, 1, "", "Mục con một"),
    (1, 2, "", "Mục cháu một"),
    (1, 0, "", "Mục số hai"),
    (2, 0, "", "Chấm một"),
    (2, 0, "", "Chấm hai"),
    (0, 0, "", "Đoạn cuối."),
];

fn lvl(i: u32, fmt: &str, text: &str) -> String {
    format!(
        r#"<w:lvl w:ilvl="{i}"><w:start w:val="1"/><w:numFmt w:val="{fmt}"/><w:lvlText w:val="{text}"/><w:lvlJc w:val="left"/><w:pPr><w:ind w:left="{}" w:hanging="{}"/></w:pPr></w:lvl>"#,
        720 * (i + 1),
        if fmt == "bullet" { 360 } else { 720 }
    )
}

fn numbering() -> String {
    let decimal =
        lvl(0, "decimal", "%1.") + &lvl(1, "decimal", "%1.%2.") + &lvl(2, "decimal", "%1.%2.%3.");
    let bullets = lvl(0, "bullet", "•") + &lvl(1, "bullet", "o") + &lvl(2, "bullet", "▪");
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:numbering xmlns:w="{W}"><w:abstractNum w:abstractNumId="0">{decimal}</w:abstractNum><w:abstractNum w:abstractNumId="1">{bullets}</w:abstractNum><w:num w:numId="1"><w:abstractNumId w:val="0"/></w:num><w:num w:numId="2"><w:abstractNumId w:val="1"/></w:num></w:numbering>"#
    )
}

fn paragraph(list: u32, level: u32, tabs: &str, text: &str) -> String {
    let num = if list == 0 {
        String::new()
    } else {
        format!(r#"<w:numPr><w:ilvl w:val="{level}"/><w:numId w:val="{list}"/></w:numPr>"#)
    };
    let ppr = if num.is_empty() && tabs.is_empty() {
        String::new()
    } else {
        format!("<w:pPr>{num}{tabs}</w:pPr>")
    };
    let runs: String = text
        .split('\t')
        .enumerate()
        .map(|(i, part)| {
            let tab = if i > 0 { "<w:tab/>" } else { "" };
            format!(r#"<w:r>{tab}<w:t xml:space="preserve">{part}</w:t></w:r>"#)
        })
        .collect();
    format!("<w:p>{ppr}{runs}</w:p>")
}

pub fn word_tabs_docx(path: &Path) -> Result<(), String> {
    let rt = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
    let body: String = PARAS
        .iter()
        .map(|(l, v, t, x)| paragraph(*l, *v, t, x))
        .collect();
    let files: [(&str, String); 7] = [
        ("[Content_Types].xml", r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/><Override PartName="/word/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml"/><Override PartName="/word/numbering.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.numbering+xml"/><Override PartName="/word/settings.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.settings+xml"/></Types>"#.into()),
        ("_rels/.rels", format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{rt}/officeDocument" Target="word/document.xml"/></Relationships>"#)),
        ("word/_rels/document.xml.rels", format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{rt}/styles" Target="styles.xml"/><Relationship Id="rId2" Type="{rt}/numbering" Target="numbering.xml"/><Relationship Id="rId3" Type="{rt}/settings" Target="settings.xml"/></Relationships>"#)),
        ("word/styles.xml", format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:styles xmlns:w="{W}"><w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:ascii="Arial" w:hAnsi="Arial" w:cs="Arial"/><w:sz w:val="24"/></w:rPr></w:rPrDefault><w:pPrDefault><w:pPr><w:spacing w:after="160" w:line="259" w:lineRule="auto"/></w:pPr></w:pPrDefault></w:docDefaults><w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/></w:style><w:style w:type="character" w:default="1" w:styleId="DefaultParagraphFont"><w:name w:val="Default Paragraph Font"/></w:style></w:styles>"#)),
        ("word/settings.xml", format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:settings xmlns:w="{W}"><w:defaultTabStop w:val="720"/></w:settings>"#)),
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
