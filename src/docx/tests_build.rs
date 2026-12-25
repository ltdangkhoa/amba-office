//! New content in the document's own styles: paragraphs, lists, fields, sections, whole
//! bodies, tables, headers/footers and templates.

use serde_json::json;

use super::test_support::*;

#[test]
fn insert_paragraphs_in_existing_styles_and_lists() {
    let input = fixture("report.docx");
    let e = run(
        &input,
        json!([{ "op": "insert_blocks", "heading": "4. Recommendations", "position": "before", "blocks": [
            ["Normal", "Rủi ro chính: tỷ giá."],
            { "style": "List Bullet", "text": "Thái Lan: cần đối tác" },
            { "text": "Bước tiếp theo", "list": "number", "level": 1 }
        ] }]),
    );
    let b = body(&e.bytes);
    let at = b
        .iter()
        .position(|x| x.1 == "Rủi ro chính: tỷ giá.")
        .unwrap();
    assert_eq!(
        b[at + 1],
        (
            "ListBullet".to_string(),
            "Thái Lan: cần đối tác".to_string()
        )
    );
    assert_eq!(b[at + 3].1, "4. Recommendations");
    let m = inspect(&e.bytes);
    let numbered = &m["blocks"][at + 2]["list"];
    assert_eq!(numbered["level"], 1, "{m}");
    assert_ne!(numbered["format"], "bullet");
    // Unknown styles are refused with the available ones listed.
    let err = try_run(
        &input,
        json!([{ "op": "insert_blocks", "blocks": [["Fancy", "x"]] }]),
        false,
    )
    .err()
    .unwrap();
    assert!(
        err.contains("no paragraph style 'Fancy'") && err.contains("Heading1"),
        "{err}"
    );
}

#[test]
fn replace_section_copies_the_formatting_of_the_replaced_paragraphs() {
    let input = fixture("report.docx");
    let e = run(
        &input,
        json!([{ "op": "replace_section", "heading": "2. market overview", "blocks": [["Normal", "Thị trường: 465 triệu USD."], ["ListBullet", "Việt Nam: tăng nhanh nhất"]] }]),
    );
    let b = body(&e.bytes);
    let h = b.iter().position(|x| x.1 == "2. Market Overview").unwrap();
    assert_eq!(b[h + 1].1, "Thị trường: 465 triệu USD.");
    assert_eq!(b[h + 3].1, "3. Financial Highlights");
    assert_eq!(b.len(), body(&input).len() - 4);
    assert_eq!(changed(&input, &e.bytes), vec!["word/document.xml"]);
}

