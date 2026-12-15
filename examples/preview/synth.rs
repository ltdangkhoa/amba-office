//! Synthetic Office files for the preview bench and the preview tests: Word documents of a
//! given length, decks of a given slide count, a workbook of a given size. Built from the
//! `zip` and `rust_xlsxwriter` crates only, so the same file serves the example and the
//! crate's own tests.

use std::io::{Cursor, Write};

const CT: &str = "http://schemas.openxmlformats.org/package/2006/content-types";
const PR: &str = "http://schemas.openxmlformats.org/package/2006/relationships";
const OD: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const W: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
const A: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";
const P: &str = "http://schemas.openxmlformats.org/presentationml/2006/main";

const WORDS: &[&str] = &[
    "quarterly",
    "revenue",
    "grew",
    "across",
    "every",
    "region",
    "while",
    "costs",
    "held",
    "steady",
    "the",
    "board",
    "approved",
    "a",
    "new",
    "plan",
    "for",
    "2027",
    "doanh",
    "thu",
    "tăng",
    "trưởng",
    "đều",
    "ở",
    "các",
    "khu",
    "vực",
    "and",
    "margins",
    "improved",
];

/// A zip package of `(name, bytes)` entries, deflated.
pub fn package(entries: &[(String, Vec<u8>)]) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let opts = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    for (name, data) in entries {
        zip.start_file(name.as_str(), opts).expect("zip entry");
        zip.write_all(data).expect("zip write");
    }
    zip.finish().expect("zip finish").into_inner()
}

fn entry(name: &str, xml: String) -> (String, Vec<u8>) {
    (name.to_string(), xml.into_bytes())
}

/// Deterministic filler text of `n` words starting at `seed`.
fn words(seed: usize, n: usize) -> String {
    let mut out = String::new();
    for i in 0..n {
        if i > 0 {
            out.push(' ');
        }
        out.push_str(WORDS[(seed * 7 + i * 13) % WORDS.len()]);
    }
    out
}

