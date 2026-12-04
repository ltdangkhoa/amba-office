//! Text, selector, gate and robustness tests on the corpus documents and templates.

use serde_json::json;

use super::test_support::*;
use crate::docx::ops::parse_ops;
use crate::edit_docx::edit_with;
use crate::gate_docx::verify_docx_edit;

const SPLIT: &str = r#"<w:p><w:r><w:t xml:space="preserve">The laws of </w:t></w:r><w:r><w:rPr><w:highlight w:val="yellow"/></w:rPr><w:t>[fill in </w:t></w:r><w:proofErr w:type="spellStart"/><w:r><w:rPr><w:highlight w:val="yellow"/></w:rPr><w:t>state]</w:t></w:r><w:r><w:t>.</w:t></w:r></w:p>"#;

#[test]
fn round_trip_without_ops_changes_nothing() {
    for input in [
        fixture("report.docx"),
        fixture("contract.docx"),
        host_corpus!("templates/docx/commonpaper-psa-v1.1.docx"),
        host_corpus!("templates/docx/mdword-reference.docx"),
    ] {
        let out = super::Document::open(input.clone())
            .unwrap()
            .save()
            .unwrap();
        assert!(changed(&input, &out).is_empty());
        let e = edit_docx_bytes_empty(&input);
        let g = verify_docx_edit(&input, &e, &identity(&input), None);
        assert!(g.ok, "{:?}", g.problems);
    }
}

fn edit_docx_bytes_empty(input: &[u8]) -> Vec<u8> {
    crate::edit_docx::edit_docx_bytes(input, &[], false, None, false)
        .unwrap()
        .bytes
}

fn identity(input: &[u8]) -> super::ops::DocScope {
    crate::edit_docx::edit_docx_bytes(input, &[], false, None, false)
        .unwrap()
        .scope
}

