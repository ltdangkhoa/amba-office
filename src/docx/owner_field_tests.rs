//! A page number inserted in a footer (WPG1): the XML written, the gate, the layout showing
//! each page's number, and the field as one unit for typing and Backspace afterwards.

use super::*;
use crate::docx::para_edit::edit_paragraph_text;
use crate::docx::target::{within, ParaScope};
use crate::docx::test_support::{changed, mini_hf, part_text};
use crate::docx_layout::{layout_docx, LayoutOptions};
use crate::gate_docx::verify_docx_edit;
use crate::text::FontLibrary;

const FOOTER: &str = "word/footer1.xml";
const BREAK: &str = r#"<w:p><w:r><w:br w:type="page"/></w:r></w:p>"#;

fn three_pages() -> Vec<u8> {
    let body = format!(
        r#"<w:p><w:r><w:t>One</w:t></w:r></w:p>{BREAK}<w:p><w:r><w:t>Two</w:t></w:r></w:p>{BREAK}<w:p><w:r><w:t>Three</w:t></w:r></w:p>"#
    );
    mini_hf(
        &body,
        r#"<w:p><w:r><w:t>Head</w:t></w:r></w:p>"#,
        r#"<w:p><w:r><w:rPr><w:b/></w:rPr><w:t xml:space="preserve">Foot </w:t></w:r></w:p>"#,
    )
}

fn in_footer<T>(f: impl FnOnce() -> T) -> T {
    within(&ParaScope::Part(FOOTER.into()), f)
}

fn gated(input: &[u8], e: &DocEdited) {
    let g = verify_docx_edit(input, &e.bytes, &e.scope, None);
    assert!(g.ok, "gate: {:?}", g.problems);
}

/// Each page's text after "Foot ".
fn footer_lines(bytes: &[u8]) -> Vec<String> {
    let d = layout_docx(bytes, &FontLibrary::bundled(), &LayoutOptions::default()).unwrap();
    d.pages
        .iter()
        .map(|p| {
            let t: String = p
                .list
                .items
                .iter()
                .filter_map(|i| match i {
                    crate::display::Item::Glyphs(g) => Some(g.text.as_str()),
                    _ => None,
                })
                .collect();
            t[t.find("Foot").expect("footer drawn")..].to_string()
        })
        .collect()
}

#[test]
fn a_page_number_goes_in_the_footer_as_a_simple_field() {
    let input = three_pages();
    let e = in_footer(|| insert_page_field(&input, 0, "Foot ", 5, PageFieldKind::Page, ""))
        .expect("insert");
    gated(&input, &e);
    assert_eq!(changed(&input, &e.bytes), vec![FOOTER.to_string()]);
    let xml = part_text(&e.bytes, FOOTER);
    assert!(
        xml.contains(r#"<w:fldSimple w:instr=" PAGE "><w:r><w:rPr><w:b/></w:rPr><w:t xml:space="preserve">1</w:t></w:r></w:fldSimple>"#),
        "{xml}"
    );
    assert_eq!(footer_lines(&e.bytes), vec!["Foot 1", "Foot 2", "Foot 3"]);
}

#[test]
fn page_x_of_y_shows_the_total_on_every_page() {
    let input = three_pages();
    let e = in_footer(|| {
        insert_page_field(&input, 0, "Foot ", 5, PageFieldKind::PageOfTotal, "Trang ")
    })
    .expect("insert");
    gated(&input, &e);
    let xml = part_text(&e.bytes, FOOTER);
    assert!(xml.contains(r#"w:instr=" NUMPAGES ""#), "{xml}");
    assert_eq!(
        footer_lines(&e.bytes),
        vec!["Foot Trang 1 / 3", "Foot Trang 2 / 3", "Foot Trang 3 / 3"]
    );
}

#[test]
fn the_body_and_a_caret_inside_a_field_are_refused() {
    let input = three_pages();
    assert!(matches!(
        insert_page_field(&input, 0, "One", 1, PageFieldKind::Page, ""),
        Err(ParaError::Refused(ParaRefusal::Unsupported(
            "page-field-outside-header"
        )))
    ));
    let one = in_footer(|| {
        insert_page_field(&input, 0, "Foot ", 5, PageFieldKind::PageOfTotal, "Trang ")
    })
    .unwrap()
    .bytes;
    // A viewer text that is not the paragraph's (stale) is refused.
    assert!(in_footer(|| insert_page_field(&one, 0, "Foot ", 5, PageFieldKind::Page, "")).is_err());
}

#[test]
fn typing_goes_beside_the_field_and_backspace_removes_it() {
    let input = three_pages();
    let one = in_footer(|| {
        insert_page_field(&input, 0, "Foot ", 5, PageFieldKind::PageOfTotal, "Trang ")
    })
    .unwrap()
    .bytes;
    // Typed right after the page number: beside the field, never in its result.
    let typed = in_footer(|| edit_paragraph_text(&one, 0, "Foot Trang 1 / 1", "Foot Trang 1x / 1"))
        .expect("type");
    gated(&one, &typed.edited);
    let xml = part_text(&typed.edited.bytes, FOOTER);
    assert!(xml.contains(r#"<w:t xml:space="preserve">1</w:t></w:r></w:fldSimple><w:r><w:rPr><w:b/></w:rPr><w:t xml:space="preserve">x"#), "{xml}");
    // Backspace over the page number removes the whole field; the count stays.
    let gone = in_footer(|| edit_paragraph_text(&one, 0, "Foot Trang 1 / 1", "Foot Trang  / 1"))
        .expect("backspace");
    gated(&one, &gone.edited);
    let xml = part_text(&gone.edited.bytes, FOOTER);
    assert!(!xml.contains(r#"" PAGE ""#), "{xml}");
    assert!(xml.contains(r#"" NUMPAGES ""#), "{xml}");
    // A deletion that takes a field with the text before it removes both.
    let tail = in_footer(|| edit_paragraph_text(&one, 0, "Foot Trang 1 / 1", "Foot Trang 1 /"))
        .expect("delete with the count");
    assert!(!part_text(&tail.edited.bytes, FOOTER).contains(r#"" NUMPAGES ""#));
}
