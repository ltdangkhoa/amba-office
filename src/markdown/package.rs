//! The `.docx` package around a converted body: the style sheet, list numbering, the
//! page-number footer, A4 section properties with 20 mm margins, and the zip itself.

use std::io::Write;

use zip::write::SimpleFileOptions;
use zip::ZipWriter;

use super::writer::{esc, Body, BULLET_NUM};
use super::MarkdownOptions;
use crate::numfmt::Locale;

const W: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
const R: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const WP: &str = "http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing";
const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const HEAD: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n";

/// Body text face (bundled, covers Vietnamese) and code face (bundled monospace).
const BODY_FONT: &str = "Noto Sans";
const CODE_FONT: &str = "Fira Mono";
/// Bullets and task boxes: the bundled face with •, ◦, ▪, □ and ■ (Noto Sans lacks the last four).
const SYMBOL_FONT: &str = "Liberation Sans";

fn fonts(face: &str) -> String {
    format!(
        "<w:rFonts w:ascii=\"{face}\" w:hAnsi=\"{face}\" w:eastAsia=\"{face}\" w:cs=\"{face}\"/>"
    )
}

fn styles(options: &MarkdownOptions) -> String {
    let body = fonts(BODY_FONT);
    let code = fonts(CODE_FONT);
    let symbols = fonts(SYMBOL_FONT);
    // The East Asian language picks the Han fallback faces (Japanese, Chinese or Korean).
    let east_asia = options
        .east_asian_lang
        .as_deref()
        .filter(|l| !l.is_empty() && l.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'))
        .unwrap_or("en-US");
    let heading = |n: u32, size: u32, before: u32, after: u32, extra: &str, rextra: &str| {
        format!(
            "<w:style w:type=\"paragraph\" w:styleId=\"Heading{n}\"><w:name w:val=\"heading {n}\"/>\
             <w:basedOn w:val=\"Normal\"/><w:next w:val=\"Normal\"/><w:uiPriority w:val=\"9\"/><w:qFormat/>\
             <w:pPr><w:keepNext/><w:keepLines/>{extra}<w:spacing w:before=\"{before}\" w:after=\"{after}\" w:line=\"264\" w:lineRule=\"auto\"/>\
             <w:outlineLvl w:val=\"{}\"/></w:pPr><w:rPr><w:b/><w:bCs/>{rextra}<w:sz w:val=\"{size}\"/><w:szCs w:val=\"{size}\"/></w:rPr></w:style>",
            n - 1
        )
    };
    let mut s = format!(
        "{HEAD}<w:styles xmlns:w=\"{W}\"><w:docDefaults><w:rPrDefault><w:rPr>{body}\
         <w:color w:val=\"1F2937\"/><w:sz w:val=\"22\"/><w:szCs w:val=\"22\"/><w:lang w:val=\"vi-VN\" w:eastAsia=\"{east_asia}\" w:bidi=\"ar-SA\"/></w:rPr></w:rPrDefault>\
         <w:pPrDefault><w:pPr><w:spacing w:after=\"140\" w:line=\"288\" w:lineRule=\"auto\"/></w:pPr></w:pPrDefault></w:docDefaults>\
         <w:style w:type=\"paragraph\" w:default=\"1\" w:styleId=\"Normal\"><w:name w:val=\"Normal\"/><w:qFormat/></w:style>\
         <w:style w:type=\"character\" w:default=\"1\" w:styleId=\"DefaultParagraphFont\"><w:name w:val=\"Default Paragraph Font\"/><w:uiPriority w:val=\"1\"/><w:semiHidden/></w:style>\
         <w:style w:type=\"table\" w:default=\"1\" w:styleId=\"TableNormal\"><w:name w:val=\"Normal Table\"/><w:semiHidden/><w:tblPr><w:tblInd w:w=\"0\" w:type=\"dxa\"/>\
         <w:tblCellMar><w:top w:w=\"0\" w:type=\"dxa\"/><w:left w:w=\"108\" w:type=\"dxa\"/><w:bottom w:w=\"0\" w:type=\"dxa\"/><w:right w:w=\"108\" w:type=\"dxa\"/></w:tblCellMar></w:tblPr></w:style>\
         <w:style w:type=\"numbering\" w:default=\"1\" w:styleId=\"NoList\"><w:name w:val=\"No List\"/><w:semiHidden/></w:style>"
    );
    s.push_str(&heading(
        1,
        40,
        360,
        200,
        "<w:pBdr><w:bottom w:val=\"single\" w:sz=\"6\" w:space=\"4\" w:color=\"CBD5E1\"/></w:pBdr>",
        "<w:color w:val=\"0F172A\"/>",
    ));
    s.push_str(&heading(2, 32, 320, 140, "", "<w:color w:val=\"0F172A\"/>"));
    s.push_str(&heading(3, 27, 280, 120, "", "<w:color w:val=\"1E293B\"/>"));
    s.push_str(&heading(4, 24, 240, 100, "", "<w:color w:val=\"1E293B\"/>"));
    s.push_str(&heading(5, 22, 200, 80, "", "<w:color w:val=\"334155\"/>"));
    s.push_str(&heading(
        6,
        22,
        200,
        80,
        "",
        "<w:i/><w:iCs/><w:color w:val=\"475569\"/>",
    ));
    s.push_str(&format!(
        "<w:style w:type=\"paragraph\" w:styleId=\"ListParagraph\"><w:name w:val=\"List Paragraph\"/><w:basedOn w:val=\"Normal\"/><w:uiPriority w:val=\"34\"/><w:qFormat/>\
         <w:pPr><w:spacing w:after=\"60\"/></w:pPr></w:style>\
         <w:style w:type=\"paragraph\" w:styleId=\"Quote\"><w:name w:val=\"Quote\"/><w:basedOn w:val=\"Normal\"/><w:uiPriority w:val=\"29\"/><w:qFormat/>\
         <w:pPr><w:pBdr><w:left w:val=\"single\" w:sz=\"18\" w:space=\"8\" w:color=\"CBD5E1\"/></w:pBdr><w:ind w:left=\"340\"/></w:pPr>\
         <w:rPr><w:color w:val=\"475569\"/></w:rPr></w:style>\
         <w:style w:type=\"paragraph\" w:styleId=\"Code\"><w:name w:val=\"Code\"/><w:basedOn w:val=\"Normal\"/><w:qFormat/>\
         <w:pPr><w:widowControl w:val=\"0\"/><w:pBdr><w:top w:val=\"single\" w:sz=\"4\" w:space=\"4\" w:color=\"E2E8F0\"/><w:left w:val=\"single\" w:sz=\"4\" w:space=\"4\" w:color=\"E2E8F0\"/>\
         <w:bottom w:val=\"single\" w:sz=\"4\" w:space=\"4\" w:color=\"E2E8F0\"/><w:right w:val=\"single\" w:sz=\"4\" w:space=\"4\" w:color=\"E2E8F0\"/></w:pBdr>\
         <w:shd w:val=\"clear\" w:color=\"auto\" w:fill=\"F8FAFC\"/><w:spacing w:before=\"80\" w:after=\"200\" w:line=\"252\" w:lineRule=\"auto\"/><w:ind w:left=\"113\" w:right=\"113\"/></w:pPr>\
         <w:rPr>{code}<w:color w:val=\"0F172A\"/><w:sz w:val=\"18\"/><w:szCs w:val=\"18\"/></w:rPr></w:style>\
         <w:style w:type=\"paragraph\" w:styleId=\"TableText\"><w:name w:val=\"Table Text\"/><w:basedOn w:val=\"Normal\"/>\
         <w:pPr><w:spacing w:before=\"0\" w:after=\"0\" w:line=\"264\" w:lineRule=\"auto\"/></w:pPr><w:rPr><w:sz w:val=\"20\"/><w:szCs w:val=\"20\"/></w:rPr></w:style>\
         <w:style w:type=\"paragraph\" w:styleId=\"TableAfter\"><w:name w:val=\"Table After\"/><w:basedOn w:val=\"Normal\"/>\
         <w:pPr><w:spacing w:before=\"0\" w:after=\"0\" w:line=\"240\" w:lineRule=\"auto\"/></w:pPr><w:rPr><w:sz w:val=\"12\"/><w:szCs w:val=\"12\"/></w:rPr></w:style>\
         <w:style w:type=\"paragraph\" w:styleId=\"Rule\"><w:name w:val=\"Horizontal Rule\"/><w:basedOn w:val=\"Normal\"/>\
         <w:pPr><w:pBdr><w:bottom w:val=\"single\" w:sz=\"6\" w:space=\"1\" w:color=\"CBD5E1\"/></w:pBdr><w:spacing w:before=\"120\" w:after=\"240\" w:line=\"240\" w:lineRule=\"auto\"/></w:pPr>\
         <w:rPr><w:sz w:val=\"8\"/><w:szCs w:val=\"8\"/></w:rPr></w:style>\
         <w:style w:type=\"paragraph\" w:styleId=\"Footer\"><w:name w:val=\"footer\"/><w:basedOn w:val=\"Normal\"/>\
         <w:pPr><w:spacing w:after=\"0\"/><w:jc w:val=\"center\"/></w:pPr><w:rPr><w:color w:val=\"64748B\"/><w:sz w:val=\"18\"/><w:szCs w:val=\"18\"/></w:rPr></w:style>\
         <w:style w:type=\"character\" w:styleId=\"InlineCode\"><w:name w:val=\"Inline Code\"/><w:basedOn w:val=\"DefaultParagraphFont\"/>\
         <w:rPr>{code}<w:color w:val=\"9F1239\"/><w:sz w:val=\"19\"/><w:szCs w:val=\"19\"/><w:shd w:val=\"clear\" w:color=\"auto\" w:fill=\"F1F5F9\"/></w:rPr></w:style>\
         <w:style w:type=\"character\" w:styleId=\"Hyperlink\"><w:name w:val=\"Hyperlink\"/><w:basedOn w:val=\"DefaultParagraphFont\"/>\
         <w:rPr><w:color w:val=\"1D4ED8\"/><w:u w:val=\"single\"/></w:rPr></w:style>\
         <w:style w:type=\"character\" w:styleId=\"TaskBox\"><w:name w:val=\"Task Box\"/><w:basedOn w:val=\"DefaultParagraphFont\"/>\
         <w:rPr>{symbols}<w:color w:val=\"475569\"/></w:rPr></w:style>\
         <w:style w:type=\"character\" w:styleId=\"ImagePlaceholder\"><w:name w:val=\"Image Placeholder\"/><w:basedOn w:val=\"DefaultParagraphFont\"/>\
         <w:rPr><w:i/><w:iCs/><w:color w:val=\"64748B\"/><w:shd w:val=\"clear\" w:color=\"auto\" w:fill=\"F1F5F9\"/></w:rPr></w:style>\
         </w:styles>"
    ));
    s
}

/// Level `l` of a list: label text, format, and indents (paragraphs set their own indent).
fn level(l: usize, ordered: bool) -> String {
    let left = 425 * (l + 1);
    let (fmt, text, rpr) = if ordered {
        let fmt = match l % 3 {
            0 => "decimal",
            1 => "lowerLetter",
            _ => "lowerRoman",
        };
        (fmt, format!("%{}.", l + 1), String::new())
    } else {
        let bullet = ["\u{2022}", "\u{25E6}", "\u{25AA}"][l % 3];
        ("bullet", bullet.to_string(), fonts(SYMBOL_FONT))
    };
    let rpr = if rpr.is_empty() {
        String::new()
    } else {
        format!("<w:rPr>{rpr}</w:rPr>")
    };
    format!(
        "<w:lvl w:ilvl=\"{l}\"><w:start w:val=\"1\"/><w:numFmt w:val=\"{fmt}\"/><w:lvlText w:val=\"{text}\"/>\
         <w:lvlJc w:val=\"left\"/><w:pPr><w:ind w:left=\"{left}\" w:hanging=\"300\"/></w:pPr>{rpr}</w:lvl>"
    )
}

fn numbering(body: &Body) -> String {
    let mut s = format!("{HEAD}<w:numbering xmlns:w=\"{W}\">");
    for (id, ordered) in [(0, false), (1, true)] {
        s.push_str(&format!(
            "<w:abstractNum w:abstractNumId=\"{id}\"><w:multiLevelType w:val=\"hybridMultilevel\"/>"
        ));
        for l in 0..9 {
            s.push_str(&level(l, ordered));
        }
        s.push_str("</w:abstractNum>");
    }
    s.push_str(&format!(
        "<w:num w:numId=\"{BULLET_NUM}\"><w:abstractNumId w:val=\"0\"/></w:num>"
    ));
    for (id, start, lvl) in &body.ordered {
        let start = (*start).min(i32::MAX as u64);
        s.push_str(&format!(
            "<w:num w:numId=\"{id}\"><w:abstractNumId w:val=\"1\"/>\
             <w:lvlOverride w:ilvl=\"{lvl}\"><w:startOverride w:val=\"{start}\"/></w:lvlOverride></w:num>"
        ));
    }
    s.push_str("</w:numbering>");
    s
}

fn field(instr: &str) -> String {
    format!(
        "<w:r><w:fldChar w:fldCharType=\"begin\"/></w:r><w:r><w:instrText xml:space=\"preserve\"> {instr} </w:instrText></w:r>\
         <w:r><w:fldChar w:fldCharType=\"separate\"/></w:r><w:r><w:t>1</w:t></w:r><w:r><w:fldChar w:fldCharType=\"end\"/></w:r>"
    )
}

fn footer(locale: Locale) -> String {
    let t = |s: &str| format!("<w:r><w:t xml:space=\"preserve\">{s}</w:t></w:r>");
    let (a, b) = match locale {
        Locale::ViVn => ("Trang ", "/"),
        Locale::EnUs => ("Page ", " of "),
    };
    format!(
        "{HEAD}<w:ftr xmlns:w=\"{W}\" xmlns:r=\"{R}\"><w:p><w:pPr><w:pStyle w:val=\"Footer\"/></w:pPr>{}{}{}{}</w:p></w:ftr>",
        t(a),
        field("PAGE"),
        t(b),
        field("NUMPAGES")
    )
}

fn document(body: &Body) -> String {
    format!(
        "{HEAD}<w:document xmlns:w=\"{W}\" xmlns:r=\"{R}\" xmlns:wp=\"{WP}\"><w:body>{}\
         <w:sectPr><w:footerReference w:type=\"default\" r:id=\"rId4\"/>\
         <w:pgSz w:w=\"11906\" w:h=\"16838\"/>\
         <w:pgMar w:top=\"1134\" w:right=\"1134\" w:bottom=\"1134\" w:left=\"1134\" w:header=\"567\" w:footer=\"567\" w:gutter=\"0\"/>\
         </w:sectPr></w:body></w:document>",
        body.xml
    )
}

fn document_rels(body: &Body) -> String {
    let mut s = format!(
        "{HEAD}<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
         <Relationship Id=\"rId1\" Type=\"{REL}/styles\" Target=\"styles.xml\"/>\
         <Relationship Id=\"rId2\" Type=\"{REL}/numbering\" Target=\"numbering.xml\"/>\
         <Relationship Id=\"rId3\" Type=\"{REL}/settings\" Target=\"settings.xml\"/>\
         <Relationship Id=\"rId4\" Type=\"{REL}/footer\" Target=\"footer1.xml\"/>"
    );
    for m in &body.media {
        s.push_str(&format!(
            "<Relationship Id=\"{}\" Type=\"{REL}/image\" Target=\"media/{}\"/>",
            m.rid, m.name
        ));
    }
    for (rid, target) in &body.links {
        s.push_str(&format!(
            "<Relationship Id=\"{rid}\" Type=\"{REL}/hyperlink\" Target=\"{}\" TargetMode=\"External\"/>",
            esc(target)
        ));
    }
    s.push_str("</Relationships>");
    s
}

fn content_types() -> String {
    let ct = "application/vnd.openxmlformats-officedocument.wordprocessingml";
    format!(
        "{HEAD}<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\">\
         <Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>\
         <Default Extension=\"xml\" ContentType=\"application/xml\"/>\
         <Default Extension=\"png\" ContentType=\"image/png\"/>\
         <Default Extension=\"jpeg\" ContentType=\"image/jpeg\"/>\
         <Override PartName=\"/word/document.xml\" ContentType=\"{ct}.document.main+xml\"/>\
         <Override PartName=\"/word/styles.xml\" ContentType=\"{ct}.styles+xml\"/>\
         <Override PartName=\"/word/numbering.xml\" ContentType=\"{ct}.numbering+xml\"/>\
         <Override PartName=\"/word/settings.xml\" ContentType=\"{ct}.settings+xml\"/>\
         <Override PartName=\"/word/footer1.xml\" ContentType=\"{ct}.footer+xml\"/>\
         <Override PartName=\"/docProps/core.xml\" ContentType=\"application/vnd.openxmlformats-package.core-properties+xml\"/>\
         </Types>"
    )
}

fn core(title: Option<&str>) -> String {
    let title = title
        .map(|t| format!("<dc:title>{}</dc:title>", esc(t)))
        .unwrap_or_default();
    format!(
        "{HEAD}<cp:coreProperties xmlns:cp=\"http://schemas.openxmlformats.org/package/2006/metadata/core-properties\" \
         xmlns:dc=\"http://purl.org/dc/elements/1.1/\">{title}</cp:coreProperties>"
    )
}

const SETTINGS: &str =
    "<w:settings xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\">\
    <w:defaultTabStop w:val=\"720\"/><w:compat><w:compatSetting w:name=\"compatibilityMode\" \
    w:uri=\"http://schemas.microsoft.com/office/word\" w:val=\"15\"/></w:compat></w:settings>";

/// The package of `body`.
pub(super) fn zip(body: &Body, opts: &MarkdownOptions) -> Result<Vec<u8>, String> {
    let root_rels = format!(
        "{HEAD}<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
         <Relationship Id=\"rId1\" Type=\"{REL}/officeDocument\" Target=\"word/document.xml\"/>\
         <Relationship Id=\"rId2\" Type=\"http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties\" Target=\"docProps/core.xml\"/>\
         </Relationships>"
    );
    let parts: Vec<(String, Vec<u8>)> = vec![
        ("[Content_Types].xml".into(), content_types().into_bytes()),
        ("_rels/.rels".into(), root_rels.into_bytes()),
        (
            "docProps/core.xml".into(),
            core(opts.title.as_deref()).into_bytes(),
        ),
        ("word/document.xml".into(), document(body).into_bytes()),
        (
            "word/_rels/document.xml.rels".into(),
            document_rels(body).into_bytes(),
        ),
        ("word/styles.xml".into(), styles(opts).into_bytes()),
        ("word/numbering.xml".into(), numbering(body).into_bytes()),
        (
            "word/settings.xml".into(),
            format!("{HEAD}{SETTINGS}").into_bytes(),
        ),
        ("word/footer1.xml".into(), footer(opts.locale).into_bytes()),
    ];
    let mut zip = ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let deflate = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    let stored = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    for (name, data) in &parts {
        zip.start_file(name.as_str(), deflate)
            .map_err(|e| e.to_string())?;
        zip.write_all(data).map_err(|e| e.to_string())?;
    }
    for m in &body.media {
        zip.start_file(format!("word/media/{}", m.name), stored)
            .map_err(|e| e.to_string())?;
        zip.write_all(&m.bytes).map_err(|e| e.to_string())?;
    }
    Ok(zip.finish().map_err(|e| e.to_string())?.into_inner())
}
