//! Insert a table of contents: the field as Word writes it, entries and pages from the
//! layout, `_Toc` links, TOC styles added in the same edit, the update that follows, refusals.

use super::{insert_toc, update_toc};
use crate::docx::test_support::{changed, mini, part_text, texts};
use crate::docx_layout::{layout_docx, LayoutOptions};
use crate::gate_docx::verify_docx_edit;
use crate::text::FontLibrary;

fn fonts() -> &'static FontLibrary {
    static F: std::sync::OnceLock<FontLibrary> = std::sync::OnceLock::new();
    F.get_or_init(FontLibrary::bundled)
}

fn p(t: &str) -> String {
    format!(r#"<w:p><w:r><w:t xml:space="preserve">{t}</w:t></w:r></w:p>"#)
}

fn h(level: u32, t: &str) -> String {
    format!(
        r#"<w:p><w:pPr><w:pStyle w:val="Heading{level}"/></w:pPr><w:r><w:t>{t}</w:t></w:r></w:p>"#
    )
}

const BREAK: &str = r#"<w:p><w:r><w:br w:type="page"/></w:r></w:p>"#;

/// Intro, then Alpha (page 1 or 2 once the contents are in), Beta and Beta one on the next page.
fn doc() -> Vec<u8> {
    mini(&format!(
        "{}{}{BREAK}{}{}",
        p("Intro"),
        h(1, "Alpha"),
        h(1, "Beta"),
        h(2, "Beta one")
    ))
}

fn insert(bytes: &[u8], index: u32, text: &str, at: usize) -> Vec<u8> {
    let e = insert_toc(bytes, fonts(), &LayoutOptions::default(), index, text, at)
        .unwrap_or_else(|e| panic!("insert: {e:?}"));
    let g = verify_docx_edit(bytes, &e.bytes, &e.scope, None);
    assert!(g.ok, "gate: {:?}", g.problems);
    crate::verifier::xml::parse(part_text(&e.bytes, "word/document.xml").as_bytes())
        .expect("well-formed");
    e.bytes
}

fn refused(bytes: &[u8], index: u32, text: &str, at: usize) -> String {
    match insert_toc(bytes, fonts(), &LayoutOptions::default(), index, text, at) {
        Err(e) => format!("{e:?}"),
        Ok(_) => panic!("not refused"),
    }
}

#[test]
fn writes_the_field_entries_pages_links_and_styles_in_one_edit() {
    let input = doc();
    let out = insert(&input, 0, "Intro", 0);
    let xml = part_text(&out, "word/document.xml");
    // The field Word writes.
    assert!(xml.contains(r#"<w:fldChar w:fldCharType="begin"/>"#));
    assert!(xml.contains(r#"TOC \o "1-3" \h \z \u"#));
    assert!(xml.contains(r#"<w:fldChar w:fldCharType="separate"/>"#));
    assert!(xml.contains(r#"<w:fldChar w:fldCharType="end"/>"#));
    // Entries with the pages of the layout, tab leader, TOC styles.
    let d = layout_docx(&out, fonts(), &LayoutOptions::default()).unwrap();
    let page = |t: &str| d.headings.iter().find(|x| x.text == t).unwrap().page + 1;
    let lines: Vec<String> = texts(&out)
        .lines()
        .filter(|l| l.contains('\t') && !l.starts_with('\t'))
        .map(String::from)
        .collect();
    assert_eq!(
        lines,
        vec![
            format!("Alpha\t{}", page("Alpha")),
            format!("Beta\t{}", page("Beta")),
            format!("Beta one\t{}", page("Beta one")),
        ]
    );
    assert!(page("Beta") > page("Alpha"));
    assert!(xml.contains(r#"<w:pStyle w:val="TOC1"/>"#));
    assert!(xml.contains(r#"<w:pStyle w:val="TOC2"/>"#));
    assert!(xml.contains(r#"w:leader="dot""#));
    // Every entry links to a `_Toc` bookmark that sits on its heading.
    assert_eq!(xml.matches("<w:hyperlink").count(), 3);
    assert_eq!(xml.matches(r#"w:name="_Toc"#).count(), 3);
    for a in xml.split(r#"w:anchor=""#).skip(1) {
        let name = a.split('"').next().unwrap();
        assert!(
            xml.contains(&format!(r#"w:name="{name}""#)),
            "no bookmark {name}"
        );
    }
    // The styles come with it; the intro stays before the field.
    let styles = part_text(&out, "word/styles.xml");
    for id in ["TOC1", "TOC2", "TOC3"] {
        assert_eq!(styles.matches(&format!(r#"w:styleId="{id}""#)).count(), 1);
    }
    assert_eq!(
        changed(&input, &out),
        vec![
            "word/document.xml".to_string(),
            "word/styles.xml".to_string()
        ]
    );
    assert!(xml.find("Intro").unwrap() > xml.find("TOC \\o").unwrap());
}

#[test]
fn update_works_on_the_inserted_field_and_is_stable() {
    let out = insert(&doc(), 0, "Intro", 0);
    let (e, n) = update_toc(&out, fonts(), &LayoutOptions::default()).unwrap();
    assert_eq!(n, 1);
    assert_eq!(texts(&e.bytes), texts(&out));
}

#[test]
fn a_caret_inside_a_paragraph_puts_the_field_between_the_halves() {
    let out = insert(&doc(), 0, "Intro", 2);
    let t = texts(&out);
    let (a, b, c) = (
        t.find("In").unwrap(),
        t.find("Alpha\t").unwrap(),
        t.find("tro").unwrap(),
    );
    assert!(a < b && b < c, "{t}");
}

#[test]
fn a_document_without_headings_says_so_as_word_does() {
    let out = insert(&mini(&p("Only text")), 0, "Only text", 0);
    assert!(texts(&out).contains("No table of contents entries found."));
}

#[test]
fn refusals_change_nothing() {
    let out = insert(&doc(), 0, "Intro", 0);
    assert!(refused(&out, 0, "Contents", 0).contains("toc-exists"));
    assert!(refused(&doc(), 0, "Intro", 99).contains("BadText"));
    assert!(!refused(&doc(), 0, "Wrong text", 0).is_empty());
}