#[test]
fn replace_across_split_runs_keeps_the_runs_formatting() {
    let input = mini(SPLIT);
    let e = run(
        &input,
        json!([{ "op": "replace_text", "find": "[fill in state]", "replace": "Delaware" }]),
    );
    assert_eq!(changed(&input, &e.bytes), vec!["word/document.xml"]);
    assert_eq!(texts(&e.bytes), "The laws of Delaware.");
    let x = part_text(&e.bytes, "word/document.xml");
    assert!(x.contains(r#"<w:r><w:rPr><w:highlight w:val="yellow"/></w:rPr><w:t xml:space="preserve">Delaware</w:t></w:r><w:r><w:t>.</w:t></w:r>"#), "{x}");
    assert!(!x.contains("[fill") && !x.contains("proofErr"), "{x}");
    // A shared prefix stays untouched: only "8" becomes "9".
    let input = mini(r#"<w:p><w:r><w:rPr><w:b/></w:rPr><w:t>Báo cáo ngày 8/10</w:t></w:r></w:p>"#);
    let e = run(
        &input,
        json!([{ "op": "replace_text", "find": "ngày 8/10", "replace": "ngày 9/10" }]),
    );
    let x = part_text(&e.bytes, "word/document.xml");
    assert!(x.contains(r#"<w:t xml:space="preserve">Báo cáo ngày </w:t></w:r><w:r><w:rPr><w:b/></w:rPr><w:t xml:space="preserve">9</w:t></w:r><w:r><w:rPr><w:b/></w:rPr><w:t xml:space="preserve">/10</w:t>"#), "{x}");
}

#[test]
fn replace_appends_after_a_hyperlink_in_the_footer_only() {
    let input = host_corpus!("templates/docx/commonpaper-mutual-nda-v1.0.docx");
    let e = run(
        &input,
        json!([{ "op": "replace_text", "find": "CC BY 4.0.", "replace": "CC BY 4.0. Modified: cover page completed.", "in": "headers_footers" }]),
    );
    assert_eq!(changed(&input, &e.bytes), vec!["word/footer1.xml"]);
    let x = part_text(&e.bytes, "word/footer1.xml");
    assert!(
        x.contains(r#"<w:t>CC BY 4.0</w:t></w:r></w:hyperlink>"#),
        "the link stays: {x}"
    );
    assert!(x.contains(" Modified: cover page completed.</w:t>"), "{x}");
    // Body only: the header text 'SOW' of the SOW template is not touched.
    let sow = host_corpus!("templates/docx/commonpaper-sow.docx");
    let e = run(
        &sow,
        json!([{ "op": "replace_text", "find": "SOW", "replace": "SOW — Dự án ERP An Phát", "in": "headers_footers" }]),
    );
    assert_eq!(changed(&sow, &e.bytes), vec!["word/header1.xml"]);
}

#[test]
fn cjk_and_vietnamese_text_occurrences_and_errors() {
    let input = fixture("contract.docx");
    let e = run(
        &input,
        json!([
            { "op": "replace_text", "find": "Signed for and on behalf of the Provider.", "replace": "代表して署名 · 서명 · Ký thay mặt Bên cung cấp." },
            { "op": "set_text", "anchor": "Điều khoản thanh toán", "text": "Thanh toán trong vòng 15 ngày." },
            { "op": "replace_text", "find": "month", "replace": "tháng", "occurrence": 2 }
        ]),
    );
    let t = texts(&e.bytes);
    assert!(
        t.contains("代表して署名 · 서명 · Ký thay mặt Bên cung cấp.")
            && t.contains("Thanh toán trong vòng 15 ngày."),
        "{t}"
    );
    let cells = table_cells(&e.bytes, 0);
    assert_eq!(
        (cells[1][1].as_str(), cells[2][1].as_str()),
        ("month", "tháng")
    );
    let err = |ops| try_run(&input, ops, false).err().unwrap_or_default();
    assert!(
        err(json!([{ "op": "replace_text", "find": "nowhere", "replace": "x" }]))
            .contains("not found")
    );
    assert!(
        err(json!([{ "op": "set_text", "anchor": "month", "text": "x" }]))
            .contains("give 'occurrence'")
    );
    assert!(err(json!([{ "op": "set_text", "block": 99, "text": "x" }]))
        .contains("block 99 does not exist"));
    assert!(
        err(json!([{ "op": "set_text", "block": 14, "text": "x" }])).contains("not a paragraph")
    );
}

#[test]
fn fields_are_never_cut() {
    let input = mini(
        r#"<w:p><w:r><w:t xml:space="preserve">Page </w:t></w:r><w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText> PAGE </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:t>3</w:t></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r><w:r><w:t xml:space="preserve"> of the report</w:t></w:r></w:p>"#,
    );
    let err = try_run(
        &input,
        json!([{ "op": "replace_text", "find": "Page 3 of", "replace": "Trang" }]),
        false,
    )
    .err()
    .unwrap();
    assert!(err.contains("boundary"), "{err}");
    let e = run(
        &input,
        json!([{ "op": "replace_text", "find": "of the report", "replace": "của báo cáo" }]),
    );
    assert!(part_text(&e.bytes, "word/document.xml").contains("<w:instrText> PAGE </w:instrText>"));
}

#[test]
fn bookmarks_and_content_controls() {
    let input = mini(concat!(
        r#"<w:p><w:r><w:t xml:space="preserve">Client: </w:t></w:r><w:bookmarkStart w:id="0" w:name="client"/><w:r><w:rPr><w:b/></w:rPr><w:t>ACME</w:t></w:r><w:bookmarkEnd w:id="0"/><w:r><w:t xml:space="preserve"> Ltd.</w:t></w:r></w:p>"#,
        r#"<w:p><w:r><w:t xml:space="preserve">Date: </w:t></w:r><w:sdt><w:sdtPr><w:alias w:val="Signing date"/><w:tag w:val="date"/><w:showingPlcHdr/></w:sdtPr><w:sdtContent><w:r><w:rPr><w:color w:val="808080"/></w:rPr><w:t>Click to enter a date.</w:t></w:r></w:sdtContent></w:sdt></w:p>"#,
        r#"<w:sdt><w:sdtPr><w:tag w:val="scope"/></w:sdtPr><w:sdtContent><w:p><w:r><w:t>[Describe the scope]</w:t></w:r></w:p><w:p><w:r><w:t>second line</w:t></w:r></w:p></w:sdtContent></w:sdt>"#
    ));
    let e = run(
        &input,
        json!([
            { "op": "set_text", "bookmark": "client", "text": "Công ty Minh An" },
            { "op": "set_text", "content_control": "Signing date", "text": "10/10/2026" },
            { "op": "set_text", "content_control": "scope", "text": "Kế toán và thuế" }
        ]),
    );
    let t = texts(&e.bytes);
    assert!(
        t.contains("Client: Công ty Minh An Ltd.")
            && t.contains("Date: 10/10/2026")
            && t.contains("Kế toán và thuế"),
        "{t}"
    );
    assert!(!t.contains("second line"));
    let x = part_text(&e.bytes, "word/document.xml");
    assert!(
        x.contains(r#"<w:rPr><w:b/></w:rPr><w:t xml:space="preserve">Công ty Minh An</w:t>"#)
            && !x.contains("showingPlcHdr"),
        "{x}"
    );
    let m = inspect(&input);
    assert_eq!(m["blocks"][0]["bookmarks"], json!(["client"]));
    assert_eq!(m["content_controls"].as_array().unwrap().len(), 2);
}

#[test]
fn gate_compares_undeclared_blocks_canonically_not_byte_for_byte() {
    use crate::verifier::xml::{El, Node};
    let input = fixture("report.docx");
    let ops = parse_ops(
        &json!([{ "op": "replace_text", "find": "USD 410 million", "replace": "USD 465 million" }]),
    )
    .unwrap();
    // An undeclared block whose tree differs only in attribute order and whitespace is the
    // same block (office-perf: identical trees skip canonicalising, others still compare).
    fn reorder(e: &mut El) -> bool {
        if e.attrs.len() >= 2 {
            e.attrs.reverse();
            return true;
        }
        e.children.iter_mut().any(|n| match n {
            Node::El(c) => reorder(c),
            _ => false,
        })
    }
    let e = edit_with(&input, &ops, false, None, false, |d| {
        let k = (0usize..).find(|k| !d.changed.contains(k)).unwrap();
        let b = d.block_mut(k)?;
        b.children.push(Node::Text("\n  ".into()));
        let _ = reorder(b);
        d.changed.remove(&k);
        Ok(())
    })
    .unwrap();
    let g = verify_docx_edit(&input, &e.bytes, &e.scope, None);
    assert!(g.ok, "{:?}", g.problems);
}

#[test]
fn gate_rejects_changes_outside_the_declared_scope() {
    let input = fixture("report.docx");
    let ops = parse_ops(
        &json!([{ "op": "replace_text", "find": "USD 410 million", "replace": "USD 465 million" }]),
    )
    .unwrap();
    // Another block changed behind the ops' back.
    let e = edit_with(&input, &ops, false, None, false, |d| {
        let b = d.block_mut(0)?;
        b.children.clear();
        d.changed.remove(&0);
        Ok(())
    })
    .unwrap();
    let g = verify_docx_edit(&input, &e.bytes, &e.scope, None);
    assert!(
        g.problems.iter().any(|p| p.contains("block 1 changed")),
        "{:?}",
        g.problems
    );
    // A part nothing declared.
    let e = edit_with(&input, &ops, false, None, false, |d| {
        let s = d.doc("word/styles.xml")?;
        s.root.children.clear();
        d.touch("word/styles.xml");
        Ok(())
    })
    .unwrap();
    let g = verify_docx_edit(&input, &e.bytes, &e.scope, None);
    assert!(
        g.problems
            .iter()
            .any(|p| p.contains("part word/styles.xml changed")),
        "{:?}",
        g.problems
    );
    // A block removed without being declared.
    let e = edit_with(&input, &ops, false, None, false, |d| {
        d.remove_block(3)?;
        d.changed.remove(&3);
        Ok(())
    })
    .unwrap();
    let g = verify_docx_edit(&input, &e.bytes, &e.scope, None);
    assert!(
        g.problems.iter().any(|p| p.contains("body blocks")),
        "{:?}",
        g.problems
    );
    // An unknown style id written into a paragraph.
    let e = edit_with(&input, &ops, false, None, false, |d| {
        let b = d.block_mut(2)?;
        let ppr = b.child_mut("pPr").unwrap();
        ppr.child_mut("pStyle").unwrap().set("w:val", "Nope");
        Ok(())
    })
    .unwrap();
    let g = verify_docx_edit(&input, &e.bytes, &e.scope, None);
    assert!(
        g.problems
            .iter()
            .any(|p| p.contains("integrity") && p.contains("Nope")),
        "{:?}",
        g.problems
    );
}

#[test]
fn declared_scope_limits_the_batch() {
    let input = fixture("report.docx");
    let ops = parse_ops(
        &json!([{ "op": "replace_text", "find": "USD 410 million", "replace": "USD 465 million" }]),
    )
    .unwrap();
    let limit = super::ops::Limit {
        blocks: Some(vec![1]),
        ..Default::default()
    };
    let err = crate::edit_docx::edit_docx_bytes(&input, &ops, false, Some(&limit), false)
        .err()
        .unwrap();
    assert!(err.contains("block 9, outside the declared scope"), "{err}");
    let ok = super::ops::Limit {
        blocks: Some(vec![9]),
        structure: Some(false),
        headers_footers: Some(false),
    };
    assert!(crate::edit_docx::edit_docx_bytes(&input, &ops, false, Some(&ok), false).is_ok());
    let add = parse_ops(&json!([{ "op": "insert_blocks", "blocks": ["x"] }])).unwrap();
    let err = crate::edit_docx::edit_docx_bytes(&input, &add, false, Some(&ok), false)
        .err()
        .unwrap();
    assert!(err.contains("scope.structure"), "{err}");
}
