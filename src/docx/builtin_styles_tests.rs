//! Built-in styles added on use: Word's definition lands in the same edit as the paragraph's
//! style, once, under the file's own id when it has the style, and the picker offers the
//! styles a file lacks.

use crate::docx::owner_format::{format_span, read_format, FormatChange, Span};
use crate::docx::test_support::{changed, mini, part_text, parts};
use crate::docx_layout::layout_docx;
use crate::gate_docx::verify_docx_edit;
use crate::text::FontLibrary;

const W: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";

fn plain_styles(normal_id: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:styles xmlns:w="{W}"><w:style w:type="paragraph" w:default="1" w:styleId="{normal_id}"><w:name w:val="Normal"/><w:qFormat/></w:style></w:styles>"#
    )
}

fn with_part(bytes: &[u8], name: &str, xml: &str) -> Vec<u8> {
    use std::io::Write;
    let mut buf = std::io::Cursor::new(Vec::new());
    let mut z = zip::ZipWriter::new(&mut buf);
    for (n, c) in parts(bytes) {
        z.start_file(n.as_str(), zip::write::SimpleFileOptions::default())
            .unwrap();
        z.write_all(if n == name { xml.as_bytes() } else { &c })
            .unwrap();
    }
    z.finish().unwrap();
    buf.into_inner()
}

fn p(text: &str) -> String {
    format!(r#"<w:p><w:r><w:t>{text}</w:t></w:r></w:p>"#)
}

/// Two paragraphs on a file whose styles.xml has Normal only.
fn bare() -> Vec<u8> {
    with_part(
        &mini(&format!("{}{}", p("Alpha"), p("Beta"))),
        "word/styles.xml",
        &plain_styles("Normal"),
    )
}

fn caret(i: u32, text: &str) -> Span {
    Span {
        from: i,
        from_text: text.into(),
        from_offset: 0,
        to: i,
        to_text: text.into(),
        to_offset: 0,
    }
}

fn set_style(input: &[u8], i: u32, text: &str, style: &str) -> Vec<u8> {
    let change: FormatChange = serde_json::from_str(&format!(r#"{{"style":"{style}"}}"#)).unwrap();
    let e = format_span(input, &caret(i, text), &change)
        .unwrap_or_else(|e| panic!("format: {e:?}"))
        .edited;
    let g = verify_docx_edit(input, &e.bytes, &e.scope, None);
    assert!(g.ok, "gate: {:?}", g.problems);
    e.bytes
}

fn style_el(bytes: &[u8], id: &str) -> String {
    let xml = part_text(bytes, "word/styles.xml");
    let at = xml
        .find(&format!(r#"w:styleId="{id}""#))
        .unwrap_or_else(|| panic!("no style {id} in {xml}"));
    let start = xml[..at].rfind("<w:style ").unwrap();
    let end = at + xml[at..].find("</w:style>").unwrap();
    xml[start..end].to_string()
}

fn count(bytes: &[u8], id: &str) -> usize {
    part_text(bytes, "word/styles.xml")
        .matches(&format!(r#"w:styleId="{id}""#))
        .count()
}

#[test]
fn heading_on_a_file_without_it_adds_word_s_definition_in_the_same_edit() {
    let input = bare();
    let out = set_style(&input, 0, "Alpha", "Heading1");
    let h = style_el(&out, "Heading1");
    for needle in [
        r#"<w:name w:val="heading 1"/>"#,
        r#"<w:basedOn w:val="Normal"/>"#,
        r#"<w:next w:val="Normal"/>"#,
        r#"<w:uiPriority w:val="9"/>"#,
        "<w:qFormat/>",
        r#"<w:outlineLvl w:val="0"/>"#,
    ] {
        assert!(h.contains(needle), "{needle} missing in {h}");
    }
    assert!(part_text(&out, "word/document.xml").contains(r#"<w:pStyle w:val="Heading1"/>"#));
    assert_eq!(
        changed(&input, &out),
        vec![
            "word/document.xml".to_string(),
            "word/styles.xml".to_string()
        ]
    );
}

#[test]
fn the_new_heading_reaches_the_navigator() {
    let input = bare();
    let out = set_style(
        &set_style(&input, 0, "Alpha", "Heading1"),
        1,
        "Beta",
        "Heading2",
    );
    let d = layout_docx(
        &out,
        &FontLibrary::bundled(),
        &crate::docx_layout::LayoutOptions::default(),
    )
    .unwrap();
    let got: Vec<(u32, String)> = d
        .headings
        .iter()
        .map(|h| (h.level, h.text.clone()))
        .collect();
    assert_eq!(got, vec![(1, "Alpha".to_string()), (2, "Beta".to_string())]);
}

#[test]
fn a_style_the_file_has_is_not_added_again() {
    let input = mini(&p("Alpha"));
    assert_eq!(count(&input, "Heading1"), 1);
    let out = set_style(&input, 0, "Alpha", "Heading1");
    assert_eq!(count(&out, "Heading1"), 1);
    assert_eq!(changed(&input, &out), vec!["word/document.xml".to_string()]);
}

#[test]
fn a_style_used_twice_is_added_once() {
    let input = bare();
    let once = set_style(&input, 0, "Alpha", "Heading3");
    let twice = set_style(&once, 1, "Beta", "Heading3");
    assert_eq!(count(&twice, "Heading3"), 1);
    assert!(style_el(&twice, "Heading3").contains(r#"<w:outlineLvl w:val="2"/>"#));
}

#[test]
fn a_localized_id_is_reused_by_the_built_in_name() {
    let styles = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:styles xmlns:w="{W}"><w:style w:type="paragraph" w:default="1" w:styleId="Chun"><w:name w:val="Normal"/></w:style><w:style w:type="paragraph" w:styleId="Tiêude1"><w:name w:val="heading 1"/><w:basedOn w:val="Chun"/><w:pPr><w:outlineLvl w:val="0"/></w:pPr></w:style></w:styles>"#
    );
    let input = with_part(&mini(&p("Alpha")), "word/styles.xml", &styles);
    let out = set_style(&input, 0, "Alpha", "Heading1");
    assert_eq!(count(&out, "Heading1"), 0);
    assert!(part_text(&out, "word/document.xml").contains(r#"<w:pStyle w:val="Tiêude1"/>"#));
    assert_eq!(changed(&input, &out), vec!["word/document.xml".to_string()]);
}

#[test]
fn the_new_style_is_based_on_the_files_default_paragraph_style() {
    let input = with_part(
        &mini(&p("Alpha")),
        "word/styles.xml",
        &plain_styles("Standard"),
    );
    let out = set_style(&input, 0, "Alpha", "Caption");
    let c = style_el(&out, "Caption");
    assert!(c.contains(r#"<w:basedOn w:val="Standard"/>"#), "{c}");
    assert!(c.contains(r#"<w:next w:val="Standard"/>"#), "{c}");
}

#[test]
fn the_picker_offers_the_built_in_styles_a_file_lacks() {
    let r = read_format(&bare(), &caret(0, "Alpha")).unwrap();
    let got: Vec<(&str, &str, Option<&str>)> = r
        .styles
        .iter()
        .map(|s| (s.id.as_str(), s.name.as_str(), s.builtin.as_deref()))
        .collect();
    assert_eq!(
        got,
        vec![
            ("Normal", "Normal", Some("normal")),
            ("Title", "Title", Some("title")),
            ("Heading1", "heading 1", Some("heading1")),
            ("Heading2", "heading 2", Some("heading2")),
            ("Heading3", "heading 3", Some("heading3")),
            ("Caption", "caption", Some("caption")),
        ]
    );
}
