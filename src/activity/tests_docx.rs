//! Activity targets for docx: intent per op family, block shifts within a batch, heading
//! resolution against a document, applied targets from a real edit, and the JSON shape.

use serde_json::{json, Value};

use super::*;
use crate::docx::test_support::{mini, run};

fn dops(v: Value) -> Vec<crate::docx::ops::Op> {
    crate::docx::ops::parse_ops(&v).unwrap_or_else(|e| panic!("{e}"))
}

fn spans(s: &TargetSet) -> Vec<(SummaryKey, Option<(u32, u32)>)> {
    s.targets
        .iter()
        .map(|t| (t.summary.key, t.paragraphs.map(|p| (p.from, p.to))))
        .collect()
}

fn p(text: &str) -> String {
    format!(r#"<w:p><w:r><w:t xml:space="preserve">{text}</w:t></w:r></w:p>"#)
}

fn h1(text: &str) -> String {
    format!(r#"<w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:r><w:t>{text}</w:t></w:r></w:p>"#)
}

fn h2(text: &str) -> String {
    format!(r#"<w:p><w:pPr><w:pStyle w:val="Heading2"/></w:pPr><w:r><w:t>{text}</w:t></w:r></w:p>"#)
}

const TABLE: &str = r#"<w:tbl><w:tblPr/><w:tblGrid><w:gridCol w:w="2000"/></w:tblGrid><w:tr><w:tc><w:p><w:r><w:t>cell</w:t></w:r></w:p></w:tc></w:tr></w:tbl>"#;

/// 1 Intro (H1), 2 text, 3 Payment (H1), 4 Terms (H2), 5 text, 6 table, 7 Scope (H1), 8 text.
fn sample() -> Vec<u8> {
    mini(
        &[
            h1("Intro"),
            p("Hello."),
            h1("Payment"),
            h2("Terms"),
            p("Pay in 30 days."),
            TABLE.to_string(),
            h1("Scope"),
            p("All work."),
        ]
        .concat(),
    )
}

#[test]
fn docx_intent_per_op_family() {
    let s = intent_docx(&dops(json!([
        {"op": "replace_text", "find": "ACME", "replace": "Amba"},
        {"op": "set_text", "block": 2, "text": "Hi"},
        {"op": "set_style", "heading": "Scope", "style": "Heading2"},
        {"op": "set_cell", "table": 1, "row": 1, "col": 1, "text": "x"},
        {"op": "set_table", "table": 1, "rows": [["a"]]},
        {"op": "add_table_rows", "table": 1, "rows": [["b"]]},
        {"op": "delete_table_rows", "table": 1, "from": 2},
        {"op": "set_header", "text": "Head"},
        {"op": "set_footer", "text": "Foot", "type": "first"},
        {"op": "update_fields"},
        {"op": "set_page", "orientation": "landscape"},
        {"op": "format_paragraphs", "target": {"blocks": [5, 6]}, "align": "justify", "space_after_pt": 6},
        {"op": "format_runs", "target": "body", "font": "Arial"},
    ])));
    assert_eq!(
        spans(&s),
        vec![
            (SummaryKey::ReplaceText, None),
            (SummaryKey::SetText, Some((2, 2))),
            (SummaryKey::ParagraphStyle, None),
            (SummaryKey::EditTable, None),
            (SummaryKey::EditTable, None),
            (SummaryKey::AddTableRows, None),
            (SummaryKey::DeleteTableRows, None),
            (SummaryKey::HeaderFooter, None),
            (SummaryKey::HeaderFooter, None),
            (SummaryKey::UpdateFields, None),
            (SummaryKey::PageSetup, None),
            (SummaryKey::FormatParagraphs, Some((5, 6))),
            (SummaryKey::FormatText, None),
        ]
    );
    let a = |i: usize| serde_json::to_value(&s.targets[i].summary.args).unwrap();
    assert_eq!(
        a(0),
        json!({"find": "ACME", "replace": "Amba", "in": "all", "all": true})
    );
    assert_eq!(a(2), json!({"heading": "Scope", "style": "Heading2"}));
    assert_eq!(a(3), json!({"table": 1, "row": 1, "col": 1}));
    assert_eq!(a(8), json!({"part": "footer", "type": "first"}));
    assert_eq!(a(11), json!({"kinds": ["align", "spaceAfter"]}));
    assert_eq!(a(12), json!({"kinds": ["font"], "body": true}));
}

#[test]
fn docx_block_shifts_within_a_batch() {
    let s = intent_docx(&dops(json!([
        {"op": "set_text", "block": 5, "text": "a"},
        {"op": "format_runs", "target": {"block": 2}, "bold": true},
        {"op": "insert_blocks", "block": 3, "position": "before", "blocks": [{"text": "x"}, {"text": "y"}]},
        {"op": "insert_page_break", "before_block": 1},
        {"op": "delete_blocks", "block": 9},
        {"op": "insert_blocks", "blocks": [{"text": "end"}]},
    ])));
    // set_text 5 → 7 (two blocks inserted at 3) → 8 (page break at 1); deleting block 9
    // leaves it. format 2 → 2 → 3; the inserted 3–4 → 4–5.
    assert_eq!(
        spans(&s),
        vec![
            (SummaryKey::SetText, Some((8, 8))),
            (SummaryKey::FormatText, Some((3, 3))),
            (SummaryKey::InsertBlocks, Some((4, 5))),
            (SummaryKey::PageBreak, Some((1, 1))),
            (SummaryKey::DeleteBlocks, Some((9, 9))),
            (SummaryKey::InsertBlocks, None),
        ]
    );
    assert_eq!(s.targets[5].summary.args["position"], "end");
    // A content-addressed structural op makes earlier numbers unknown.
    let s = intent_docx(&dops(json!([
        {"op": "set_text", "block": 5, "text": "a"},
        {"op": "replace_section", "heading": "Payment", "blocks": [{"text": "new"}]},
    ])));
    assert_eq!(
        spans(&s),
        vec![
            (SummaryKey::SetText, None),
            (SummaryKey::ReplaceSection, None)
        ]
    );
    assert_eq!(s.targets[0].summary.args["block"], 5);
}

#[test]
fn docx_headings_resolve_against_the_document() {
    let doc = sample();
    let s = intent_docx(&dops(json!([
        {"op": "format_paragraphs", "target": {"heading": "Payment"}, "align": "center"},
        {"op": "set_style", "heading": "Terms", "style": "Heading1"},
        {"op": "set_text", "anchor": "30 days", "text": "Pay in 45 days."},
        {"op": "replace_section", "heading": "Scope", "blocks": [{"text": "x"}]},
        {"op": "set_cell", "table": 1, "row": 1, "col": 1, "text": "y"},
        {"op": "format_runs", "target": "body", "size_pt": 11},
        {"op": "format_runs", "target": {"heading": "Nope"}, "size_pt": 11},
    ])));
    let resolved: Vec<Option<(u32, u32)>> = s
        .targets
        .iter()
        .map(|t| resolve_docx(t, &doc).paragraphs.map(|p| (p.from, p.to)))
        .collect();
    assert_eq!(
        resolved,
        vec![
            Some((3, 6)), // Payment + its section (Terms is a lower level), up to Scope
            Some((4, 4)), // a paragraph selector: the heading paragraph only
            Some((5, 5)),
            Some((7, 8)),
            Some((6, 6)),
            Some((1, 8)),
            None, // not in the document: unchanged
        ]
    );
    // Already placed, other kinds and bad bytes are returned unchanged.
    let placed = intent_docx(&dops(json!([{"op": "set_text", "block": 2, "text": "a"}])));
    assert_eq!(resolve_docx(&placed.targets[0], &doc), placed.targets[0]);
    assert_eq!(resolve_docx(&s.targets[0], b"not a zip"), s.targets[0]);
    let x = whole_file(FileKind::Xlsx);
    assert_eq!(resolve_docx(&x.targets[0], &doc), x.targets[0]);
}

#[test]
fn docx_format_paragraphs_on_a_heading_json() {
    let s = intent_docx(&dops(json!([
        {"op": "format_paragraphs", "target": {"heading": "Payment"}, "align": "justify", "line": {"rule": "auto", "value": 1.15}}
    ])));
    let v = serde_json::to_value(&s).unwrap();
    assert_eq!(
        v,
        json!({"targets": [{"kind": "docx", "sheet": null, "ranges": [], "paragraphs": null,
            "slides": [], "shapes": [], "wholeFile": false,
            "summary": {"key": "format_paragraphs",
                "args": {"heading": "Payment", "section": true, "kinds": ["align", "line"]}}}],
            "collapsed": false})
    );
    let r = resolve_docx(&s.targets[0], &sample());
    assert_eq!(
        serde_json::to_value(r.paragraphs).unwrap(),
        json!({"from": 3, "to": 6})
    );
}

#[test]
fn applied_docx_from_a_real_edit() {
    let doc = sample();
    let e = run(
        &doc,
        json!([
            {"op": "set_text", "block": 2, "text": "Hello again."},
            {"op": "insert_blocks", "block": 5, "blocks": [{"text": "a"}, {"text": "b"}]},
            {"op": "delete_blocks", "block": 10},
            {"op": "set_header", "text": "Head"},
        ]),
    );
    let s = applied_docx(&e.scope, e.blocks_after);
    let got = spans(&s);
    assert!(
        got.contains(&(SummaryKey::ChangedBlocks, Some((2, 2)))),
        "{got:?}"
    );
    assert!(
        got.contains(&(SummaryKey::ChangedBlocks, Some((6, 7)))),
        "{got:?}"
    );
    // Block 10 after the insert was "All work." (original 8); it is gone, so the marker sits
    // at the end of the body.
    assert!(
        got.contains(&(SummaryKey::DeleteBlocks, Some((9, 9)))),
        "{got:?}"
    );
    assert!(
        got.iter().any(|(k, _)| *k == SummaryKey::HeaderFooter),
        "{got:?}"
    );
    let n: u64 = s
        .targets
        .iter()
        .filter(|t| t.summary.key == SummaryKey::ChangedBlocks)
        .map(|t| t.summary.args["n"].as_u64().unwrap())
        .sum();
    assert_eq!(n, 3);
}
