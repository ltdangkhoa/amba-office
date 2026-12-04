//! Step diff of Word documents: changed, added and removed blocks, tables, real edits.

use serde_json::json;

use super::*;
use crate::docx::test_support::{mini, run};

fn p(text: &str) -> String {
    format!(r#"<w:p><w:r><w:t xml:space="preserve">{text}</w:t></w:r></w:p>"#)
}

const TABLE: &str = r#"<w:tbl><w:tblPr/><w:tblGrid><w:gridCol w:w="2000"/></w:tblGrid><w:tr><w:tc><w:p><w:r><w:t>cell</w:t></w:r></w:p></w:tc></w:tr></w:tbl>"#;

fn b(text: &str) -> BlockText {
    BlockText {
        kind: BlockKind::Paragraph,
        text: text.into(),
    }
}

fn bs(t: &[&str]) -> Vec<BlockText> {
    t.iter().map(|x| b(x)).collect()
}

fn row(c: &BlockChange) -> (u32, &str, &str) {
    (c.block, c.old.as_str(), c.new.as_str())
}

#[test]
fn an_unchanged_document_has_no_changes() {
    let d = mini(&format!("{}{}", p("one"), p("two")));
    assert!(docx_step_diff(&d, &d).unwrap().is_empty());
}

#[test]
fn a_changed_paragraph_is_old_to_new_at_its_block() {
    let c = diff_blocks(&bs(&["a", "b", "c"]), &bs(&["a", "B", "c"]));
    assert_eq!(c.iter().map(row).collect::<Vec<_>>(), vec![(2, "b", "B")]);
}

#[test]
fn added_and_removed_blocks_keep_their_place() {
    let added = diff_blocks(&bs(&["a", "c"]), &bs(&["a", "b", "c"]));
    assert_eq!(
        added.iter().map(row).collect::<Vec<_>>(),
        vec![(2, "", "b")]
    );
    let removed = diff_blocks(&bs(&["a", "b", "c"]), &bs(&["a", "c"]));
    assert_eq!(
        removed.iter().map(row).collect::<Vec<_>>(),
        vec![(2, "b", "")],
        "the block that now follows"
    );
    let tail = diff_blocks(&bs(&["a", "b"]), &bs(&["a"]));
    assert_eq!(
        tail.iter().map(row).collect::<Vec<_>>(),
        vec![(1, "b", "")],
        "clamped to the last block"
    );
}

#[test]
fn a_run_of_changes_pairs_by_position_and_the_rest_are_additions() {
    let c = diff_blocks(&bs(&["x", "a", "b", "y"]), &bs(&["x", "A", "B", "C", "y"]));
    assert_eq!(
        c.iter().map(row).collect::<Vec<_>>(),
        vec![(2, "a", "A"), (3, "b", "B"), (4, "", "C")]
    );
}

#[test]
fn a_huge_middle_is_paired_by_position_without_aligning() {
    let old: Vec<BlockText> = (0..2500).map(|i| b(&format!("o{i}"))).collect();
    let new: Vec<BlockText> = (0..2500).map(|i| b(&format!("n{i}"))).collect();
    let c = diff_blocks(&old, &new);
    assert_eq!(c.len(), 2500);
    assert_eq!(row(&c[0]), (1, "o0", "n0"));
}

#[test]
fn a_real_edit_reads_back_old_and_new_text() {
    let before = mini(&format!("{}{}{}", p("Intro"), p("Pay in 30 days."), TABLE));
    let after = run(
        &before,
        json!([{"op": "set_text", "block": 2, "text": "Pay in 14 days."}]),
    )
    .bytes;
    let c = docx_step_diff(&before, &after).unwrap();
    assert_eq!(
        c.iter().map(row).collect::<Vec<_>>(),
        vec![(2, "Pay in 30 days.", "Pay in 14 days.")]
    );
    assert_eq!(c[0].kind, BlockKind::Paragraph);
}

#[test]
fn a_table_is_one_block_with_its_cells_as_text() {
    let before = mini(&format!("{}{}", p("Intro"), TABLE));
    let after = run(
        &before,
        json!([{"op": "set_cell", "table": 1, "row": 1, "col": 1, "text": "cell 2"}]),
    )
    .bytes;
    let c = docx_step_diff(&before, &after).unwrap();
    assert_eq!(c.len(), 1);
    assert_eq!(
        (c[0].block, c[0].kind, c[0].old.as_str(), c[0].new.as_str()),
        (2, BlockKind::Table, "cell", "cell 2")
    );
}
