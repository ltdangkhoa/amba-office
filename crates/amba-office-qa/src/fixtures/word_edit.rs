//! The Word editing corpus of the `w3-edit-sweep` QA scenario: a dozen
//! and more made-up Vietnamese business documents, each mixing the constructs real files mix
//! (sections and columns, notes, fields, links, content controls, bookmarks, comments, tracked
//! changes, tables, lists, text boxes, images, headers and footers). The building blocks are
//! here; the document recipes are in `word_edit_docs`. QA fixture kinds are
//! `word-edit-<name>`.

use std::io::Write;
use std::path::Path;

use zip::write::SimpleFileOptions;
use zip::ZipWriter;

use super::word_sweep::{anchored_box, complex, run, tbl, tc, NS, W};

/// One corpus document: `body` is the inside of `w:body` (without the final `sectPr`).
pub(super) struct Doc {
    pub name: &'static str,
    pub body: String,
    /// Different even-page headers (`evenAndOddHeaders`).
    pub even: bool,
    /// Columns and first-page header of the final section.
    pub cols: u8,
    pub title_pg: bool,
}

/// Fresh ids for bookmarks, drawings, content controls and tracked changes of one document.
pub(super) struct G(u32);

impl G {
    pub fn new() -> Self {
        G(100)
    }
    pub fn id(&mut self) -> u32 {
        self.0 += 1;
        self.0
    }
}

const VN: [&str; 10] = [
    "Công ty Cổ phần Thương mại Dịch vụ Hoàng Long thông báo kế hoạch làm việc quý bốn năm 2026.",
    "Các phòng ban gửi báo cáo tiến độ trước ngày 25 tháng 11 để tổng hợp trình Ban Giám đốc.",
    "Mọi thay đổi về ngân sách phải được Kế toán trưởng xác nhận bằng văn bản trước khi thực hiện.",
    "Nguyễn Thị Thuỳ Dương, Trần Quốc Việt và Lê Hoàng Phương chịu trách nhiệm kiểm tra hồ sơ.",
    "Địa điểm họp: Phòng họp tầng 5, số 12 đường Nguyễn Huệ, Quận 1, Thành phố Hồ Chí Minh.",
    "Giá trị hợp đồng chưa bao gồm thuế giá trị gia tăng, thanh toán thành hai đợt bằng chuyển khoản.",
    "Bên B cam kết giao hàng đúng hạn, đủ số lượng và chất lượng theo phụ lục đính kèm hợp đồng.",
    "Doanh thu tăng 12,5% so với cùng kỳ; chi phí vận chuyển giảm nhờ tối ưu tuyến giao hàng.",
    "Đề nghị quý khách hàng kiểm tra kỹ thông tin và phản hồi trong vòng bảy ngày làm việc.",
    "Người lao động được nghỉ phép năm, nghỉ lễ và nghỉ việc riêng theo quy định của pháp luật.",
];
pub(super) const CJK: [&str; 3] = [
    "这是一份中英越三语混排的测试文档，包含中文段落。",
    "日本語の文章です。ルビや句読点を含みます。",
    "한국어 문장 테스트입니다. 베트남어와 함께 쓰입니다.",
];

pub(super) fn vn(i: usize) -> &'static str {
    VN[i % VN.len()]
}

pub(super) fn par(ppr: &str, inner: &str) -> String {
    let ppr = if ppr.is_empty() { String::new() } else { format!("<w:pPr>{ppr}</w:pPr>") };
    format!("<w:p>{ppr}{inner}</w:p>")
}

/// A plain paragraph with the i-th sentence.
pub(super) fn pt(i: usize) -> String {
    par("", &run(vn(i)))
}

