//! XML helpers, the shared style sheet and the zip of a template.

use std::io::Write;

use zip::write::SimpleFileOptions;

use super::super::builtin_styles::{heading_xml, CAPTION_XML, TITLE_XML};
use super::TemplateFields;

const W: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const HEAD: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n";
const FONT: &str = "Times New Roman";

/// A4 text width with margins left 30 mm, right 15 mm, twips.
pub(super) const TEXT_W: u32 = 11906 - 1701 - 851;

/// The fields with placeholders for the empty ones.
pub(super) struct Fields {
    pub org: String,
    pub number: String,
    pub place: String,
    pub recipient: String,
    pub subject: String,
    date: Option<(u32, u32, u32)>,
    date_free: Option<String>,
}

fn pick(v: &Option<String>, placeholder: &str) -> String {
    match v.as_deref().map(str::trim) {
        Some(s) if !s.is_empty() => s.to_string(),
        _ => placeholder.to_string(),
    }
}

impl Fields {
    pub fn new(f: &TemplateFields) -> Self {
        let raw = f.date.as_deref().map(str::trim).unwrap_or("");
        let iso: Vec<u32> = raw.split('-').filter_map(|p| p.parse().ok()).collect();
        let (date, date_free) = if iso.len() == 3 && raw.split('-').count() == 3 && iso[0] > 999 {
            (Some((iso[2], iso[1], iso[0])), None)
        } else if raw.is_empty() {
            (None, None)
        } else {
            (None, Some(raw.to_string()))
        };
        Self {
            org: pick(&f.org_name, "[Tên cơ quan]"),
            number: pick(&f.doc_number, "[Số]/[Ký hiệu]"),
            place: pick(&f.place, "[Địa danh]"),
            recipient: pick(&f.recipient, "[Tên cơ quan, tổ chức hoặc cá nhân nhận]"),
            subject: pick(&f.subject, "[Trích yếu nội dung]"),
            date,
            date_free,
        }
    }

    /// "ngày 14 tháng 11 năm 2026", the text as typed, or "ngày … tháng … năm …".
    pub fn date_line(&self) -> String {
        match (&self.date, &self.date_free) {
            (Some((d, m, y)), _) => format!("ngày {d} tháng {m} năm {y}"),
            (_, Some(t)) => t.clone(),
            _ => "ngày … tháng … năm …".into(),
        }
    }

    pub fn year(&self) -> String {
        self.date
            .map(|(_, _, y)| y.to_string())
            .unwrap_or_else(|| "[Năm]".into())
    }
}

pub(super) fn esc(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '"' => o.push_str("&quot;"),
            c if (c as u32) < 0x20 => o.push(' '),
            c => o.push(c),
        }
    }
    o
}

/// A run: `rpr` is the inner XML of `w:rPr` (`<w:b/>`, `<w:sz w:val="24"/>` ...).
pub(super) fn run(t: &str, rpr: &str) -> String {
    let rpr = if rpr.is_empty() {
        String::new()
    } else {
        format!("<w:rPr>{rpr}</w:rPr>")
    };
    format!(
        "<w:r>{rpr}<w:t xml:space=\"preserve\">{}</w:t></w:r>",
        esc(t)
    )
}

pub(super) fn plain(t: &str) -> String {
    run(t, "")
}
pub(super) fn bold(t: &str) -> String {
    run(t, "<w:b/><w:bCs/>")
}
pub(super) fn italic(t: &str) -> String {
    run(t, "<w:i/><w:iCs/>")
}
pub(super) fn sized(t: &str, half_pt: u32, extra: &str) -> String {
    run(
        t,
        &format!("{extra}<w:sz w:val=\"{half_pt}\"/><w:szCs w:val=\"{half_pt}\"/>"),
    )
}

/// A paragraph: optional style, extra `w:pPr` children (schema order is the caller's job:
/// keepNext, pBdr, spacing, ind, jc), and the runs.
pub(super) fn para(style: Option<&str>, ppr: &str, runs: &str) -> String {
    let style = style
        .map(|s| format!("<w:pStyle w:val=\"{s}\"/>"))
        .unwrap_or_default();
    let ppr = if style.is_empty() && ppr.is_empty() {
        String::new()
    } else {
        format!("<w:pPr>{style}{ppr}</w:pPr>")
    };
    format!("<w:p>{ppr}{runs}</w:p>")
}