/// A Word document of about `pages` Letter pages: a heading every few paragraphs, body
/// paragraphs of 11 pt Calibri, a small table every ten paragraphs. `thumbnail`, when given,
/// is stored as `docProps/thumbnail.png` with its package relationship.
pub fn docx(pages: usize, thumbnail: Option<&[u8]>) -> Vec<u8> {
    let mut body = String::new();
    for i in 0..pages.max(1) * 7 {
        if i % 7 == 0 {
            body.push_str(&format!(
                r#"<w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:r><w:t>Section {}</w:t></w:r></w:p>"#,
                i / 7 + 1
            ));
        }
        body.push_str(&format!(
            r#"<w:p><w:r><w:t xml:space="preserve">{}</w:t></w:r><w:r><w:rPr><w:b/></w:rPr><w:t xml:space="preserve"> {}</w:t></w:r></w:p>"#,
            words(i, 70),
            words(i + 3, 6)
        ));
        if i % 10 == 9 {
            body.push_str(r#"<w:tbl><w:tblPr><w:tblW w:w="5000" w:type="pct"/><w:tblBorders><w:top w:val="single" w:sz="4"/><w:bottom w:val="single" w:sz="4"/><w:insideH w:val="single" w:sz="4"/></w:tblBorders></w:tblPr><w:tblGrid><w:gridCol w:w="4500"/><w:gridCol w:w="4500"/></w:tblGrid>"#);
            for r in 0..3 {
                body.push_str(&format!(
                    r#"<w:tr><w:tc><w:p><w:r><w:t>Item {r}</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>{}</w:t></w:r></w:p></w:tc></w:tr>"#,
                    (i + 1) * 1000 + r
                ));
            }
            body.push_str("</w:tbl>");
        }
    }
    let document = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:document xmlns:w="{W}" xmlns:r="{OD}"><w:body>{body}<w:sectPr><w:pgSz w:w="12240" w:h="15840"/><w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440" w:header="720" w:footer="720"/></w:sectPr></w:body></w:document>"#
    );
    let styles = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:styles xmlns:w="{W}"><w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:ascii="Calibri" w:hAnsi="Calibri"/><w:sz w:val="22"/></w:rPr></w:rPrDefault><w:pPrDefault><w:pPr><w:spacing w:after="160" w:line="259" w:lineRule="auto"/></w:pPr></w:pPrDefault></w:docDefaults><w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/></w:style><w:style w:type="paragraph" w:styleId="Heading1"><w:name w:val="heading 1"/><w:basedOn w:val="Normal"/><w:pPr><w:keepNext/><w:spacing w:before="240"/><w:outlineLvl w:val="0"/></w:pPr><w:rPr><w:b/><w:color w:val="2E75B6"/><w:sz w:val="32"/></w:rPr></w:style></w:styles>"#
    );
    let thumb_ct = if thumbnail.is_some() {
        r#"<Default Extension="png" ContentType="image/png"/>"#
    } else {
        ""
    };
    let thumb_rel = if thumbnail.is_some() {
        r#"<Relationship Id="rId2" Type="http://schemas.openxmlformats.org/package/2006/relationships/metadata/thumbnail" Target="docProps/thumbnail.png"/>"#
    } else {
        ""
    };
    let mut entries = vec![
        entry(
            "[Content_Types].xml",
            format!(
                r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Types xmlns="{CT}"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/>{thumb_ct}<Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/><Override PartName="/word/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml"/></Types>"#
            ),
        ),
        entry(
            "_rels/.rels",
            format!(
                r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="{PR}"><Relationship Id="rId1" Type="{OD}/officeDocument" Target="word/document.xml"/>{thumb_rel}</Relationships>"#
            ),
        ),
        entry("word/document.xml", document),
        entry("word/styles.xml", styles),
        entry(
            "word/_rels/document.xml.rels",
            format!(
                r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="{PR}"><Relationship Id="rId1" Type="{OD}/styles" Target="styles.xml"/></Relationships>"#
            ),
        ),
    ];
    if let Some(png) = thumbnail {
        entries.push(("docProps/thumbnail.png".to_string(), png.to_vec()));
    }
    package(&entries)
}

const SP_TREE_START: &str =
    r#"<p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>"#;

fn slide_xml(n: usize) -> String {
    let mut bullets = String::new();
    for b in 0..5 {
        bullets.push_str(&format!(
            r#"<a:p><a:pPr marL="342900" indent="-342900"><a:buChar char="•"/></a:pPr><a:r><a:rPr lang="en-US" sz="2000"><a:latin typeface="Calibri"/></a:rPr><a:t>{}</a:t></a:r></a:p>"#,
            words(n * 5 + b, 9)
        ));
    }
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><p:sld xmlns:a="{A}" xmlns:r="{OD}" xmlns:p="{P}"><p:cSld><p:spTree>{SP_TREE_START}<p:sp><p:nvSpPr><p:cNvPr id="2" name="Title 1"/><p:cNvSpPr/><p:nvPr><p:ph type="title"/></p:nvPr></p:nvSpPr><p:spPr><a:xfrm><a:off x="838200" y="365125"/><a:ext cx="10515600" cy="1325563"/></a:xfrm></p:spPr><p:txBody><a:bodyPr/><a:p><a:r><a:rPr lang="en-US" sz="4000" b="1"><a:latin typeface="Calibri"/></a:rPr><a:t>Slide {} — {}</a:t></a:r></a:p></p:txBody></p:sp><p:sp><p:nvSpPr><p:cNvPr id="3" name="Body 2"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="838200" y="1825625"/><a:ext cx="6400800" cy="4351338"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr><p:txBody><a:bodyPr wrap="square"/>{bullets}</p:txBody></p:sp><p:sp><p:nvSpPr><p:cNvPr id="4" name="Box 3"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="7620000" y="1825625"/><a:ext cx="3733800" cy="2743200"/></a:xfrm><a:prstGeom prst="roundRect"><a:avLst/></a:prstGeom><a:solidFill><a:srgbClr val="2E75B6"/></a:solidFill></p:spPr><p:txBody><a:bodyPr anchor="ctr"/><a:p><a:pPr algn="ctr"/><a:r><a:rPr lang="en-US" sz="2400"><a:solidFill><a:srgbClr val="FFFFFF"/></a:solidFill><a:latin typeface="Calibri"/></a:rPr><a:t>{}%</a:t></a:r></a:p></p:txBody></p:sp></p:spTree></p:cSld></p:sld>"#,
        n + 1,
        words(n, 3),
        (n * 37) % 100
    )
}

