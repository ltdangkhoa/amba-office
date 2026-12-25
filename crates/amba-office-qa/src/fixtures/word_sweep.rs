//! The Word typing stress corpus of the `w3-type-sweep` QA scenario: one paragraph per
//! real-world construct (fields, content controls, links, markers, notes, tracked changes,
//! special run content, drawings, math, ruby, bidi, empty and section-break paragraphs,
//! tables, lists, long and decomposed Vietnamese text, Word's `rsid` attributes), each with
//! text before and after it. Every construct paragraph starts with its label `[Kxx] ` and
//! reads `[Kxx] Trước nghiêng <construct> sau cùng.` ("nghiêng" in its own italic run), so the
//! sweep finds it and knows where the construct sits. Made-up text only.

use std::io::Write;
use std::path::Path;

use zip::write::SimpleFileOptions;
use zip::ZipWriter;

pub(super) const W: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
pub(super) const NS: &str = r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:pic="http://schemas.openxmlformats.org/drawingml/2006/picture" xmlns:wps="http://schemas.microsoft.com/office/word/2010/wordprocessingShape" xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006" xmlns:v="urn:schemas-microsoft-com:vml" xmlns:m="http://schemas.openxmlformats.org/officeDocument/2006/math" xmlns:w14="http://schemas.microsoft.com/office/word/2010/wordml" mc:Ignorable="w14""#;

/// `[Kxx] Trước ` + italic `nghiêng ` + `construct` + ` sau cùng.`, with `ppr` first.
fn kp(label: &str, ppr: &str, construct: &str) -> String {
    format!(
        r#"<w:p>{ppr}<w:r><w:t xml:space="preserve">[{label}] Trước </w:t></w:r><w:r><w:rPr><w:i/></w:rPr><w:t xml:space="preserve">nghiêng </w:t></w:r>{construct}<w:r><w:t xml:space="preserve"> sau cùng.</w:t></w:r></w:p>"#
    )
}