pub(super) fn jc(v: &str) -> String {
    format!("<w:jc w:val=\"{v}\"/>")
}

/// A plain paragraph with the given alignment (`left`, `center`, `right`, `both`).
pub(super) fn pj(align: &str, runs: &str) -> String {
    para(None, &jc(align), runs)
}

/// A body paragraph: justified, first line indented 1.27 cm.
pub(super) fn body_p(t: &str) -> String {
    para(
        None,
        "<w:ind w:firstLine=\"720\"/><w:jc w:val=\"both\"/>",
        &plain(t),
    )
}

pub(super) fn heading(level: u32, t: &str) -> String {
    para(Some(&format!("Heading{level}")), "", &plain(t))
}

pub(super) fn empty() -> String {
    "<w:p/>".into()
}

/// A short centred rule, used under the tiêu ngữ and the issuing body's name.
pub(super) fn rule(indent: u32) -> String {
    para(
        None,
        &format!(
            "<w:pBdr><w:bottom w:val=\"single\" w:sz=\"6\" w:space=\"1\" w:color=\"000000\"/></w:pBdr>\
             <w:spacing w:before=\"0\" w:after=\"60\" w:line=\"120\" w:lineRule=\"exact\"/>\
             <w:ind w:left=\"{indent}\" w:right=\"{indent}\"/>"
        ),
        "",
    )
}

/// Quốc hiệu and tiêu ngữ, centred paragraphs with the rule under the tiêu ngữ.
pub(super) fn national_header() -> String {
    let mut s = pj(
        "center",
        &sized("CỘNG HÒA XÃ HỘI CHỦ NGHĨA VIỆT NAM", 26, "<w:b/><w:bCs/>"),
    );
    s.push_str(&pj(
        "center",
        &sized("Độc lập - Tự do - Hạnh phúc", 28, "<w:b/><w:bCs/>"),
    ));
    s.push_str(&rule(2400));
    s
}

/// A table: column widths in twips, rows of cells (each cell the XML of its paragraphs).
pub(super) fn table(widths: &[u32], rows: &[Vec<String>], borders: bool) -> String {
    let total: u32 = widths.iter().sum();
    let b = if borders {
        let e = |n: &str| {
            format!("<w:{n} w:val=\"single\" w:sz=\"4\" w:space=\"0\" w:color=\"000000\"/>")
        };
        format!(
            "<w:tblBorders>{}{}{}{}{}{}</w:tblBorders>",
            e("top"),
            e("left"),
            e("bottom"),
            e("right"),
            e("insideH"),
            e("insideV")
        )
    } else {
        String::new()
    };
    let mut s = format!(
        "<w:tbl><w:tblPr><w:tblW w:w=\"{total}\" w:type=\"dxa\"/>{b}<w:tblLayout w:type=\"fixed\"/></w:tblPr><w:tblGrid>"
    );
    for w in widths {
        s.push_str(&format!("<w:gridCol w:w=\"{w}\"/>"));
    }
    s.push_str("</w:tblGrid>");
    for row in rows {
        s.push_str("<w:tr>");
        for (c, w) in row.iter().zip(widths) {
            s.push_str(&format!(
                "<w:tc><w:tcPr><w:tcW w:w=\"{w}\" w:type=\"dxa\"/></w:tcPr>{c}</w:tc>"
            ));
        }
        s.push_str("</w:tr>");
    }
    s.push_str("</w:tbl>");
    s
}

/// Signature block: two columns, each a centred title, a note and room to sign.
pub(super) fn signatures(left: (&str, &str, &str), right: (&str, &str, &str)) -> String {
    let cell = |(title, note, name): (&str, &str, &str)| {
        let mut c = pj("center", &bold(title));
        if !note.is_empty() {
            c.push_str(&pj("center", &sized(note, 24, "<w:i/><w:iCs/>")));
        }
        for _ in 0..3 {
            c.push_str(&empty());
        }
        c.push_str(&pj("center", &bold(name)));
        c
    };
    table(
        &[TEXT_W / 2, TEXT_W - TEXT_W / 2],
        &[vec![cell(left), cell(right)]],
        false,
    )
}

