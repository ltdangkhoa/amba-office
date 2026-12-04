//! Synthetic Word packages built in memory for the layout tests (no files on disk).

use std::io::Write;

pub const W: &str = r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:pic="http://schemas.openxmlformats.org/drawingml/2006/picture""#;

/// A package to build: the inner XML of each part.
#[derive(Default)]
pub struct Fx {
    /// `w:styles` children (after a default `docDefaults` unless `defaults` is set).
    pub styles: String,
    /// Replaces the default `w:docDefaults`.
    pub defaults: Option<String>,
    /// `w:numbering` children.
    pub numbering: String,
    /// `w:body` children before the final `w:sectPr`.
    pub body: String,
    /// The final `w:sectPr` children; header/footer references use `rIdH1`... and `rIdF1`...
    pub sect: String,
    /// Header parts' `w:hdr` children, referenced as `rIdH{n}` (1-based).
    pub headers: Vec<String>,
    /// Footer parts' `w:ftr` children, referenced as `rIdF{n}`.
    pub footers: Vec<String>,
    /// Extra `w:settings` children.
    pub settings: String,
    /// Images as `word/media/image{n}.png`, referenced as `rIdI{n}`.
    pub images: Vec<Vec<u8>>,
    /// `w:footnote` elements of `word/footnotes.xml` (after the separators); no part when
    /// empty.
    pub footnotes: String,
    /// `w:endnote` elements of `word/endnotes.xml`; no part when empty.
    pub endnotes: String,
    /// External hyperlink targets, referenced as `rIdL{n}` (1-based).
    pub links: Vec<String>,
    /// `w:font` elements of `word/fontTable.xml`; no part when empty.
    pub font_table: String,
}

pub const A4: &str = r#"<w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1134" w:right="850" w:bottom="1134" w:left="1701" w:header="709" w:footer="709" w:gutter="0"/>"#;

const THEME: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" name="T"><a:themeElements><a:clrScheme name="T"><a:dk1><a:sysClr val="windowText" lastClr="000000"/></a:dk1><a:lt1><a:sysClr val="window" lastClr="FFFFFF"/></a:lt1><a:dk2><a:srgbClr val="44546A"/></a:dk2><a:lt2><a:srgbClr val="E7E6E6"/></a:lt2><a:accent1><a:srgbClr val="1F4E79"/></a:accent1><a:accent2><a:srgbClr val="ED7D31"/></a:accent2><a:accent3><a:srgbClr val="A5A5A5"/></a:accent3><a:accent4><a:srgbClr val="FFC000"/></a:accent4><a:accent5><a:srgbClr val="5B9BD5"/></a:accent5><a:accent6><a:srgbClr val="70AD47"/></a:accent6><a:hlink><a:srgbClr val="0563C1"/></a:hlink><a:folHlink><a:srgbClr val="954F72"/></a:folHlink></a:clrScheme><a:fontScheme name="T"><a:majorFont><a:latin typeface="Cambria"/></a:majorFont><a:minorFont><a:latin typeface="Calibri"/></a:minorFont></a:fontScheme></a:themeElements></a:theme>"#;

const DEFAULTS: &str = r#"<w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:asciiTheme="minorHAnsi" w:hAnsiTheme="minorHAnsi"/><w:sz w:val="22"/><w:lang w:val="vi-VN"/></w:rPr></w:rPrDefault><w:pPrDefault><w:pPr><w:spacing w:after="160" w:line="259" w:lineRule="auto"/></w:pPr></w:pPrDefault></w:docDefaults>"#;

