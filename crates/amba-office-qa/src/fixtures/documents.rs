//! Small Word documents of the editor scenarios, hand-written packages with made-up text, and the
//! list of all `.docx` kinds ([`write`]); the bigger builders have a module each (`word_*`).

use std::path::Path;

use super::sheets::{patch_zip, zip_parts};

/// A short service agreement with a comment, a footnote, a picture, a table, a header and a
/// footer; the invented parties and all text were written for the tests.
pub const CONTRACT: &[u8] = include_bytes!("contract.docx");

const W: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";

fn docx_package(path: &Path, body: &str) -> Result<(), String> {
    docx_package_with(path, body, &HeaderFooter::default())
}

/// A header and a footer for `docx_package_with`: the inner XML of `word/header1.xml` and
/// `word/footer1.xml` (default ones of the one section); none when empty.
#[derive(Default)]
struct HeaderFooter {
    header: String,
    footer: String,
}

fn docx_package_with(path: &Path, body: &str, hf: &HeaderFooter) -> Result<(), String> {
    let content_types = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/><Override PartName="/word/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml"/></Types>"#;
    let rels = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>"#;
    let doc_rels = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/></Relationships>"#;
    let styles = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:styles xmlns:w="{W}"><w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:ascii="Arial" w:hAnsi="Arial" w:cs="Arial"/><w:sz w:val="24"/></w:rPr></w:rPrDefault><w:pPrDefault><w:pPr><w:spacing w:after="160" w:line="259" w:lineRule="auto"/></w:pPr></w:pPrDefault></w:docDefaults><w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/><w:qFormat/></w:style><w:style w:type="paragraph" w:styleId="Heading1"><w:name w:val="heading 1"/><w:basedOn w:val="Normal"/><w:next w:val="Normal"/><w:qFormat/><w:pPr><w:keepNext/><w:spacing w:before="240" w:after="120"/><w:outlineLvl w:val="0"/></w:pPr><w:rPr><w:b/><w:sz w:val="32"/></w:rPr></w:style><w:style w:type="character" w:default="1" w:styleId="DefaultParagraphFont"><w:name w:val="Default Paragraph Font"/></w:style><w:style w:type="table" w:default="1" w:styleId="TableNormal"><w:name w:val="Normal Table"/><w:tblPr><w:tblCellMar><w:left w:w="108" w:type="dxa"/><w:right w:w="108" w:type="dxa"/></w:tblCellMar></w:tblPr></w:style></w:styles>"#
    );
    let mut refs = String::new();
    let mut doc_rels = doc_rels.to_string();
    let mut content_types = content_types.to_string();
    let mut extra: Vec<(&str, String)> = Vec::new();
    for (kind, root, name, inner) in [("header", "hdr", "word/header1.xml", &hf.header), ("footer", "ftr", "word/footer1.xml", &hf.footer)] {
        if inner.is_empty() {
            continue;
        }
        refs.push_str(&format!(r#"<w:{kind}Reference w:type="default" r:id="rId{kind}"/>"#));
        doc_rels = doc_rels.replace("</Relationships>", &format!(r#"<Relationship Id="rId{kind}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/{kind}" Target="{kind}1.xml"/></Relationships>"#));
        content_types = content_types.replace("</Types>", &format!(r#"<Override PartName="/{name}" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.{kind}+xml"/></Types>"#));
        extra.push((name, format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:{root} xmlns:w="{W}">{inner}</w:{root}>"#)));
    }
    let document = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="{W}" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><w:body>{body}<w:sectPr>{refs}<w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440" w:header="708" w:footer="708" w:gutter="0"/></w:sectPr></w:body></w:document>"#
    );
    let mut parts: Vec<(&str, String)> = vec![
        ("[Content_Types].xml", content_types),
        ("_rels/.rels", rels.to_string()),
        ("word/_rels/document.xml.rels", doc_rels),
        ("word/styles.xml", styles),
        ("word/document.xml", document),
    ];
    parts.extend(extra);
    zip_parts(path, &parts)
}

/// Body paragraphs around a text box (typing in headers, footers and text boxes), the header
/// and the footer, and the text inside the box.
pub const HDR_PARAS: &[&str] = &["Đoạn thân bài thứ nhất.", "Đoạn có hộp chữ bên cạnh.", "Đoạn thân bài cuối."];
pub const HDR_HEADER: &str = "Đầu trang kiểm tra";
pub const HDR_FOOTER: &str = "Chân trang kiểm tra";
pub const HDR_BOX: &str = "Chữ trong hộp";

/// A header, a footer and a text box beside the second body paragraph.
fn hdr_txbx_docx(path: &Path) -> Result<(), String> {
    let float = format!(
        r#"<w:r><w:drawing><wp:anchor xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" distT="0" distB="0" distL="114300" distR="0" simplePos="0" relativeHeight="1" behindDoc="0" locked="0" layoutInCell="1" allowOverlap="1"><wp:simplePos x="0" y="0"/><wp:positionH relativeFrom="margin"><wp:posOffset>3200400</wp:posOffset></wp:positionH><wp:positionV relativeFrom="paragraph"><wp:posOffset>0</wp:posOffset></wp:positionV><wp:extent cx="1905000" cy="635000"/><wp:wrapSquare wrapText="bothSides"/><wp:docPr id="9" name="Hộp"/><a:graphic><a:graphicData uri="http://schemas.microsoft.com/office/word/2010/wordprocessingShape"><wps:wsp xmlns:wps="http://schemas.microsoft.com/office/word/2010/wordprocessingShape"><wps:spPr><a:solidFill><a:srgbClr val="FFF2CC"/></a:solidFill></wps:spPr><wps:txbx><w:txbxContent>{}</w:txbxContent></wps:txbx><wps:bodyPr/></wps:wsp></a:graphicData></a:graphic></wp:anchor></w:drawing></w:r>"#,
        para(HDR_BOX)
    );
    // A page break before the last paragraph: the header and footer show on two pages.
    let body = format!(
        "{}<w:p>{float}<w:r><w:t xml:space=\"preserve\">{}</w:t></w:r></w:p><w:p><w:r><w:br w:type=\"page\"/></w:r></w:p>{}",
        para(HDR_PARAS[0]),
        HDR_PARAS[1],
        para(HDR_PARAS[2])
    );
    docx_package_with(path, &body, &HeaderFooter { header: para(HDR_HEADER), footer: para(HDR_FOOTER) })
}

/// Three pages (different first page, header tables): a default header with a 2 x 2 table
/// ("Mã hiệu" "Ngày" / "BM-01" "20/11") and an empty paragraph, a default footer, no `w:titlePg`.
pub const HFP_PARAS: &[&str] = &["Trang một của bài kiểm tra.", "Trang hai của bài kiểm tra.", "Trang ba của bài kiểm tra."];
pub const HFP_CELLS: [&str; 4] = ["Mã hiệu", "Ngày", "BM-01", "20/11"];
pub const HFP_FOOTER: &str = "Chân trang chung";

fn hdr_first_docx(path: &Path) -> Result<(), String> {
    let brk = r#"<w:p><w:r><w:br w:type="page"/></w:r></w:p>"#;
    let body = format!("{}{brk}{}{brk}{}", para(HFP_PARAS[0]), para(HFP_PARAS[1]), para(HFP_PARAS[2]));
    let row = |a: &str, b: &str| format!("<w:tr>{}{}</w:tr>", cell(a), cell(b));
    let border = |side: &str| format!(r#"<w:{side} w:val="single" w:sz="4" w:space="0" w:color="000000"/>"#);
    let table = format!(
        r#"<w:tbl><w:tblPr><w:tblW w:w="8000" w:type="dxa"/><w:tblBorders>{}</w:tblBorders></w:tblPr><w:tblGrid><w:gridCol w:w="4000"/><w:gridCol w:w="4000"/></w:tblGrid>{}{}</w:tbl><w:p/>"#,
        ["top", "left", "bottom", "right", "insideH", "insideV"].map(border).concat(),
        row(HFP_CELLS[0], HFP_CELLS[1]),
        row(HFP_CELLS[2], HFP_CELLS[3])
    );
    docx_package_with(path, &body, &HeaderFooter { header: table, footer: para(HFP_FOOTER) })
}

/// One page whose header holds only a classic VML WordArt watermark: silver, half
/// transparent, turned 315 degrees in a 750 x 60 pt box centred on the margins.
pub const WATERMARK_TEXT: &str = "CONFIDENTIAL";
pub const WATERMARK_BODY: &str = "Body text under a VML WordArt watermark in the header.";

fn watermark_docx(path: &Path) -> Result<(), String> {
    let header = format!(
        r##"<w:p><w:r><w:pict xmlns:v="urn:schemas-microsoft-com:vml" xmlns:o="urn:schemas-microsoft-com:office:office"><v:shapetype id="_x0000_t136" coordsize="21600,21600" o:spt="136" adj="10800" path="m@7,l@8,m@5,21600l@6,21600e"><v:path textpathok="t" o:connecttype="custom"/><v:textpath on="t" fitshape="t"/></v:shapetype><v:shape id="PowerPlusWaterMarkObject1" type="#_x0000_t136" style="position:absolute;margin-left:0;margin-top:0;width:750pt;height:60pt;rotation:315;z-index:-251656192;mso-position-horizontal:center;mso-position-horizontal-relative:margin;mso-position-vertical:center;mso-position-vertical-relative:margin" o:allowincell="f" fillcolor="silver" stroked="f"><v:fill opacity=".5"/><v:textpath style="font-family:&quot;Times New Roman&quot;;font-size:54pt" fitpath="t" string="{WATERMARK_TEXT}"/></v:shape></w:pict></w:r></w:p>"##
    );
    docx_package_with(path, &para(WATERMARK_BODY), &HeaderFooter { header, footer: String::new() })
}

fn para(text: &str) -> String {
    format!(r#"<w:p><w:r><w:t xml:space="preserve">{text}</w:t></w:r></w:p>"#)
}

fn cell(text: &str) -> String {
    format!(r#"<w:tc><w:tcPr><w:tcW w:w="4000" w:type="dxa"/></w:tcPr>{}</w:tc>"#, para(text))
}

/// Paragraphs to join and format (P1–P3), a paragraph holding only a page break (P4), text
/// after it (P5, P6), a 2×2 table and a last paragraph. Defines "heading 1".
pub const EDIT_PARAS: &[&str] = &["Đoạn một của bài kiểm tra.", "Đoạn hai nối vào đây.", "Đoạn ba có chữ đậm.", "Sau ngắt trang là đoạn này.", "Đoạn sáu trước bảng."];

fn edit_docx(path: &Path) -> Result<(), String> {
    let mut body = String::new();
    for t in &EDIT_PARAS[..3] {
        body.push_str(&para(t));
    }
    body.push_str(r#"<w:p><w:r><w:br w:type="page"/></w:r></w:p>"#);
    for t in &EDIT_PARAS[3..] {
        body.push_str(&para(t));
    }
    body.push_str(&format!(
        r#"<w:tbl><w:tblPr><w:tblW w:w="8000" w:type="dxa"/><w:tblBorders><w:top w:val="single" w:sz="4" w:space="0" w:color="000000"/><w:left w:val="single" w:sz="4" w:space="0" w:color="000000"/><w:bottom w:val="single" w:sz="4" w:space="0" w:color="000000"/><w:right w:val="single" w:sz="4" w:space="0" w:color="000000"/><w:insideH w:val="single" w:sz="4" w:space="0" w:color="000000"/><w:insideV w:val="single" w:sz="4" w:space="0" w:color="000000"/></w:tblBorders></w:tblPr><w:tblGrid><w:gridCol w:w="4000"/><w:gridCol w:w="4000"/></w:tblGrid><w:tr>{}{}</w:tr><w:tr>{}{}</w:tr></w:tbl>"#,
        cell("Ô một"),
        cell("Ô hai"),
        cell("Ô ba"),
        cell("Ô bốn")
    ));
    body.push_str(&para("Đoạn cuối sau bảng."));
    docx_package(path, &body)
}

/// Three one-line paragraphs, the first two beginning with a word a Telex keyboard can put a mark on.
fn busy_keys_docx(path: &Path) -> Result<(), String> {
    let paras = ["Trang 1 đoạn 1: doanh thu tăng.", "Trang 1 đoạn 2: chi phí giảm.", "Đoạn cuối."];
    docx_package(path, &paras.map(para).concat())
}

/// Words of the `format-select-docx` candidates: candidate `n` holds the first `n`, so one of
/// them ends with a nearly full last line (bold then wraps it onto one more line).
const SELECT_WORDS: &str = "Báo cáo này trình bày kết quả kinh doanh của công ty trong năm qua cùng với kế hoạch phát triển cho năm tới và những rủi ro chính mà ban giám đốc cần theo dõi trong từng quý để kịp thời điều chỉnh chiến lược";

/// Three paragraphs with a bold, an italic and a red word followed by plain text (typing
/// after the word), then candidates of 18 to 44 words (a selection that rewraps when bold).
fn format_select_docx(path: &Path) -> Result<(), String> {
    let run = |rpr: &str, t: &str| format!(r#"<w:r>{rpr}<w:t xml:space="preserve">{t}</w:t></w:r>"#);
    let mut body = String::new();
    for (rpr, word) in [("<w:rPr><w:b/></w:rPr>", "đậm"), ("<w:rPr><w:i/></w:rPr>", "nghiêng"), (r#"<w:rPr><w:color w:val="FF0000"/></w:rPr>"#, "màu")] {
        body.push_str(&format!("<w:p>{}{}{}</w:p>", run("", "Chữ "), run(rpr, word), run("", " tiếp theo đây.")));
    }
    let words: Vec<&str> = SELECT_WORDS.split(' ').collect();
    for n in 18..=words.len().min(44) {
        body.push_str(&para(&format!("Ứng viên {n}: {}.", words[..n].join(" "))));
    }
    docx_package(path, &body)
}

/// A paragraph, a 3x3 table (cells "R1C1" … "R3C3"), a paragraph to take a page break and a last
/// one.
pub const TABLE_PARAS: &[&str] = &["Đoạn đầu trước bảng.", "Đoạn để ngắt trang ở đây.", "Đoạn cuối."];

fn table_docx(path: &Path) -> Result<(), String> {
    let mut body = para(TABLE_PARAS[0]);
    body.push_str(r#"<w:tbl><w:tblPr><w:tblW w:w="9000" w:type="dxa"/><w:tblBorders><w:top w:val="single" w:sz="4" w:space="0" w:color="000000"/><w:left w:val="single" w:sz="4" w:space="0" w:color="000000"/><w:bottom w:val="single" w:sz="4" w:space="0" w:color="000000"/><w:right w:val="single" w:sz="4" w:space="0" w:color="000000"/><w:insideH w:val="single" w:sz="4" w:space="0" w:color="000000"/><w:insideV w:val="single" w:sz="4" w:space="0" w:color="000000"/></w:tblBorders></w:tblPr><w:tblGrid><w:gridCol w:w="3000"/><w:gridCol w:w="3000"/><w:gridCol w:w="3000"/></w:tblGrid>"#);
    for r in 1..=3 {
        body.push_str("<w:tr>");
        for c in 1..=3 {
            body.push_str(&format!(r#"<w:tc><w:tcPr><w:tcW w:w="3000" w:type="dxa"/></w:tcPr>{}</w:tc>"#, para(&format!("R{r}C{c}"))));
        }
        body.push_str("</w:tr>");
    }
    body.push_str("</w:tbl>");
    body.push_str(&para(TABLE_PARAS[1]));
    body.push_str(&para(TABLE_PARAS[2]));
    docx_package(path, &body)
}

/// Four tracked changes by two authors: an insertion (An), a deletion (Bình), a formatting
/// change (An) and an insertion (Bình), plus plain paragraphs around them.
fn review_docx(path: &Path) -> Result<(), String> {
    let date = "2026-11-01T09:00:00Z";
    let body = [
        para("Văn bản gốc không thay đổi."),
        format!(r#"<w:p><w:r><w:t xml:space="preserve">Câu có </w:t></w:r><w:ins w:id="101" w:author="An" w:date="{date}"><w:r><w:t xml:space="preserve">phần chèn của An </w:t></w:r></w:ins><w:r><w:t>ở giữa.</w:t></w:r></w:p>"#),
        format!(r#"<w:p><w:r><w:t xml:space="preserve">Câu có </w:t></w:r><w:del w:id="102" w:author="Bình" w:date="{date}"><w:r><w:delText xml:space="preserve">phần xoá của Bình </w:delText></w:r></w:del><w:r><w:t>đã bỏ.</w:t></w:r></w:p>"#),
        format!(r#"<w:p><w:r><w:rPr><w:b/><w:rPrChange w:id="103" w:author="An" w:date="{date}"><w:rPr/></w:rPrChange></w:rPr><w:t>Chữ được An in đậm.</w:t></w:r></w:p>"#),
        format!(r#"<w:p><w:r><w:t xml:space="preserve">Cuối cùng </w:t></w:r><w:ins w:id="104" w:author="Bình" w:date="{date}"><w:r><w:t>Bình thêm câu này.</w:t></w:r></w:ins></w:p>"#),
        para("Đoạn thường ở cuối."),
    ]
    .concat();
    docx_package(path, &body)
}

/// Three "heading 1" sections (`Giới thiệu`, `Thanh toán`, `Phạm vi`), each with 24 body
/// paragraphs, so the later headings sit pages down (`agent-follow`).
fn headings_docx(path: &Path) -> Result<(), String> {
    let mut body = String::new();
    for h in ["Giới thiệu", "Thanh toán", "Phạm vi"] {
        body.push_str(&format!(r#"<w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:r><w:t>{h}</w:t></w:r></w:p>"#));
        for i in 1..=24 {
            body.push_str(&para(&format!("{h}: đoạn {i} của mục này, nội dung giả lập để có nhiều trang.")));
        }
    }
    docx_package(path, &body)
}

/// Three headings, each on its own page (page break before), under a table of contents whose
/// field result is stale: every entry reads page 99.
fn toc_docx(path: &Path) -> Result<(), String> {
    let heads = ["Giới thiệu", "Thanh toán", "Phạm vi"];
    let fld = |t: &str| format!(r#"<w:r><w:fldChar w:fldCharType="{t}"/></w:r>"#);
    let mut body = para("Mục lục");
    for (i, h) in heads.iter().enumerate() {
        let start = if i == 0 { format!(r#"{}<w:r><w:instrText xml:space="preserve"> TOC \o "1-3" \h \z \u </w:instrText></w:r>{}"#, fld("begin"), fld("separate")) } else { String::new() };
        body.push_str(&format!(r#"<w:p>{start}<w:hyperlink w:anchor="_Toc{i}" w:history="1"><w:r><w:t>{h}</w:t></w:r><w:r><w:tab/></w:r><w:r><w:t>99</w:t></w:r></w:hyperlink></w:p>"#));
    }
    body.push_str(&format!("<w:p>{}</w:p>", fld("end")));
    for h in heads {
        body.push_str(&format!(r#"<w:p><w:pPr><w:pStyle w:val="Heading1"/><w:pageBreakBefore/></w:pPr><w:r><w:t>{h}</w:t></w:r></w:p>"#));
        for i in 1..=3 {
            body.push_str(&para(&format!("{h}: đoạn {i} của mục này.")));
        }
    }
    docx_package(path, &body)
}

/// A report with no heading, caption or contents style in its `styles.xml` (Normal only), three
/// pages (page breaks before the 2nd and 3rd part): the editor adds Heading 1-3, Caption and TOC 1-3 on use.
fn styles_docx(path: &Path) -> Result<(), String> {
    let brk = r#"<w:p><w:r><w:br w:type="page"/></w:r></w:p>"#;
    let body = [
        para("Báo cáo kết quả"),
        para("Tổng quan"),
        para("Doanh thu quý này tăng so với quý trước."),
        brk.to_string(),
        para("Chi tiết theo khu vực"),
        para("Miền Bắc tăng nhiều nhất."),
        para("Hình 1. Doanh thu theo quý"),
        brk.to_string(),
        para("Kết luận"),
        para("Kế hoạch quý sau giữ nguyên."),
    ]
    .concat();
    docx_package(path, &body)?;
    patch_zip(path, |name, xml| match (name, xml.find(r#"<w:style w:type="paragraph" w:styleId="Heading1">"#)) {
        ("word/styles.xml", Some(a)) => {
            let end = a + xml[a..].find("</w:style>").map_or(0, |e| e + "</w:style>".len());
            format!("{}{}", &xml[..a], &xml[end..])
        }
        _ => xml,
    })
}

/// Synthetic Markdown with Japanese (kana and kanji), Simplified Chinese and Korean, one line
/// per paragraph under a heading.
pub const CJK_MD: &str = "# CJK QA

日本語のテキスト：ひらがな、カタカナ、漢字。

简体中文：你好，世界。

한국어 텍스트: 안녕하세요.
";

/// The Word document of [`CJK_MD`] with `w:lang w:eastAsia="ja-JP"`.
fn cjk_docx(path: &Path) -> Result<(), String> {
    let options = amba_office::markdown::MarkdownOptions::default().with_title("CJK QA").with_east_asian_lang("ja-JP");
    let bytes = amba_office::markdown::markdown_docx(CJK_MD, &options).map_err(|e| e.to_string())?;
    std::fs::write(path, bytes).map_err(|e| e.to_string())
}

/// The text of the paragraphs of `capitals-docx`, each of one run: the first is drawn in capitals,
/// the second in small capitals. "ß" is drawn as two letters.
pub const CAPITALS: [&str; 2] = ["Straße và đường phố", "Maß của tiếng Việt"];

fn capitals_docx(path: &Path) -> Result<(), String> {
    let look = ["<w:caps/>", "<w:smallCaps/>"];
    let body = [0, 1].map(|i| format!("<w:p><w:r><w:rPr>{}</w:rPr><w:t>{}</w:t></w:r></w:p>", look[i], CAPITALS[i]));
    docx_package(path, &body.concat())
}

/// Writes the Word document of `kind`; `None` when it is not one of these.
pub(super) fn write(kind: &str, path: &Path) -> Option<Result<(), String>> {
    Some(match kind {
        "cjk-docx" => cjk_docx(path),
        "capitals-docx" => capitals_docx(path),
        "edit-docx" => edit_docx(path),
        "busy-keys-docx" => busy_keys_docx(path),
        "format-select-docx" => format_select_docx(path),
        "word-sweep-docx" => super::word_sweep::word_sweep_docx(path),
        "word-notes-docx" => super::word_notes::word_notes_docx(path),
        "word-comments-docx" => super::word_comments::word_comments_docx(path),
        "word-lists-docx" => super::word_lists::word_lists_docx(path),
        "word-tabs-docx" => super::word_tabs::word_tabs_docx(path),
        "word-widths-docx" => docx_package(path, &super::word_widths::body()),
        "word-footer-frame-docx" => super::word_footer_frame::word_footer_frame_docx(path),
        "word-header-frames-docx" => super::word_footer_frame::word_header_frames_docx(path),
        k if k.starts_with("hunt-") => return super::word_hunt::write(k, path),
        "corpus-nda-docx" => super::contracts::nda_docx(path),
        "corpus-psa-docx" => super::contracts::psa_docx(path),
        "corpus-contract-docx" => std::fs::write(path, CONTRACT).map_err(|e| e.to_string()),
        k if k.starts_with("word-edit-") => return super::word_edit::word_edit_docx(k, path),
        "hdr-txbx-docx" => hdr_txbx_docx(path),
        "hdr-first-docx" => hdr_first_docx(path),
        "watermark-docx" => watermark_docx(path),
        "review-docx" => review_docx(path),
        "table-docx" => table_docx(path),
        "headings-docx" => headings_docx(path),
        "toc-docx" => toc_docx(path),
        "styles-docx" => styles_docx(path),
        "perf-docx" => super::word_perf::perf_docx(path),
        k if k.starts_with("perf-docx-") => match k["perf-docx-".len()..].parse::<usize>() {
            Ok(n) if (1..=400).contains(&n) => super::word_perf::perf_docx_sections(path, n),
            _ => Err(format!("unknown sized perf document {k}")),
        },
        "big-docx-300" => super::word_perf::perf_docx_sections(path, super::word_perf::BIG_DOCX_SECTIONS),
        "big-doc" => std::fs::write(path, super::word_perf::big_doc(super::word_perf::BIG_DOC_PARAS)).map_err(|e| e.to_string()),
        _ => return None,
    })
}
