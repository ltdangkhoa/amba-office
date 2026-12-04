//! Layout ops (TASK-849): `set_page`, `format_paragraphs`, `format_runs`,
//! `insert_page_break` on synthetic documents, untracked and tracked, through the gate.

use serde_json::{json, Value};

use super::test_support::*;
use crate::docx_layout::{layout_docx, LayoutOptions};
use crate::edit_docx::edit_with;
use crate::gate_docx::verify_docx_edit;
use crate::text::FontLibrary;

fn doc_xml(b: &[u8]) -> String {
    part_text(b, "word/document.xml")
}

fn p(text: &str) -> String {
    format!(r#"<w:p><w:r><w:t xml:space="preserve">{text}</w:t></w:r></w:p>"#)
}

fn h1(text: &str) -> String {
    format!(r#"<w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:r><w:t>{text}</w:t></w:r></w:p>"#)
}

/// The JSON object a `set_page` result line carries.
fn page_report(line: &str) -> Value {
    let i = line
        .find('{')
        .unwrap_or_else(|| panic!("no report in '{line}'"));
    serde_json::from_str(&line[i..]).unwrap()
}

/// Applying the batch again to its own output changes nothing more (formatting merges).
fn idempotent(out: &[u8], ops: Value) {
    let again = run(out, ops);
    assert_eq!(doc_xml(&again.bytes), doc_xml(out));
    let reopened = super::Document::open(again.bytes.clone())
        .unwrap()
        .save()
        .unwrap();
    assert!(changed(&again.bytes, &reopened).is_empty());
}

/// Tracked and untracked runs both pass the gate (which checks accept-all = untracked).
fn tracked(input: &[u8], ops: Value) -> String {
    let t = run_t(input, ops.clone(), true);
    let u = run(input, ops);
    assert_eq!(accepted(&t.bytes), accepted(&u.bytes));
    doc_xml(&t.bytes)
}

#[test]
fn set_page_a4_landscape_swaps_width_and_height_and_reports_the_page() {
    let input = mini(&p("Body"));
    let ops = json!([{ "op": "set_page", "size": "A4", "orientation": "landscape" }]);
    let e = run(&input, ops.clone());
    let x = doc_xml(&e.bytes);
    assert!(
        x.contains(r#"<w:pgSz w:w="16838" w:h="11906" w:orient="landscape"/>"#),
        "{x}"
    );
    let r = page_report(&e.applied[0]);
    assert_eq!(r["size"], "A4");
    assert_eq!(r["orientation"], "landscape");
    assert_eq!(r["w_mm"], 297.0);
    assert_eq!(r["h_mm"], 210.0);
    assert_eq!(r["margins_mm"]["left"], 25.4);
    // The block holding the section is declared as page setup, not as changed content.
    assert_eq!(
        e.scope.page_setup.iter().copied().collect::<Vec<_>>(),
        vec![1]
    );
    assert!(e.scope.changed.is_empty());
    idempotent(&e.bytes, ops);

    // Back to portrait: the orientation attribute goes, the sides swap back.
    let back = run(
        &e.bytes,
        json!([{ "op": "set_page", "orientation": "portrait" }]),
    );
    assert!(doc_xml(&back.bytes).contains(r#"<w:pgSz w:w="11906" w:h="16838"/>"#));
    // A size in mm is taken as given; a named size keeps the current orientation.
    let custom = run(
        &input,
        json!([{ "op": "set_page", "size": { "w_mm": 200, "h_mm": 100 } }]),
    );
    assert_eq!(page_report(&custom.applied[0])["orientation"], "landscape");
    let kept = run(&e.bytes, json!([{ "op": "set_page", "size": "A5" }]));
    let r = page_report(&kept.applied[0]);
    assert_eq!(
        (r["size"].as_str(), r["w_mm"].as_f64()),
        (Some("A5"), Some(210.0))
    );
}

#[test]
fn set_page_margins_merge_only_the_given_keys() {
    let input = mini(&p("Body"));
    let e = run(
        &input,
        json!([{ "op": "set_page", "margins_mm": { "top": 15, "left": 20 } }]),
    );
    let x = doc_xml(&e.bytes);
    assert!(
        x.contains(r#"<w:pgMar w:top="850" w:right="1440" w:bottom="1440" w:left="1134" w:header="708" w:footer="708" w:gutter="0"/>"#),
        "{x}"
    );
    assert!(
        x.contains(r#"<w:pgSz w:w="11906" w:h="16838"/>"#),
        "size kept"
    );
    let r = page_report(&e.applied[0]);
    assert_eq!(r["margins_mm"]["top"], 15.0);
    assert_eq!(r["margins_mm"]["left"], 20.0);
    assert_eq!(r["margins_mm"]["right"], 25.4);
    assert_eq!(r["margins_mm"]["header"], 12.5);
    assert_eq!(r["text_w_mm"], 164.6);
}

#[test]
fn set_page_rejects_bad_sections_and_absurd_values() {
    let input = mini(&p("Body"));
    let err = |ops: Value| try_run(&input, ops, false).err().expect("rejected");
    assert!(
        err(json!([{ "op": "set_page", "section": 2, "size": "A4" }]))
            .contains("section 2 does not exist (the document has 1 section(s))")
    );
    assert!(
        err(json!([{ "op": "set_page", "margins_mm": { "left": 120, "right": 100 } }]))
            .contains("text width")
    );
    assert!(
        err(json!([{ "op": "set_page", "margins_mm": { "top": 400 } }])).contains("out of range")
    );
    assert!(err(json!([{ "op": "set_page", "size": "B5" }])).contains("'size' must be"));
    assert!(
        err(json!([{ "op": "set_page", "size": { "w_mm": 5000, "h_mm": 297 } }]))
            .contains("out of range")
    );
    assert!(
        err(json!([{ "op": "set_page", "orientation": "sideways" }]))
            .contains("portrait or landscape")
    );
    assert!(err(json!([{ "op": "set_page" }])).contains("at least one"));
    assert!(
        err(json!([{ "op": "set_page", "margins_mm": { "inner": 3 } }])).contains("unknown field")
    );
}

const TWO_SECTIONS: &str = r#"<w:p><w:r><w:t>Cover</w:t></w:r></w:p><w:p><w:pPr><w:sectPr><w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440" w:header="708" w:footer="708" w:gutter="0"/><w:cols w:space="708"/></w:sectPr></w:pPr><w:r><w:t>End of section one</w:t></w:r></w:p><w:p><w:r><w:t>Second section</w:t></w:r></w:p>"#;

#[test]
fn set_page_on_a_section_break_paragraph_keeps_the_paragraph() {
    let input = mini(TWO_SECTIONS);
    let e = run(
        &input,
        json!([{ "op": "set_page", "section": 1, "orientation": "landscape", "margins_mm": { "top": 10 } }]),
    );
    let x = doc_xml(&e.bytes);
    assert!(x.contains(r#"<w:pPr><w:sectPr><w:pgSz w:w="16838" w:h="11906" w:orient="landscape"/><w:pgMar w:top="567" "#), "{x}");
    assert!(x.contains(
        r#"<w:cols w:space="708"/></w:sectPr></w:pPr><w:r><w:t>End of section one</w:t>"#
    ));
    assert_eq!(page_report(&e.applied[0])["section"], 1);
    assert_eq!(texts(&e.bytes), "Cover\nEnd of section one\nSecond section");
    // The final section is untouched.
    assert!(x.contains(r#"<w:sectPr><w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1440""#));
}

#[test]
fn the_gate_allows_only_the_declared_page_setup() {
    let input = mini(TWO_SECTIONS);
    let ops = super::ops::parse_ops(&json!([{ "op": "set_page", "section": 2, "size": "Letter" }]))
        .unwrap();
    let check = |hook: fn(&mut super::Document) -> crate::opc::EResult<()>| {
        let e = edit_with(&input, &ops, false, None, false, hook).unwrap();
        verify_docx_edit(&input, &e.bytes, &e.scope, None)
    };
    assert!(check(|_| Ok(())).ok);
    // Section 1 was not declared: changing its page size fails the gate.
    let g = check(|d| {
        let b = d.block_raw_mut(1)?;
        let s = b.child_mut("pPr").unwrap().child_mut("sectPr").unwrap();
        s.child_mut("pgSz").unwrap().set("w:w", "12240");
        Ok(())
    });
    assert!(
        !g.ok && g.problems.iter().any(|p| p.contains("block 2")),
        "{:?}",
        g.problems
    );
    // Section 2's other properties stay protected.
    let g = check(|d| {
        let last = d.block_count()? - 1;
        let s = d.block_raw_mut(last)?;
        s.children.push(crate::verifier::xml::Node::El(
            crate::verifier::xml::El::new("w:vAlign").with_attr("w:val", "center"),
        ));
        Ok(())
    });
    assert!(!g.ok, "an undeclared section property change passed");
}

#[test]
fn format_paragraphs_merges_alignment_spacing_and_indents() {
    let input = mini(&format!(
        r#"{}<w:p><w:pPr><w:keepNext/><w:spacing w:before="100" w:beforeAutospacing="1" w:after="200"/><w:ind w:left="720" w:hanging="360"/><w:outlineLvl w:val="2"/></w:pPr><w:r><w:t>Existing</w:t></w:r></w:p>"#,
        p("Plain")
    ));
    let ops = json!([{
        "op": "format_paragraphs", "target": { "blocks": [1, 2] },
        "align": "justify", "space_before_pt": 6, "line": { "rule": "auto", "value": 1.15 },
        "indent_mm": { "first_line": 5 }, "keep_lines": true, "page_break_before": false
    }]);
    let e = run(&input, ops.clone());
    let x = doc_xml(&e.bytes);
    assert!(x.contains(r#"<w:p><w:pPr><w:keepLines/><w:pageBreakBefore w:val="0"/><w:spacing w:before="120" w:line="276" w:lineRule="auto"/><w:ind w:firstLine="283"/><w:jc w:val="both"/></w:pPr><w:r><w:t xml:space="preserve">Plain</w:t>"#), "{x}");
    // Existing properties stay; after and left are kept, the autospacing and hanging go.
    assert!(x.contains(r#"<w:pPr><w:keepNext/><w:keepLines/><w:pageBreakBefore w:val="0"/><w:spacing w:after="200" w:before="120" w:line="276" w:lineRule="auto"/><w:ind w:left="720" w:firstLine="283"/><w:jc w:val="both"/><w:outlineLvl w:val="2"/></w:pPr>"#), "{x}");
    assert_eq!(
        e.scope.changed.iter().copied().collect::<Vec<_>>(),
        vec![0, 1]
    );
    idempotent(&e.bytes, ops);
}

#[test]
fn format_paragraphs_line_spacing_exact_and_at_least() {
    let input = mini(&p("A"));
    let e = run(
        &input,
        json!([{ "op": "format_paragraphs", "target": "body", "line": { "rule": "exact", "value": 12 }, "space_after_pt": 0 }]),
    );
    assert!(
        doc_xml(&e.bytes).contains(r#"<w:spacing w:after="0" w:line="240" w:lineRule="exact"/>"#)
    );
    let e = run(
        &e.bytes,
        json!([{ "op": "format_paragraphs", "target": { "block": 1 }, "line": { "rule": "at_least", "value": 14.5 } }]),
    );
    assert!(
        doc_xml(&e.bytes).contains(r#"<w:spacing w:after="0" w:line="290" w:lineRule="atLeast"/>"#)
    );
    let err = try_run(&input, json!([{ "op": "format_paragraphs", "target": "body", "line": { "rule": "double", "value": 2 } }]), false).err().unwrap();
    assert!(err.contains("auto, exact or at_least"), "{err}");
    let err = try_run(
        &input,
        json!([{ "op": "format_paragraphs", "target": "body" }]),
        false,
    )
    .err()
    .unwrap();
    assert!(err.contains("at least one"), "{err}");
    let err = try_run(
        &input,
        json!([{ "op": "format_paragraphs", "target": { "blocks": [1, 5] }, "align": "left" }]),
        false,
    )
    .err()
    .unwrap();
    assert!(err.contains("block 5 does not exist"), "{err}");
    let err = try_run(
        &input,
        json!([{ "op": "format_paragraphs", "target": "all", "align": "left" }]),
        false,
    )
    .err()
    .unwrap();
    assert!(err.contains("'target' must be"), "{err}");
}

#[test]
fn heading_targets_take_the_section_and_reject_ambiguity() {
    let body = [
        h1("Payment"),
        p("Pay in 30 days."),
        h1("Term"),
        p("One year."),
        h1("Payment"),
        p("Second payment section."),
    ]
    .concat();
    let input = mini(&body);
    let err = try_run(
        &input,
        json!([{ "op": "format_runs", "target": { "heading": "Payment" }, "size_pt": 9 }]),
        false,
    )
    .err()
    .unwrap();
    assert!(
        err.contains("2 paragraphs with heading 'Payment' (blocks 1 'Payment', 5 'Payment')"),
        "{err}"
    );
    let e = run(
        &input,
        json!([{ "op": "format_runs", "target": { "heading": "Term" }, "size_pt": 9 }]),
    );
    assert_eq!(
        e.scope.changed.iter().copied().collect::<Vec<_>>(),
        vec![2, 3]
    );
    assert!(
        e.applied[0].contains("section 'Term' (blocks 3–4)"),
        "{}",
        e.applied[0]
    );
    let e = run(
        &input,
        json!([{ "op": "format_runs", "target": { "heading": "Payment", "occurrence": 2 }, "bold": true }]),
    );
    assert_eq!(
        e.scope.changed.iter().copied().collect::<Vec<_>>(),
        vec![4, 5]
    );
}

const FIELD: &str = r#"<w:p><w:r><w:t xml:space="preserve">Page </w:t></w:r><w:r><w:rPr><w:sz w:val="20"/></w:rPr><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve"> PAGE </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:t>1</w:t></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r></w:p>"#;

#[test]
fn format_runs_skips_field_codes_and_keeps_szcs_with_sz() {
    let input = mini(&format!(
        r#"{FIELD}<w:p><w:r><w:rPr><w:rFonts w:asciiTheme="minorHAnsi" w:hAnsiTheme="minorHAnsi" w:hint="eastAsia"/><w:sz w:val="28"/><w:szCs w:val="30"/><w:lang w:val="vi-VN"/></w:rPr><w:t>Big</w:t></w:r></w:p><w:p/>"#
    ));
    let ops = json!([{ "op": "format_runs", "target": "body", "size_pt": 9, "font": "Arial", "italic": true, "underline": false, "color": "#1f3864" }]);
    let e = run(&input, ops.clone());
    let x = doc_xml(&e.bytes);
    let fmt = r#"<w:rPr><w:rFonts w:ascii="Arial" w:hAnsi="Arial" w:eastAsia="Arial" w:cs="Arial"/><w:i/><w:iCs/><w:color w:val="1F3864"/><w:sz w:val="18"/><w:szCs w:val="18"/><w:u w:val="none"/></w:rPr>"#;
    // Field code runs are left as they are; the result run is formatted.
    assert!(x.contains(&format!(
        r#"<w:r>{fmt}<w:t xml:space="preserve">Page </w:t></w:r><w:r><w:rPr><w:sz w:val="20"/></w:rPr><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve"> PAGE </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r>{fmt}<w:t>1</w:t></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r>"#
    )), "{x}");
    // Theme fonts go, the hint and the language stay, szCs follows sz.
    assert!(x.contains(r#"<w:rPr><w:rFonts w:hint="eastAsia" w:ascii="Arial" w:hAnsi="Arial" w:eastAsia="Arial" w:cs="Arial"/><w:i/><w:iCs/><w:color w:val="1F3864"/><w:sz w:val="18"/><w:szCs w:val="18"/><w:u w:val="none"/><w:lang w:val="vi-VN"/></w:rPr><w:t>Big</w:t>"#), "{x}");
    // Paragraph marks too, so an empty line shrinks.
    assert!(
        x.contains(&format!("<w:p><w:pPr>{fmt}</w:pPr></w:p>")),
        "{x}"
    );
    assert!(
        e.applied[0].contains("4 field-code run(s) left as they are"),
        "{}",
        e.applied[0]
    );
    idempotent(&e.bytes, ops);
    let err = try_run(
        &input,
        json!([{ "op": "format_runs", "target": "body", "color": "blue" }]),
        false,
    )
    .err()
    .unwrap();
    assert!(err.contains("6 hex digits"), "{err}");
}

#[test]
fn formatting_reaches_table_cells_and_keeps_the_section_break() {
    let table = r#"<w:tbl><w:tblPr><w:tblW w:w="0" w:type="auto"/></w:tblPr><w:tblGrid><w:gridCol w:w="4000"/><w:gridCol w:w="4000"/></w:tblGrid><w:tr><w:tc><w:p><w:r><w:t>A1</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>B1</w:t></w:r></w:p><w:p><w:r><w:t>B1 second</w:t></w:r></w:p></w:tc></w:tr></w:tbl>"#;
    let input = mini(&format!("{TWO_SECTIONS}{table}"));
    let ops = json!([
        { "op": "format_paragraphs", "target": "body", "align": "center", "space_after_pt": 3 },
        { "op": "format_runs", "target": "body", "size_pt": 10, "bold": true }
    ]);
    let e = run(&input, ops.clone());
    let x = doc_xml(&e.bytes);
    assert_eq!(x.matches(r#"<w:jc w:val="center"/>"#).count(), 6, "{x}");
    assert!(x.contains(r#"<w:tc><w:p><w:pPr><w:spacing w:after="60"/><w:jc w:val="center"/><w:rPr><w:b/><w:bCs/><w:sz w:val="20"/><w:szCs w:val="20"/></w:rPr></w:pPr><w:r><w:rPr><w:b/><w:bCs/><w:sz w:val="20"/><w:szCs w:val="20"/></w:rPr><w:t>A1</w:t>"#), "{x}");
    // The section break stays in its paragraph, after the mark's run properties.
    assert!(x.contains(r#"<w:jc w:val="center"/><w:rPr><w:b/><w:bCs/><w:sz w:val="20"/><w:szCs w:val="20"/></w:rPr><w:sectPr><w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440" w:header="708" w:footer="708" w:gutter="0"/><w:cols w:space="708"/></w:sectPr></w:pPr><w:r>"#), "{x}");
    assert_eq!(
        texts(&e.bytes),
        "Cover\nEnd of section one\nSecond section\n1x2"
    );
    idempotent(&e.bytes, ops);
}

#[test]
fn insert_page_break_goes_before_the_block() {
    let input = mini(&[p("One"), p("Two"), p("Three")].concat());
    let e = run(
        &input,
        json!([{ "op": "insert_page_break", "before_block": 3 }]),
    );
    let x = doc_xml(&e.bytes);
    assert!(x.contains(r#"<w:t xml:space="preserve">Two</w:t></w:r></w:p><w:p><w:r><w:br w:type="page"/></w:r></w:p><w:p><w:r><w:t xml:space="preserve">Three</w:t>"#), "{x}");
    assert_eq!(
        e.scope.body_map,
        vec![Some(0), Some(1), None, Some(2), Some(3)]
    );
    assert!(e.scope.changed.is_empty());
    let pages = layout_docx(&e.bytes, &FontLibrary::bundled(), &LayoutOptions::default())
        .unwrap()
        .pages
        .len();
    assert_eq!(pages, 2);
    let err = try_run(
        &input,
        json!([{ "op": "insert_page_break", "before_block": 4 }]),
        false,
    )
    .err()
    .unwrap();
    assert!(err.contains("block 4 does not exist"), "{err}");
}

#[test]
fn layout_ops_are_tracked_changes() {
    let input = mini(&[TWO_SECTIONS, FIELD].concat());
    let x = tracked(
        &input,
        json!([
            { "op": "set_page", "size": "A4", "margins_mm": { "top": 15, "bottom": 15 } },
            { "op": "format_paragraphs", "target": "body", "align": "justify", "keep_next": true },
            { "op": "format_runs", "target": "body", "size_pt": 9 },
            { "op": "insert_page_break", "before_block": 3 }
        ]),
    );
    for m in [
        "<w:pPrChange ",
        "<w:rPrChange ",
        "<w:sectPrChange ",
        "<w:ins ",
    ] {
        assert!(x.contains(m), "{m} missing: {x}");
    }
    // The old run properties are kept for review, the section's old page too.
    assert!(x.contains(r#"<w:rPrChange w:id="#), "{x}");
    assert!(
        x.contains(r#"<w:sectPr><w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1440""#),
        "{x}"
    );
}

/// A 3-page contract at 12 pt with 25.4 mm margins fits 2 pages after A4 with 15 mm
/// margins, 9 pt in one heading's section and tighter paragraph spacing.
#[test]
#[cfg_attr(not(feature = "bundled-fonts"), ignore = "needs the bundled fonts")]
fn a_three_page_contract_shrinks_to_two_pages() {
    let clause = |n: usize, sec: &str| {
        format!(
            r#"<w:p><w:pPr><w:spacing w:after="240" w:line="360" w:lineRule="auto"/></w:pPr><w:r><w:rPr><w:sz w:val="24"/><w:szCs w:val="24"/></w:rPr><w:t xml:space="preserve">{sec}.{n} The Supplier shall perform the services described in this clause with due care and skill, in accordance with good industry practice and the applicable laws, and shall keep the Customer informed of progress at reasonable intervals agreed between the parties.</w:t></w:r></w:p>"#
        )
    };
    let mut body = String::new();
    for (i, h) in ["1. Definitions", "2. Services", "3. Payment", "4. Term"]
        .iter()
        .enumerate()
    {
        body.push_str(&h1(h));
        for n in 1..=5 {
            body.push_str(&clause(n, &(i + 1).to_string()));
        }
    }
    let input = mini(&body);
    let fonts = FontLibrary::bundled();
    let pages = |b: &[u8]| {
        layout_docx(b, &fonts, &LayoutOptions::default())
            .unwrap()
            .pages
            .len()
    };
    assert_eq!(
        pages(&input),
        3,
        "the synthetic contract should start at 3 pages"
    );
    let e = run(
        &input,
        json!([
            { "op": "set_page", "size": "A4", "margins_mm": { "top": 15, "bottom": 15, "left": 15, "right": 15 } },
            { "op": "format_runs", "target": { "heading": "2. Services" }, "size_pt": 9 },
            { "op": "format_paragraphs", "target": "body", "space_after_pt": 3, "line": { "rule": "auto", "value": 1.0 } }
        ]),
    );
    let r = page_report(&e.applied[0]);
    assert_eq!(r["text_w_mm"], 180.0);
    assert_eq!(pages(&e.bytes), 2, "{:?}", e.applied);
}