impl Fx {
    /// The package bytes.
    pub fn build(&self) -> Vec<u8> {
        let mut ct = String::from(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Default Extension="png" ContentType="image/png"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/><Override PartName="/word/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml"/><Override PartName="/word/numbering.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.numbering+xml"/><Override PartName="/word/settings.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.settings+xml"/><Override PartName="/word/theme/theme1.xml" ContentType="application/vnd.openxmlformats-officedocument.theme+xml"/>"#,
        );
        let mut rels = String::from(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/numbering" Target="numbering.xml"/><Relationship Id="rId3" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/settings" Target="settings.xml"/><Relationship Id="rId4" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/theme" Target="theme/theme1.xml"/>"#,
        );
        let mut files: Vec<(String, Vec<u8>)> = Vec::new();
        for (i, h) in self.headers.iter().enumerate() {
            let n = i + 1;
            ct.push_str(&format!(r#"<Override PartName="/word/header{n}.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.header+xml"/>"#));
            rels.push_str(&format!(r#"<Relationship Id="rIdH{n}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/header" Target="header{n}.xml"/>"#));
            files.push((format!("word/header{n}.xml"), format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:hdr {W}>{h}</w:hdr>"#).into_bytes()));
        }
        for (i, f) in self.footers.iter().enumerate() {
            let n = i + 1;
            ct.push_str(&format!(r#"<Override PartName="/word/footer{n}.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.footer+xml"/>"#));
            rels.push_str(&format!(r#"<Relationship Id="rIdF{n}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/footer" Target="footer{n}.xml"/>"#));
            files.push((format!("word/footer{n}.xml"), format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:ftr {W}>{f}</w:ftr>"#).into_bytes()));
        }
        for (i, img) in self.images.iter().enumerate() {
            let n = i + 1;
            rels.push_str(&format!(r#"<Relationship Id="rIdI{n}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="media/image{n}.png"/>"#));
            files.push((format!("word/media/image{n}.png"), img.clone()));
        }
        for (i, url) in self.links.iter().enumerate() {
            let n = i + 1;
            rels.push_str(&format!(r#"<Relationship Id="rIdL{n}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink" Target="{}" TargetMode="External"/>"#, esc(url)));
        }
        for (kind, root, inner) in [
            ("footnotes", "footnote", &self.footnotes),
            ("endnotes", "endnote", &self.endnotes),
        ] {
            if inner.is_empty() {
                continue;
            }
            ct.push_str(&format!(r#"<Override PartName="/word/{kind}.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.{kind}+xml"/>"#));
            rels.push_str(&format!(r#"<Relationship Id="rId{kind}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/{kind}" Target="{kind}.xml"/>"#));
            files.push((format!("word/{kind}.xml"), format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:{kind} {W}><w:{root} w:type="separator" w:id="-1"><w:p><w:r><w:separator/></w:r></w:p></w:{root}><w:{root} w:type="continuationSeparator" w:id="0"><w:p><w:r><w:continuationSeparator/></w:r></w:p></w:{root}>{inner}</w:{kind}>"#).into_bytes()));
        }
        if !self.font_table.is_empty() {
            ct.push_str(r#"<Override PartName="/word/fontTable.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.fontTable+xml"/>"#);
            rels.push_str(r#"<Relationship Id="rIdFT" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/fontTable" Target="fontTable.xml"/>"#);
            files.push((
                "word/fontTable.xml".into(),
                format!(r#"<w:fonts {W}>{}</w:fonts>"#, self.font_table).into_bytes(),
            ));
        }
        ct.push_str("</Types>");
        rels.push_str("</Relationships>");
        let defaults = self.defaults.as_deref().unwrap_or(DEFAULTS);
        let sect = if self.sect.is_empty() { A4 } else { &self.sect };
        files.extend([
            ("[Content_Types].xml".to_string(), ct.into_bytes()),
            (
                "_rels/.rels".to_string(),
                br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>"#.to_vec(),
            ),
            ("word/_rels/document.xml.rels".to_string(), rels.into_bytes()),
            ("word/styles.xml".to_string(), format!(r#"<w:styles {W}>{defaults}{}</w:styles>"#, self.styles).into_bytes()),
            ("word/numbering.xml".to_string(), format!(r#"<w:numbering {W}>{}</w:numbering>"#, self.numbering).into_bytes()),
            (
                "word/settings.xml".to_string(),
                format!(r#"<w:settings {W}><w:defaultTabStop w:val="720"/>{}</w:settings>"#, self.settings).into_bytes(),
            ),
            ("word/theme/theme1.xml".to_string(), THEME.as_bytes().to_vec()),
            (
                "word/document.xml".to_string(),
                format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:document {W}><w:body>{}<w:sectPr>{sect}</w:sectPr></w:body></w:document>"#, self.body)
                    .into_bytes(),
            ),
        ]);
        let mut buf = std::io::Cursor::new(Vec::new());
        let mut z = zip::ZipWriter::new(&mut buf);
        let o = zip::write::SimpleFileOptions::default();
        for (n, c) in files {
            z.start_file(n, o).unwrap();
            z.write_all(&c).unwrap();
        }
        z.finish().unwrap();
        buf.into_inner()
    }
}

/// Escapes text for XML.
pub fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// A paragraph of one run, with optional style and extra `w:pPr` children.
pub fn p(style: Option<&str>, ppr: &str, text: &str) -> String {
    let st = style
        .map(|s| format!(r#"<w:pStyle w:val="{s}"/>"#))
        .unwrap_or_default();
    format!(r#"<w:p><w:pPr>{st}{ppr}</w:pPr>{}</w:p>"#, r("", text))
}

/// A run with `w:rPr` children; `\t` in `text` becomes `w:tab`.
pub fn r(rpr: &str, text: &str) -> String {
    let mut inner = String::new();
    for (i, piece) in text.split('\t').enumerate() {
        if i > 0 {
            inner.push_str("<w:tab/>");
        }
        if !piece.is_empty() {
            inner.push_str(&format!(
                r#"<w:t xml:space="preserve">{}</w:t>"#,
                esc(piece)
            ));
        }
    }
    format!(r#"<w:r><w:rPr>{rpr}</w:rPr>{inner}</w:r>"#)
}

/// A complex field (`PAGE`, `NUMPAGES`) with a cached result.
pub fn field(instr: &str, cached: &str) -> String {
    format!(
        r#"<w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve"> {instr} </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:t>{cached}</w:t></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r>"#
    )
}

/// A table cell with `w:tcPr` children and one paragraph per text.
pub fn tc(tcpr: &str, paras: &[&str]) -> String {
    let body: String = paras.iter().map(|t| p(None, "", t)).collect();
    let body = if body.is_empty() {
        "<w:p/>".to_string()
    } else {
        body
    };
    format!("<w:tc><w:tcPr>{tcpr}</w:tcPr>{body}</w:tc>")
}

/// A 1×1 red PNG.
pub fn tiny_png() -> Vec<u8> {
    let mut pm = tiny_skia::Pixmap::new(4, 4).unwrap();
    pm.fill(tiny_skia::Color::from_rgba8(200, 30, 30, 255));
    pm.encode_png().unwrap()
}

/// An inline picture `w`×`h` points of image `n`.
pub fn picture(n: usize, w: f32, h: f32) -> String {
    let (cx, cy) = ((w * 12700.0) as i64, (h * 12700.0) as i64);
    format!(
        r#"<w:r><w:drawing><wp:inline><wp:extent cx="{cx}" cy="{cy}"/><wp:docPr id="{n}" name="P{n}"/><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/picture"><pic:pic><pic:blipFill><a:blip r:embed="rIdI{n}"/></pic:blipFill></pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing></w:r>"#
    )
}

/// A footnote (`kind` = "footnote") or endnote of `paras` paragraphs; the first starts with
/// the note's own number.
pub fn note(kind: &str, id: u32, paras: &[&str]) -> String {
    let mut body = String::new();
    for (i, t) in paras.iter().enumerate() {
        let mark = if i == 0 {
            format!(r#"<w:r><w:rPr><w:vertAlign w:val="superscript"/></w:rPr><w:{kind}Ref/></w:r>"#)
        } else {
            String::new()
        };
        body.push_str(&format!(
            r#"<w:p><w:pPr><w:spacing w:after="0" w:line="240" w:lineRule="auto"/></w:pPr>{mark}{}</w:p>"#,
            r(r#"<w:sz w:val="20"/>"#, t)
        ));
    }
    format!(r#"<w:{kind} w:id="{id}">{body}</w:{kind}>"#)
}

/// A reference mark to footnote (`kind` = "footnote") or endnote `id`, superscript.
pub fn note_ref(kind: &str, id: u32) -> String {
    format!(
        r#"<w:r><w:rPr><w:vertAlign w:val="superscript"/></w:rPr><w:{kind}Reference w:id="{id}"/></w:r>"#
    )
}

/// A floating picture or text box: `wp:anchor` children for position and wrap, size in
/// points, and the graphic (`pic` for image `n`, or `txbx` with that inner body XML).
pub fn anchor(pos_wrap: &str, w: f32, h: f32, graphic: &str) -> String {
    let (cx, cy) = ((w * 12700.0) as i64, (h * 12700.0) as i64);
    format!(
        r#"<w:r><w:drawing><wp:anchor distT="0" distB="0" distL="0" distR="0" simplePos="0" relativeHeight="1" behindDoc="0" locked="0" layoutInCell="1" allowOverlap="1"><wp:simplePos x="0" y="0"/>{pos_wrap}<wp:extent cx="{cx}" cy="{cy}"/><wp:docPr id="9" name="F"/><a:graphic><a:graphicData uri="x">{graphic}</a:graphicData></a:graphic></wp:anchor></w:drawing></w:r>"#
    )
}

/// The graphic of a picture of image `n`.
pub fn pic_graphic(n: usize) -> String {
    format!(r#"<pic:pic><pic:blipFill><a:blip r:embed="rIdI{n}"/></pic:blipFill></pic:pic>"#)
}

/// The graphic of a text box with these body paragraphs.
pub fn txbx_graphic(body: &str) -> String {
    format!(
        r#"<wps:wsp xmlns:wps="http://schemas.microsoft.com/office/word/2010/wordprocessingShape"><wps:spPr><a:solidFill><a:srgbClr val="FFF2CC"/></a:solidFill></wps:spPr><wps:txbx><w:txbxContent>{body}</w:txbxContent></wps:txbx><wps:bodyPr/></wps:wsp>"#
    )
}

/// `wp:positionH` / `wp:positionV` with offsets in points.
pub fn position(h_rel: &str, x: f32, v_rel: &str, y: f32) -> String {
    format!(
        r#"<wp:positionH relativeFrom="{h_rel}"><wp:posOffset>{}</wp:posOffset></wp:positionH><wp:positionV relativeFrom="{v_rel}"><wp:posOffset>{}</wp:posOffset></wp:positionV>"#,
        (x * 12700.0) as i64,
        (y * 12700.0) as i64
    )
}

/// An 8×8 grey JPEG.
pub fn tiny_jpeg() -> Vec<u8> {
    let mut out = Vec::new();
    let px = vec![128u8; 8 * 8 * 3];
    image::codecs::jpeg::JpegEncoder::new(&mut out)
        .encode(&px, 8, 8, image::ExtendedColorType::Rgb8)
        .unwrap();
    out
}
