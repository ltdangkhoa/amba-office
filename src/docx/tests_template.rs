//! New documents from templates (TASK-461): the bundled neutral template, customer
//! templates with their body emptied or kept, pictures and links in new content, and
//! template field highlighting dropped on fill.

use std::sync::Arc;

use serde_json::{json, Value};

use super::ops::parse_ops;
use super::test_support::*;
use crate::edit_docx::{edit_full, DocEdited, Pre};
use crate::gate_docx::verify_docx_edit;

fn png() -> Vec<u8> {
    crate::pptx::test_support::png()
}

fn try_new(
    template: &[u8],
    clear: bool,
    ops: Value,
    media: Vec<(String, Vec<u8>)>,
    tracked: bool,
) -> Result<DocEdited, String> {
    let ops = parse_ops(&ops)?;
    let pre = Pre {
        clear_body: clear,
        to_document: true,
    };
    let e = edit_full(template, pre, &ops, tracked, None, Arc::new(media), |_| {
        Ok(())
    })?;
    let g = verify_docx_edit(template, &e.bytes, &e.scope, e.untracked.as_deref());
    if !g.ok {
        return Err(format!("gate: {:?}", g.problems));
    }
    Ok(e)
}

fn new_doc(template: &[u8], clear: bool, ops: Value, media: Vec<(String, Vec<u8>)>) -> DocEdited {
    try_new(template, clear, ops, media, false).unwrap_or_else(|e| panic!("{e}"))
}

fn neutral() -> Vec<u8> {
    super::neutral::template_bytes().unwrap()
}

