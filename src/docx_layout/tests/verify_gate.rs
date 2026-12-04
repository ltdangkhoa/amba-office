//! The Word verification gate on a ~30-page document (WL34): it parses the main document once
//! per side, compares parts by bytes and works out the original's issues only when the output
//! has any. Each test tampers with a verified edit and checks the gate still refuses it.

use std::time::Instant;

use crate::verifier::package::Package;

use super::perf_doc;
use crate::docx::test_support::{run, run_t};
use crate::edit_docx::DocEdited;
use crate::gate_docx::verify_docx_edit;

const DOC: &str = "word/document.xml";

fn doc30() -> Vec<u8> {
    perf_doc::package(perf_doc::body(21), "")
}

/// A verified one-paragraph edit of block 40.
fn edit(input: &[u8]) -> DocEdited {
    run(
        input,
        serde_json::json!([{"op": "set_text", "block": 40, "text": "Pay in 14 days."}]),
    )
}

/// `bytes` with `f` applied to its package.
fn tamper(bytes: &[u8], f: impl FnOnce(&mut Package)) -> Vec<u8> {
    let mut p = Package::open(bytes.to_vec()).unwrap();
    f(&mut p);
    p.save().unwrap()
}

fn replace(p: &mut Package, part: &str, from: &str, to: &str) {
    let s = p.read_str(part).unwrap();
    assert!(s.contains(from), "{part} has no {from:?}");
    p.write(part, s.replacen(from, to, 1).into_bytes());
}

/// The gate's problems for `out` against `input` with the edit's scope.
fn problems(input: &[u8], e: &DocEdited, out: &[u8]) -> Vec<String> {
    let g = verify_docx_edit(input, out, &e.scope, e.untracked.as_deref());
    assert_eq!(g.ok, g.problems.is_empty());
    g.problems
}

fn has(p: &[String], what: &str) -> bool {
    p.iter().any(|x| x.contains(what))
}

#[test]
fn the_gate_passes_the_edit_and_counts_parts_by_bytes() {
    let input = doc30();
    let e = edit(&input);
    let g = verify_docx_edit(&input, &e.bytes, &e.scope, None);
    assert!(g.ok, "{:?}", g.problems);
    assert_eq!(g.parts_changed, vec![DOC.to_string()]);
    assert_eq!(g.parts_identical, g.parts_total - 1);
}

#[test]
fn ill_formed_xml_in_the_main_document_is_refused() {
    let input = doc30();
    let e = edit(&input);
    let out = tamper(&e.bytes, |p| replace(p, DOC, "</w:body>", "</w:bod>"));
    let p = problems(&input, &e, &out);
    assert!(has(&p, "ill-formed XML in word/document.xml"), "{p:?}");
}

#[test]
fn ill_formed_xml_in_another_part_is_refused() {
    let input = doc30();
    let e = edit(&input);
    let out = tamper(&e.bytes, |p| {
        replace(p, "word/header1.xml", "</w:hdr>", "<w:p>")
    });
    let p = problems(&input, &e, &out);
    assert!(has(&p, "ill-formed XML in word/header1.xml"), "{p:?}");
    assert!(has(&p, "part word/header1.xml changed"), "{p:?}");
}

#[test]
fn a_change_to_an_undeclared_block_is_refused() {
    let input = doc30();
    let e = edit(&input);
    let out = tamper(&e.bytes, |p| replace(p, DOC, "Mục 2: ", "Mục 2 sửa: "));
    let p = problems(&input, &e, &out);
    assert!(has(&p, "outside the requested change: block"), "{p:?}");
}

#[test]
fn a_change_outside_the_body_is_refused() {
    let input = doc30();
    let e = edit(&input);
    let out = tamper(&e.bytes, |p| {
        replace(
            p,
            DOC,
            "<w:body>",
            "<w:background w:color=\"FF0000\"/><w:body>",
        )
    });
    let p = problems(&input, &e, &out);
    assert!(
        has(&p, "document properties outside the body changed"),
        "{p:?}"
    );
}