/// A `TOC` field over headings 1-3 with a placeholder result (updated by the owner's
/// "update table of contents").
pub(super) fn toc_field() -> String {
    para(
        Some("TOC1"),
        "",
        "<w:r><w:fldChar w:fldCharType=\"begin\"/></w:r>\
         <w:r><w:instrText xml:space=\"preserve\"> TOC \\o \"1-3\" \\h \\z \\u </w:instrText></w:r>\
         <w:r><w:fldChar w:fldCharType=\"separate\"/></w:r>\
         <w:r><w:t>Cập nhật mục lục để hiện các mục.</w:t></w:r>\
         <w:r><w:fldChar w:fldCharType=\"end\"/></w:r>",
    )
}

fn fonts() -> String {
    format!(
        "<w:rFonts w:ascii=\"{FONT}\" w:hAnsi=\"{FONT}\" w:eastAsia=\"{FONT}\" w:cs=\"{FONT}\"/>"
    )
}

fn styles() -> String {
    let f = fonts();
    let toc = |n: u32| {
        format!(
            "<w:style w:type=\"paragraph\" w:styleId=\"TOC{n}\"><w:name w:val=\"toc {n}\"/><w:basedOn w:val=\"Normal\"/>\
             <w:next w:val=\"Normal\"/><w:uiPriority w:val=\"39\"/>\
             <w:pPr><w:tabs><w:tab w:val=\"right\" w:leader=\"dot\" w:pos=\"{TEXT_W}\"/></w:tabs>\
             <w:spacing w:after=\"60\"/><w:ind w:left=\"{}\"/></w:pPr></w:style>",
            (n - 1) * 240
        )
    };
    let mut s = format!(
        "{HEAD}<w:styles xmlns:w=\"{W}\"><w:docDefaults><w:rPrDefault><w:rPr>{f}\
         <w:sz w:val=\"26\"/><w:szCs w:val=\"26\"/><w:lang w:val=\"vi-VN\" w:eastAsia=\"vi-VN\" w:bidi=\"ar-SA\"/></w:rPr></w:rPrDefault>\
         <w:pPrDefault><w:pPr><w:spacing w:after=\"120\" w:line=\"288\" w:lineRule=\"auto\"/></w:pPr></w:pPrDefault></w:docDefaults>\
         <w:style w:type=\"paragraph\" w:default=\"1\" w:styleId=\"Normal\"><w:name w:val=\"Normal\"/><w:qFormat/></w:style>\
         <w:style w:type=\"character\" w:default=\"1\" w:styleId=\"DefaultParagraphFont\"><w:name w:val=\"Default Paragraph Font\"/><w:uiPriority w:val=\"1\"/><w:semiHidden/></w:style>\
         <w:style w:type=\"table\" w:default=\"1\" w:styleId=\"TableNormal\"><w:name w:val=\"Normal Table\"/><w:semiHidden/><w:tblPr><w:tblInd w:w=\"0\" w:type=\"dxa\"/>\
         <w:tblCellMar><w:top w:w=\"0\" w:type=\"dxa\"/><w:left w:w=\"108\" w:type=\"dxa\"/><w:bottom w:w=\"0\" w:type=\"dxa\"/><w:right w:w=\"108\" w:type=\"dxa\"/></w:tblCellMar></w:tblPr></w:style>\
         <w:style w:type=\"numbering\" w:default=\"1\" w:styleId=\"NoList\"><w:name w:val=\"No List\"/><w:semiHidden/></w:style>\
         <w:style w:type=\"table\" w:styleId=\"TableGrid\"><w:name w:val=\"Table Grid\"/><w:basedOn w:val=\"TableNormal\"/><w:uiPriority w:val=\"39\"/>\
         <w:tblPr><w:tblBorders><w:top w:val=\"single\" w:sz=\"4\" w:space=\"0\" w:color=\"auto\"/><w:left w:val=\"single\" w:sz=\"4\" w:space=\"0\" w:color=\"auto\"/>\
         <w:bottom w:val=\"single\" w:sz=\"4\" w:space=\"0\" w:color=\"auto\"/><w:right w:val=\"single\" w:sz=\"4\" w:space=\"0\" w:color=\"auto\"/>\
         <w:insideH w:val=\"single\" w:sz=\"4\" w:space=\"0\" w:color=\"auto\"/><w:insideV w:val=\"single\" w:sz=\"4\" w:space=\"0\" w:color=\"auto\"/></w:tblBorders></w:tblPr></w:style>"
    );
    s.push_str(TITLE_XML);
    s.push_str(CAPTION_XML);
    for n in 1..=3 {
        s.push_str(&heading_xml(n));
    }
    for n in 1..=3 {
        s.push_str(&toc(n));
    }
    s.push_str("</w:styles>");
    s
}

