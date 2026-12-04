//! Each template builds, is well-formed, lays out on A4 with the Nghị định 30 margins, and
//! the pieces the format bar and the table-of-contents update rely on are present.

use super::{build, list, TemplateFields};
use crate::docx::owner_page::read_page;
use crate::docx::test_support::part_text;
use crate::docx::toc::update_toc;
use crate::docx_layout::{layout_docx, LayoutOptions};
use crate::text::FontLibrary;

fn fonts() -> &'static FontLibrary {
    static F: std::sync::OnceLock<FontLibrary> = std::sync::OnceLock::new();
    F.get_or_init(FontLibrary::bundled)
}

fn filled() -> TemplateFields {
    TemplateFields {
        org_name: Some("Công ty TNHH Ánh Dương".into()),
        doc_number: Some("12/CV-AD".into()),
        place: Some("Hà Nội".into()),
        date: Some("2026-11-14".into()),
        recipient: Some("Sở Kế hoạch và Đầu tư".into()),
        subject: Some("đề nghị gia hạn giấy phép & <thủ tục>".into()),
    }
}

/// Every paragraph's text, table cells included, one per line.
fn texts(bytes: &[u8]) -> String {
    let xml = part_text(bytes, "word/document.xml")
        .replace("</w:p>", "\n")
        .replace("<w:tab/>", "\t");
    let mut out = String::new();
    let mut in_tag = false;
    for c in xml.chars() {
        match c {
            '<' => in_tag = true,
            '>' => in_tag = false,
            c if !in_tag => out.push(c),
            _ => {}
        }
    }
    out.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&amp;", "&")
}

fn assert_well_formed(bytes: &[u8]) {
    let parts = crate::verifier::package::read_all(bytes).expect("a zip package");
    for (name, data) in &parts {
        if crate::verifier::wellformed::is_xml_part(name) {
            crate::verifier::wellformed::check(data).unwrap_or_else(|e| panic!("{name}: {e}"));
        }
    }
    let issues = crate::verifier::checks::structure_issues(&parts);
    assert!(issues.is_empty(), "structure issues: {issues:?}");
    crate::verifier::model_doc::load_docx(&parts).expect("the verifier opens it");
}

#[test]
fn the_list_has_the_four_templates() {
    let ids: Vec<_> = list().iter().map(|t| t.id).collect();
    assert_eq!(
        ids,
        ["cong-van", "hop-dong", "bien-ban", "thuyet-minh-bctc"]
    );
    assert!(build("nope", &TemplateFields::default()).is_err());
}

#[test]
fn every_template_is_well_formed_empty_and_filled() {
    for t in list() {
        for fields in [TemplateFields::default(), filled()] {
            let bytes = build(t.id, &fields).unwrap();
            assert_well_formed(&bytes);
        }
    }
}

#[test]
fn every_template_lays_out_on_a4_with_the_decree_margins() {
    for t in list() {
        let bytes = build(t.id, &filled()).unwrap();
        let paged = layout_docx(&bytes, fonts(), &LayoutOptions::default()).unwrap();
        assert!(!paged.pages.is_empty(), "{}", t.id);
        for p in &paged.pages {
            assert!((p.list.width - 595.3).abs() < 1.0, "{} width", t.id);
            assert!((p.list.height - 841.9).abs() < 1.0, "{} height", t.id);
        }
        let page = read_page(&bytes, None).unwrap().page;
        assert_eq!(page["size"], "A4", "{}", t.id);
        let m = &page["margins_mm"];
        let mm = |k: &str| m[k].as_f64().unwrap();
        assert!((mm("top") - 20.0).abs() < 0.1, "{} top", t.id);
        assert!((mm("bottom") - 20.0).abs() < 0.1, "{} bottom", t.id);
        assert!((mm("left") - 30.0).abs() < 0.1, "{} left", t.id);
        assert!((mm("right") - 15.0).abs() < 0.1, "{} right", t.id);
    }
}

#[test]
fn placeholders_stand_in_for_empty_fields_and_values_are_escaped() {
    let empty = texts(&build("cong-van", &TemplateFields::default()).unwrap());
    assert!(empty.contains("[Tên cơ quan]") || empty.contains("[TÊN CƠ QUAN]"));
    assert!(empty.contains("ngày … tháng … năm …"));
    let full = texts(&build("cong-van", &filled()).unwrap());
    assert!(full.contains("Hà Nội, ngày 14 tháng 11 năm 2026"));
    assert!(full.contains("đề nghị gia hạn giấy phép & <thủ tục>"));
    assert!(full.contains("CÔNG TY TNHH ÁNH DƯƠNG"));
}

