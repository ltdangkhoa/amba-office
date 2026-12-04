//! Deleting breaks and ranges across paragraphs (TASK-858): formatting kept, refusals,
//! layout order, gate, exact restore.

use super::*;
use crate::docx::test_support::{changed, mini, part_text};
use crate::gate_docx::verify_docx_edit;

const B: &str = "<w:rPr><w:b/></w:rPr>";
const I: &str = "<w:rPr><w:i/></w:rPr>";
const H1: &str = r#"<w:pPr><w:pStyle w:val="Heading1"/></w:pPr>"#;
const LIST: &str = r#"<w:pPr><w:pStyle w:val="ListBullet"/><w:ind w:left="720"/></w:pPr>"#;
const PAGE_BREAK: &str = r#"<w:p><w:r><w:br w:type="page"/></w:r></w:p>"#;

fn run(rpr: &str, text: &str) -> String {
    format!(r#"<w:r>{rpr}<w:t xml:space="preserve">{text}</w:t></w:r>"#)
}

fn para(ppr: &str, runs: &[(&str, &str)]) -> String {
    let inner: String = runs.iter().map(|(p, t)| run(p, t)).collect();
    format!("<w:p>{ppr}{inner}</w:p>")
}

fn gate(input: &[u8], e: &crate::edit_docx::DocEdited) -> String {
    let g = verify_docx_edit(input, &e.bytes, &e.scope, None);
    assert!(g.ok, "gate: {:?}", g.problems);
    assert_eq!(
        changed(input, &e.bytes),
        vec!["word/document.xml".to_string()]
    );
    part_text(&e.bytes, "word/document.xml")
}

fn body(xml: &str) -> El {
    let doc = crate::verifier::xml::parse(xml.as_bytes()).unwrap();
    doc.root.child("body").unwrap().clone()
}

/// The body as written, for comparing two documents.
fn body_xml(xml: &str) -> String {
    let mut out = String::new();
    crate::verifier::xml::write_el(&body(xml), &mut out);
    out
}

fn paragraphs(xml: &str) -> Vec<El> {
    body(xml)
        .els()
        .filter(|e| e.local() == "p")
        .cloned()
        .collect()
}

/// Runs of a paragraph as (property names, text).
fn runs(p: &El) -> Vec<(String, String)> {
    p.els()
        .filter(|e| e.local() == "r")
        .map(|r| {
            let props = r
                .child("rPr")
                .map(|x| {
                    x.els()
                        .map(|e| e.local().to_string())
                        .collect::<Vec<_>>()
                        .join(",")
                })
                .unwrap_or_default();
            (
                props,
                r.els()
                    .filter(|e| e.local() == "t")
                    .map(|t| t.text())
                    .collect(),
            )
        })
        .collect()
}

fn pairs(v: &[(&str, &str)]) -> Vec<(String, String)> {
    v.iter()
        .map(|(a, b)| (a.to_string(), b.to_string()))
        .collect()
}

fn texts(bytes: &[u8]) -> Vec<String> {
    let fonts = crate::text::FontLibrary::bundled();
    crate::docx_layout::layout_docx(bytes, &fonts, &Default::default())
        .unwrap()
        .texts
}

fn refusal<T>(r: Result<T, ParaError>) -> ParaRefusal {
    match r {
        Err(ParaError::Refused(r)) => r,
        Err(ParaError::Failed(m)) => panic!("failed instead of refused: {m}"),
        Ok(_) => panic!("not refused"),
    }
}

fn breaks(p: &El) -> usize {
    p.find_all("br").len()
}

#[test]
fn check_reports_where_the_breaks_are() {
    let input = mini(
        r#"<w:p><w:r><w:t>Ab</w:t><w:br w:type="column"/><w:t>c</w:t></w:r><w:r><w:br w:type="page"/></w:r></w:p>"#,
    );
    let info = super::super::para_edit::check_paragraph(&input, 0, "Abc").unwrap();
    assert_eq!(info.breaks, vec![2, 3]);
    // The page layout reads them at the same places.
    let fonts = crate::text::FontLibrary::bundled();
    let laid = crate::docx_layout::layout_docx(&input, &fonts, &Default::default()).unwrap();
    assert_eq!(laid.breaks, vec![(0, 2), (0, 3)]);
    let sect = mini(
        r#"<w:p><w:pPr><w:sectPr/></w:pPr><w:r><w:t>End</w:t></w:r></w:p><w:p><w:r><w:t>Next</w:t></w:r></w:p>"#,
    );
    let laid = crate::docx_layout::layout_docx(&sect, &fonts, &Default::default()).unwrap();
    assert_eq!(laid.section_ends, vec![0]);
}

#[test]
fn a_break_inside_a_paragraph_is_removed_in_place() {
    let input = mini(&format!(
        r#"<w:p><w:r>{B}<w:t>Before</w:t></w:r><w:r><w:br w:type="column"/></w:r><w:r><w:t>After</w:t></w:r></w:p>{}"#,
        para("", &[("", "Next")])
    ));
    let done = delete_break(&input, 0, "BeforeAfter", 6, false).unwrap();
    assert!(!done.dropped);
    assert_eq!(done.text, "BeforeAfter");
    let ps = paragraphs(&gate(&input, &done.edited));
    assert_eq!(breaks(&ps[0]), 0);
    assert_eq!(runs(&ps[0]), pairs(&[("b", "Before"), ("", "After")]));
    assert_eq!(texts(&done.edited.bytes), vec!["BeforeAfter", "Next"]);
    // A break sharing its run with text: only the break goes.
    let shared = mini(
        r#"<w:p><w:r><w:t>Top</w:t><w:br w:type="page"/></w:r></w:p><w:p><w:r><w:t>Below</w:t></w:r></w:p>"#,
    );
    let done = delete_break(&shared, 0, "Top", 3, false).unwrap();
    let ps = paragraphs(&gate(&shared, &done.edited));
    assert_eq!((breaks(&ps[0]), runs(&ps[0])), (0, pairs(&[("", "Top")])));
}

#[test]
fn a_paragraph_holding_only_a_break_goes_and_the_next_keeps_its_style() {
    let input = mini(&format!(
        "{}{PAGE_BREAK}{}",
        para("", &[("", "Intro")]),
        para(H1, &[("", "Chương 2")])
    ));
    assert_eq!(texts(&input), vec!["Intro", "", "Chương 2"]);
    let done = delete_break(&input, 1, "", 0, true).unwrap();
    assert!(done.dropped);
    assert_eq!(done.text, "Chương 2");
    let ps = paragraphs(&gate(&input, &done.edited));
    assert_eq!(ps.len(), 2);
    assert_eq!(crate::docx::p_style(&ps[1]).as_deref(), Some("Heading1"));
    assert_eq!(texts(&done.edited.bytes), vec!["Intro", "Chương 2"]);
    // Without `drop` the empty paragraph stays.
    let kept = delete_break(&input, 1, "", 0, false).unwrap();
    assert_eq!(paragraphs(&gate(&input, &kept.edited)).len(), 3);
}

#[test]
fn break_refusals_change_nothing() {
    let input = mini(&format!(
        r#"{}<w:p><w:r><w:t>Text</w:t><w:br w:type="page"/></w:r></w:p>{PAGE_BREAK}"#,
        para("", &[("", "Plain")])
    ));
    // No break there.
    assert_eq!(
        refusal(delete_break(&input, 0, "Plain", 2, false)),
        ParaRefusal::Unsupported("")
    );
    // Still holds text: not dropped.
    assert_eq!(
        refusal(delete_break(&input, 1, "Text", 4, true)),
        ParaRefusal::Unsupported("")
    );
    // The last paragraph has no paragraph after it to take its place.
    assert_eq!(
        refusal(delete_break(&input, 2, "", 0, true)),
        ParaRefusal::Unsupported("")
    );
    assert_eq!(
        refusal(delete_break(&input, 1, "Other", 4, false)),
        ParaRefusal::Unsupported("")
    );
    // A section break is not a page break.
    let sect = mini(
        r#"<w:p><w:pPr><w:sectPr/></w:pPr><w:r><w:t>End</w:t></w:r></w:p><w:p><w:r><w:t>Next</w:t></w:r></w:p>"#,
    );
    assert_eq!(
        refusal(delete_break(&sect, 0, "End", 3, false)),
        ParaRefusal::Unsupported("")
    );
}

#[test]
fn a_range_across_paragraphs_keeps_the_first_properties_and_the_runs() {
    let input = mini(&format!(
        "{}{}{}{}",
        para(LIST, &[(B, "Một "), ("", "hai")]),
        para("", &[(I, "giữa")]),
        para(H1, &[("", "ba "), (I, "bốn")]),
        para("", &[("", "Last")])
    ));
    let done = delete_range(&input, 0, "Một hai", 2, 2, "ba bốn", 3).unwrap();
    assert_eq!((done.text.as_str(), done.junction), ("Mộbốn", 2));
    let ps = paragraphs(&gate(&input, &done.edited));
    assert_eq!(ps.len(), 2);
    assert_eq!(runs(&ps[0]), pairs(&[("b", "Mộ"), ("i", "bốn")]));
    assert_eq!(crate::docx::p_style(&ps[0]).as_deref(), Some("ListBullet"));
    assert_eq!(texts(&done.edited.bytes), vec!["Mộbốn", "Last"]);
    // The whole of both ends.
    let all = delete_range(&input, 0, "Một hai", 0, 2, "ba bốn", 6).unwrap();
    gate(&input, &all.edited);
    assert_eq!(texts(&all.edited.bytes), vec!["", "Last"]);
    // The read-only check gives the same text.
    assert_eq!(
        check_range(&input, 0, "Một hai", 2, 2, "ba bốn", 3).unwrap(),
        "Mộbốn"
    );
}

#[test]
fn a_whole_table_between_goes_with_the_range_and_comes_back() {
    let table = format!(
        r#"<w:tbl><w:tblGrid><w:gridCol w:w="2000"/></w:tblGrid><w:tr><w:tc>{}</w:tc></w:tr></w:tbl>"#,
        para("", &[("", "Cell")])
    );
    let input = mini(&format!(
        "{}{table}{}{}",
        para("", &[("", "Above")]),
        para("", &[(B, "Below")]),
        para("", &[("", "End")])
    ));
    assert_eq!(texts(&input), vec!["Above", "Cell", "Below", "End"]);
    let done = delete_range(&input, 0, "Above", 3, 2, "Below", 2).unwrap();
    let xml = gate(&input, &done.edited);
    assert!(!xml.contains("w:tbl>"));
    assert_eq!(texts(&done.edited.bytes), vec!["Abolow", "End"]);
    let back = restore_paragraphs(&done.edited.bytes, &input, 0, "Abolow", 3).unwrap();
    assert_eq!(back.text, "Above");
    let xml = gate(&done.edited.bytes, &back.edited);
    assert_eq!(
        body_xml(&xml),
        body_xml(&part_text(&input, "word/document.xml"))
    );
    assert_eq!(texts(&back.edited.bytes), texts(&input));
}

#[test]
fn a_range_inside_one_cell_and_one_out_of_it() {
    let cell = format!(
        "<w:tc>{}{}{}</w:tc>",
        para("", &[("", "Một")]),
        para("", &[("", "Hai")]),
        para("", &[("", "Ba")])
    );
    let input = mini(&format!(
        r#"{}<w:tbl><w:tblGrid><w:gridCol w:w="2000"/></w:tblGrid><w:tr>{cell}</w:tr></w:tbl>{}"#,
        para("", &[("", "Before")]),
        para("", &[("", "After")])
    ));
    let done = delete_range(&input, 1, "Một", 1, 3, "Ba", 1).unwrap();
    gate(&input, &done.edited);
    assert_eq!(texts(&done.edited.bytes), vec!["Before", "Ma", "After"]);
    let back = restore_paragraphs(&done.edited.bytes, &input, 1, "Ma", 3).unwrap();
    let xml = gate(&done.edited.bytes, &back.edited);
    assert_eq!(
        body_xml(&xml),
        body_xml(&part_text(&input, "word/document.xml"))
    );
    // Out of the table, into it, or from a cell to the body: refused.
    assert_eq!(
        refusal(delete_range(&input, 0, "Before", 2, 1, "Một", 1)),
        ParaRefusal::Unsupported("")
    );
    assert_eq!(
        refusal(delete_range(&input, 3, "Ba", 1, 4, "After", 1)),
        ParaRefusal::Unsupported("")
    );
}

#[test]
fn range_refusals_change_nothing() {
    let plain = |t: &str| para("", &[("", t)]);
    let cases: Vec<(String, ParaRefusal)> = vec![
        (r#"<w:p><w:r><w:t xml:space="preserve">Page </w:t></w:r><w:fldSimple w:instr="PAGE"><w:r><w:t>1</w:t></w:r></w:fldSimple></w:p>"#.into(), ParaRefusal::Field),
        (r#"<w:p><w:ins w:id="1" w:author="x"><w:r><w:t>new</w:t></w:r></w:ins></w:p>"#.into(), ParaRefusal::TrackedInside),
        (r#"<w:sdt><w:sdtContent><w:p><w:r><w:t>cc</w:t></w:r></w:p></w:sdtContent></w:sdt>"#.into(), ParaRefusal::Control),
        (r#"<w:p><w:r><w:drawing/></w:r></w:p>"#.into(), ParaRefusal::Object),
        (r#"<w:p><w:hyperlink w:anchor="a"><w:r><w:t>link</w:t></w:r></w:hyperlink></w:p>"#.into(), ParaRefusal::Link),
        (r#"<w:p><w:pPr><w:sectPr/></w:pPr><w:r><w:t>sect</w:t></w:r></w:p>"#.into(), ParaRefusal::Section),
        (r#"<w:p><w:r><w:t>c</w:t></w:r><w:r><w:commentReference w:id="0"/></w:r></w:p>"#.into(), ParaRefusal::Unsupported("")),
    ];
    for (middle, want) in cases {
        let input = mini(&format!("{}{middle}{}", plain("First"), plain("Last")));
        assert_eq!(
            refusal(delete_range(&input, 0, "First", 1, 2, "Last", 1)),
            want,
            "{middle}"
        );
    }
    // A hyperlink in the removed part of an end paragraph.
    let link = format!(
        r#"<w:p>{}<w:hyperlink w:anchor="a">{}</w:hyperlink></w:p>"#,
        run("", "See "),
        run("", "site")
    );
    let input = mini(&format!("{link}{}", plain("Next")));
    assert_eq!(
        refusal(delete_range(&input, 0, "See site", 2, 1, "Next", 1)),
        ParaRefusal::Link
    );
    // Kept whole before the cut: fine.
    delete_range(&input, 0, "See site", 8, 1, "Next", 1).unwrap();
    // A section break on the last paragraph would be lost; bad offsets and texts.
    let input = mini(&format!(
        r#"{}<w:p><w:pPr><w:sectPr/></w:pPr><w:r><w:t>End</w:t></w:r></w:p>{}"#,
        plain("A"),
        plain("Z")
    ));
    assert_eq!(
        refusal(delete_range(&input, 0, "A", 0, 1, "End", 1)),
        ParaRefusal::Section
    );
    assert_eq!(
        refusal(delete_range(&input, 1, "End", 0, 1, "End", 1)),
        ParaRefusal::BadText
    );
    assert_eq!(
        refusal(delete_range(&input, 0, "A", 5, 2, "Z", 0)),
        ParaRefusal::BadText
    );
    assert_eq!(
        refusal(delete_range(&input, 0, "B", 0, 2, "Z", 0)),
        ParaRefusal::Unsupported("")
    );
}

#[test]
fn bookmarks_of_the_removed_part_stay_at_the_junction() {
    let input = mini(&format!(
        r#"<w:p><w:r><w:t>One</w:t></w:r><w:bookmarkStart w:id="0" w:name="_Toc1"/><w:r><w:t>Two</w:t></w:r></w:p><w:p><w:r><w:t>Three</w:t></w:r><w:bookmarkEnd w:id="0"/></w:p>{}"#,
        para("", &[("", "Four")])
    ));
    let done = delete_range(&input, 0, "OneTwo", 3, 1, "Three", 5).unwrap();
    let ps = paragraphs(&gate(&input, &done.edited));
    assert_eq!(ps[0].find_all("bookmarkStart").len(), 1);
    assert_eq!(ps[0].find_all("bookmarkEnd").len(), 1);
    assert_eq!(texts(&done.edited.bytes), vec!["One", "Four"]);
}

#[test]
fn a_dropped_break_paragraph_comes_back_on_restore() {
    let input = mini(&format!(
        "{}{PAGE_BREAK}{}",
        para("", &[("", "Intro")]),
        para(H1, &[("", "Head")])
    ));
    let done = delete_break(&input, 1, "", 0, true).unwrap();
    let back = restore_paragraphs(&done.edited.bytes, &input, 1, "Head", 2).unwrap();
    assert_eq!(back.text, "");
    let xml = gate(&done.edited.bytes, &back.edited);
    assert_eq!(
        body_xml(&xml),
        body_xml(&part_text(&input, "word/document.xml"))
    );
    // The paragraph to replace must read as expected, and sit where the first one did.
    assert_eq!(
        refusal(restore_paragraphs(
            &done.edited.bytes,
            &input,
            1,
            "Other",
            2
        )),
        ParaRefusal::Unsupported("")
    );
    assert_eq!(
        refusal(restore_paragraphs(
            &done.edited.bytes,
            &input,
            0,
            "Intro",
            0
        )),
        ParaRefusal::Unsupported("")
    );
}
