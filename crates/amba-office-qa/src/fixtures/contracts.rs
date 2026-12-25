//! Two contracts with the shape of documents people download and fill in (`corpus-nda-docx`,
//! `corpus-psa-docx`), for the typing sweep (`w3-type-sweep`): a cover with two-column tables,
//! check boxes with tabs, highlighted blanks between proofing marks, signature tables with empty
//! cells, a header with a colour band per section, a footer with a link, and pages of numbered
//! terms whose paragraphs are split into many runs. The first numbers its terms with a list on
//! each paragraph, the second with its heading styles on three levels. Text in `contract_text`.

use std::path::Path;

use super::contract_text as text;
use super::contract_text::{Clause, Row};
use super::pictures::solid_png;
use super::sheets::zip_parts;

const W: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
const RT: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const XML: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#;
/// Text width between the margins of a Letter page, in twips.
const WIDTH: u32 = 10_080;

/// The look of a run; `size` is in half points.
#[derive(Clone, Copy, Default)]
struct Look {
    size: u32,
    bold: bool,
    italic: bool,
    underline: bool,
    highlight: bool,
}

impl Look {
    fn size(size: u32) -> Self {
        Look {
            size,
            ..Look::default()
        }
    }

    fn rpr(self) -> String {
        let on = |set: bool, xml: &'static str| if set { xml } else { "" };
        format!(
            r#"<w:rPr><w:rFonts w:ascii="Arial" w:hAnsi="Arial" w:cs="Arial"/>{}{}<w:color w:val="000000"/><w:sz w:val="{s}"/><w:szCs w:val="{s}"/>{}{}</w:rPr>"#,
            on(self.bold, "<w:b/><w:bCs/>"),
            on(self.italic, "<w:i/><w:iCs/>"),
            on(self.highlight, r#"<w:highlight w:val="yellow"/>"#),
            on(self.underline, r#"<w:u w:val="single"/>"#),
            s = self.size,
        )
    }
}

/// One run of `text`; a highlighted one sits between proofing marks, as Word saves it.
fn run(look: Look, text: &str) -> String {
    if text.is_empty() {
        return String::new();
    }
    let run = format!(
        r#"<w:r>{}<w:t xml:space="preserve">{text}</w:t></w:r>"#,
        look.rpr()
    );
    if look.highlight {
        format!(r#"<w:proofErr w:type="spellStart"/>{run}<w:proofErr w:type="spellEnd"/>"#)
    } else {
        run
    }
}

/// The runs of a marked text (the marks are listed in `contract_text`).
fn runs(mut look: Look, text: &str) -> String {
    let mut out = String::new();
    let mut held = String::new();
    for c in text.chars() {
        if !matches!(c, '*' | '_' | '~' | '{' | '}' | '<' | '>' | '\t') {
            held.push(c);
            continue;
        }
        out += &run(look, &std::mem::take(&mut held));
        match c {
            '*' => look.bold = !look.bold,
            '_' => look.italic = !look.italic,
            '~' => look.underline = !look.underline,
            '{' => look.highlight = true,
            '}' => look.highlight = false,
            '<' => out += r#"<w:hyperlink r:id="rIdLink" w:history="1">"#,
            '>' => out += "</w:hyperlink>",
            _ => out += &format!("<w:r>{}<w:tab/></w:r>", look.rpr()),
        }
    }
    out + &run(look, &held)
}

fn para(ppr: &str, look: Look, text: &str) -> String {
    format!("<w:p><w:pPr>{ppr}</w:pPr>{}</w:p>", runs(look, text))
}

/// A paragraph of a cover: check boxes hang on a tab stop.
fn cover_para(size: u32, text: &str) -> String {
    let ppr = if text.contains('\t') {
        r#"<w:keepLines/><w:tabs><w:tab w:val="left" w:pos="500"/></w:tabs><w:spacing w:before="40" w:after="40"/><w:ind w:left="500" w:hanging="500"/>"#
    } else {
        r#"<w:keepLines/><w:spacing w:before="40" w:after="40"/>"#
    };
    para(ppr, Look::size(size), text)
}

/// A cell of `width` twips; `props` go after the width, `edge` is its border line.
fn cell(width: u32, props: &str, edge: &str, paras: &str) -> String {
    format!(
        r#"<w:tc><w:tcPr><w:tcW w:w="{width}" w:type="dxa"/>{props}{edge}<w:tcMar><w:top w:w="60" w:type="dxa"/><w:left w:w="100" w:type="dxa"/><w:bottom w:w="60" w:type="dxa"/><w:right w:w="100" w:type="dxa"/></w:tcMar><w:vAlign w:val="center"/></w:tcPr>{paras}</w:tc>"#
    )
}

fn cell_paras(size: u32, text: &str) -> String {
    text.split('\n').map(|t| cover_para(size, t)).collect()
}

fn row(cells: &str) -> String {
    format!("<w:tr><w:trPr><w:cantSplit/></w:trPr>{cells}</w:tr>")
}

fn table(widths: &[u32], lines: bool, rows: &str) -> String {
    let border = |side: &str| {
        let kind = if lines { "single" } else { "nil" };
        format!(r#"<w:{side} w:val="{kind}" w:sz="4" w:space="0" w:color="B7B7B7"/>"#)
    };
    let borders = ["top", "left", "bottom", "right", "insideH", "insideV"]
        .map(border)
        .concat();
    let grid: String = widths
        .iter()
        .map(|w| format!(r#"<w:gridCol w:w="{w}"/>"#))
        .collect();
    format!(
        r#"<w:tbl><w:tblPr><w:tblW w:w="{WIDTH}" w:type="dxa"/><w:tblBorders>{borders}</w:tblBorders><w:tblLayout w:type="fixed"/></w:tblPr><w:tblGrid>{grid}</w:tblGrid>{rows}</w:tbl>"#
    )
}

/// A cover table: a title across both columns when there is one, then a row per entry.
fn cover_table(size: u32, title: Option<(&str, &str)>, entries: &[Row]) -> String {
    let (left, right) = (3_080, WIDTH - 3_080);
    let mut rows = String::new();
    if let Some((title, note)) = title {
        let span = r#"<w:gridSpan w:val="2"/>"#;
        let paras = para("<w:keepNext/>", Look::size(size + 4), &format!("*{title}*"))
            + &cover_para(size, note);
        rows += &row(&cell(WIDTH, span, "", &paras));
    }
    for (what, filled) in entries {
        rows += &row(&(cell(left, "", "", &cell_paras(size, what))
            + &cell(right, "", "", &cell_paras(size, filled))));
    }
    table(&[left, right], true, &rows)
}

/// The signature table: a label, a space for one party, a gap, a space for the other.
fn signatures(size: u32, parties: [&str; 2]) -> String {
    let widths = [1_880, 3_900, 400, 3_900];
    let line = r#"<w:tcBorders><w:bottom w:val="single" w:sz="4" w:space="0" w:color="000000"/></w:tcBorders>"#;
    let empty = || cover_para(size, "");
    let mut rows = row(&(cell(widths[0], "", "", &empty())
        + &cell(widths[1], "", "", &cover_para(size, parties[0]))
        + &cell(widths[2], "", "", &empty())
        + &cell(widths[3], "", "", &cover_para(size, parties[1]))));
    for label in [
        "*Chữ ký*",
        "*Họ và tên*",
        "*Chức vụ*",
        "*Đơn vị*",
        "*Địa chỉ nhận thông báo*\n_Thư điện tử hoặc thư bảo đảm_",
        "*Ngày ký*",
    ] {
        rows += &row(&(cell(widths[0], "", "", &cell_paras(size, label))
            + &cell(widths[1], "", line, &empty())
            + &cell(widths[2], "", "", &empty())
            + &cell(widths[3], "", line, &empty())));
    }
    table(&widths, false, &rows)
}

/// The section whose header is number `header`; page numbers start again in each.
fn section(header: usize) -> String {
    format!(
        r#"<w:sectPr><w:headerReference w:type="default" r:id="rIdHdr{header}"/><w:footerReference w:type="default" r:id="rIdFtr"/><w:pgSz w:w="12240" w:h="15840"/><w:pgMar w:top="1080" w:right="1080" w:bottom="1080" w:left="1080" w:header="360" w:footer="432" w:gutter="0"/><w:pgNumType w:start="1"/><w:cols w:space="720"/></w:sectPr>"#
    )
}

/// The empty paragraph that ends the section of header `header`.
fn section_end(header: usize) -> String {
    format!("<w:p><w:pPr>{}</w:pPr></w:p>", section(header))
}

fn title(text: &str) -> String {
    para(r#"<w:spacing w:after="120"/>"#, Look::size(44), text)
}

/// A term numbered by its heading style; an article's title holds a bookmark, and every other
/// one the page break Word last drew.
fn clause(n: usize, (level, text): &Clause) -> String {
    let look = Look {
        bold: *level == 0,
        ..Look::size(20)
    };
    let (mut before, mut after) = (String::new(), String::new());
    if *level == 0 {
        before = format!(r#"<w:bookmarkStart w:id="{n}" w:name="_Dieu{n}"/>"#);
        after = format!(r#"<w:bookmarkEnd w:id="{n}"/>"#);
        if n % 2 == 1 {
            before += "<w:r><w:lastRenderedPageBreak/></w:r>";
        }
    }
    format!(
        r#"<w:p><w:pPr><w:pStyle w:val="Heading{}"/></w:pPr>{before}{}{after}</w:p>"#,
        level + 1,
        runs(look, text)
    )
}

/// The mutual confidentiality agreement: a cover, then eleven numbered terms.
pub fn nda_docx(path: &Path) -> Result<(), String> {
    let mut body = title("Thỏa thuận bảo mật thông tin");
    body += &cover_para(16, "");
    body += &table(
        &[WIDTH],
        true,
        &row(&cell(WIDTH, "", "", &cover_para(18, text::NDA_INTRO))),
    );
    body += &cover_para(16, "");
    body += &cover_table(18, None, text::NDA_ROWS);
    body += &cover_para(16, "");
    body += &cover_para(18, text::NDA_CLOSE);
    body += &signatures(18, ["*BÊN THỨ NHẤT*", "*BÊN THỨ HAI*"]);
    body += &section_end(1);
    for term in text::NDA_TERMS {
        let ppr = r#"<w:pStyle w:val="ListParagraph"/><w:numPr><w:ilvl w:val="0"/><w:numId w:val="1"/></w:numPr><w:spacing w:after="80"/><w:ind w:left="360"/><w:jc w:val="both"/>"#;
        body += &para(ppr, Look::size(18), term);
    }
    body += &section(2);
    let footer = "Mẫu thỏa thuận bảo mật dùng để kiểm thử";
    write(
        path,
        &body,
        &["TRANG THÔNG TIN", "ĐIỀU KHOẢN BẢO MẬT"],
        footer,
    )
}

/// The services contract: a work order, the key terms and twelve articles of common terms.
pub fn psa_docx(path: &Path) -> Result<(), String> {
    let parties = ["*BÊN B:* {[tên đầy đủ]}", "*BÊN A:* {[tên đầy đủ]}"];
    let mut body = title("Hợp đồng dịch vụ");
    let head = (
        "Phiếu công việc",
        "_Những điểm chính của một lần giao việc._",
    );
    body += &cover_table(18, Some(head), text::PSA_ORDER);
    body += &cover_para(16, "");
    body += &cover_para(18, text::PSA_SIGN);
    body += &signatures(18, parties);
    body += &section_end(1);

    body += &title("Hợp đồng dịch vụ");
    let head = (
        "Điều khoản chính",
        "_Áp dụng cho mọi phiếu công việc; xem thêm <trang điều khoản mẫu>._",
    );
    body += &cover_table(18, Some(head), text::PSA_KEY);
    body += &cover_para(16, "");
    for (heading, small, note, lines) in text::PSA_ATTACHED {
        body += &para("<w:keepNext/>", Look::size(22), &format!("*{heading}*"));
        body += &para("<w:keepNext/>", Look::size(14), &format!("*{small}*"));
        body += &cover_para(18, &format!("_{{{note}}}_"));
        body += &cover_para(18, "");
        for line in *lines {
            body += &cover_para(18, line);
        }
    }
    let half = WIDTH / 2;
    let checks: String = text::PSA_CHECKS
        .iter()
        .map(|(a, b)| {
            row(&(cell(half, "", "", &cover_para(18, a)) + &cell(half, "", "", &cover_para(18, b))))
        })
        .collect();
    body += &table(&[half, half], true, &checks);
    body += &cover_para(16, "");
    body += &cover_para(18, text::PSA_CLOSE);
    body += &signatures(18, parties);
    body += &section_end(2);

    let mut article = 0;
    for term in text::PSA_TERMS {
        article += usize::from(term.0 == 0);
        body += &clause(article, term);
    }
    body += &section(3);
    let headers = ["PHIẾU CÔNG VIỆC", "ĐIỀU KHOẢN CHÍNH", "ĐIỀU KHOẢN CHUNG"];
    let footer = "Mẫu hợp đồng dịch vụ dùng để kiểm thử";
    write(path, &body, &headers, footer)
}

fn rels(entries: &str) -> String {
    format!(
        r#"{XML}<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{entries}</Relationships>"#
    )
}

fn link() -> String {
    format!(
        r#"<Relationship Id="rIdLink" Type="{RT}/hyperlink" Target="https://example.com/dieu-khoan" TargetMode="External"/>"#
    )
}

/// A header: its text at the right and a colour band across the top edge of the page.
fn header_xml(text: &str) -> String {
    let look = Look {
        bold: true,
        ..Look::size(18)
    };
    format!(
        r#"{XML}<w:hdr xmlns:w="{W}" xmlns:r="{RT}"><w:p><w:pPr><w:jc w:val="right"/></w:pPr><w:r><w:drawing><wp:anchor xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing" distT="0" distB="0" distL="0" distR="0" simplePos="0" relativeHeight="251659264" behindDoc="0" locked="0" layoutInCell="1" allowOverlap="1"><wp:simplePos x="0" y="0"/><wp:positionH relativeFrom="page"><wp:posOffset>0</wp:posOffset></wp:positionH><wp:positionV relativeFrom="page"><wp:posOffset>0</wp:posOffset></wp:positionV><wp:extent cx="7772400" cy="137160"/><wp:effectExtent l="0" t="0" r="0" b="0"/><wp:wrapSquare wrapText="bothSides"/><wp:docPr id="1" name="Dải màu"/><wp:cNvGraphicFramePr/><a:graphic xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/picture"><pic:pic xmlns:pic="http://schemas.openxmlformats.org/drawingml/2006/picture"><pic:nvPicPr><pic:cNvPr id="1" name="Dải màu"/><pic:cNvPicPr/></pic:nvPicPr><pic:blipFill><a:blip r:embed="rIdBand"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill><pic:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="7772400" cy="137160"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></pic:spPr></pic:pic></a:graphicData></a:graphic></wp:anchor></w:drawing></w:r>{}</w:p></w:hdr>"#,
        runs(look, text)
    )
}

fn footer_xml(text: &str) -> String {
    let look = Look::size(14);
    let field = |kind: &str| {
        format!(
            r#"<w:r>{}<w:fldChar w:fldCharType="{kind}"/></w:r>"#,
            look.rpr()
        )
    };
    format!(
        r#"{XML}<w:ftr xmlns:w="{W}" xmlns:r="{RT}"><w:p><w:pPr><w:tabs><w:tab w:val="right" w:pos="{WIDTH}"/></w:tabs></w:pPr>{}{}<w:r>{}<w:instrText xml:space="preserve"> PAGE </w:instrText></w:r>{}{}{}</w:p></w:ftr>"#,
        runs(look, &format!("{text} (<phiên bản 1>).\tTrang ")),
        field("begin"),
        look.rpr(),
        field("separate"),
        run(look, "1"),
        field("end")
    )
}

fn styles_xml() -> String {
    let heading = |n: u32, name: &str, spacing: u32| {
        format!(
            r#"<w:style w:type="paragraph" w:styleId="Heading{n}"><w:name w:val="{name}"/><w:basedOn w:val="Normal"/><w:qFormat/><w:pPr><w:numPr><w:ilvl w:val="{l}"/><w:numId w:val="2"/></w:numPr><w:spacing w:before="{spacing}" w:after="80"/><w:outlineLvl w:val="{l}"/></w:pPr></w:style>"#,
            l = n - 1
        )
    };
    format!(
        r#"{XML}<w:styles xmlns:w="{W}"><w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:ascii="Arial" w:hAnsi="Arial" w:cs="Arial"/><w:sz w:val="20"/><w:szCs w:val="20"/></w:rPr></w:rPrDefault><w:pPrDefault/></w:docDefaults><w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/><w:qFormat/></w:style><w:style w:type="paragraph" w:styleId="ListParagraph"><w:name w:val="List Paragraph"/><w:basedOn w:val="Normal"/><w:qFormat/><w:pPr><w:ind w:left="720"/><w:contextualSpacing/></w:pPr></w:style>{}{}{}</w:styles>"#,
        heading(1, "heading 1", 240),
        heading(2, "heading 2", 80),
        heading(3, "heading 3", 40)
    )
}

fn numbering_xml() -> String {
    let level = |l: u32, style: &str, format: &str, text: &str, left: u32, hanging: u32| {
        format!(
            r#"<w:lvl w:ilvl="{l}"><w:start w:val="1"/><w:numFmt w:val="{format}"/>{style}<w:lvlText w:val="{text}"/><w:lvlJc w:val="left"/><w:pPr><w:ind w:left="{left}" w:hanging="{hanging}"/></w:pPr></w:lvl>"#
        )
    };
    let style = |n: u32| format!(r#"<w:pStyle w:val="Heading{n}"/>"#);
    format!(
        r#"{XML}<w:numbering xmlns:w="{W}"><w:abstractNum w:abstractNumId="0"><w:multiLevelType w:val="hybridMultilevel"/>{}</w:abstractNum><w:abstractNum w:abstractNumId="1"><w:multiLevelType w:val="multilevel"/>{}{}{}</w:abstractNum><w:num w:numId="1"><w:abstractNumId w:val="0"/></w:num><w:num w:numId="2"><w:abstractNumId w:val="1"/></w:num></w:numbering>"#,
        level(0, "", "decimal", "%1.", 720, 360),
        level(0, &style(1), "decimal", "%1.", 500, 500),
        level(1, &style(2), "decimal", "%1.%2", 500, 500),
        level(2, &style(3), "lowerLetter", "(%3)", 1_000, 500)
    )
}

/// The package: `body` holds its own sections, one per entry of `headers`.
fn write(path: &Path, body: &str, headers: &[&str], footer: &str) -> Result<(), String> {
    let kind = "application/vnd.openxmlformats-officedocument.wordprocessingml";
    let mut types = format!(
        r#"{XML}<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Default Extension="png" ContentType="image/png"/><Override PartName="/word/document.xml" ContentType="{kind}.document.main+xml"/><Override PartName="/word/styles.xml" ContentType="{kind}.styles+xml"/><Override PartName="/word/numbering.xml" ContentType="{kind}.numbering+xml"/><Override PartName="/word/footer1.xml" ContentType="{kind}.footer+xml"/>"#
    );
    let mut linked = format!(
        r#"<Relationship Id="rIdStyles" Type="{RT}/styles" Target="styles.xml"/><Relationship Id="rIdNum" Type="{RT}/numbering" Target="numbering.xml"/><Relationship Id="rIdFtr" Type="{RT}/footer" Target="footer1.xml"/>{}"#,
        link()
    );
    let band =
        format!(r#"<Relationship Id="rIdBand" Type="{RT}/image" Target="media/image1.png"/>"#);
    let mut parts: Vec<(String, Vec<u8>)> = vec![];
    for (i, text) in headers.iter().enumerate() {
        let n = i + 1;
        types += &format!(
            r#"<Override PartName="/word/header{n}.xml" ContentType="{kind}.header+xml"/>"#
        );
        linked +=
            &format!(r#"<Relationship Id="rIdHdr{n}" Type="{RT}/header" Target="header{n}.xml"/>"#);
        parts.push((format!("word/header{n}.xml"), header_xml(text).into_bytes()));
        parts.push((
            format!("word/_rels/header{n}.xml.rels"),
            rels(&band).into_bytes(),
        ));
    }
    types += "</Types>";
    let document = format!(
        r#"{XML}<w:document xmlns:w="{W}" xmlns:r="{RT}"><w:body>{body}</w:body></w:document>"#
    );
    let office = format!(
        r#"<Relationship Id="rId1" Type="{RT}/officeDocument" Target="word/document.xml"/>"#
    );
    let first = [
        ("[Content_Types].xml", types.into_bytes()),
        ("_rels/.rels", rels(&office).into_bytes()),
        ("word/document.xml", document.into_bytes()),
        ("word/_rels/document.xml.rels", rels(&linked).into_bytes()),
        ("word/styles.xml", styles_xml().into_bytes()),
        ("word/numbering.xml", numbering_xml().into_bytes()),
        ("word/footer1.xml", footer_xml(footer).into_bytes()),
        ("word/_rels/footer1.xml.rels", rels(&link()).into_bytes()),
        ("word/media/image1.png", solid_png([90, 60, 150])?),
    ];
    let mut all: Vec<(&str, Vec<u8>)> = first.into_iter().collect();
    all.extend(
        parts
            .iter()
            .map(|(name, bytes)| (name.as_str(), bytes.clone())),
    );
    zip_parts(path, &all)
}

#[cfg(test)]
mod tests {
    use super::*;

    type Make = fn(&Path) -> Result<(), String>;

    fn laid(name: &str, make: Make) -> (usize, Vec<String>) {
        let file = format!("amba-qa-{name}-{}.docx", std::process::id());
        let path = std::env::temp_dir().join(file);
        make(&path).unwrap();
        let bytes = std::fs::read(&path).unwrap();
        let _ = std::fs::remove_file(&path);
        let fonts = amba_office::text::FontLibrary::bundled();
        let doc =
            amba_office::docx_layout::layout_docx(&bytes, &fonts, &Default::default()).unwrap();
        (doc.pages.len(), doc.texts)
    }

    #[test]
    fn the_contracts_have_their_pages_and_no_mark_left_in_the_text() {
        for (name, make, pages, long) in [
            ("nda", nda_docx as Make, 2, 25),
            ("psa", psa_docx as Make, 6, 90),
        ] {
            let (count, texts) = laid(name, make);
            println!("{name}: {count} pages, {} paragraphs", texts.len());
            assert!(count >= pages, "{name}: {count} pages");
            let found = texts.iter().filter(|t| t.trim().chars().count() >= 12);
            assert!(found.count() >= long, "{name}");
            for t in &texts {
                assert!(!t.contains(['*', '_', '~', '{', '}', '<', '>']), "{t}");
            }
        }
    }
}