#[test]
fn cong_van_has_the_header_table_and_the_national_motto() {
    let bytes = build("cong-van", &filled()).unwrap();
    let doc = part_text(&bytes, "word/document.xml");
    // The two-column header table comes first in the body.
    let first_tbl = doc.find("<w:tbl>").unwrap();
    assert!(
        doc[..first_tbl].matches("<w:p>").count() == 0,
        "table leads"
    );
    assert!(doc.contains("<w:gridCol w:w=\"4200\"/>"));
    let t = texts(&bytes);
    assert!(t.contains("CỘNG HÒA XÃ HỘI CHỦ NGHĨA VIỆT NAM"));
    assert!(t.contains("Độc lập - Tự do - Hạnh phúc"));
    assert!(t.contains("Số: 12/CV-AD"));
    assert!(t.contains("V/v đề nghị"));
    assert!(t.contains("Kính gửi: Sở Kế hoạch và Đầu tư"));
    assert!(t.contains("Nơi nhận:"));
    assert!(t.contains("Lưu: VT"));
    assert!(
        doc.contains("w:bottom w:val=\"single\""),
        "the rule under the motto"
    );
    // Times New Roman, 13 pt body.
    let styles = part_text(&bytes, "word/styles.xml");
    assert!(styles.contains("Times New Roman") && styles.contains("<w:sz w:val=\"26\"/>"));
}

#[test]
fn contract_and_minutes_have_their_structure() {
    let t = texts(&build("hop-dong", &filled()).unwrap());
    for s in [
        "CỘNG HÒA XÃ HỘI CHỦ NGHĨA VIỆT NAM",
        "HỢP ĐỒNG DỊCH VỤ",
        "Căn cứ",
        "BÊN A",
        "BÊN B",
        "Điều 1.",
        "Điều 9.",
        "ĐẠI DIỆN BÊN A",
    ] {
        assert!(t.contains(s), "contract lacks {s}");
    }
    let t = texts(&build("bien-ban", &filled()).unwrap());
    for s in [
        "BIÊN BẢN HỌP",
        "Thời gian:",
        "Địa điểm:",
        "Thành phần tham dự:",
        "Kết luận",
        "THƯ KÝ",
        "CHỦ TRÌ",
    ] {
        assert!(t.contains(s), "minutes lack {s}");
    }
}

#[test]
fn headings_use_real_word_styles() {
    let bytes = build("thuyet-minh-bctc", &filled()).unwrap();
    let styles = part_text(&bytes, "word/styles.xml");
    for id in [
        "Normal", "Heading1", "Heading2", "Heading3", "Title", "Caption", "TOC1", "TOC2", "TOC3",
    ] {
        assert!(styles.contains(&format!("w:styleId=\"{id}\"")), "{id}");
    }
    let paged = layout_docx(&bytes, fonts(), &LayoutOptions::default()).unwrap();
    assert!(paged.headings.iter().filter(|h| h.level == 1).count() >= 7);
}

#[test]
fn thuyet_minh_has_a_toc_the_update_fills_and_an_amount_table() {
    let bytes = build("thuyet-minh-bctc", &filled()).unwrap();
    let doc = part_text(&bytes, "word/document.xml");
    assert!(doc.contains("TOC \\o \"1-3\""));
    assert!(doc.contains("<w:jc w:val=\"right\"/>"));
    let t = texts(&bytes);
    assert!(t.contains("1,875,000,000"));
    assert!(t.contains("năm 2026"));
    for roman in ["I.", "II.", "III.", "IV.", "V.", "VI.", "VII."] {
        assert!(t.contains(&format!("{roman} ")), "{roman}");
    }
    let (edited, n) = update_toc(&bytes, fonts(), &LayoutOptions::default()).unwrap();
    assert_eq!(n, 1);
    assert_well_formed(&edited.bytes);
    let out = texts(&edited.bytes);
    assert!(out.contains("I. Đặc điểm hoạt động của doanh nghiệp\t"));
    assert!(out.contains("VII. Những thông tin khác\t"));
    assert!(!out.contains("Cập nhật mục lục để hiện các mục."));
}