#[test]
fn an_undeclared_part_changed_added_or_removed_is_refused() {
    let input = doc30();
    let e = edit(&input);
    let out = tamper(&e.bytes, |p| {
        replace(p, "word/styles.xml", "heading 1", "heading 9")
    });
    assert!(has(
        &problems(&input, &e, &out),
        "part word/styles.xml changed"
    ));
    let out = tamper(&e.bytes, |p| p.write("word/extra.xml", b"<x/>".to_vec()));
    let p = problems(&input, &e, &out);
    assert!(has(&p, "part word/extra.xml added"), "{p:?}");
    assert!(
        has(&p, "orphan part left in the package: word/extra.xml"),
        "{p:?}"
    );
    let out = tamper(&e.bytes, |p| p.remove("word/footer1.xml"));
    let p = problems(&input, &e, &out);
    assert!(has(&p, "part word/footer1.xml removed"), "{p:?}");
    assert!(has(&p, "package: dangling relationship"), "{p:?}");
}

#[test]
fn a_new_dangling_style_is_refused_but_an_old_one_is_not() {
    let input = doc30();
    let e = run(
        &input,
        serde_json::json!([{"op": "set_text", "block": 40, "text": "x"}]),
    );
    // The output gains a reference to a style that does not exist.
    let bad = tamper(&e.bytes, |p| {
        replace(p, DOC, "w:val=\"Heading1\"", "w:val=\"Nope\"")
    });
    let scope = {
        let mut s = e.scope.clone();
        s.changed.insert(0);
        s
    };
    let g = verify_docx_edit(&input, &bad, &scope, None);
    assert!(
        has(
            &g.problems,
            "integrity: word/document.xml: paragraph style \"Nope\""
        ),
        "{:?}",
        g.problems
    );
    // The same dangling reference already in the original is not new: the edit passes.
    let input2 = bad.clone();
    let e2 = edit(&input2);
    let g = verify_docx_edit(&input2, &e2.bytes, &e2.scope, None);
    assert!(g.ok, "{:?}", g.problems);
}

#[test]
fn a_document_without_a_body_is_refused() {
    let input = doc30();
    let e = edit(&input);
    let out = tamper(&e.bytes, |p| {
        let s = p.read_str(DOC).unwrap();
        let (a, b) = (s.find("<w:body>").unwrap(), s.find("</w:body>").unwrap());
        p.write(
            DOC,
            format!("{}{}", &s[..a], &s[b + "</w:body>".len()..]).into_bytes(),
        );
    });
    let p = problems(&input, &e, &out);
    assert!(has(&p, "the edited document does not open"), "{p:?}");
    assert!(has(&p, "the document body is unreadable"), "{p:?}");
}

#[test]
fn a_tracked_edit_must_accept_to_the_untracked_result() {
    let input = doc30();
    let e = run_t(
        &input,
        serde_json::json!([{"op": "set_text", "block": 40, "text": "Pay in 14 days."}]),
        true,
    );
    assert!(e.scope.tracked);
    let other = edit(&input);
    let wrong = run(
        &input,
        serde_json::json!([{"op": "set_text", "block": 40, "text": "Pay in 30 days."}]),
    );
    let g = verify_docx_edit(&input, &e.bytes, &e.scope, Some(&wrong.bytes));
    assert!(
        has(
            &g.problems,
            "accepting all does not give the requested result"
        ),
        "{:?}",
        g.problems
    );
    let g = verify_docx_edit(&input, &e.bytes, &e.scope, Some(&other.bytes));
    assert!(g.ok, "{:?}", g.problems);
}

/// Time of the gate on the 30-page edit (run with `--ignored --nocapture`).
#[test]
#[ignore]
fn verify_profile() {
    let input = doc30();
    let e = edit(&input);
    for _ in 0..5 {
        let t = Instant::now();
        let g = verify_docx_edit(&input, &e.bytes, &e.scope, None);
        assert!(g.ok, "{:?}", g.problems);
        eprintln!(
            "verify 30p ({} KB package): {:?}",
            e.bytes.len() / 1024,
            t.elapsed()
        );
    }
}
