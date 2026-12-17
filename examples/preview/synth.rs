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
    package(&docx_entries(pages, thumbnail))
}

/// The parts of [`docx`].
fn docx_entries(pages: usize, thumbnail: Option<&[u8]>) -> Vec<(String, Vec<u8>)> {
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
    entries
}

/// A [`docx`] whose `word/document.xml` inflates to about `min_xml_bytes` (a long text that
/// compresses well: the package stays small).
pub fn docx_of_xml(min_xml_bytes: usize) -> Vec<u8> {
    let xml_len = |pages| {
        docx_entries(pages, None)
            .into_iter()
            .find(|(n, _)| n == "word/document.xml")
            .map_or(1, |(_, d)| d.len())
    };
    let per_page = xml_len(20) as f64 / 20.0;
    docx(
        (min_xml_bytes as f64 / per_page).ceil().max(1.0) as usize,
        None,
    )
}

/// A [`docx`] of `pages` pages whose package is at least `min_bytes` long: the rest is
/// pictures' worth of incompressible media (`word/media/blobN.bin`, 8 MB each, not drawn), as
/// in a large real document whose size is its pictures.
pub fn docx_with_media(pages: usize, min_bytes: usize) -> Vec<u8> {
    let mut entries = docx_entries(pages, None);
    let mut seed = 0x2545_f491_4f6c_dd1d_u64;
    let mut n = 0;
    while n < min_bytes {
        let len = (8 << 20).min(min_bytes - n).max(1);
        let mut blob = Vec::with_capacity(len);
        while blob.len() < len {
            // xorshift64: deterministic noise that does not compress.
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            blob.extend_from_slice(&seed.to_le_bytes());
        }
        blob.truncate(len);
        entries.push((format!("word/media/blob{}.bin", entries.len()), blob));
        n += len;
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

const S: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";

/// A workbook package of about `min_bytes` (at least 95% of it): the columns of
/// [`xlsx_rows`] written as SpreadsheetML straight into the zip, row by row, so a file of
/// hundreds of megabytes is built without holding its cells.
pub fn xlsx_streamed(min_bytes: usize) -> Vec<u8> {
    let probe = 20_000u32;
    let small = xlsx_streamed_rows(probe).len().max(1);
    let rows = (min_bytes as f64 / small as f64 * f64::from(probe) * 1.02).ceil();
    xlsx_streamed_rows(rows.clamp(1.0, 50_000_000.0) as u32)
}

/// [`xlsx_streamed`] with `rows` data rows under a header.
pub fn xlsx_streamed_rows(rows: u32) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let opts = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    let mut part = |name: &str, xml: String| {
        zip.start_file(name, opts).expect("zip entry");
        zip.write_all(xml.as_bytes()).expect("zip write");
    };
    part(
        "[Content_Types].xml",
        format!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Types xmlns="{CT}"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/><Override PartName="/xl/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml"/><Override PartName="/xl/sharedStrings.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sharedStrings+xml"/></Types>"#
        ),
    );
    part(
        "_rels/.rels",
        format!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="{PR}"><Relationship Id="rId1" Type="{OD}/officeDocument" Target="xl/workbook.xml"/></Relationships>"#
        ),
    );
    part(
        "xl/workbook.xml",
        format!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><workbook xmlns="{S}" xmlns:r="{OD}"><sheets><sheet name="Data" sheetId="1" r:id="rId1"/></sheets></workbook>"#
        ),
    );
    part(
        "xl/_rels/workbook.xml.rels",
        format!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="{PR}"><Relationship Id="rId1" Type="{OD}/worksheet" Target="worksheets/sheet1.xml"/><Relationship Id="rId2" Type="{OD}/styles" Target="styles.xml"/><Relationship Id="rId3" Type="{OD}/sharedStrings" Target="sharedStrings.xml"/></Relationships>"#
        ),
    );
    part(
        "xl/styles.xml",
        format!(
            r##"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><styleSheet xmlns="{S}"><numFmts count="1"><numFmt numFmtId="164" formatCode="#,##0.00"/></numFmts><fonts count="2"><font><sz val="11"/><name val="Calibri"/></font><font><b/><sz val="11"/><name val="Calibri"/></font></fonts><fills count="2"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill></fills><borders count="1"><border/></borders><cellStyleXfs count="1"><xf/></cellStyleXfs><cellXfs count="3"><xf/><xf fontId="1" applyFont="1"/><xf numFmtId="164" applyNumberFormat="1"/></cellXfs></styleSheet>"##
        ),
    );
    // Shared strings: the headers, the words, then "Item 0" to "Item 996".
    let heads = ["Region", "Item", "Q1", "Q2", "Q3", "Q4", "Total"];
    let mut sst =
        format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><sst xmlns="{S}">"#);
    for t in heads.iter().chain(WORDS.iter()) {
        sst.push_str(&format!("<si><t>{t}</t></si>"));
    }
    for i in 0..997 {
        sst.push_str(&format!("<si><t>Item {i}</t></si>"));
    }
    sst.push_str("</sst>");
    part("xl/sharedStrings.xml", sst);

    zip.start_file("xl/worksheets/sheet1.xml", opts)
        .expect("zip entry");
    let mut xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><worksheet xmlns="{S}"><dimension ref="A1:G{}"/><sheetViews><sheetView workbookViewId="0"/></sheetViews><sheetFormatPr defaultRowHeight="15"/><cols><col min="1" max="1" width="14" customWidth="1"/><col min="2" max="2" width="12" customWidth="1"/></cols><sheetData><row r="1">"#,
        rows + 1
    );
    for (c, _) in heads.iter().enumerate() {
        let col = (b'A' + c as u8) as char;
        xml.push_str(&format!(r#"<c r="{col}1" s="1" t="s"><v>{c}</v></c>"#));
    }
    xml.push_str("</row>");
    let words = heads.len();
    let items = words + WORDS.len();
    for r in 1..=rows {
        let i = r as usize;
        let n = r + 1;
        xml.push_str(&format!(
            r#"<row r="{n}"><c r="A{n}" t="s"><v>{}</v></c><c r="B{n}" t="s"><v>{}</v></c>"#,
            words + i % WORDS.len(),
            items + i % 997
        ));
        let mut total = 0.0;
        for c in 2..6usize {
            let v = ((i * 31 + c * 17) % 10_000) as f64 / 7.0;
            total += v;
            let col = (b'A' + c as u8) as char;
            xml.push_str(&format!(r#"<c r="{col}{n}" s="2"><v>{v}</v></c>"#));
        }
        xml.push_str(&format!(
            r#"<c r="G{n}" s="2"><f>SUM(C{n}:F{n})</f><v>{total}</v></c></row>"#
        ));
        if xml.len() > 1 << 20 {
            zip.write_all(xml.as_bytes()).expect("zip write");
            xml.clear();
        }
    }
    xml.push_str(r#"</sheetData><pageMargins left="0.7" right="0.7" top="0.75" bottom="0.75" header="0.3" footer="0.3"/></worksheet>"#);
    zip.write_all(xml.as_bytes()).expect("zip write");
    zip.finish().expect("zip finish").into_inner()
}

/// One sheet of [`xlsx_report`]: tab name, data rows, columns, and a print area far past the
/// data (so the sheet would print more pages than the planner allows).
#[derive(Clone, Copy)]
pub struct ReportSheet<'a> {
    pub name: &'a str,
    pub rows: u32,
    pub cols: u32,
    pub huge_print_area: bool,
}

/// The sheets of the switch bench: one big input sheet (20k rows × 60 columns, mostly
/// styled empty cells, fills and borders on a subset, merges, custom row heights), smaller
/// summary sheets, and a sheet whose print area would print over 5,000 pages.
pub const REPORT_SHEETS: &[ReportSheet<'static>] = &[
    ReportSheet {
        name: "Summary",
        rows: 60,
        cols: 12,
        huge_print_area: false,
    },
    ReportSheet {
        name: "Input",
        rows: 20_000,
        cols: 60,
        huge_print_area: false,
    },
    ReportSheet {
        name: "Brands",
        rows: 2_000,
        cols: 30,
        huge_print_area: false,
    },
    ReportSheet {
        name: "Lists",
        rows: 400,
        cols: 8,
        huge_print_area: true,
    },
    ReportSheet {
        name: "Notes",
        rows: 30,
        cols: 4,
        huge_print_area: false,
    },
];

/// Column letters of 0-based `col`.
fn col_name(col: u32) -> String {
    let mut n = col + 1;
    let mut out = Vec::new();
    while n > 0 {
        let r = (n - 1) % 26;
        out.push(b'A' + r as u8);
        n = (n - 1) / 26;
    }
    out.reverse();
    String::from_utf8(out).expect("ascii")
}

/// A monthly-report shaped workbook of `sheets`, written as SpreadsheetML straight into the
/// zip. Cell styles: 0 default, 1 header (bold, fill, border), 2 number, 3 italic font only
/// (an empty cell of it draws nothing), 4 fill, 5 border, 6 number with border, 7 wrapped
/// text. Each data row has values in its first twelve columns and styled empty cells after
/// them (a fill every tenth row, a border down the last column), plus styled empty cells far
/// right on some rows; every 25th row is taller, every 97th hidden; every 100th row merges
/// its first four cells.
pub fn xlsx_report(sheets: &[ReportSheet<'_>]) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let opts = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    let mut types = String::new();
    let mut rels = String::new();
    let mut tabs = String::new();
    let mut names = String::new();
    for (i, s) in sheets.iter().enumerate() {
        let n = i + 1;
        types.push_str(&format!(r#"<Override PartName="/xl/worksheets/sheet{n}.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>"#));
        rels.push_str(&format!(
            r#"<Relationship Id="rId{n}" Type="{OD}/worksheet" Target="worksheets/sheet{n}.xml"/>"#
        ));
        tabs.push_str(&format!(
            r#"<sheet name="{}" sheetId="{n}" r:id="rId{n}"/>"#,
            s.name
        ));
        if s.huge_print_area {
            names.push_str(&format!(
                r#"<definedName name="_xlnm.Print_Area" localSheetId="{i}">{}!$A$1:$ZZ$200000</definedName>"#,
                s.name
            ));
        }
    }
    let mut part = |name: &str, xml: String| {
        zip.start_file(name, opts).expect("zip entry");
        zip.write_all(xml.as_bytes()).expect("zip write");
    };
    part(
        "[Content_Types].xml",
        format!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Types xmlns="{CT}"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/>{types}<Override PartName="/xl/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml"/><Override PartName="/xl/sharedStrings.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sharedStrings+xml"/></Types>"#
        ),
    );
    part(
        "_rels/.rels",
        format!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="{PR}"><Relationship Id="rId1" Type="{OD}/officeDocument" Target="xl/workbook.xml"/></Relationships>"#
        ),
    );
    let defined = if names.is_empty() {
        String::new()
    } else {
        format!("<definedNames>{names}</definedNames>")
    };
    part(
        "xl/workbook.xml",
        format!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><workbook xmlns="{S}" xmlns:r="{OD}"><sheets>{tabs}</sheets>{defined}</workbook>"#
        ),
    );
    let k = sheets.len();
    part(
        "xl/_rels/workbook.xml.rels",
        format!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="{PR}">{rels}<Relationship Id="rId{}" Type="{OD}/styles" Target="styles.xml"/><Relationship Id="rId{}" Type="{OD}/sharedStrings" Target="sharedStrings.xml"/></Relationships>"#,
            k + 1,
            k + 2
        ),
    );
    part(
        "xl/styles.xml",
        format!(
            r##"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><styleSheet xmlns="{S}"><numFmts count="1"><numFmt numFmtId="164" formatCode="#,##0.00"/></numFmts><fonts count="3"><font><sz val="11"/><name val="Calibri"/></font><font><b/><sz val="11"/><name val="Calibri"/></font><font><i/><sz val="10"/><name val="Arial"/></font></fonts><fills count="3"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill><fill><patternFill patternType="solid"><fgColor rgb="FFDDEEFF"/></patternFill></fill></fills><borders count="2"><border/><border><left style="thin"/><right style="thin"/><top style="thin"/><bottom style="thin"/></border></borders><cellStyleXfs count="1"><xf/></cellStyleXfs><cellXfs count="8"><xf/><xf fontId="1" fillId="2" borderId="1" applyFont="1" applyFill="1" applyBorder="1"/><xf numFmtId="164" applyNumberFormat="1"/><xf fontId="2" applyFont="1"/><xf fillId="2" applyFill="1"/><xf borderId="1" applyBorder="1"/><xf numFmtId="164" borderId="1" applyNumberFormat="1" applyBorder="1"/><xf applyAlignment="1"><alignment wrapText="1"/></xf></cellXfs></styleSheet>"##
        ),
    );
    let mut sst =
        format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><sst xmlns="{S}">"#);
    for t in WORDS {
        sst.push_str(&format!("<si><t>{t}</t></si>"));
    }
    for i in 0..997 {
        sst.push_str(&format!("<si><t>Item {i}</t></si>"));
    }
    sst.push_str("</sst>");
    part("xl/sharedStrings.xml", sst);
    for (i, s) in sheets.iter().enumerate() {
        zip.start_file(format!("xl/worksheets/sheet{}.xml", i + 1), opts)
            .expect("zip entry");
        report_sheet(&mut zip, s);
    }
    zip.finish().expect("zip finish").into_inner()
}

/// The worksheet part of one [`ReportSheet`], streamed into `zip`.
fn report_sheet<W: Write>(zip: &mut W, s: &ReportSheet<'_>) {
    let cols = s.cols.max(1);
    let mut xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><worksheet xmlns="{S}"><dimension ref="A1:{}{}"/><sheetViews><sheetView workbookViewId="0"><pane ySplit="1" topLeftCell="A2" activePane="bottomLeft" state="frozen"/></sheetView></sheetViews><sheetFormatPr defaultRowHeight="15"/><cols><col min="1" max="1" width="24" customWidth="1"/><col min="2" max="4" width="14" customWidth="1"/><col min="{}" max="{}" width="11" customWidth="1" style="3"/></cols><sheetData><row r="1">"#,
        col_name(cols + 140),
        s.rows + 1,
        cols.min(5),
        cols + 1,
    );
    for c in 0..cols {
        xml.push_str(&format!(
            r#"<c r="{}1" s="1" t="s"><v>{}</v></c>"#,
            col_name(c),
            c as usize % WORDS.len()
        ));
    }
    xml.push_str("</row>");
    let item = WORDS.len();
    let mut merges = Vec::new();
    for r in 1..=s.rows {
        let n = r + 1;
        let i = r as usize;
        let mut attrs = String::new();
        if r % 25 == 0 {
            attrs.push_str(r#" ht="30" customHeight="1""#);
        }
        if r % 97 == 0 {
            attrs.push_str(r#" hidden="1""#);
        }
        xml.push_str(&format!(r#"<row r="{n}"{attrs}>"#));
        for c in 0..cols {
            let name = col_name(c);
            if c < 12 {
                match c {
                    0 => xml.push_str(&format!(
                        r#"<c r="{name}{n}" s="7" t="s"><v>{}</v></c>"#,
                        item + i % 997
                    )),
                    1 | 2 => xml.push_str(&format!(
                        r#"<c r="{name}{n}" t="s"><v>{}</v></c>"#,
                        (i + c as usize) % WORDS.len()
                    )),
                    _ => {
                        let v = ((i * 31 + c as usize * 17) % 10_000) as f64 / 7.0;
                        let st = if c == 11 { 6 } else { 2 };
                        xml.push_str(&format!(r#"<c r="{name}{n}" s="{st}"><v>{v}</v></c>"#));
                    }
                }
            } else {
                let st = if c == cols - 1 {
                    5
                } else if r % 10 == 0 {
                    4
                } else {
                    3
                };
                xml.push_str(&format!(r#"<c r="{name}{n}" s="{st}"/>"#));
            }
        }
        if r % 7 == 0 {
            // Styled empty cells far right that draw nothing.
            for c in cols + 100..cols + 140 {
                xml.push_str(&format!(r#"<c r="{}{n}" s="3"/>"#, col_name(c)));
            }
        }
        xml.push_str("</row>");
        if r % 100 == 0 && cols >= 4 {
            merges.push(format!("A{n}:D{n}"));
        }
        if xml.len() > 1 << 20 {
            zip.write_all(xml.as_bytes()).expect("zip write");
            xml.clear();
        }
    }
    xml.push_str("</sheetData>");
    if !merges.is_empty() {
        xml.push_str(&format!(r#"<mergeCells count="{}">"#, merges.len()));
        for m in merges {
            xml.push_str(&format!(r#"<mergeCell ref="{m}"/>"#));
        }
        xml.push_str("</mergeCells>");
    }
    xml.push_str(r#"<pageMargins left="0.7" right="0.7" top="0.75" bottom="0.75" header="0.3" footer="0.3"/></worksheet>"#);
    zip.write_all(xml.as_bytes()).expect("zip write");
}

/// A workbook whose first sheet ("Drawings") holds `charts` column charts over its data in
/// row 0 to 11, a picture at B2 (offset 4, 6 px) and a text box at J20, with 2 frozen rows;
/// the second ("Plain") has cells and no drawing part.
pub fn xlsx_drawings(charts: usize) -> Vec<u8> {
    use rust_xlsxwriter::{Chart, ChartType, Image, Shape, Workbook};
    let mut wb = Workbook::new();
    let ws = wb.add_worksheet().set_name("Drawings").expect("name");
    ws.set_freeze_panes(2, 0).expect("freeze");
    for r in 0..12u32 {
        ws.write_string(r, 0, format!("M{}", r + 1)).expect("cell");
        ws.write_number(r, 1, f64::from(r * 7 % 11 + 1))
            .expect("cell");
    }
    for i in 0..charts {
        let mut ch = Chart::new(ChartType::Column);
        ch.add_series()
            .set_categories(("Drawings", 0, 0, 11, 0))
            .set_values(("Drawings", 0, 1, 11, 1));
        let row = 30 + 16 * u32::try_from(i).unwrap_or(0);
        ws.insert_chart(row, 2, &ch).expect("chart");
    }
    let image = Image::new_from_buffer(&png(40, 30)).expect("image");
    ws.insert_image_with_offset(1, 1, &image, 4, 6)
        .expect("image");
    let shape = Shape::textbox().set_text("Note");
    ws.insert_shape(19, 9, &shape).expect("shape");
    let plain = wb.add_worksheet().set_name("Plain").expect("name");
    plain.write_string(0, 0, "no drawings").expect("cell");
    wb.save_to_buffer().expect("xlsx")
}