/// A 16:9 deck of `slides` slides, each with a title, five bullets and a filled shape.
pub fn pptx(slides: usize) -> Vec<u8> {
    let mut ct = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Types xmlns="{CT}"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/ppt/presentation.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml"/><Override PartName="/ppt/slideLayouts/slideLayout1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slideLayout+xml"/><Override PartName="/ppt/slideMasters/slideMaster1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slideMaster+xml"/>"#
    );
    let mut ids = String::new();
    let mut rels = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="{PR}"><Relationship Id="rId1" Type="{OD}/slideMaster" Target="slideMasters/slideMaster1.xml"/>"#
    );
    let mut entries = Vec::new();
    for i in 0..slides {
        let n = i + 1;
        ct.push_str(&format!(
            r#"<Override PartName="/ppt/slides/slide{n}.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slide+xml"/>"#
        ));
        ids.push_str(&format!(
            r#"<p:sldId id="{}" r:id="rId{}"/>"#,
            256 + i,
            100 + i
        ));
        rels.push_str(&format!(
            r#"<Relationship Id="rId{}" Type="{OD}/slide" Target="slides/slide{n}.xml"/>"#,
            100 + i
        ));
        entries.push(entry(&format!("ppt/slides/slide{n}.xml"), slide_xml(i)));
        entries.push(entry(
            &format!("ppt/slides/_rels/slide{n}.xml.rels"),
            format!(
                r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="{PR}"><Relationship Id="rId1" Type="{OD}/slideLayout" Target="../slideLayouts/slideLayout1.xml"/></Relationships>"#
            ),
        ));
    }
    ct.push_str("</Types>");
    rels.push_str("</Relationships>");
    let ids = if ids.is_empty() {
        String::new()
    } else {
        format!("<p:sldIdLst>{ids}</p:sldIdLst>")
    };
    let mut all = vec![
        entry("[Content_Types].xml", ct),
        entry(
            "_rels/.rels",
            format!(
                r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="{PR}"><Relationship Id="rId1" Type="{OD}/officeDocument" Target="ppt/presentation.xml"/></Relationships>"#
            ),
        ),
        entry(
            "ppt/presentation.xml",
            format!(
                r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><p:presentation xmlns:a="{A}" xmlns:r="{OD}" xmlns:p="{P}"><p:sldMasterIdLst><p:sldMasterId id="2147483648" r:id="rId1"/></p:sldMasterIdLst>{ids}<p:sldSz cx="12192000" cy="6858000"/><p:notesSz cx="6858000" cy="9144000"/></p:presentation>"#
            ),
        ),
        entry("ppt/_rels/presentation.xml.rels", rels),
        entry(
            "ppt/slideLayouts/slideLayout1.xml",
            format!(
                r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><p:sldLayout xmlns:a="{A}" xmlns:r="{OD}" xmlns:p="{P}" type="titleOnly"><p:cSld name="Title Only"><p:spTree>{SP_TREE_START}</p:spTree></p:cSld></p:sldLayout>"#
            ),
        ),
        entry(
            "ppt/slideLayouts/_rels/slideLayout1.xml.rels",
            format!(
                r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="{PR}"><Relationship Id="rId1" Type="{OD}/slideMaster" Target="../slideMasters/slideMaster1.xml"/></Relationships>"#
            ),
        ),
        entry(
            "ppt/slideMasters/slideMaster1.xml",
            format!(
                r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><p:sldMaster xmlns:a="{A}" xmlns:r="{OD}" xmlns:p="{P}"><p:cSld><p:bg><p:bgPr><a:solidFill><a:srgbClr val="FFFFFF"/></a:solidFill><a:effectLst/></p:bgPr></p:bg><p:spTree>{SP_TREE_START}</p:spTree></p:cSld><p:sldLayoutIdLst><p:sldLayoutId id="2147483649" r:id="rId1"/></p:sldLayoutIdLst></p:sldMaster>"#
            ),
        ),
        entry(
            "ppt/slideMasters/_rels/slideMaster1.xml.rels",
            format!(
                r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="{PR}"><Relationship Id="rId1" Type="{OD}/slideLayout" Target="../slideLayouts/slideLayout1.xml"/></Relationships>"#
            ),
        ),
    ];
    all.extend(entries);
    package(&all)
}