pub(super) fn rs(rpr: &str, text: &str) -> String {
    format!(r#"<w:r><w:rPr>{rpr}</w:rPr><w:t xml:space="preserve">{text}</w:t></w:r>"#)
}

pub(super) fn heading(k: u32, lvl: u8, text: &str) -> String {
    par(
        &format!(r#"<w:pStyle w:val="Heading{lvl}"/>"#),
        &format!(r#"<w:bookmarkStart w:id="{}" w:name="_Toc{k}"/>{}<w:bookmarkEnd w:id="{}"/>"#, 5000 + k, run(text), 5000 + k),
    )
}

/// A TOC field over `entries` (heading numbers `k` with titles): begin in the first entry
/// paragraph, end after the last.
pub(super) fn toc(entries: &[(u32, &str)]) -> String {
    let mut s = String::new();
    for (n, (k, text)) in entries.iter().enumerate() {
        let mut inner = String::new();
        if n == 0 {
            inner.push_str(r#"<w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve"> TOC \o "1-3" \h \z \u </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r>"#);
        }
        inner.push_str(&format!(
            r#"<w:hyperlink w:anchor="_Toc{k}" w:history="1">{}<w:r><w:tab/></w:r>{}</w:hyperlink>"#,
            run(text),
            complex(&[&format!(" PAGEREF _Toc{k} \\h ")], &[&format!("{}", 1 + n / 3)])
        ));
        if n + 1 == entries.len() {
            inner.push_str(r#"<w:r><w:fldChar w:fldCharType="end"/></w:r>"#);
        }
        s.push_str(&par(
            r#"<w:pStyle w:val="TOC1"/><w:tabs><w:tab w:val="right" w:leader="dot" w:pos="9020"/></w:tabs>"#,
            &inner,
        ));
    }
    s
}

pub(super) fn fnref(id: u32) -> String {
    format!(r#"<w:r><w:rPr><w:rStyle w:val="FootnoteReference"/></w:rPr><w:footnoteReference w:id="{id}"/></w:r>"#)
}
pub(super) fn enref(id: u32) -> String {
    format!(r#"<w:r><w:rPr><w:vertAlign w:val="superscript"/></w:rPr><w:endnoteReference w:id="{id}"/></w:r>"#)
}

/// A sentence with a footnote (or endnote) reference in the middle.
pub(super) fn with_note(i: usize, reference: &str) -> String {
    let s = vn(i);
    let cut = s.char_indices().nth(40).map_or(s.len(), |(b, _)| b);
    par("", &format!("{}{}{}", run(&s[..cut]), reference, run(&s[cut..])))
}

pub(super) fn link_ext(text: &str) -> String {
    format!(r#"<w:hyperlink r:id="rIdLink" w:history="1"><w:r><w:rPr><w:rStyle w:val="Hyperlink"/></w:rPr><w:t>{text}</w:t></w:r></w:hyperlink>"#)
}
pub(super) fn link_int(anchor: &str, text: &str) -> String {
    format!(r#"<w:hyperlink w:anchor="{anchor}" w:history="1"><w:r><w:rPr><w:rStyle w:val="Hyperlink"/></w:rPr><w:t>{text}</w:t></w:r></w:hyperlink>"#)
}

/// A run-level content control (`kind`: `<w:text/>`, a drop-down list, a date …).
pub(super) fn sdt_run(g: &mut G, alias: &str, kind: &str, text: &str) -> String {
    let id = g.id();
    format!(r#"<w:sdt><w:sdtPr><w:alias w:val="{alias}"/><w:id w:val="{id}"/>{kind}</w:sdtPr><w:sdtContent>{}</w:sdtContent></w:sdt>"#, run(text))
}
pub(super) fn sdt_block(g: &mut G, inner: &str) -> String {
    let id = g.id();
    format!(r#"<w:sdt><w:sdtPr><w:id w:val="{id}"/><w:docPartObj><w:docPartGallery w:val="Cover Pages"/></w:docPartObj></w:sdtPr><w:sdtContent>{inner}</w:sdtContent></w:sdt>"#)
}

pub(super) fn bookmark(g: &mut G, name: &str, inner: &str) -> String {
    let id = g.id();
    format!(r#"<w:bookmarkStart w:id="{id}" w:name="{name}"/>{inner}<w:bookmarkEnd w:id="{id}"/>"#)
}

pub(super) fn comment(id: u32, inner: &str) -> String {
    format!(r#"<w:commentRangeStart w:id="{id}"/>{inner}<w:commentRangeEnd w:id="{id}"/><w:r><w:commentReference w:id="{id}"/></w:r>"#)
}

const REV: &str = r#"w:author="Phạm Minh Châu" w:date="2026-11-03T09:30:00Z""#;
pub(super) fn ins(g: &mut G, text: &str) -> String {
    format!(r#"<w:ins w:id="{}" {REV}>{}</w:ins>"#, g.id(), run(text))
}
pub(super) fn del(g: &mut G, text: &str) -> String {
    format!(r#"<w:del w:id="{}" {REV}><w:r><w:delText xml:space="preserve">{text}</w:delText></w:r></w:del>"#, g.id())
}

/// A list paragraph (`num`: 1 decimal, 2 bullets, 3 legal "Điều").
pub(super) fn item(num: u32, lvl: u8, text: &str) -> String {
    par(&format!(r#"<w:pStyle w:val="ListParagraph"/><w:numPr><w:ilvl w:val="{lvl}"/><w:numId w:val="{num}"/></w:numPr>"#), &run(text))
}

/// `<w:sectPr>` for a paragraph's `pPr`: `kind` continuous / nextPage, `cols` columns.
pub(super) fn sect(kind: &str, cols: u8, landscape: bool, hf: bool) -> String {
    let refs = if hf { hf_refs() } else { String::new() };
    let (w, h, o) = if landscape { (16838, 11906, r#" w:orient="landscape""#) } else { (11906, 16838, "") };
    let cols = if cols > 1 { format!(r#"<w:cols w:num="{cols}" w:space="567"/>"#) } else { String::new() };
    format!(r#"<w:sectPr>{refs}<w:type w:val="{kind}"/><w:pgSz w:w="{w}" w:h="{h}"{o}/><w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440" w:header="708" w:footer="708" w:gutter="0"/>{cols}</w:sectPr>"#)
}

/// A paragraph that ends a section (`sectPr` inside its `pPr`).
pub(super) fn sect_para(text: &str, sectpr: &str) -> String {
    par(sectpr, &run(text))
}

fn hf_refs() -> String {
    ["header", "footer"]
        .iter()
        .flat_map(|k| [("default", 1), ("first", 2), ("even", 3)].map(move |(t, n)| format!(r#"<w:{k}Reference w:type="{t}" r:id="rId{}{n}"/>"#, if *k == "header" { "H" } else { "F" })))
        .collect()
}

pub(super) fn inline_img(id: u32) -> String {
    format!(r#"<w:r><w:drawing><wp:inline distT="0" distB="0" distL="0" distR="0"><wp:extent cx="540000" cy="360000"/><wp:docPr id="{id}" name="Ảnh {id}" descr="Ảnh minh hoạ"/><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/picture"><pic:pic><pic:nvPicPr><pic:cNvPr id="{id}" name="anh.png"/><pic:cNvPicPr/></pic:nvPicPr><pic:blipFill><a:blip r:embed="rIdImg"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill><pic:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="540000" cy="360000"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></pic:spPr></pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing></w:r>"#)
}

pub(super) fn float_img(id: u32) -> String {
    format!(r#"<w:r><w:drawing><wp:anchor distT="0" distB="0" distL="114300" distR="114300" simplePos="0" relativeHeight="{id}" behindDoc="0" locked="0" layoutInCell="1" allowOverlap="1"><wp:simplePos x="0" y="0"/><wp:positionH relativeFrom="margin"><wp:align>right</wp:align></wp:positionH><wp:positionV relativeFrom="paragraph"><wp:posOffset>0</wp:posOffset></wp:positionV><wp:extent cx="720000" cy="540000"/><wp:wrapSquare wrapText="bothSides"/><wp:docPr id="{id}" name="Ảnh nổi {id}"/><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/picture"><pic:pic><pic:nvPicPr><pic:cNvPr id="{id}" name="anh.png"/><pic:cNvPicPr/></pic:nvPicPr><pic:blipFill><a:blip r:embed="rIdImg"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill><pic:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="720000" cy="540000"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></pic:spPr></pic:pic></a:graphicData></a:graphic></wp:anchor></w:drawing></w:r>"#)
}

pub(super) fn text_box(g: &mut G, text: &str) -> String {
    let id = g.id();
    format!("<w:r><w:drawing>{}</w:drawing></w:r>", anchored_box(id, text))
}

/// 3 columns; row 1 spans two columns, rows 2-3 merge the first column vertically.
pub(super) fn merged_table(label: &str) -> String {
    let cell = |t: &str| tc(&par("", &run(t)), "");
    let r1 = tc(&par("", &run(&format!("{label}: tiêu đề gộp ngang"))), r#"<w:gridSpan w:val="2"/>"#) + &cell("Cột ba");
    let r2 = tc(&par("", &run("Nhóm gộp dọc")), r#"<w:vMerge w:val="restart"/>"#) + &cell("Số lượng 10") + &cell("Đơn giá 250.000");
    let r3 = tc("<w:p/>", "<w:vMerge/>") + &cell("Số lượng 4") + &cell("Đơn giá 1.200.000");
    tbl(3, &[r1, r2, r3])
}

/// A table of `depth` levels nested in each other's first cell.
pub(super) fn nested_table(depth: u8, text: &str) -> String {
    let inner = if depth <= 1 { par("", &run(text)) } else { format!("{}<w:p/>", nested_table(depth - 1, text)) };
    tbl(2, &[tc(&inner, "") + &tc(&par("", &run(&format!("Ô cạnh mức {depth}"))), "")])
}

fn hf_part(root: &str, label: &str, body: &str) -> String {
    format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:{root} {NS}>{}</w:{root}>"#, par("", &format!("{}{body}", run(label))))
}

fn notes_xml(root: &str, item: &str, texts: &[&str]) -> String {
    let mut s = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:{root} xmlns:w="{W}"><w:{item} w:type="separator" w:id="-1"><w:p><w:r><w:separator/></w:r></w:p></w:{item}><w:{item} w:type="continuationSeparator" w:id="0"><w:p><w:r><w:continuationSeparator/></w:r></w:p></w:{item}>"#
    );
    for (i, t) in texts.iter().enumerate() {
        s.push_str(&format!(r#"<w:{item} w:id="{}"><w:p><w:r><w:rPr><w:vertAlign w:val="superscript"/></w:rPr><w:{item}Ref/></w:r><w:r><w:t xml:space="preserve"> {t}</w:t></w:r></w:p></w:{item}>"#, i + 1));
    }
    s + &format!("</w:{root}>")
}

fn level(i: u8, fmt: &str, text: &str, left: u32) -> String {
    format!(r#"<w:lvl w:ilvl="{i}"><w:start w:val="1"/><w:numFmt w:val="{fmt}"/><w:lvlText w:val="{text}"/><w:lvlJc w:val="left"/><w:pPr><w:ind w:left="{left}" w:hanging="360"/></w:pPr></w:lvl>"#)
}

/// A level linked to a paragraph style (`w:pStyle`): paragraphs of that style are list items without a `w:numPr` of their own.
fn style_level(i: u8, fmt: &str, text: &str, left: u32, style: &str) -> String {
    format!(r#"<w:lvl w:ilvl="{i}"><w:start w:val="1"/><w:numFmt w:val="{fmt}"/><w:pStyle w:val="{style}"/><w:lvlText w:val="{text}"/><w:lvlJc w:val="left"/><w:pPr><w:ind w:left="{left}" w:hanging="360"/></w:pPr></w:lvl>"#)
}

/// Lists: 1 decimal / letter / roman, 2 bullets, 3 legal "Điều", 4 restarts list 1 at 1
/// (`startOverride`), 5 style-linked headings "Mục 1." (styles `MucCap1`, `MucCap2`), 6 upper roman from III.
fn numbering() -> String {
    let abs = |id: u32, lv: [String; 3]| format!(r#"<w:abstractNum w:abstractNumId="{id}"><w:multiLevelType w:val="multilevel"/>{}</w:abstractNum>"#, lv.concat());
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:numbering xmlns:w="{W}">{}{}{}{}{}<w:num w:numId="1"><w:abstractNumId w:val="0"/></w:num><w:num w:numId="2"><w:abstractNumId w:val="1"/></w:num><w:num w:numId="3"><w:abstractNumId w:val="2"/></w:num><w:num w:numId="4"><w:abstractNumId w:val="0"/><w:lvlOverride w:ilvl="0"><w:startOverride w:val="1"/></w:lvlOverride></w:num><w:num w:numId="5"><w:abstractNumId w:val="3"/></w:num><w:num w:numId="6"><w:abstractNumId w:val="4"/></w:num></w:numbering>"#,
        abs(0, [level(0, "decimal", "%1.", 720), level(1, "lowerLetter", "%2)", 1440), level(2, "lowerRoman", "%3.", 2160)]),
        abs(1, [level(0, "bullet", "•", 720), level(1, "bullet", "–", 1440), level(2, "bullet", "▪", 2160)]),
        abs(2, [level(0, "decimal", "Điều %1.", 720), level(1, "decimal", "%1.%2.", 1440), level(2, "lowerLetter", "%3)", 2160)]),
        abs(3, [style_level(0, "decimal", "Mục %1.", 720, "MucCap1"), style_level(1, "decimal", "%1.%2.", 1440, "MucCap2"), level(2, "lowerLetter", "%3)", 2160)]),
        abs(4, [r#"<w:lvl w:ilvl="0"><w:start w:val="3"/><w:numFmt w:val="upperRoman"/><w:lvlText w:val="%1."/><w:lvlJc w:val="left"/><w:pPr><w:ind w:left="720" w:hanging="360"/></w:pPr></w:lvl>"#.to_string(), level(1, "upperLetter", "%2.", 1440), level(2, "decimal", "%3)", 2160)]),
    )
}

fn styles() -> String {
    let st = |ty: &str, id: &str, name: &str, based: &str, ppr: &str, rpr: &str| {
        format!(r#"<w:style w:type="{ty}" w:styleId="{id}"><w:name w:val="{name}"/>{based}<w:qFormat/><w:pPr>{ppr}</w:pPr><w:rPr>{rpr}</w:rPr></w:style>"#)
    };
    let nb = r#"<w:basedOn w:val="Normal"/>"#;
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:styles xmlns:w="{W}"><w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:ascii="Arial" w:hAnsi="Arial" w:cs="Arial"/><w:sz w:val="22"/></w:rPr></w:rPrDefault><w:pPrDefault><w:pPr><w:spacing w:after="120" w:line="259" w:lineRule="auto"/></w:pPr></w:pPrDefault></w:docDefaults><w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/><w:qFormat/></w:style>{}{}{}{}{}{}{}{}{}<w:style w:type="character" w:default="1" w:styleId="DefaultParagraphFont"><w:name w:val="Default Paragraph Font"/></w:style><w:style w:type="character" w:styleId="Hyperlink"><w:name w:val="Hyperlink"/><w:rPr><w:color w:val="0563C1"/><w:u w:val="single"/></w:rPr></w:style><w:style w:type="character" w:styleId="Strong"><w:name w:val="Strong"/><w:rPr><w:b/></w:rPr></w:style><w:style w:type="character" w:styleId="Emphasis"><w:name w:val="Emphasis"/><w:rPr><w:i/></w:rPr></w:style><w:style w:type="character" w:styleId="FootnoteReference"><w:name w:val="footnote reference"/><w:rPr><w:vertAlign w:val="superscript"/></w:rPr></w:style><w:style w:type="table" w:default="1" w:styleId="TableNormal"><w:name w:val="Normal Table"/><w:tblPr><w:tblCellMar><w:left w:w="108" w:type="dxa"/><w:right w:w="108" w:type="dxa"/></w:tblCellMar></w:tblPr></w:style></w:styles>"#,
        st("paragraph", "Heading1", "heading 1", nb, r#"<w:keepNext/><w:spacing w:before="240" w:after="120"/><w:outlineLvl w:val="0"/>"#, r#"<w:b/><w:sz w:val="32"/>"#),
        st("paragraph", "Heading2", "heading 2", nb, r#"<w:keepNext/><w:spacing w:before="160" w:after="80"/><w:outlineLvl w:val="1"/>"#, r#"<w:b/><w:sz w:val="26"/>"#),
        st("paragraph", "ListParagraph", "List Paragraph", nb, r#"<w:ind w:left="720"/>"#, ""),
        st("paragraph", "TOC1", "toc 1", nb, r#"<w:spacing w:after="60"/>"#, ""),
        st("paragraph", "Title", "Title", nb, r#"<w:jc w:val="center"/>"#, r#"<w:b/><w:sz w:val="40"/>"#),
        st("paragraph", "MucCap1", "Mục cấp 1", nb, r#"<w:numPr><w:ilvl w:val="0"/><w:numId w:val="5"/></w:numPr>"#, r#"<w:b/>"#),
        st("paragraph", "MucCap2", "Mục cấp 2", r#"<w:basedOn w:val="MucCap1"/>"#, r#"<w:numPr><w:ilvl w:val="1"/><w:numId w:val="5"/></w:numPr>"#, r#"<w:b w:val="0"/>"#),
        st("paragraph", "Quote", "Quote", nb, r#"<w:ind w:left="567" w:right="567"/>"#, r#"<w:i/><w:color w:val="404040"/>"#),
        st("paragraph", "Caption", "caption", r#"<w:basedOn w:val="Quote"/>"#, r#"<w:jc w:val="center"/><w:spacing w:after="200"/>"#, r#"<w:sz w:val="18"/>"#),
    )
}

const CT: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Default Extension="png" ContentType="image/png"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/><Override PartName="/word/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml"/><Override PartName="/word/settings.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.settings+xml"/><Override PartName="/word/numbering.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.numbering+xml"/><Override PartName="/word/footnotes.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.footnotes+xml"/><Override PartName="/word/endnotes.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.endnotes+xml"/><Override PartName="/word/comments.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.comments+xml"/><Override PartName="/word/header1.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.header+xml"/><Override PartName="/word/header2.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.header+xml"/><Override PartName="/word/header3.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.header+xml"/><Override PartName="/word/footer1.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.footer+xml"/><Override PartName="/word/footer2.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.footer+xml"/><Override PartName="/word/footer3.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.footer+xml"/></Types>"#;

fn package(doc: &Doc) -> Result<Vec<(String, Vec<u8>)>, String> {
    let rt = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
    let rels = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>"#;
    let mut doc_rels = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{rt}/styles" Target="styles.xml"/><Relationship Id="rId2" Type="{rt}/numbering" Target="numbering.xml"/><Relationship Id="rId3" Type="{rt}/footnotes" Target="footnotes.xml"/><Relationship Id="rId4" Type="{rt}/endnotes" Target="endnotes.xml"/><Relationship Id="rId5" Type="{rt}/comments" Target="comments.xml"/><Relationship Id="rId6" Type="{rt}/settings" Target="settings.xml"/><Relationship Id="rIdImg" Type="{rt}/image" Target="media/image1.png"/><Relationship Id="rIdLink" Type="{rt}/hyperlink" Target="https://example.com/" TargetMode="External"/>"#
    );
    for n in 1..=3 {
        doc_rels.push_str(&format!(r#"<Relationship Id="rIdH{n}" Type="{rt}/header" Target="header{n}.xml"/><Relationship Id="rIdF{n}" Type="{rt}/footer" Target="footer{n}.xml"/>"#));
    }
    doc_rels.push_str("</Relationships>");
    let settings = format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:settings xmlns:w="{W}"><w:zoom w:percent="100"/>{}</w:settings>"#, if doc.even { "<w:evenAndOddHeaders/>" } else { "" });
    let comments = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:comments xmlns:w="{W}">{}</w:comments>"#,
        (0..4).map(|i| format!(r#"<w:comment w:id="{i}" w:author="Phạm Minh Châu" w:date="2026-11-03T09:30:00Z" w:initials="PC"><w:p><w:r><w:annotationRef/></w:r><w:r><w:t>Ghi chú số {}: kiểm tra lại số liệu.</w:t></w:r></w:p></w:comment>"#, i + 1)).collect::<String>()
    );
    let field = |instr: &str| complex(&[instr], &["1"]);
    let cols = if doc.cols > 1 { format!(r#"<w:cols w:num="{}" w:space="567"/>"#, doc.cols) } else { String::new() };
    let title = if doc.title_pg { "<w:titlePg/>" } else { "" };
    let document = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document {NS}><w:body>{}<w:sectPr>{}<w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440" w:header="708" w:footer="708" w:gutter="0"/>{cols}{title}</w:sectPr></w:body></w:document>"#,
        doc.body,
        hf_refs()
    );
    let png = super::pictures::solid_png([40, 120, 200])?;
    let mut parts: Vec<(String, Vec<u8>)> = vec![
        ("[Content_Types].xml".into(), CT.as_bytes().to_vec()),
        ("_rels/.rels".into(), rels.as_bytes().to_vec()),
        ("word/_rels/document.xml.rels".into(), doc_rels.into_bytes()),
        ("word/styles.xml".into(), styles().into_bytes()),
        ("word/settings.xml".into(), settings.into_bytes()),
        ("word/numbering.xml".into(), numbering().into_bytes()),
        ("word/footnotes.xml".into(), notes_xml("footnotes", "footnote", &["Theo quy chế nội bộ số 15/QC-HL.", "Số liệu chưa kiểm toán, đơn vị: triệu đồng.", "Xem thêm tại trang web của công ty.", "Văn bản gốc do phòng Pháp chế lưu trữ."]).into_bytes()),
        ("word/endnotes.xml".into(), notes_xml("endnotes", "endnote", &["Nguồn: báo cáo nội bộ quý ba.", "Tham chiếu phụ lục A.", "Cập nhật ngày 20/11/2026."]).into_bytes()),
        ("word/comments.xml".into(), comments.into_bytes()),
        ("word/document.xml".into(), document.into_bytes()),
        ("word/media/image1.png".into(), png),
    ];
    for (n, kind) in [(1, "default"), (2, "first"), (3, "even")] {
        parts.push((format!("word/header{n}.xml"), hf_part("hdr", &format!("Công ty Hoàng Long, đầu trang {kind} "), &field(" PAGE ")).into_bytes()));
        parts.push((format!("word/footer{n}.xml"), hf_part("ftr", &format!("Chân trang {kind} trang "), &field(" PAGE ")).into_bytes()));
    }
    Ok(parts)
}

/// The document as a `.docx` at `path`.
pub(super) fn write_doc(doc: &Doc, path: &Path) -> Result<(), String> {
    let file = std::fs::File::create(path).map_err(|e| e.to_string())?;
    let mut zip = ZipWriter::new(file);
    let opts = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    for (name, body) in package(doc)? {
        zip.start_file(name, opts).map_err(|e| e.to_string())?;
        zip.write_all(&body).map_err(|e| e.to_string())?;
    }
    zip.finish().map_err(|e| e.to_string())?;
    Ok(())
}

/// Fixture kind `word-edit-<name>`, or None for any other kind.
pub fn word_edit_docx(kind: &str, path: &Path) -> Option<Result<(), String>> {
    let name = kind.strip_prefix("word-edit-")?;
    let doc = super::word_edit_docs::docs().into_iter().find(|d| d.name == name)?;
    Some(write_doc(&doc, path))
}

/// Every fixture kind of the corpus, in order.
pub fn word_edit_kinds() -> Vec<String> {
    super::word_edit_docs::docs().iter().map(|d| format!("word-edit-{}", d.name)).collect()
}

/// Writes the whole corpus into `dir` (created), one `<name>.docx` each.
pub fn write_corpus(dir: &Path) -> Result<Vec<std::path::PathBuf>, String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    super::word_edit_docs::docs()
        .iter()
        .map(|d| {
            let p = dir.join(format!("{}.docx", d.name));
            write_doc(d, &p).map(|()| p)
        })
        .collect()
}