#[test]
fn replace_body_of_a_template_with_toc_lists_table_and_caption() {
    let input = host_corpus!("templates/docx/python-docx-default.docx");
    let e = run(
        &input,
        json!([{ "op": "replace_body", "blocks": [
            ["Title", "Báo cáo quý III"],
            { "field": "TOC" },
            ["Heading 1", "Tổng quan"],
            { "style": "List Number", "text": "Mở chi nhánh", "list": true },
            { "table": [["Khu vực", "Doanh thu"], ["Hà Nội", 420]], "style": "Table Grid" },
            { "style": "Caption", "runs": ["Bảng ", { "field": "SEQ Bảng \\* ARABIC", "result": "1" }, ": Doanh thu"] },
            { "text": "", "page_break": true },
            { "runs": [{ "text": "Kết luận", "bold": true, "size": 14, "color": "1F3864" }], "align": "center" }
        ] }]),
    );
    let b = body(&e.bytes);
    assert_eq!(b[0], ("Title".into(), "Báo cáo quý III".into()));
    assert_eq!(b[4], ("<table>".into(), "2x2".into()));
    assert_eq!(b[5], ("Caption".into(), "Bảng 1: Doanh thu".into()));
    let x = part_text(&e.bytes, "word/document.xml");
    assert!(
        x.contains(r#"<w:fldChar w:fldCharType="begin" w:dirty="true"/>"#) && x.contains("TOC \\o"),
        "{x}"
    );
    assert!(
        x.contains(r#"<w:tblStyle w:val="TableGrid"/>"#)
            && x.contains(r#"<w:sz w:val="28"/>"#)
            && x.contains(r#"<w:jc w:val="center"/>"#)
    );
    assert!(part_text(&e.bytes, "word/settings.xml").contains(r#"<w:updateFields w:val="true"/>"#));
    let mut c = changed(&input, &e.bytes);
    c.sort();
    assert_eq!(c, vec!["word/document.xml", "word/settings.xml"]);
    let err = try_run(
        &input,
        json!([{ "op": "replace_body", "blocks": [{ "table": [["a"]], "style": "Nope" }] }]),
        false,
    )
    .err()
    .unwrap();
    assert!(err.contains("no table style 'Nope'"), "{err}");
}

#[test]
fn table_cells_rows_added_like_their_neighbours_and_deleted() {
    let input = fixture("report.docx");
    let e = run(
        &input,
        json!([
            { "op": "add_table_rows", "table": 1, "after": 4, "rows": [["2030", "7,100", "1,850", "980"], ["2031", "9,000", "2,400", "1,200"]] },
            { "op": "set_cell", "table": 1, "row": 7, "col": 2, "text": "26,050" },
            { "op": "set_table", "table": 1, "start_row": 2, "start_col": 4, "rows": [["185"], ["415"]] },
            { "op": "delete_table_rows", "table": 1, "from": 3 }
        ]),
    );
    let t = table_cells(&e.bytes, 0);
    assert_eq!(t.len(), 6);
    assert_eq!(t[1], vec!["2027", "1,250", "-320", "185"]);
    assert_eq!(t[3], vec!["2030", "7,100", "1,850", "980"]);
    assert_eq!(t[5], vec!["Total", "26,050", "850", "690"]);
    // The new rows carry the row, cell and run properties of the row they copy.
    let x = part_text(&e.bytes, "word/document.xml");
    let src_row = part_text(&input, "word/document.xml");
    let row_of = |xml: &str, needle: &str| {
        let i = xml.find(needle).unwrap();
        let s = xml[..i].rfind("<w:tr").unwrap();
        let e = i + xml[i..].find("</w:tr>").unwrap();
        xml[s..e]
            .replace(needle, "#")
            .replace(r#" xml:space="preserve""#, "")
    };
    assert_eq!(
        row_of(&x, "2030")
            .replace("7,100", "#")
            .replace("1,850", "#")
            .replace(">980<", ">#<"),
        row_of(&src_row, "2029")
            .replace("4,800", "#")
            .replace(">960<", ">#<")
            .replace(">690<", ">#<")
    );
    let err = try_run(
        &input,
        json!([{ "op": "add_table_rows", "table": 2, "rows": [["x"]] }]),
        false,
    )
    .err()
    .unwrap();
    assert!(
        err.contains("table 2 does not exist (the document has 1 tables)"),
        "{err}"
    );
    let err = try_run(
        &input,
        json!([{ "op": "delete_table_rows", "table": 1, "from": 1, "count": 5 }]),
        false,
    )
    .err()
    .unwrap();
    assert!(err.contains("delete_blocks"), "{err}");
}

#[test]
fn headers_and_footers_created_edited_and_first_page() {
    let input = host_corpus!("templates/docx/python-docx-default.docx");
    let e = run(
        &input,
        json!([
            { "op": "set_header", "text": "Công ty CP An Phát — Báo cáo nội bộ" },
            { "op": "set_footer", "paragraphs": [{ "runs": ["Trang ", { "field": "PAGE", "result": "1" }, " / ", { "field": "NUMPAGES", "result": "1" }], "align": "right" }] },
            { "op": "set_header", "type": "first", "text": "Bìa" }
        ]),
    );
    let mut c = changed(&input, &e.bytes);
    c.sort();
    assert_eq!(
        c,
        vec![
            "[Content_Types].xml",
            "word/_rels/document.xml.rels",
            "word/document.xml",
            "word/footer1.xml",
            "word/header1.xml",
            "word/header2.xml"
        ]
    );
    let m = inspect(&e.bytes);
    let hf = m["sections"][0]["headers_footers"].as_array().unwrap();
    assert!(
        hf.iter().any(|h| h["kind"] == "header"
            && h["type"] == "default"
            && h["text"] == "Công ty CP An Phát — Báo cáo nội bộ"),
        "{m}"
    );
    assert!(
        hf.iter().any(|h| h["kind"] == "footer"
            && h["fields"].as_array().unwrap().iter().any(|f| f == "PAGE")),
        "{m}"
    );
    assert_eq!(m["sections"][0]["first_page_different"], true);
    assert!(part_text(&e.bytes, "word/header1.xml").contains(r#"<w:pStyle w:val="Header"/>"#));
    // Editing an existing header keeps its paragraph formatting; the body is untouched.
    let sow = host_corpus!("templates/docx/commonpaper-sow.docx");
    let e = run(&sow, json!([{ "op": "set_header", "text": "SOW — ERP" }]));
    assert_eq!(changed(&sow, &e.bytes), vec!["word/header1.xml"]);
    let err = try_run(
        &input,
        json!([{ "op": "set_footer", "type": "even", "text": "x" }]),
        false,
    )
    .err()
    .unwrap();
    assert!(err.contains("odd and even"), "{err}");
}

#[test]
fn template_becomes_a_document_and_styles_change() {
    let dotx = as_dotx(&host_corpus!("templates/docx/mdword-reference.docx"));
    let ops =
        super::ops::parse_ops(&json!([{ "op": "set_style", "block": 2, "style": "Heading 2" }]))
            .unwrap();
    let e = crate::edit_docx::edit_docx_bytes(&dotx, &ops, false, None, true).unwrap();
    assert!(e.scope.converted_template);
    let g = crate::gate_docx::verify_docx_edit(&dotx, &e.bytes, &e.scope, None);
    assert!(g.ok, "{:?}", g.problems);
    assert!(part_text(&e.bytes, "[Content_Types].xml").contains(super::CT_DOC_MAIN));
    assert_eq!(body(&e.bytes)[1].0, "Heading2");
    assert_eq!(inspect(&dotx)["template"], true);
}

#[test]
#[allow(deprecated)]
fn content_outside_an_edit_takes_the_lists_its_caller_names() {
    use super::build::{Ctx, ParaSpec};
    let mut doc = super::Document::open(fixture("report.docx")).unwrap();
    let styles = doc.styles().unwrap();
    let item = |kind: &str, start| ParaSpec {
        text: Some("Mục".into()),
        list: Some(json!(kind)),
        start,
        ..Default::default()
    };
    let mut ctx = Ctx::new(styles, 9000);
    assert!(ctx.paragraph(&ParaSpec::default()).is_ok());
    let none = ctx.paragraph(&item("number", None)).unwrap_err();
    assert!(none.contains("no numbered list definition"), "{none}");
    ctx.number = Some("77".into());
    let (p, _) = ctx.paragraph(&item("number", None)).unwrap();
    let num = p.child("pPr").and_then(|x| x.child("numPr")).unwrap();
    assert_eq!(super::child_val(num, "numId").as_deref(), Some("77"));
    let start = ctx.paragraph(&item("number", Some(3))).unwrap_err();
    assert!(start.contains("insert_blocks"), "{start}");
}