/// A workbook whose package is at least `min_bytes` long: one sheet of rows with a date, a
/// text, five numbers and a formula with its cached value.
pub fn xlsx(min_bytes: usize) -> Vec<u8> {
    let mut rows: u32 = 2_000;
    loop {
        let bytes = xlsx_rows(rows);
        if bytes.len() >= min_bytes || rows > 2_000_000 {
            return bytes;
        }
        let grow = (min_bytes as f64 / bytes.len().max(1) as f64 * 1.05).max(1.1);
        rows = (rows as f64 * grow) as u32;
    }
}

/// A workbook of `rows` data rows under a header.
pub fn xlsx_rows(rows: u32) -> Vec<u8> {
    use rust_xlsxwriter::{Format, Formula, Workbook};
    let mut wb = Workbook::new();
    let ws = wb.add_worksheet();
    ws.set_name("Data").expect("name");
    let bold = Format::new().set_bold();
    let money = Format::new().set_num_format("#,##0.00");
    for (c, h) in ["Region", "Item", "Q1", "Q2", "Q3", "Q4", "Total"]
        .iter()
        .enumerate()
    {
        ws.write_string_with_format(0, c as u16, *h, &bold)
            .expect("cell");
    }
    for r in 1..=rows {
        let i = r as usize;
        ws.write_string(r, 0, WORDS[i % WORDS.len()]).expect("cell");
        ws.write_string(r, 1, format!("Item {}", i % 997))
            .expect("cell");
        let mut total = 0.0;
        for c in 2..6u16 {
            let v = ((i * 31 + c as usize * 17) % 10_000) as f64 / 7.0;
            total += v;
            ws.write_number_with_format(r, c, v, &money).expect("cell");
        }
        let f = Formula::new(format!("=SUM(C{0}:F{0})", r + 1)).set_result(format!("{total}"));
        ws.write_formula_with_format(r, 6, f, &money).expect("cell");
    }
    ws.set_column_width(0, 14).expect("width");
    ws.set_column_width(1, 12).expect("width");
    wb.save_to_buffer().expect("xlsx")
}

/// A PNG of `w` × `h` pixels (a gradient), for embedded thumbnails.
pub fn png(w: u32, h: u32) -> Vec<u8> {
    let mut pm = tiny_skia::Pixmap::new(w, h).expect("pixmap");
    for (i, px) in pm.pixels_mut().iter_mut().enumerate() {
        let (x, y) = (i as u32 % w, i as u32 / w);
        *px = tiny_skia::ColorU8::from_rgba((x * 255 / w) as u8, (y * 255 / h) as u8, 160, 255)
            .premultiply();
    }
    pm.encode_png().expect("png")
}