fn document(body: &str) -> String {
    format!(
        "{HEAD}<w:document xmlns:w=\"{W}\" xmlns:r=\"{REL}\"><w:body>{body}\
         <w:sectPr><w:pgSz w:w=\"11906\" w:h=\"16838\"/>\
         <w:pgMar w:top=\"1134\" w:right=\"851\" w:bottom=\"1134\" w:left=\"1701\" w:header=\"567\" w:footer=\"567\" w:gutter=\"0\"/>\
         </w:sectPr></w:body></w:document>"
    )
}

/// The package of `body`.
pub(super) fn zip(body: &str, title: &str) -> Result<Vec<u8>, String> {
    let ct = "application/vnd.openxmlformats-officedocument.wordprocessingml";
    let content_types = format!(
        "{HEAD}<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\">\
         <Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>\
         <Default Extension=\"xml\" ContentType=\"application/xml\"/>\
         <Override PartName=\"/word/document.xml\" ContentType=\"{ct}.document.main+xml\"/>\
         <Override PartName=\"/word/styles.xml\" ContentType=\"{ct}.styles+xml\"/>\
         <Override PartName=\"/word/settings.xml\" ContentType=\"{ct}.settings+xml\"/>\
         <Override PartName=\"/docProps/core.xml\" ContentType=\"application/vnd.openxmlformats-package.core-properties+xml\"/>\
         </Types>"
    );
    let root_rels = format!(
        "{HEAD}<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
         <Relationship Id=\"rId1\" Type=\"{REL}/officeDocument\" Target=\"word/document.xml\"/>\
         <Relationship Id=\"rId2\" Type=\"http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties\" Target=\"docProps/core.xml\"/>\
         </Relationships>"
    );
    let doc_rels = format!(
        "{HEAD}<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
         <Relationship Id=\"rId1\" Type=\"{REL}/styles\" Target=\"styles.xml\"/>\
         <Relationship Id=\"rId2\" Type=\"{REL}/settings\" Target=\"settings.xml\"/>\
         </Relationships>"
    );
    let core = format!(
        "{HEAD}<cp:coreProperties xmlns:cp=\"http://schemas.openxmlformats.org/package/2006/metadata/core-properties\" \
         xmlns:dc=\"http://purl.org/dc/elements/1.1/\"><dc:title>{}</dc:title></cp:coreProperties>",
        esc(title)
    );
    let settings = format!(
        "{HEAD}<w:settings xmlns:w=\"{W}\"><w:defaultTabStop w:val=\"720\"/><w:compat>\
         <w:compatSetting w:name=\"compatibilityMode\" w:uri=\"http://schemas.microsoft.com/office/word\" w:val=\"15\"/></w:compat></w:settings>"
    );
    let parts: [(&str, String); 7] = [
        ("[Content_Types].xml", content_types),
        ("_rels/.rels", root_rels),
        ("docProps/core.xml", core),
        ("word/document.xml", document(body)),
        ("word/_rels/document.xml.rels", doc_rels),
        ("word/styles.xml", styles()),
        ("word/settings.xml", settings),
    ];
    let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let opt = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    for (name, data) in &parts {
        z.start_file(*name, opt).map_err(|e| e.to_string())?;
        z.write_all(data.as_bytes()).map_err(|e| e.to_string())?;
    }
    Ok(z.finish().map_err(|e| e.to_string())?.into_inner())
}
