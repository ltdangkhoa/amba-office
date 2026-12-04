//! Tracked changes: every op writes `w:ins` / `w:del` (paragraph marks, rows, pPrChange)
//! by AMBA, and "accept all" gives exactly the untracked result (checked by the gate).

use crate::verifier::revisions;
use serde_json::{json, Value};

use super::test_support::*;
use crate::edit_docx::edit_with;
use crate::gate_docx::verify_docx_edit;

/// Runs `ops` tracked and untracked; both pass the gate and accept-all equals untracked.
fn both(input: &[u8], ops: Value) -> (Vec<u8>, Vec<u8>) {
    let t = run_t(input, ops.clone(), true);
    let u = run(input, ops);
    assert_eq!(accepted(&t.bytes), accepted(&u.bytes));
    let others = |b: &[u8]| {
        revisions::marks(&parts(b))
            .into_iter()
            .filter(|m| m.author != "AMBA")
            .count()
    };
    assert!(revisions::marks(&parts(&t.bytes))
        .iter()
        .any(|m| m.author == "AMBA"));
    assert_eq!(
        others(&t.bytes),
        others(input),
        "revisions by others are kept as they are"
    );
    (t.bytes, u.bytes)
}

#[test]
fn tracked_fill_of_a_contract_template() {
    let input = host_corpus!("templates/docx/commonpaper-mutual-nda-v1.0.docx");
    let (t, _) = both(
        &input,
        json!([
            { "op": "replace_text", "find": "[fill in state]", "replace": "Delaware", "in": "body" },
            { "op": "replace_text", "find": "CC BY 4.0.", "replace": "CC BY 4.0. Modified: cover page completed.", "in": "headers_footers" },
            { "op": "set_cell", "table": 3, "row": 3, "col": 2, "text": "Nguyễn Văn An" }
        ]),
    );
    let x = part_text(&t, "word/document.xml");
    assert!(
        x.contains(r#"<w:delText>fill in state</w:delText>"#) && x.contains(r#"w:author="AMBA""#),
        "deleted text kept for review"
    );
    assert!(part_text(&t, "word/footer1.xml").contains("<w:ins "));
    // No settings / people parts are needed for revisions.
    let mut c = changed(&input, &t);
    c.sort();
    assert_eq!(c, vec!["word/document.xml", "word/footer1.xml"]);
}

#[test]
fn tracked_blocks_sections_rows_and_styles() {
    let input = fixture("report.docx");
    let (t, u) = both(
        &input,
        json!([
            { "op": "replace_section", "heading": "2. Market Overview", "blocks": [["Normal", "Thị trường mới."], ["ListBullet", "Việt Nam"]] },
            { "op": "insert_blocks", "heading": "4. Recommendations", "blocks": [["Normal", "Ưu tiên:"]] },
            { "op": "delete_blocks", "anchor": "Prepared by the strategy team" },
            { "op": "add_table_rows", "table": 1, "after": 4, "rows": [["2030", "7,100", "1,850", "980"]] },
            { "op": "delete_table_rows", "table": 1, "from": 2 },
            { "op": "set_style", "anchor": "Client: Example Holdings", "style": "ListBullet" },
            { "op": "set_text", "anchor": "Key figures for the first", "text": "Số liệu chính:" }
        ]),
    );
    let x = part_text(&t, "word/document.xml");
    for m in ["<w:pPrChange ", "<w:trPr><w:del ", "<w:delText>", "<w:ins "] {
        assert!(x.contains(m), "{m} missing");
    }
    assert_eq!(table_cells(&u, 0).len(), 5);
    let accepted_cells = {
        let a = revisions::accept_all(&parts(&t));
        let m = crate::verifier::model_doc::load_docx(&a).unwrap();
        m.blocks
            .iter()
            .filter(|b| matches!(b, crate::verifier::model_doc::Block::Table { .. }))
            .count()
    };
    assert_eq!(accepted_cells, 1);
}

#[test]
fn tracked_mode_refuses_what_accept_all_cannot_reproduce() {
    let input = fixture("contract.docx");
    let err = try_run(
        &input,
        json!([{ "op": "delete_blocks", "block": 14 }]),
        true,
    )
    .err()
    .unwrap();
    assert!(err.contains("tables cannot be deleted"), "{err}");
}

#[test]
fn gate_catches_a_tracked_output_that_does_not_accept_to_the_request() {
    let input = mini(
        r#"<w:p><w:r><w:t>Effective [date]</w:t></w:r></w:p><w:p><w:r><w:t>Other</w:t></w:r></w:p>"#,
    );
    let ops = super::ops::parse_ops(
        &json!([{ "op": "replace_text", "find": "[date]", "replace": "1 Nov 2026" }]),
    )
    .unwrap();
    let e = edit_with(&input, &ops, true, None, false, |d| {
        let b = d.block_mut(1)?;
        b.children.clear();
        Ok(())
    })
    .unwrap();
    let g = verify_docx_edit(&input, &e.bytes, &e.scope, e.untracked.as_deref());
    assert!(
        g.problems.iter().any(|p| p.contains("accepting all")),
        "{:?}",
        g.problems
    );
    // Revisions by someone else than AMBA are rejected.
    let e = edit_with(&input, &ops, true, None, false, |d| {
        let b = d.block_mut(0)?;
        b.walk_mut(&mut |x| {
            if x.local() == "ins" {
                x.set("w:author", "Mallory");
            }
        });
        Ok(())
    })
    .unwrap();
    let g = verify_docx_edit(&input, &e.bytes, &e.scope, e.untracked.as_deref());
    assert!(
        g.problems.iter().any(|p| p.contains("Mallory")),
        "{:?}",
        g.problems
    );
}
