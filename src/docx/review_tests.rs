//! Accept and reject of tracked changes (TASK-859) on synthetic documents: every kind both
//! ways, ids versus all, the gate, and the result read back by the verifier and the layout.

use super::*;
use crate::docx::test_support::{changed, mini, part_text, table_cells, texts};
use crate::gate_docx::verify_docx_edit;
use crate::verifier::revisions::{accept_all, marks};

use ReviewAction::{Accept, Reject};

const A: &str = r#"w:author="Lan" w:date="2026-11-01T09:00:00Z""#;

fn ins(id: u32, text: &str) -> String {
    format!(r#"<w:ins w:id="{id}" {A}><w:r><w:t xml:space="preserve">{text}</w:t></w:r></w:ins>"#)
}

fn del(id: u32, text: &str) -> String {
    format!(
        r#"<w:del w:id="{id}" {A}><w:r><w:delText xml:space="preserve">{text}</w:delText></w:r></w:del>"#
    )
}

fn r(text: &str) -> String {
    format!(r#"<w:r><w:t xml:space="preserve">{text}</w:t></w:r>"#)
}

fn p(inner: &str) -> String {
    format!("<w:p>{inner}</w:p>")
}

fn ids(v: &[&str]) -> ReviewTarget {
    ReviewTarget::Ids(v.iter().map(|s| s.to_string()).collect())
}

/// Reviews, checks the gate and that only the main part changed; returns the new package.
fn review(input: &[u8], action: ReviewAction, target: &ReviewTarget) -> Vec<u8> {
    let out = review_changes(input, action, target).unwrap_or_else(|e| panic!("{e:?}"));
    let g = verify_docx_edit(input, &out.edited.bytes, &out.edited.scope, None);
    assert!(g.ok, "gate: {:?}", g.problems);
    assert_eq!(
        changed(input, &out.edited.bytes),
        vec!["word/document.xml".to_string()]
    );
    out.edited.bytes
}

fn xml(b: &[u8]) -> String {
    part_text(b, "word/document.xml")
}

fn revision_count(b: &[u8]) -> usize {
    marks(&crate::docx::test_support::parts(b)).len()
}

fn sample() -> Vec<u8> {
    mini(&p(&format!(
        "{}{}{}{}",
        r("The laws of "),
        del(1, "[state]"),
        ins(2, "Delaware"),
        r(".")
    )))
}

#[test]
fn accepting_an_insertion_unwraps_it_and_rejecting_removes_it() {
    let doc = sample();
    let a = review(&doc, Accept, &ids(&["2"]));
    assert!(!xml(&a).contains("<w:ins"));
    assert!(xml(&a).contains("<w:del "), "the deletion stays");
    assert_eq!(texts(&a), "The laws of Delaware.");
    let rj = review(&doc, Reject, &ids(&["2"]));
    assert!(!xml(&rj).contains("Delaware"));
    assert_eq!(revision_count(&rj), 1);
}

#[test]
fn accepting_a_deletion_removes_its_text_and_rejecting_restores_it() {
    let doc = sample();
    let a = review(&doc, Accept, &ids(&["1"]));
    assert!(!xml(&a).contains("[state]"));
    let rj = review(&doc, Reject, &ids(&["1"]));
    let x = xml(&rj);
    assert!(!x.contains("delText") && !x.contains("<w:del "), "{x}");
    assert!(
        x.contains(r#"<w:t xml:space="preserve">[state]</w:t>"#),
        "{x}"
    );
    // Both rejected: the original sentence.
    let both = review(&doc, Reject, &ReviewTarget::All);
    assert_eq!(texts(&both), "The laws of [state].");
    assert_eq!(revision_count(&both), 0);
}

#[test]
fn accept_all_matches_the_verifiers_accept_all() {
    let doc = mini(&format!(
        "{}{}",
        p(&format!("{}{}", r("Một "), ins(3, "hai "))),
        p(&format!("{}{}", del(4, "ba "), r("bốn")))
    ));
    let a = review(&doc, Accept, &ReviewTarget::All);
    assert_eq!(revision_count(&a), 0);
    let theirs = accept_all(&crate::docx::test_support::parts(&doc));
    let ours = crate::docx::test_support::parts(&a);
    assert_eq!(
        crate::verifier::model_doc::load_docx(&theirs)
            .unwrap()
            .blocks
            .len(),
        crate::verifier::model_doc::load_docx(&ours)
            .unwrap()
            .blocks
            .len()
    );
    assert_eq!(texts(&a), "Một hai \nbốn");
}

#[test]
fn run_formatting_changes_are_dropped_or_restored() {
    let run = format!(
        r#"<w:r><w:rPr><w:b/><w:rPrChange w:id="7" {A}><w:rPr><w:i/></w:rPr></w:rPrChange></w:rPr><w:t>Đậm</w:t></w:r>"#
    );
    let doc = mini(&p(&run));
    let a = xml(&review(&doc, Accept, &ids(&["7"])));
    assert!(a.contains("<w:rPr><w:b/></w:rPr>"), "{a}");
    let rj = xml(&review(&doc, Reject, &ids(&["7"])));
    assert!(
        rj.contains("<w:rPr><w:i/></w:rPr>") && !rj.contains("<w:b/>"),
        "{rj}"
    );
}

#[test]
fn paragraph_formatting_changes_keep_the_mark_and_section() {
    let ppr = format!(
        r#"<w:pPr><w:jc w:val="center"/><w:rPr><w:b/></w:rPr><w:pPrChange w:id="8" {A}><w:pPr><w:ind w:left="720"/></w:pPr></w:pPrChange></w:pPr>"#
    );
    let doc = mini(&p(&format!("{ppr}{}", r("Giữa"))));
    let a = xml(&review(&doc, Accept, &ids(&["8"])));
    assert!(
        a.contains(r#"<w:pPr><w:jc w:val="center"/><w:rPr><w:b/></w:rPr></w:pPr>"#),
        "{a}"
    );
    let rj = xml(&review(&doc, Reject, &ids(&["8"])));
    assert!(
        rj.contains(r#"<w:pPr><w:ind w:left="720"/><w:rPr><w:b/></w:rPr></w:pPr>"#),
        "{rj}"
    );
}

fn mark(kind: &str, id: u32) -> String {
    format!(r#"<w:pPr><w:rPr><w:{kind} w:id="{id}" {A}/></w:rPr></w:pPr>"#)
}

#[test]
fn an_inserted_paragraph_mark_rejected_joins_the_paragraphs() {
    let doc = mini(&format!(
        "{}{}",
        p(&format!("{}{}", mark("ins", 5), r("Đầu "))),
        p(&r("cuối"))
    ));
    let a = review(&doc, Accept, &ids(&["5"]));
    assert_eq!(texts(&a), "Đầu \ncuối");
    assert_eq!(revision_count(&a), 0);
    let rj = review(&doc, Reject, &ids(&["5"]));
    assert_eq!(texts(&rj), "Đầu cuối");
}

#[test]
fn a_deleted_paragraph_mark_accepted_joins_the_paragraphs_also_in_a_cell() {
    let doc = mini(&format!(
        "{}{}",
        p(&format!("{}{}", mark("del", 6), r("Một "))),
        p(&r("hai"))
    ));
    assert_eq!(texts(&review(&doc, Accept, &ids(&["6"]))), "Một hai");
    assert_eq!(texts(&review(&doc, Reject, &ids(&["6"]))), "Một \nhai");
    let cell = format!(
        "<w:tbl><w:tblGrid><w:gridCol w:w=\"4000\"/></w:tblGrid><w:tr><w:tc>{}{}</w:tc></w:tr></w:tbl>{}",
        p(&format!("{}{}", mark("del", 9), r("A"))),
        p(&r("B")),
        p("")
    );
    let doc = mini(&cell);
    let a = review(&doc, Accept, &ReviewTarget::All);
    assert_eq!(table_cells(&a, 0), vec![vec!["AB".to_string()]]);
}

#[test]
fn moves_are_a_deletion_and_an_insertion_and_lose_their_ranges() {
    let from = format!(
        r#"<w:moveFromRangeStart w:id="20" w:name="move1" {A}/><w:moveFrom w:id="21" {A}><w:r><w:t>Chuyển</w:t></w:r></w:moveFrom><w:moveFromRangeEnd w:id="20"/>"#
    );
    let to = format!(
        r#"<w:moveToRangeStart w:id="22" w:name="move1" {A}/><w:moveTo w:id="23" {A}><w:r><w:t>Chuyển</w:t></w:r></w:moveTo><w:moveToRangeEnd w:id="22"/>"#
    );
    let doc = mini(&format!(
        "{}{}",
        p(&format!("{}{from}", r("A "))),
        p(&format!("{to}{}", r(" B")))
    ));
    let a = review(&doc, Accept, &ReviewTarget::All);
    let x = xml(&a);
    assert!(!x.contains("move"), "{x}");
    assert_eq!(texts(&a), "A \nChuyển B");
    let rj = review(&doc, Reject, &ReviewTarget::All);
    assert!(!xml(&rj).contains("move"));
    assert_eq!(texts(&rj), "A Chuyển\n B");
    // One side only: its range goes, the other stays.
    let half = xml(&review(&doc, Accept, &ids(&["21"])));
    assert!(
        !half.contains("moveFromRangeStart") && half.contains("moveToRangeStart"),
        "{half}"
    );
}

fn row(trpr: &str, text: &str) -> String {
    format!("<w:tr>{trpr}<w:tc>{}</w:tc></w:tr>", p(&r(text)))
}

#[test]
fn table_rows_inserted_or_deleted_are_kept_or_removed() {
    let tbl = |rows: &str| {
        format!(
            "<w:tbl><w:tblGrid><w:gridCol w:w=\"4000\"/></w:tblGrid>{rows}</w:tbl>{}",
            p("")
        )
    };
    let doc = mini(&tbl(&format!(
        "{}{}{}",
        row("", "giữ"),
        row(
            &format!(r#"<w:trPr><w:ins w:id="30" {A}/></w:trPr>"#),
            "thêm"
        ),
        row(&format!(r#"<w:trPr><w:del w:id="31" {A}/></w:trPr>"#), "bỏ")
    )));
    let cells = |b: &[u8]| {
        table_cells(b, 0)
            .into_iter()
            .map(|r| r.join("|"))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        cells(&review(&doc, Accept, &ReviewTarget::All)),
        vec!["giữ", "thêm"]
    );
    assert_eq!(
        cells(&review(&doc, Reject, &ReviewTarget::All)),
        vec!["giữ", "bỏ"]
    );
    // The last row gone: the table goes.
    let only = mini(&tbl(&row(
        &format!(r#"<w:trPr><w:del w:id="32" {A}/></w:trPr>"#),
        "bỏ",
    )));
    let gone = review(&only, Accept, &ids(&["32"]));
    assert!(!xml(&gone).contains("<w:tbl>"));
}

#[test]
fn table_and_cell_property_changes_are_reviewed() {
    let doc = mini(&format!(
        r#"<w:tbl><w:tblPr><w:tblW w:w="5000" w:type="pct"/><w:tblPrChange w:id="40" {A}><w:tblPr><w:tblW w:w="0" w:type="auto"/></w:tblPr></w:tblPrChange></w:tblPr><w:tblGrid><w:gridCol w:w="4000"/></w:tblGrid><w:tr><w:tc><w:tcPr><w:shd w:fill="FF0000"/><w:tcPrChange w:id="41" {A}><w:tcPr/></w:tcPrChange></w:tcPr>{}</w:tc></w:tr></w:tbl>{}"#,
        p(&r("ô")),
        p("")
    ));
    let rj = xml(&review(&doc, Reject, &ReviewTarget::All));
    assert!(
        rj.contains(r#"<w:tblW w:w="0" w:type="auto"/>"#)
            && !rj.contains("FF0000")
            && !rj.contains("Change"),
        "{rj}"
    );
    let a = xml(&review(&doc, Accept, &ids(&["41"])));
    assert!(
        a.contains("FF0000") && !a.contains("tcPrChange") && a.contains("tblPrChange"),
        "{a}"
    );
}

#[test]
fn nested_changes_inside_removed_content_count_as_resolved() {
    let inner = format!(
        r#"<w:ins w:id="50" {A}><w:r><w:rPr><w:b/><w:rPrChange w:id="51" {A}><w:rPr/></w:rPrChange></w:rPr><w:t>x</w:t></w:r></w:ins>"#
    );
    let doc = mini(&p(&format!("{}{inner}", r("a"))));
    let out = review(&doc, Reject, &ids(&["50", "51"]));
    assert_eq!(texts(&out), "a");
}

#[test]
fn unknown_ids_and_documents_without_changes_are_refused() {
    let doc = sample();
    for t in [ids(&["999"]), ids(&["1", "999"]), ReviewTarget::Ids(vec![])] {
        assert!(
            matches!(
                review_changes(&doc, Accept, &t),
                Err(ParaError::Refused(ParaRefusal::NotFound))
            ),
            "{t:?}"
        );
    }
    let plain = mini(&p(&r("không có thay đổi")));
    assert!(matches!(
        review_changes(&plain, Accept, &ReviewTarget::All),
        Err(ParaError::Refused(ParaRefusal::NotFound))
    ));
}

#[test]
fn the_result_lays_out_with_the_reviewed_text() {
    use crate::docx_layout::{layout_docx, LayoutOptions};
    let fonts = crate::text::FontLibrary::bundled();
    let doc = sample();
    let opts = LayoutOptions {
        markup: true,
        ..Default::default()
    };
    let before = layout_docx(&doc, &fonts, &opts).unwrap();
    assert_eq!(before.texts[0], "The laws of [state]Delaware.");
    assert_eq!(before.revisions.len(), 2);
    let after = layout_docx(&review(&doc, Accept, &ReviewTarget::All), &fonts, &opts).unwrap();
    assert_eq!(after.texts[0], "The laws of Delaware.");
    assert!(after.revisions.is_empty());
}
