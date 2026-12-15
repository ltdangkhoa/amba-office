//! Hyperlinks, bookmarks and headings as PDF navigation (TASK-868): `w:hyperlink` with an
//! external relationship or a `w:anchor`, `HYPERLINK` fields, bookmarks as named places,
//! headings as the outline.

use super::fixture::{field, p, r, Fx};
#[cfg(feature = "pdf")]
use super::fonts;
use super::{layout, runs};
#[cfg(feature = "pdf")]
use crate::display::pdf::PdfOptions;
use crate::display::{LinkTarget, Rect};

const STYLES: &str = r#"<w:style w:type="paragraph" w:styleId="Heading1"><w:name w:val="heading 1"/><w:pPr><w:outlineLvl w:val="0"/></w:pPr><w:rPr><w:sz w:val="32"/></w:rPr></w:style><w:style w:type="paragraph" w:styleId="Heading2"><w:name w:val="heading 2"/><w:pPr><w:outlineLvl w:val="1"/></w:pPr></w:style>"#;

fn body() -> String {
    [
        p(Some("Heading1"), "", "Tổng quan"),
        format!(
            r#"<w:p>{}<w:hyperlink r:id="rIdL1">{}</w:hyperlink>{}<w:hyperlink w:anchor="ket_luan">{}</w:hyperlink></w:p>"#,
            r("", "Xem "),
            r("", "trang chủ"),
            r("", " và "),
            r("", "kết luận"),
        ),
        format!(
            r#"<w:p>{}{}</w:p>"#,
            r("", "Mẫu: "),
            field(r#"HYPERLINK "https://example.vn/mau""#, "biểu mẫu")
        ),
        p(Some("Heading2"), "", "Phạm vi"),
        r#"<w:p><w:r><w:br w:type="page"/></w:r></w:p>"#.to_string(),
        format!(
            r#"<w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:bookmarkStart w:id="0" w:name="ket_luan"/>{}<w:bookmarkEnd w:id="0"/></w:p>"#,
            r("", "Kết luận")
        ),
    ]
    .concat()
}

fn doc_bytes() -> Vec<u8> {
    Fx {
        styles: STYLES.into(),
        body: body(),
        links: vec!["https://ambadesk.com/".into()],
        ..Fx::default()
    }
    .build()
}

#[test]
fn hyperlinks_cover_their_text_and_bookmarks_name_their_page() {
    let doc = layout(&doc_bytes());
    assert_eq!(doc.pages.len(), 2);
    let l0 = &doc.pages[0].list;
    let targets: Vec<&LinkTarget> = l0.links.iter().map(|l| &l.target).collect();
    assert_eq!(
        targets,
        vec![
            &LinkTarget::Uri("https://ambadesk.com/".into()),
            &LinkTarget::Anchor("ket_luan".into()),
            &LinkTarget::Uri("https://example.vn/mau".into()),
        ]
    );
    // Each link rectangle covers the glyphs of its text, and only those.
    let covers = |rect: &Rect, text: &str| {
        let run = runs(l0)
            .into_iter()
            .find(|g| g.text.contains(text))
            .unwrap();
        let first = run.glyphs.first().unwrap();
        let x = run.x + first.x;
        let y = run.y + first.y;
        x >= rect.x - 0.01 && x < rect.right() && y > rect.y && y <= rect.bottom()
    };
    assert!(covers(&l0.links[0].rect, "trang chủ"));
    assert!(covers(&l0.links[1].rect, "kết luận"));
    assert!(covers(&l0.links[2].rect, "biểu mẫu"));
    assert!(!covers(&l0.links[0].rect, "Xem"));
    // The bookmark is on page 2, at its paragraph.
    let a = &doc.pages[1].list.anchors;
    assert_eq!(a.len(), 1);
    assert_eq!(a[0].name, "ket_luan");
    assert!((a[0].y - doc.headings[2].y).abs() < 0.01);
    // Headings are the outline, on their pages.
    let outline: Vec<(u32, &str)> = doc
        .pages
        .iter()
        .flat_map(|p| p.list.outline.iter().map(|o| (o.level, o.title.as_str())))
        .collect();
    assert_eq!(
        outline,
        vec![(1, "Tổng quan"), (2, "Phạm vi"), (1, "Kết luận")]
    );
}

#[cfg(feature = "pdf")]
#[test]
fn the_word_pdf_has_the_annotations_and_the_outline() {
    let doc = layout(&doc_bytes());
    let bytes = doc.to_pdf(fonts(), &PdfOptions::default()).unwrap();
    let pdf = lopdf::Document::load_mem(&bytes).unwrap();
    let pages: Vec<_> = pdf.get_pages().values().copied().collect();
    let annots = pdf
        .get_dictionary(pages[0])
        .unwrap()
        .get(b"Annots")
        .unwrap()
        .as_array()
        .unwrap()
        .clone();
    assert_eq!(annots.len(), 3);
    let a1 = pdf
        .get_dictionary(annots[1].as_reference().unwrap())
        .unwrap();
    let dest = a1.get(b"Dest").unwrap().as_array().unwrap();
    assert_eq!(
        dest[0].as_reference().unwrap(),
        pages[1],
        "the bookmark's page"
    );
    let outlines = pdf
        .get_dictionary(
            pdf.catalog()
                .unwrap()
                .get(b"Outlines")
                .unwrap()
                .as_reference()
                .unwrap(),
        )
        .unwrap();
    assert_eq!(outlines.get(b"Count").unwrap().as_i64().unwrap(), 3);
}
