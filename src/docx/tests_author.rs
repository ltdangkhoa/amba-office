//! Tracked changes by a caller-chosen author (`edit_docx_bytes_as` / `edit_full_as`): the
//! writer records and escapes the author, the gate accepts new revisions by that author only.

use std::sync::Arc;

use serde_json::json;

use super::ops::{parse_ops, Op};
use super::test_support::*;
use crate::edit_docx::{edit_docx_bytes_as, edit_full_as, Pre};
use crate::gate_docx::{check_author, verify_docx_edit, MAX_AUTHOR_CHARS, REVISION_AUTHOR};
use crate::verifier::revisions;

fn input() -> Vec<u8> {
    mini(
        r#"<w:p><w:r><w:t>Effective [date]</w:t></w:r></w:p><w:p><w:r><w:t>Other</w:t></w:r></w:p>"#,
    )
}

fn ops() -> Vec<Op> {
    parse_ops(&json!([{ "op": "replace_text", "find": "[date]", "replace": "1 Nov 2026" }]))
        .unwrap()
}

fn authors(bytes: &[u8]) -> Vec<String> {
    revisions::marks(&parts(bytes))
        .into_iter()
        .map(|m| m.author)
        .collect()
}

#[test]
fn custom_author_round_trips_through_the_gate() {
    let input = input();
    for who in ["Nguyễn Thị Lan", r#"Smith & Sons <legal> "QA""#] {
        let e = edit_docx_bytes_as(&input, &ops(), Some(who), None, false).unwrap();
        assert_eq!(e.scope.revision_author(), who);
        let a = authors(&e.bytes);
        assert!(!a.is_empty() && a.iter().all(|x| x == who), "{a:?}");
        let g = verify_docx_edit(&input, &e.bytes, &e.scope, e.untracked.as_deref());
        assert!(g.ok, "{:?}", g.problems);
    }
}

#[test]
fn the_writer_escapes_the_author() {
    let e = edit_docx_bytes_as(&input(), &ops(), Some(r#"A & B <C> "D""#), None, false).unwrap();
    let x = part_text(&e.bytes, "word/document.xml");
    // `>` needs no escape inside an attribute value.
    assert!(
        x.contains(r#"w:author="A &amp; B &lt;C> &quot;D&quot;""#),
        "{x}"
    );
    let e = edit_docx_bytes_as(&input(), &ops(), Some("Nguyễn Thị Lan"), None, false).unwrap();
    assert!(part_text(&e.bytes, "word/document.xml").contains(r#"w:author="Nguyễn Thị Lan""#));
}

#[test]
fn default_author_is_unchanged() {
    let e = crate::edit_docx::edit_docx_bytes(&input(), &ops(), true, None, false).unwrap();
    assert_eq!(e.scope.author, REVISION_AUTHOR);
    assert!(authors(&e.bytes).iter().all(|a| a == REVISION_AUTHOR));
    let plain = edit_docx_bytes_as(&input(), &ops(), None, None, false).unwrap();
    assert!(!plain.scope.tracked && authors(&plain.bytes).is_empty());
    // A scope without an author (built by hand) still means the default.
    assert_eq!(
        super::ops::DocScope::default().revision_author(),
        REVISION_AUTHOR
    );
}

#[test]
fn gate_rejects_revisions_by_a_third_author() {
    let input = input();
    let hook = |d: &mut super::Document| {
        d.block_mut(0)?.walk_mut(&mut |x| {
            if x.local() == "ins" {
                x.set("w:author", "Mallory");
            }
        });
        Ok(())
    };
    let e = edit_full_as(
        &input,
        Pre::default(),
        &ops(),
        Some("Lan"),
        None,
        Arc::default(),
        hook,
    )
    .unwrap();
    let g = verify_docx_edit(&input, &e.bytes, &e.scope, e.untracked.as_deref());
    assert!(
        g.problems
            .iter()
            .any(|p| p.contains("'Mallory'") && p.contains("'Lan'")),
        "{:?}",
        g.problems
    );
    // Revisions by the default author are foreign too when the scope names another.
    let e = edit_docx_bytes_as(&input, &ops(), Some(REVISION_AUTHOR), None, false).unwrap();
    let mut scope = e.scope.clone();
    scope.author = "Lan".into();
    let g = verify_docx_edit(&input, &e.bytes, &scope, e.untracked.as_deref());
    assert!(
        g.problems.iter().any(|p| p.contains("'AMBA'")),
        "{:?}",
        g.problems
    );
}

#[test]
fn invalid_authors_are_rejected() {
    let long = "a".repeat(MAX_AUTHOR_CHARS + 1);
    for bad in ["", "   ", "Lan\nTran", "Lan\u{7}", "\t", long.as_str()] {
        assert!(check_author(bad).is_err(), "{bad:?}");
        let err = edit_docx_bytes_as(&input(), &ops(), Some(bad), None, false).err();
        assert!(
            err.is_some_and(|e| e.contains("revision author")),
            "{bad:?}"
        );
    }
    assert!(check_author(&"ễ".repeat(MAX_AUTHOR_CHARS)).is_ok());
    assert!(check_author(" Lan ").is_ok());
    // Untracked edits ignore the author.
    assert!(edit_docx_bytes_as(&input(), &ops(), None, None, false).is_ok());
}