pub(super) fn run(text: &str) -> String {
    format!(r#"<w:r><w:t xml:space="preserve">{text}</w:t></w:r>"#)
}

/// A complex field: begin, instruction (in `instr` pieces, one run each), separate, result
/// runs, end.
pub(super) fn complex(instr: &[&str], result: &[&str]) -> String {
    let mut s = String::from(r#"<w:r><w:fldChar w:fldCharType="begin"/></w:r>"#);
    for i in instr {
        s.push_str(&format!(
            r#"<w:r><w:instrText xml:space="preserve">{i}</w:instrText></w:r>"#
        ));
    }
    s.push_str(r#"<w:r><w:fldChar w:fldCharType="separate"/></w:r>"#);
    for r in result {
        s.push_str(&run(r));
    }
    s.push_str(r#"<w:r><w:fldChar w:fldCharType="end"/></w:r>"#);
    s
}

pub(super) fn tc(inner: &str, tcpr: &str) -> String {
    format!(r#"<w:tc><w:tcPr><w:tcW w:w="4500" w:type="dxa"/>{tcpr}</w:tcPr>{inner}</w:tc>"#)
}

pub(super) fn tbl(cols: usize, rows: &[String]) -> String {
    let grid: String = (0..cols).map(|_| r#"<w:gridCol w:w="4500"/>"#).collect();
    let rows: String = rows.iter().map(|r| format!("<w:tr>{r}</w:tr>")).collect();
    format!(
        r#"<w:tbl><w:tblPr><w:tblW w:w="0" w:type="auto"/><w:tblBorders><w:top w:val="single" w:sz="4" w:space="0" w:color="auto"/><w:left w:val="single" w:sz="4" w:space="0" w:color="auto"/><w:bottom w:val="single" w:sz="4" w:space="0" w:color="auto"/><w:right w:val="single" w:sz="4" w:space="0" w:color="auto"/><w:insideH w:val="single" w:sz="4" w:space="0" w:color="auto"/><w:insideV w:val="single" w:sz="4" w:space="0" w:color="auto"/></w:tblBorders></w:tblPr><w:tblGrid>{grid}</w:tblGrid>{rows}</w:tbl>"#
    )
}

pub(super) fn plain(text: &str) -> String {
    format!("<w:p>{}</w:p>", run(text))
}

pub(super) const INLINE_PIC: &str = r#"<w:r><w:drawing><wp:inline distT="0" distB="0" distL="0" distR="0"><wp:extent cx="457200" cy="457200"/><wp:docPr id="31" name="Ảnh 1"/><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/picture"><pic:pic><pic:nvPicPr><pic:cNvPr id="31" name="anh.png"/><pic:cNvPicPr/></pic:nvPicPr><pic:blipFill><a:blip r:embed="rIdImg"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill><pic:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="457200" cy="457200"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></pic:spPr></pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing></w:r>"#;

pub(super) fn anchored_box(id: u32, text: &str) -> String {
    format!(
        r#"<wp:anchor distT="0" distB="0" distL="114300" distR="114300" simplePos="0" relativeHeight="{id}" behindDoc="0" locked="0" layoutInCell="1" allowOverlap="1"><wp:simplePos x="0" y="0"/><wp:positionH relativeFrom="margin"><wp:posOffset>4000000</wp:posOffset></wp:positionH><wp:positionV relativeFrom="paragraph"><wp:posOffset>0</wp:posOffset></wp:positionV><wp:extent cx="1500000" cy="400000"/><wp:wrapSquare wrapText="bothSides"/><wp:docPr id="{id}" name="Hộp {id}"/><a:graphic><a:graphicData uri="http://schemas.microsoft.com/office/word/2010/wordprocessingShape"><wps:wsp><wps:spPr><a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:solidFill><a:srgbClr val="FFF2CC"/></a:solidFill></wps:spPr><wps:txbx><w:txbxContent>{}</w:txbxContent></wps:txbx><wps:bodyPr/></wps:wsp></a:graphicData></a:graphic></wp:anchor>"#,
        plain(text)
    )
}

/// The construct paragraphs (and tables) of the sweep document, in order.
fn body() -> String {
    let mut b = String::new();
    b.push_str(&plain("Tài liệu kiểm tra gõ chữ: mỗi đoạn một cấu trúc."));
    // Fields.
    b.push_str(&kp(
        "K01",
        "",
        &format!(
            r#"<w:fldSimple w:instr=" PAGE ">{}</w:fldSimple>"#,
            run("1")
        ),
    ));
    b.push_str(&kp(
        "K02",
        "",
        &format!(
            r#"<w:fldSimple w:instr=" DATE \@ &quot;d/M/yyyy&quot; ">{}</w:fldSimple>"#,
            run("19/11/2026")
        ),
    ));
    b.push_str(&kp(
        "K03",
        "",
        &complex(&[r#" HYPERLINK "https://example.com/" "#], &["trang chủ"]),
    ));
    b.push_str(&kp("K04", "", &complex(&[" REF _Ref1 \\h "], &["Mục 2"])));
    b.push_str(&kp(
        "K05",
        "",
        &complex(&[" PA", "GE \\* MERGEFORMAT "], &["1", "2"]),
    ));
    b.push_str(&kp(
        "K06",
        "",
        &complex(&[r#" DATE \@ "dd/MM/yyyy" "#], &["19/11/2026"]),
    ));
    b.push_str(&kp(
        "K07",
        "",
        &format!(
            r#"<w:hyperlink w:anchor="_Toc1" w:history="1">{}<w:r><w:tab/></w:r>{}</w:hyperlink>"#,
            run("Mục lục một"),
            complex(&[" PAGEREF _Toc1 \\h "], &["3"])
        ),
    ));
    // Content controls.
    b.push_str(&kp("K08", "", &format!(r#"<w:sdt><w:sdtPr><w:alias w:val="Tên"/><w:id w:val="801"/><w:text/></w:sdtPr><w:sdtContent>{}</w:sdtContent></w:sdt>"#, run("Nguyễn Văn A"))));
    b.push_str(&kp("K09", "", &format!(r#"<w:sdt><w:sdtPr><w:id w:val="901"/></w:sdtPr><w:sdtContent>{}</w:sdtContent></w:sdt>"#, run("nội dung giàu"))));
    b.push_str(&kp("K10", "", &format!(r#"<w:sdt><w:sdtPr><w:id w:val="1001"/><w:dropDownList><w:listItem w:displayText="Có" w:value="1"/><w:listItem w:displayText="Không" w:value="2"/></w:dropDownList></w:sdtPr><w:sdtContent>{}</w:sdtContent></w:sdt>"#, run("Có"))));
    b.push_str(&format!(
        r#"<w:sdt><w:sdtPr><w:id w:val="1101"/></w:sdtPr><w:sdtContent>{}</w:sdtContent></w:sdt>"#,
        kp("K11", "", "")
    ));
    b.push_str(&tbl(
        2,
        &[
            tc(&format!(r#"<w:sdt><w:sdtPr><w:id w:val="1201"/></w:sdtPr><w:sdtContent>{}</w:sdtContent></w:sdt>"#, kp("K12", "", "")), "")
                + &tc(&kp("K13", "", &format!(r#"<w:sdt><w:sdtPr><w:id w:val="1301"/><w:text/></w:sdtPr><w:sdtContent>{}</w:sdtContent></w:sdt>"#, run("ô điều khiển"))), ""),
        ],
    ));
    // Links, smart tags, custom XML.
    b.push_str(&kp("K14", "", r#"<w:hyperlink r:id="rIdLink" w:history="1"><w:r><w:rPr><w:rStyle w:val="Hyperlink"/></w:rPr><w:t>liên kết ngoài</w:t></w:r></w:hyperlink>"#));
    b.push_str(&kp("K15", "", r#"<w:hyperlink w:anchor="dich" w:history="1"><w:r><w:rPr><w:rStyle w:val="Hyperlink"/></w:rPr><w:t>liên kết trong</w:t></w:r></w:hyperlink>"#));
    b.push_str(&kp("K16", "", &format!(r#"<w:smartTag w:uri="urn:schemas-microsoft-com:office:smarttags" w:element="place">{}</w:smartTag>"#, run("Hà Nội"))));
    b.push_str(&kp(
        "K17",
        "",
        &format!(
            r#"<w:customXml w:uri="urn:amba:qa" w:element="ten">{}</w:customXml>"#,
            run("dữ liệu riêng")
        ),
    ));
    // Markers.
    b.push_str(&kp(
        "K18",
        "",
        &format!(
            r#"<w:bookmarkStart w:id="1" w:name="dich"/>{}<w:bookmarkEnd w:id="1"/>"#,
            run("đánh dấu")
        ),
    ));
    b.push_str(&kp(
        "K19",
        "",
        &format!(
            r#"<w:proofErr w:type="spellStart"/>{}<w:proofErr w:type="spellEnd"/>"#,
            run("chínhtả")
        ),
    ));
    b.push_str(&kp(
        "K20",
        "",
        &format!(
            r#"<w:permStart w:id="2" w:edGrp="everyone"/>{}<w:permEnd w:id="2"/>"#,
            run("vùng sửa")
        ),
    ));
    b.push_str(&kp("K21", "", &format!(r#"<w:commentRangeStart w:id="0"/>{}<w:commentRangeEnd w:id="0"/><w:r><w:commentReference w:id="0"/></w:r>"#, run("có ghi chú"))));
    b.push_str(&kp("K22", "", r#"<w:r><w:rPr><w:vertAlign w:val="superscript"/></w:rPr><w:footnoteReference w:id="1"/></w:r>"#));
    b.push_str(&kp("K23", "", r#"<w:r><w:rPr><w:vertAlign w:val="superscript"/></w:rPr><w:endnoteReference w:id="1"/></w:r>"#));
    // Tracked changes.
    b.push_str(&kp(
        "K24",
        "",
        &format!(
            r#"<w:ins w:id="41" w:author="QA" w:date="2026-11-01T00:00:00Z">{}</w:ins>"#,
            run("chữ chèn")
        ),
    ));
    b.push_str(&kp("K25", "", r#"<w:del w:id="42" w:author="QA" w:date="2026-11-01T00:00:00Z"><w:r><w:delText>chữ xoá</w:delText></w:r></w:del>"#));
    b.push_str(&kp("K26", "", r#"<w:moveFromRangeStart w:id="43" w:author="QA" w:date="2026-11-01T00:00:00Z" w:name="mv1"/><w:moveFrom w:id="44" w:author="QA" w:date="2026-11-01T00:00:00Z"><w:r><w:t>chuyển đi</w:t></w:r></w:moveFrom><w:moveFromRangeEnd w:id="43"/><w:moveToRangeStart w:id="45" w:author="QA" w:date="2026-11-01T00:00:00Z" w:name="mv1"/><w:moveTo w:id="46" w:author="QA" w:date="2026-11-01T00:00:00Z"><w:r><w:t>chuyển đi</w:t></w:r></w:moveTo><w:moveToRangeEnd w:id="45"/>"#));
    b.push_str(&kp("K27", "", r#"<w:r><w:rPr><w:b/><w:rPrChange w:id="47" w:author="QA" w:date="2026-11-01T00:00:00Z"><w:rPr/></w:rPrChange></w:rPr><w:t>đổi định dạng</w:t></w:r>"#));
    b.push_str(&kp("K28", r#"<w:pPr><w:jc w:val="center"/><w:pPrChange w:id="48" w:author="QA" w:date="2026-11-01T00:00:00Z"><w:pPr/></w:pPrChange></w:pPr>"#, &run("đoạn đổi")));
    // Special run content.
    b.push_str(&kp(
        "K29",
        "",
        &format!("<w:r><w:tab/></w:r>{}", run("sau tab")),
    ));
    b.push_str(&kp(
        "K30",
        "",
        &format!("<w:r><w:br/></w:r>{}", run("dòng mới")),
    ));
    b.push_str(&kp(
        "K31",
        "",
        &format!("<w:r><w:cr/></w:r>{}", run("dòng cr")),
    ));
    b.push_str(&kp(
        "K32",
        "",
        r#"<w:r><w:t>siêu</w:t><w:softHyphen/><w:t>dài</w:t></w:r>"#,
    ));
    b.push_str(&kp(
        "K33",
        "",
        r#"<w:r><w:t>Hà</w:t><w:noBreakHyphen/><w:t>Nội</w:t></w:r>"#,
    ));
    b.push_str(&kp(
        "K34",
        "",
        r#"<w:r><w:sym w:font="Wingdings" w:char="F0FC"/></w:r>"#,
    ));
    b.push_str(&kp(
        "K35",
        "",
        r#"<w:r><w:ptab w:relativeTo="margin" w:alignment="center" w:leader="none"/></w:r>"#,
    ));
    // Drawings.
    b.push_str(&kp("K36", "", INLINE_PIC));
    b.push_str(&kp(
        "K37",
        "",
        &format!(
            "<w:r><w:drawing>{}</w:drawing></w:r>",
            anchored_box(37, "[K38] Chữ trong hộp")
        ),
    ));
    b.push_str(&kp(
        "K39",
        "",
        &format!(
            r#"<w:r><mc:AlternateContent><mc:Choice Requires="wps"><w:drawing>{}</w:drawing></mc:Choice><mc:Fallback><w:pict><v:rect style="width:118pt;height:31pt"/></w:pict></mc:Fallback></mc:AlternateContent></w:r>"#,
            anchored_box(39, "Hộp thay thế")
        ),
    ));
    // Math, ruby, bidi.
    b.push_str(&kp(
        "K40",
        "",
        r#"<m:oMath><m:r><m:t>x=1</m:t></m:r></m:oMath>"#,
    ));
    b.push_str(&kp("K41", "", r#"<w:r><w:ruby><w:rubyPr><w:rubyAlign w:val="center"/><w:hps w:val="12"/><w:hpsRaise w:val="22"/><w:hpsBaseText w:val="24"/><w:lid w:val="ja-JP"/></w:rubyPr><w:rt><w:r><w:t>かん</w:t></w:r></w:rt><w:rubyBase><w:r><w:t>漢</w:t></w:r></w:rubyBase></w:ruby></w:r>"#));
    b.push_str(&kp(
        "K42",
        "",
        r#"<w:dir w:val="rtl"><w:r><w:rPr><w:rtl/></w:rPr><w:t>שלום</w:t></w:r></w:dir>"#,
    ));
    b.push_str(&kp(
        "K43",
        "",
        r#"<w:bdo w:val="rtl"><w:r><w:t>abc</w:t></w:r></w:bdo>"#,
    ));
    // Empty, page-break-only and section-break paragraphs.
    b.push_str(&plain("[K44] Đoạn trước đoạn rỗng."));
    b.push_str(r#"<w:p><w:pPr><w:spacing w:after="120"/></w:pPr></w:p>"#);
    b.push_str(&plain("[K45] Đoạn trước đoạn chỉ có dấu ngắt trang đã vẽ."));
    b.push_str(r#"<w:p><w:r><w:lastRenderedPageBreak/></w:r></w:p>"#);
    b.push_str(&kp(
        "K46",
        r#"<w:pPr><w:sectPr><w:type w:val="continuous"/><w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440" w:header="708" w:footer="708" w:gutter="0"/></w:sectPr></w:pPr>"#,
        &run("ngắt mục"),
    ));
    // Tables: nested, vertical merge.
    let inner = tbl(1, &[tc(&kp("K47", "", &run("bảng lồng")), "")]);
    b.push_str(&tbl(1, &[tc(&format!("{inner}<w:p/>"), "")]));
    b.push_str(&plain("Giữa hai bảng."));
    b.push_str(&tbl(
        2,
        &[
            tc(
                &kp("K48", "", &run("ô gộp dọc")),
                r#"<w:vMerge w:val="restart"/>"#,
            ) + &tc(&plain("Ô phải một"), ""),
            tc("<w:p/>", "<w:vMerge/>") + &tc(&plain("Ô phải hai"), ""),
        ],
    ));
    // List, long, decomposed Vietnamese, Word's rsid attributes, hidden text.
    b.push_str(&kp("K49", r#"<w:pPr><w:pStyle w:val="ListParagraph"/><w:numPr><w:ilvl w:val="0"/><w:numId w:val="1"/></w:numPr></w:pPr>"#, &run("mục danh sách")));
    let long = "Câu rất dài để kiểm tra đoạn văn nhiều dòng. ".repeat(60);
    b.push_str(&kp("K50", "", &run(long.trim_end())));
    b.push_str(&kp(
        "K51",
        "",
        &run("Tie\u{0302}\u{0301}ng Vie\u{0323}\u{0302}t to\u{0302}\u{0309} ho\u{031B}\u{0323}p"),
    ));
    b.push_str(r#"<w:p w14:paraId="1A2B3C4D" w14:textId="77777777" w:rsidR="00A1B2C3" w:rsidRDefault="00D4E5F6" w:rsidP="00A1B2C3"><w:pPr><w:rPr><w:rFonts w:ascii="Arial" w:hAnsi="Arial"/></w:rPr></w:pPr><w:r w:rsidRPr="00A1B2C3"><w:rPr><w:rFonts w:ascii="Arial" w:hAnsi="Arial"/></w:rPr><w:t xml:space="preserve">[K52] Trước </w:t></w:r><w:r w:rsidR="00D4E5F6"><w:rPr><w:rFonts w:ascii="Arial" w:hAnsi="Arial"/><w:i/></w:rPr><w:t xml:space="preserve">nghiêng </w:t></w:r><w:proofErr w:type="gramStart"/><w:r w:rsidR="00E7F8A9"><w:rPr><w:rFonts w:ascii="Arial" w:hAnsi="Arial"/></w:rPr><w:t>chữ Word</w:t></w:r><w:proofErr w:type="gramEnd"/><w:r w:rsidR="00E7F8A9"><w:rPr><w:rFonts w:ascii="Arial" w:hAnsi="Arial"/></w:rPr><w:t xml:space="preserve"> sau cùng.</w:t></w:r></w:p>"#);
    b.push_str(&kp(
        "K53",
        "",
        r#"<w:r><w:rPr><w:vanish/></w:rPr><w:t>chữ ẩn</w:t></w:r>"#,
    ));
    // A field nested in another field's instruction (IF around a MERGEFIELD).
    b.push_str(&kp(
        "K54",
        "",
        &format!(
            r#"<w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve"> IF </w:instrText></w:r>{}<w:r><w:instrText xml:space="preserve"> = "" "trống" "có" </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r>{}<w:r><w:fldChar w:fldCharType="end"/></w:r>"#,
            complex(&[" MERGEFIELD Ten "], &["«Ten»"]),
            run("có")
        ),
    ));
    b.push_str(&plain("Đoạn cuối của tài liệu."));
    b
}

fn header_footer(root: &str, text: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:{root} {NS}>{}</w:{root}>"#,
        kp(text, "", &complex(&[" PAGE "], &["1"]))
    )
}

fn notes(root: &str, item: &str, text: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:{root} xmlns:w="{W}"><w:{item} w:type="separator" w:id="-1"><w:p><w:r><w:separator/></w:r></w:p></w:{item}><w:{item} w:type="continuationSeparator" w:id="0"><w:p><w:r><w:continuationSeparator/></w:r></w:p></w:{item}><w:{item} w:id="1"><w:p><w:r><w:rPr><w:vertAlign w:val="superscript"/></w:rPr><w:{item}Ref/></w:r><w:r><w:t xml:space="preserve"> {text}</w:t></w:r></w:p></w:{item}></w:{root}>"#
    )
}

fn package() -> Result<Vec<(&'static str, Vec<u8>)>, String> {
    let ct = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Default Extension="png" ContentType="image/png"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/><Override PartName="/word/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml"/><Override PartName="/word/numbering.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.numbering+xml"/><Override PartName="/word/footnotes.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.footnotes+xml"/><Override PartName="/word/endnotes.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.endnotes+xml"/><Override PartName="/word/comments.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.comments+xml"/><Override PartName="/word/header1.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.header+xml"/><Override PartName="/word/footer1.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.footer+xml"/></Types>"#;
    let rels = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>"#;
    let rt = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
    let doc_rels = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{rt}/styles" Target="styles.xml"/><Relationship Id="rId2" Type="{rt}/numbering" Target="numbering.xml"/><Relationship Id="rId3" Type="{rt}/footnotes" Target="footnotes.xml"/><Relationship Id="rId4" Type="{rt}/endnotes" Target="endnotes.xml"/><Relationship Id="rId5" Type="{rt}/comments" Target="comments.xml"/><Relationship Id="rIdHdr" Type="{rt}/header" Target="header1.xml"/><Relationship Id="rIdFtr" Type="{rt}/footer" Target="footer1.xml"/><Relationship Id="rIdImg" Type="{rt}/image" Target="media/image1.png"/><Relationship Id="rIdLink" Type="{rt}/hyperlink" Target="https://example.com/" TargetMode="External"/></Relationships>"#
    );
    let styles = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:styles xmlns:w="{W}"><w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:ascii="Arial" w:hAnsi="Arial" w:cs="Arial"/><w:sz w:val="22"/></w:rPr></w:rPrDefault><w:pPrDefault><w:pPr><w:spacing w:after="120" w:line="259" w:lineRule="auto"/></w:pPr></w:pPrDefault></w:docDefaults><w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/><w:qFormat/></w:style><w:style w:type="paragraph" w:styleId="ListParagraph"><w:name w:val="List Paragraph"/><w:basedOn w:val="Normal"/><w:pPr><w:ind w:left="720"/></w:pPr></w:style><w:style w:type="character" w:default="1" w:styleId="DefaultParagraphFont"><w:name w:val="Default Paragraph Font"/></w:style><w:style w:type="character" w:styleId="Hyperlink"><w:name w:val="Hyperlink"/><w:rPr><w:color w:val="0563C1"/><w:u w:val="single"/></w:rPr></w:style><w:style w:type="table" w:default="1" w:styleId="TableNormal"><w:name w:val="Normal Table"/><w:tblPr><w:tblCellMar><w:left w:w="108" w:type="dxa"/><w:right w:w="108" w:type="dxa"/></w:tblCellMar></w:tblPr></w:style></w:styles>"#
    );
    let numbering = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:numbering xmlns:w="{W}"><w:abstractNum w:abstractNumId="0"><w:multiLevelType w:val="hybridMultilevel"/><w:lvl w:ilvl="0"><w:start w:val="1"/><w:numFmt w:val="decimal"/><w:lvlText w:val="%1."/><w:lvlJc w:val="left"/><w:pPr><w:ind w:left="720" w:hanging="360"/></w:pPr></w:lvl></w:abstractNum><w:num w:numId="1"><w:abstractNumId w:val="0"/></w:num></w:numbering>"#
    );
    let comments = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:comments xmlns:w="{W}"><w:comment w:id="0" w:author="QA" w:date="2026-11-01T00:00:00Z" w:initials="Q"><w:p><w:r><w:annotationRef/></w:r><w:r><w:t>Một ghi chú.</w:t></w:r></w:p></w:comment></w:comments>"#
    );
    let document = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document {NS}><w:body>{}<w:sectPr><w:headerReference w:type="default" r:id="rIdHdr"/><w:footerReference w:type="default" r:id="rIdFtr"/><w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440" w:header="708" w:footer="708" w:gutter="0"/></w:sectPr></w:body></w:document>"#,
        body()
    );
    let png = super::pictures::solid_png([200, 60, 60])?;
    Ok(vec![
        ("[Content_Types].xml", ct.as_bytes().to_vec()),
        ("_rels/.rels", rels.as_bytes().to_vec()),
        ("word/_rels/document.xml.rels", doc_rels.into_bytes()),
        ("word/styles.xml", styles.into_bytes()),
        ("word/numbering.xml", numbering.into_bytes()),
        (
            "word/footnotes.xml",
            notes("footnotes", "footnote", "Chú thích cuối trang.").into_bytes(),
        ),
        (
            "word/endnotes.xml",
            notes("endnotes", "endnote", "Chú thích cuối bài.").into_bytes(),
        ),
        ("word/comments.xml", comments.into_bytes()),
        ("word/header1.xml", header_footer("hdr", "H01").into_bytes()),
        ("word/footer1.xml", header_footer("ftr", "F01").into_bytes()),
        ("word/document.xml", document.into_bytes()),
        ("word/media/image1.png", png),
    ])
}

/// The sweep corpus at `path`.
pub fn word_sweep_docx(path: &Path) -> Result<(), String> {
    let file = std::fs::File::create(path).map_err(|e| e.to_string())?;
    let mut zip = ZipWriter::new(file);
    let opts = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    for (name, body) in package()? {
        zip.start_file(name, opts).map_err(|e| e.to_string())?;
        zip.write_all(&body).map_err(|e| e.to_string())?;
    }
    zip.finish().map_err(|e| e.to_string())?;
    Ok(())
}
