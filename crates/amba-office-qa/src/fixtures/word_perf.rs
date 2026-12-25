//! Big synthetic Word files of the Office perf scenarios (`word-perf`, `office-big`): a ~150-page
//! report with headings, bullet lists, tables, pictures, a header and a footer, and a Word 97
//! document of about 2 MB of text (the engine's synthetic Word writer). Made-up text only, never
//! a customer file.

use std::path::Path;

use super::pictures::banded_png;
use super::sheets::zip_parts;

const W: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
const R: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

/// Sections of `perf-docx`; each is about 1.4 pages (151 pages in all).
pub const PERF_DOCX_SECTIONS: usize = 108;
/// Text that starts the body paragraph the Word perf scenario types into (section 54, mid-document).
pub const PERF_DOCX_TYPE_AT: &str = "Mục 54, đoạn 3:";

/// Sections of `big-docx-300` (`perf-docx` lays out about 1.4 pages per section).
pub const BIG_DOCX_SECTIONS: usize = 215;
/// Body paragraphs of `big-doc` (a 3 × 4 table after every [`BIG_DOC_TABLE_EVERY`]).
pub const BIG_DOC_PARAS: usize = 2_000;
pub const BIG_DOC_TABLE_EVERY: usize = 12;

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

/// `n` made-up words, varied by `seed`.
pub fn words(seed: usize, n: usize) -> String {
    (0..n)
        .map(|i| WORDS[(seed * 7 + i * 13 + i * i) % WORDS.len()])
        .collect::<Vec<_>>()
        .join(" ")
}

fn p(text: &str) -> String {
    format!(r#"<w:p><w:r><w:t xml:space="preserve">{text}</w:t></w:r></w:p>"#)
}

fn bullet(text: &str) -> String {
    format!(
        r#"<w:p><w:pPr><w:numPr><w:ilvl w:val="0"/><w:numId w:val="1"/></w:numPr></w:pPr><w:r><w:t xml:space="preserve">{text}</w:t></w:r></w:p>"#
    )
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
                p(&text)
            ));
        }
        t.push_str("</w:tr>");
    }
    t.push_str("</w:tbl>");
    t
}

/// An inline picture (`rIdImg`), 4 × 3 inches.
fn picture(id: usize) -> String {
    let (cx, cy) = (3_657_600, 2_743_200);
    format!(
        r#"<w:p><w:r><w:drawing><wp:inline xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing" distT="0" distB="0" distL="0" distR="0"><wp:extent cx="{cx}" cy="{cy}"/><wp:docPr id="{id}" name="Ảnh {id}"/><a:graphic xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/picture"><pic:pic xmlns:pic="http://schemas.openxmlformats.org/drawingml/2006/picture"><pic:nvPicPr><pic:cNvPr id="{id}" name="Ảnh {id}"/><pic:cNvPicPr/></pic:nvPicPr><pic:blipFill><a:blip r:embed="rIdImg"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill><pic:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="{cx}" cy="{cy}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></pic:spPr></pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing></w:r></w:p>"#
    )
}

/// About 150 A4 pages: `PERF_DOCX_SECTIONS` sections of a heading, six paragraphs of ~90 words,
/// a four-item bullet list, a 5 × 3 table and, every other section, a picture; a header and a
/// footer on every page.
pub fn perf_docx(path: &Path) -> Result<(), String> {
    perf_docx_sections(path, PERF_DOCX_SECTIONS)
}

