//! Rule tests on minimal in-memory packages with the face-free [`ApproxMetrics`]. The
//! labelled spike variants (neutral deck/doc, Velis, Common Paper NDA) run in the app with
//! the bundled Noto Sans (`src-tauri/src/office/layout/tests.rs`).

use super::*;
use std::collections::BTreeMap;

const NS: &str = r#"xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main""#;
const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

fn rels(items: &[(&str, &str)]) -> Vec<u8> {
    let r: String = items
        .iter()
        .enumerate()
        .map(|(i, (t, tg))| {
            format!(
                r#"<Relationship Id="rId{}" Type="{REL}/{t}" Target="{tg}"/>"#,
                i + 1
            )
        })
        .collect();
    format!(r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{r}</Relationships>"#).into_bytes()
}

/// A 960×540 pt deck with one slide holding `shapes`; the layout has a body placeholder
/// (idx 1) at (50,100) 860×380 pt with `fit` (e.g. `<a:normAutofit/>`), body text 20 pt.
fn deck(shapes: &str, fit: &str) -> BTreeMap<String, Vec<u8>> {
    let mut p = BTreeMap::new();
    p.insert("ppt/presentation.xml".into(), format!(r#"<p:presentation {NS}><p:sldIdLst><p:sldId id="256" r:id="rId1"/></p:sldIdLst><p:sldSz cx="12192000" cy="6858000"/></p:presentation>"#).into_bytes());
    p.insert(
        "ppt/_rels/presentation.xml.rels".into(),
        rels(&[("slide", "slides/slide1.xml")]),
    );
    p.insert(
        "ppt/slides/slide1.xml".into(),
        format!(r#"<p:sld {NS}><p:cSld><p:spTree>{shapes}</p:spTree></p:cSld></p:sld>"#)
            .into_bytes(),
    );
    p.insert(
        "ppt/slides/_rels/slide1.xml.rels".into(),
        rels(&[("slideLayout", "../slideLayouts/slideLayout1.xml")]),
    );
    let body = format!(
        r#"<p:sp><p:nvSpPr><p:cNvPr id="3" name="Content"/><p:cNvSpPr/><p:nvPr><p:ph idx="1"/></p:nvPr></p:nvSpPr><p:spPr><a:xfrm><a:off x="635000" y="1270000"/><a:ext cx="10922000" cy="4826000"/></a:xfrm></p:spPr><p:txBody><a:bodyPr>{fit}</a:bodyPr><a:lstStyle/><a:p/></p:txBody></p:sp>"#
    );
    p.insert(
        "ppt/slideLayouts/slideLayout1.xml".into(),
        format!(r#"<p:sldLayout {NS}><p:cSld><p:spTree>{body}</p:spTree></p:cSld></p:sldLayout>"#)
            .into_bytes(),
    );
    p.insert(
        "ppt/slideLayouts/_rels/slideLayout1.xml.rels".into(),
        rels(&[("slideMaster", "../slideMasters/slideMaster1.xml")]),
    );
    p.insert(
        "ppt/slideMasters/slideMaster1.xml".into(),
        format!(r#"<p:sldMaster {NS}><p:cSld><p:spTree/></p:cSld><p:txStyles><p:titleStyle><a:lvl1pPr><a:defRPr sz="4000"/></a:lvl1pPr></p:titleStyle><p:bodyStyle><a:lvl1pPr marL="0"><a:defRPr sz="2000"/></a:lvl1pPr></p:bodyStyle><p:otherStyle/></p:txStyles></p:sldMaster>"#).into_bytes(),
    );
    p
}

fn body_ph(paras: &[String], body_pr: &str) -> String {
    let ps: String = paras
        .iter()
        .map(|t| format!("<a:p><a:r><a:rPr lang=\"en-US\"/><a:t>{t}</a:t></a:r></a:p>"))
        .collect();
    format!(
        r#"<p:sp><p:nvSpPr><p:cNvPr id="3" name="Content"/><p:cNvSpPr/><p:nvPr><p:ph idx="1"/></p:nvPr></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr>{body_pr}</a:bodyPr><a:lstStyle/>{ps}</p:txBody></p:sp>"#
    )
}

fn textbox(id: u32, x_pt: i64, y_pt: i64, w_pt: i64, h_pt: i64, text: &str, sz: u32) -> String {
    let e = 12700;
    format!(
        r#"<p:sp><p:nvSpPr><p:cNvPr id="{id}" name="TextBox {id}"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="{}" y="{}"/><a:ext cx="{}" cy="{}"/></a:xfrm></p:spPr><p:txBody><a:bodyPr wrap="square"><a:noAutofit/></a:bodyPr><a:lstStyle/><a:p><a:r><a:rPr lang="en-US" sz="{sz}"/><a:t>{text}</a:t></a:r></a:p></p:txBody></p:sp>"#,
        x_pt * e,
        y_pt * e,
        w_pt * e,
        h_pt * e
    )
}

fn bullets(n: usize) -> Vec<String> {
    (0..n)
        .map(|i| {
            format!("Point {i}: revenue grew in the northern region after the new pricing model")
        })
        .collect()
}

fn subs(r: &PptxReport) -> Vec<&'static str> {
    r.findings.iter().map(|f| f.sub).collect()
}

#[test]
fn a_body_that_fits_has_no_findings_and_an_estimate() {
    let r = check_pptx(
        &deck(&body_ph(&bullets(5), ""), "<a:normAutofit/>"),
        &ApproxMetrics,
    );
    assert!(r.findings.is_empty(), "{:?}", r.findings);
    let s = &r.shapes[0];
    assert!(
        s.fits && s.overflow_pt == 0.0 && s.autofit == "normAutofit",
        "{s:?}"
    );
    assert_eq!(s.min_font_pt, Some(20.0));
    assert!(s.text_pt > 0.0 && s.text_pt < s.avail_pt);
}

#[test]
fn too_many_bullets_overflow_and_name_the_pending_shrink() {
    let r = check_pptx(
        &deck(&body_ph(&bullets(30), ""), "<a:normAutofit/>"),
        &ApproxMetrics,
    );
    assert_eq!(subs(&r), vec![TEXT_OVERFLOW], "{:?}", r.findings);
    assert!(
        r.findings[0].detail.contains("normAutofit not applied yet"),
        "{}",
        r.findings[0].detail
    );
    let s = &r.shapes[0];
    assert!(
        !s.fits && s.overflow_pt > 0.0 && s.shrink_needed.is_some_and(|x| x < 1.0),
        "{s:?}"
    );
    assert!(r.findings[0]
        .message()
        .starts_with("slide 1: text overflows"));
}

#[test]
fn a_written_font_scale_is_honoured_and_can_make_text_tiny() {
    let fits = check_pptx(
        &deck(
            &body_ph(
                &bullets(12),
                "<a:normAutofit fontScale=\"85000\" lnSpcReduction=\"10000\"/>",
            ),
            "",
        ),
        &ApproxMetrics,
    );
    assert!(fits.findings.is_empty(), "{:?}", fits.findings);
    assert_eq!(fits.shapes[0].font_scale, Some(0.85));
    let tiny = check_pptx(
        &deck(
            &body_ph(&bullets(12), "<a:normAutofit fontScale=\"40000\"/>"),
            "",
        ),
        &ApproxMetrics,
    );
    assert_eq!(subs(&tiny), vec![TINY_FONT], "{:?}", tiny.findings);
}

#[test]
fn a_growing_body_goes_off_the_slide() {
    let r = check_pptx(
        &deck(&body_ph(&bullets(30), ""), "<a:spAutoFit/>"),
        &ApproxMetrics,
    );
    assert_eq!(subs(&r), vec![OFF_SLIDE], "{:?}", r.findings);
    assert!(!r.shapes[0].fits && r.shapes[0].autofit == "spAutoFit");
    let ok = check_pptx(
        &deck(&body_ph(&bullets(6), ""), "<a:spAutoFit/>"),
        &ApproxMetrics,
    );
    assert!(ok.findings.is_empty(), "{:?}", ok.findings);
}

#[test]
fn text_boxes_off_the_edge_or_over_other_text() {
    let off = check_pptx(
        &deck(
            &textbox(20, 850, 20, 240, 40, "Source: internal finance team", 1400),
            "",
        ),
        &ApproxMetrics,
    );
    assert_eq!(subs(&off), vec![OFF_SLIDE], "{:?}", off.findings);
    let flush = check_pptx(
        &deck(&textbox(20, 720, 20, 240, 40, "Source: finance", 1400), ""),
        &ApproxMetrics,
    );
    assert!(flush.findings.is_empty(), "{:?}", flush.findings);
    let over = body_ph(&bullets(3), "")
        + &textbox(
            20,
            60,
            110,
            500,
            50,
            "Note: figures are preliminary and unaudited",
            2000,
        );
    let r = check_pptx(&deck(&over, "<a:normAutofit/>"), &ApproxMetrics);
    assert_eq!(subs(&r), vec![OVERLAP], "{:?}", r.findings);
    let below = body_ph(&bullets(2), "")
        + &textbox(20, 60, 420, 500, 40, "Note: figures are preliminary", 1600);
    assert!(
        check_pptx(&deck(&below, "<a:normAutofit/>"), &ApproxMetrics)
            .findings
            .is_empty()
    );
}

#[test]
fn keys_are_position_free_and_change_with_the_shape() {
    let a = check_pptx(
        &deck(&body_ph(&bullets(30), ""), "<a:normAutofit/>"),
        &ApproxMetrics,
    );
    let b = check_pptx(
        &deck(&body_ph(&bullets(31), ""), "<a:normAutofit/>"),
        &ApproxMetrics,
    );
    assert!(a.findings[0].key.starts_with("textOverflow:"));
    assert!(!a.findings[0].key.contains("slide"));
    assert_ne!(a.findings[0].key, b.findings[0].key);
}

fn docx(blocks: &str) -> BTreeMap<String, Vec<u8>> {
    let w = r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing""#;
    let mut p = BTreeMap::new();
    // A4, 1440 twip margins: a 451 pt text column.
    p.insert(
        "word/document.xml".into(),
        format!(r#"<w:document {w}><w:body>{blocks}<w:sectPr><w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:left="1440" w:right="1440"/></w:sectPr></w:body></w:document>"#).into_bytes(),
    );
    p
}

fn para(t: &str) -> String {
    format!(r#"<w:p><w:r><w:t xml:space="preserve">{t}</w:t></w:r></w:p>"#)
}

fn picture(cx_pt: i64) -> String {
    format!(
        r#"<w:p><w:r><w:drawing><wp:inline><wp:extent cx="{}" cy="1270000"/><wp:docPr id="1" name="Chart"/></wp:inline></w:drawing></w:r></w:p>"#,
        cx_pt * 12700
    )
}

fn table(cols: &[i64], cell: &str, fixed: bool) -> String {
    let grid: String = cols
        .iter()
        .map(|w| format!(r#"<w:gridCol w:w="{w}"/>"#))
        .collect();
    let tcs: String = cols
        .iter()
        .map(|_| format!("<w:tc>{}</w:tc>", para(cell)))
        .collect();
    let layout = if fixed {
        r#"<w:tblLayout w:type="fixed"/>"#
    } else {
        ""
    };
    format!(
        r#"<w:tbl><w:tblPr>{layout}</w:tblPr><w:tblGrid>{grid}</w:tblGrid><w:tr>{tcs}</w:tr></w:tbl>"#
    )
}

fn dsubs(parts: &BTreeMap<String, Vec<u8>>) -> Vec<&'static str> {
    check_docx(parts, &ApproxMetrics)
        .0
        .iter()
        .map(|f| f.sub)
        .collect()
}

#[test]
fn docx_pictures_tables_and_long_strings_against_the_column() {
    assert_eq!(dsubs(&docx(&picture(700))), vec![IMAGE_TOO_WIDE]);
    assert!(dsubs(&docx(&picture(440))).is_empty());
    assert_eq!(
        dsubs(&docx(&table(&[4000, 4000, 4000], "cell", true))),
        vec![TABLE_TOO_WIDE]
    );
    assert!(dsubs(&docx(&table(&[3000, 3000, 3000], "cell", true))).is_empty());
    let id = "INV".to_string() + &"0".repeat(120);
    assert_eq!(
        dsubs(&docx(&table(&[3000, 3000, 3000], &id, false))),
        vec![TABLE_TOO_WIDE]
    );
    assert_eq!(
        dsubs(&docx(&para(&format!(
            "Payment reference {id} (see statement)"
        )))),
        vec![LONG_STRING]
    );
    let url = "https://example.com/standards/professional-services-agreement/1.1/cover-page-and-key-terms/appendix-b-acceptance-criteria";
    assert!(dsubs(&docx(&para(&format!("See {url}")))).is_empty());
    let (_, fits) = check_docx(&docx(&(para("Intro") + &picture(700))), &ApproxMetrics);
    assert_eq!(fits.len(), 1);
    assert_eq!(fits[0].block, 2);
    assert!(fits[0].overflow_pt > 240.0, "{fits:?}");
}