#[test]
fn the_neutral_template_has_the_styles_lists_page_and_footer_new_documents_need() {
    let t = neutral();
    let m = inspect(&t);
    let styles: Vec<String> = ["paragraph", "character", "table"]
        .iter()
        .flat_map(|k| m["styles"][k].as_array().cloned().unwrap_or_default())
        .filter_map(|s| s["id"].as_str().map(String::from))
        .collect();
    for want in [
        "Title",
        "Subtitle",
        "Heading1",
        "Heading2",
        "Heading3",
        "ListBullet",
        "ListNumber",
        "Caption",
        "Quote",
        "TableGrid",
        "Code",
        "Hyperlink",
    ] {
        assert!(
            styles.iter().any(|s| s == want),
            "{want} missing: {styles:?}"
        );
    }
    let doc = part_text(&t, "word/document.xml");
    assert!(doc.contains(r#"<w:pgSz w:w="11906" w:h="16838"/>"#), "A4");
    assert!(part_text(&t, "word/footer1.xml").contains(" PAGE "));
    let theme = part_text(&t, "word/theme/theme1.xml");
    for script in ["Jpan", "Hang", "Hans", "Hant"] {
        assert!(theme.contains(&format!(r#"script="{script}""#)), "{script}");
    }
    let parts = parts(&t);
    assert!(
        crate::verifier::integrity::docx_issues(&parts).is_empty(),
        "{:?}",
        crate::verifier::integrity::docx_issues(&parts)
    );
    assert!(
        crate::verifier::checks::structure_issues(&parts).is_empty(),
        "{:?}",
        crate::verifier::checks::structure_issues(&parts)
    );
}

#[test]
fn a_new_document_on_the_neutral_template_uses_its_styles_lists_tables_pictures_and_links() {
    let e = new_doc(
        &neutral(),
        true,
        json!([{ "op": "insert_blocks", "blocks": [
            ["Title", "Báo cáo quý 3"],
            { "field": "TOC" },
            ["Heading1", "1. 概要"],
            { "runs": ["Xem ", { "text": "trang web", "link": "https://example.com/a?b=1&c=2" }, " và ", { "text": "mã", "font": "Consolas" }] },
            { "style": "ListBullet", "text": "Cấp 1" },
            { "style": "ListBullet", "text": "Cấp 2", "level": 1 },
            { "style": "ListNumber", "text": "Bước một" },
            { "table": [[{ "runs": [{ "text": "Khu vực", "bold": true }] }, "Doanh thu"], ["日本", "420"]] },
            { "image": "input/chart.png", "alt": "Biểu đồ", "width": 8 },
            ["Caption", "Hình 1"]
        ] }]),
        vec![("/p/input/chart.png".into(), png())],
    );
    let b = body(&e.bytes);
    let styles: Vec<&str> = b.iter().map(|x| x.0.as_str()).collect();
    assert_eq!(styles[0], "Title");
    assert!(
        styles.contains(&"Heading1")
            && styles.contains(&"ListBullet")
            && styles.contains(&"ListNumber")
            && styles.contains(&"<table>"),
        "{b:?}"
    );
    assert!(texts(&e.bytes).contains("Xem trang web và mã"), "{b:?}");
    let doc = part_text(&e.bytes, "word/document.xml");
    assert!(!doc.contains("amba-pending"), "placeholders resolved");
    assert!(doc.contains(r#"w:fldCharType="begin" w:dirty="true""#) && doc.contains("TOC \\o"));
    assert!(
        doc.contains(r#"<w:ilvl w:val="1"/>"#),
        "nested bullet level"
    );
    assert!(doc.contains(r#"<w:rStyle w:val="Hyperlink"/>"#));
    assert!(
        doc.contains(r#"<wp:docPr id="1" name="chart.png" descr="Biểu đồ"/>"#),
        "{doc}"
    );
    assert!(doc.contains(r#"cx="2880000""#), "8 cm wide");
    let rels = part_text(&e.bytes, "word/_rels/document.xml.rels");
    assert!(
        rels.contains(r#"Target="https://example.com/a?b=1&amp;c=2" TargetMode="External""#),
        "{rels}"
    );
    assert!(rels.contains(r#"Target="media/image1.png""#));
    assert!(parts(&e.bytes).contains_key("word/media/image1.png"));
    assert!(part_text(&e.bytes, "[Content_Types].xml").contains(r#"Extension="png""#));
    assert!(
        part_text(&e.bytes, "[Content_Types].xml").contains(super::CT_DOC_MAIN),
        "converted to a document"
    );
    assert!(part_text(&e.bytes, "word/settings.xml").contains("updateFields"));
    // The template's own parts stay byte for byte.
    let ch = changed(&neutral(), &e.bytes);
    for keep in [
        "word/styles.xml",
        "word/numbering.xml",
        "word/footer1.xml",
        "word/theme/theme1.xml",
    ] {
        assert!(!ch.contains(&keep.to_string()), "{keep} changed");
    }
}

#[test]
fn a_customer_template_keeps_its_styles_numbering_and_headers_with_the_body_emptied_or_kept() {
    let t = as_dotx(&host_corpus!("templates/docx/commonpaper-psa-v1.1.docx"));
    let e = new_doc(
        &t,
        true,
        json!([{ "op": "insert_blocks", "blocks": [["Heading1", "Scope"], "Body text."] }]),
        vec![],
    );
    assert_eq!(texts(&e.bytes), "Scope\nBody text.");
    let ch = changed(&t, &e.bytes);
    assert!(
        ch.iter()
            .all(|p| matches!(p.as_str(), "word/document.xml" | "[Content_Types].xml")),
        "{ch:?}"
    );
    let kept = new_doc(
        &t,
        false,
        json!([{ "op": "insert_blocks", "position": "end", "blocks": ["Appendix"] }]),
        vec![],
    );
    assert!(
        texts(&kept.bytes).starts_with(&texts(&t)[..20])
            && texts(&kept.bytes).ends_with("Appendix")
    );
    // No ops: the template's frame only.
    let empty = edit_full(
        &t,
        Pre {
            clear_body: true,
            to_document: true,
        },
        &[],
        false,
        None,
        Arc::default(),
        |_| Ok(()),
    )
    .unwrap();
    assert!(verify_docx_edit(&t, &empty.bytes, &empty.scope, None).ok);
    assert_eq!(texts(&empty.bytes), "");
}

#[test]
fn pictures_must_be_listed_and_links_must_be_web_or_mail_addresses() {
    let t = neutral();
    let err = try_new(
        &t,
        true,
        json!([{ "op": "insert_blocks", "blocks": [{ "image": "input/x.png" }] }]),
        vec![],
        false,
    )
    .err()
    .unwrap();
    assert!(err.contains("not listed in 'media'"), "{err}");
    for bad in ["javascript:alert(1)", "file:///etc/passwd", "https://a b"] {
        let err = try_new(&t, true, json!([{ "op": "insert_blocks", "blocks": [{ "runs": [{ "text": "x", "link": bad }] }] }]), vec![], false).err().unwrap();
        assert!(err.contains("http(s) or mailto"), "{bad}: {err}");
    }
    let err = try_new(&t, true, json!([{ "op": "insert_blocks", "blocks": [{ "runs": [{ "text": "x", "link": "mailto:a@b.vn" }] }] }]), vec![], true).err().unwrap();
    assert!(err.contains("tracked"), "{err}");
    let err = try_new(&t, true, json!([{ "op": "set_footer", "paragraphs": [{ "runs": [{ "text": "x", "link": "https://a.vn" }] }] }]), vec![], false).err().unwrap();
    assert!(err.contains("body only"), "{err}");
    // The same picture twice is stored once; tracked pictures pass the accept-all check.
    let m = vec![("input/a.png".to_string(), png())];
    let e = try_new(&t, true, json!([{ "op": "insert_blocks", "blocks": [{ "image": "input/a.png" }, { "image": "a.png" }] }]), m, true).unwrap();
    let doc = part_text(&e.bytes, "word/document.xml");
    assert_eq!(doc.matches(r#"r:embed="rId7""#).count(), 2, "{doc}");
    assert!(doc.contains(r#"<wp:docPr id="2""#));
    assert!(!parts(&e.bytes).contains_key("word/media/image2.png"));
}

#[test]
fn clear_highlight_drops_the_template_field_marking_from_the_filled_text_only() {
    let input = host_corpus!("templates/docx/commonpaper-mutual-nda-v1.0.docx");
    let fill = |clear: bool| {
        run(&input, json!([{ "op": "replace_text", "find": "[Fill in: today’s date]", "replace": "10 October 2026", "clear_highlight": clear }])).bytes
    };
    let run_of = |doc: &str| {
        let at = doc.find("10 October 2026").unwrap();
        let start = doc[..at]
            .rfind("<w:r>")
            .or_else(|| doc[..at].rfind("<w:r "))
            .unwrap();
        doc[start..at].to_string()
    };
    let cleared = part_text(&fill(true), "word/document.xml");
    assert!(
        !run_of(&cleared).contains("w:highlight"),
        "{}",
        run_of(&cleared)
    );
    assert_eq!(
        cleared.matches("<w:highlight").count(),
        part_text(&input, "word/document.xml")
            .matches("<w:highlight")
            .count()
            - 3,
        "only the replaced runs lose it"
    );
    let kept = part_text(&fill(false), "word/document.xml");
    assert!(run_of(&kept).contains("w:highlight"));
    // set_text too.
    let e = run(
        &mini(
            r#"<w:p><w:r><w:rPr><w:highlight w:val="yellow"/></w:rPr><w:t>[Name]</w:t></w:r></w:p>"#,
        ),
        json!([{ "op": "set_text", "anchor": "[Name]", "text": "An", "clear_highlight": true }]),
    );
    assert!(!part_text(&e.bytes, "word/document.xml").contains("highlight"));
}