/// `perf-docx` with `sections` sections (about 1.4 pages each): the sized documents of
/// `w-hunt3-perf` (`perf-docx-<sections>`).
pub fn perf_docx_sections(path: &Path, sections: usize) -> Result<(), String> {
    let mut body = String::new();
    for s in 1..=sections {
        body.push_str(&format!(r#"<w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:r><w:t>Mục {s}: {}</w:t></w:r></w:p>"#, words(s, 4)));
        for k in 1..=6 {
            body.push_str(&p(&format!(
                "Mục {s}, đoạn {k}: {}.",
                words(s * 10 + k, 90)
            )));
            if k == 3 {
                for i in 1..=4 {
                    body.push_str(&bullet(&format!("Ý {i} của mục {s}: {}", words(s + i, 12))));
                }
            }
        }
        body.push_str(&table(s));
        if s % 2 == 0 {
            body.push_str(&picture(100 + s));
        }
    }
    let document = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="{W}" xmlns:r="{R}"><w:body>{body}<w:sectPr><w:headerReference w:type="default" r:id="rIdHdr"/><w:footerReference w:type="default" r:id="rIdFtr"/><w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440" w:header="708" w:footer="708" w:gutter="0"/></w:sectPr></w:body></w:document>"#
    );
    let types = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Default Extension="png" ContentType="image/png"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/><Override PartName="/word/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml"/><Override PartName="/word/numbering.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.numbering+xml"/><Override PartName="/word/header1.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.header+xml"/><Override PartName="/word/footer1.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.footer+xml"/></Types>"#;
    let rels = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>"#;
    let rt = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
    let doc_rels = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{rt}/styles" Target="styles.xml"/><Relationship Id="rIdNum" Type="{rt}/numbering" Target="numbering.xml"/><Relationship Id="rIdHdr" Type="{rt}/header" Target="header1.xml"/><Relationship Id="rIdFtr" Type="{rt}/footer" Target="footer1.xml"/><Relationship Id="rIdImg" Type="{rt}/image" Target="media/image1.png"/></Relationships>"#
    );
    let styles = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:styles xmlns:w="{W}"><w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:ascii="Arial" w:hAnsi="Arial" w:cs="Arial"/><w:sz w:val="24"/></w:rPr></w:rPrDefault><w:pPrDefault><w:pPr><w:spacing w:after="160" w:line="259" w:lineRule="auto"/></w:pPr></w:pPrDefault></w:docDefaults><w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/><w:qFormat/></w:style><w:style w:type="paragraph" w:styleId="Heading1"><w:name w:val="heading 1"/><w:basedOn w:val="Normal"/><w:next w:val="Normal"/><w:qFormat/><w:pPr><w:keepNext/><w:spacing w:before="240" w:after="120"/><w:outlineLvl w:val="0"/></w:pPr><w:rPr><w:b/><w:sz w:val="32"/></w:rPr></w:style><w:style w:type="character" w:default="1" w:styleId="DefaultParagraphFont"><w:name w:val="Default Paragraph Font"/></w:style><w:style w:type="table" w:default="1" w:styleId="TableNormal"><w:name w:val="Normal Table"/><w:tblPr><w:tblCellMar><w:left w:w="108" w:type="dxa"/><w:right w:w="108" w:type="dxa"/></w:tblCellMar></w:tblPr></w:style></w:styles>"#
    );
    let numbering = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:numbering xmlns:w="{W}"><w:abstractNum w:abstractNumId="0"><w:multiLevelType w:val="hybridMultilevel"/><w:lvl w:ilvl="0"><w:start w:val="1"/><w:numFmt w:val="bullet"/><w:lvlText w:val="•"/><w:lvlJc w:val="left"/><w:pPr><w:ind w:left="720" w:hanging="360"/></w:pPr></w:lvl></w:abstractNum><w:num w:numId="1"><w:abstractNumId w:val="0"/></w:num></w:numbering>"#
    );
    let header = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:hdr xmlns:w="{W}">{}</w:hdr>"#,
        p("Báo cáo hiệu năng — đầu trang")
    );
    let footer = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:ftr xmlns:w="{W}">{}</w:ftr>"#,
        p("Tài liệu giả lập — chân trang")
    );
    let png = banded_png(800, 600)?;
    let parts: Vec<(&str, Vec<u8>)> = vec![
        ("[Content_Types].xml", types.as_bytes().to_vec()),
        ("_rels/.rels", rels.as_bytes().to_vec()),
        ("word/_rels/document.xml.rels", doc_rels.into_bytes()),
        ("word/styles.xml", styles.into_bytes()),
        ("word/numbering.xml", numbering.into_bytes()),
        ("word/header1.xml", header.into_bytes()),
        ("word/footer1.xml", footer.into_bytes()),
        ("word/media/image1.png", png),
        ("word/document.xml", document.into_bytes()),
    ];
    zip_parts(path, &parts)
}

/// `big-doc`: the Word writer's sample styles with a heading every 30 paragraphs, `paras`
/// body paragraphs of ~100 words, a 3 × 4 table after every [`BIG_DOC_TABLE_EVERY`].
pub fn big_doc(paras: usize) -> Vec<u8> {
    use amba_office::doc::test_writer::{def_table, run_of, sample_doc, sprm, table_borders, write, Para, Pieces};
    let mut doc = sample_doc(Pieces::Unicode);
    let p = |istd: u16, papx: Vec<u8>, text: String, end: u16| Para { runs: if text.is_empty() { vec![] } else { vec![run_of(&text)] }, istd, papx, end };
    // sprmPFInTable, sprmPFTtp (row end), sprmPItap.
    let cell = || [vec![0x16, 0x24, 1], sprm(0x6649, &1i32.to_le_bytes())].concat();
    let row = || [vec![0x16, 0x24, 1, 0x17, 0x24, 1], sprm(0x6649, &1i32.to_le_bytes()), def_table(&[0, 3000, 6000, 9000], &[0, 0, 0]), table_borders()].concat();
    let mut body = Vec::with_capacity(paras * 2);
    for i in 0..paras {
        if i % 30 == 0 {
            body.push(p(1, vec![], format!("Chương {}: {}", i / 30 + 1, words(i, 4)), 0x0D));
        }
        body.push(p(0, vec![], format!("Đoạn {}: {}.", i + 1, words(i * 3 + 1, 100)), 0x0D));
        if i % BIG_DOC_TABLE_EVERY == BIG_DOC_TABLE_EVERY - 1 {
            for r in 0..4 {
                for c in 0..3 {
                    let text = if r == 0 { ["Chỉ tiêu", "Năm nay", "Năm trước"][c].to_string() } else if c == 0 { words(i + r, 3) } else { format!("{}.{:03}", i * 10 + r, (r * 37 + c * 11) % 1000) };
                    body.push(p(0, cell(), text, 0x07));
                }
                body.push(p(0, row(), String::new(), 0x07));
            }
        }
    }
    body.push(p(0, vec![], "Hết tài liệu.".into(), 0x0D));
    doc.paras = body;
    doc.sections = vec![doc.sections.first().cloned().unwrap_or_default()];
    write(&doc)
}
