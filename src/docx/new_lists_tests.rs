//! Lists that new blocks bring, read back from the written file: the labels are those of the page
//! layout, and the gate has passed each edit.

use serde_json::{json, Value};

use super::super::list_edit_tests::{doc, item, shown, styled};
use super::super::para_split::split_paragraph;
use super::super::step_undo::{undo, Job};
use super::super::test_support::{changed, mini, part_text, parts, run, run_t, try_run};
use super::NewDefinition;
use crate::edit_docx::edit_with;
use crate::gate_docx::verify_docx_edit;
use crate::verifier::xml::{El, Node};

const NUMBERING: &str = "word/numbering.xml";

fn plain(text: &str) -> String {
    format!(r#"<w:p><w:r><w:t xml:space="preserve">{text}</w:t></w:r></w:p>"#)
}

/// A numbered item in the `ListNumber` style.
fn num(text: &str, level: u32, start: Option<u32>) -> Value {
    let mut v = json!({ "style": "ListNumber", "text": text, "list": "number", "level": level });
    if let Some(n) = start {
        v["start"] = json!(n);
    }
    v
}

fn dot(text: &str, level: u32) -> Value {
    json!({ "text": text, "list": "bullet", "level": level })
}

fn append(blocks: Value) -> Value {
    json!([{ "op": "insert_blocks", "position": "end", "blocks": blocks }])
}

fn count(bytes: &[u8], what: &str) -> usize {
    numbering(bytes).matches(what).count()
}

/// An item without a style.
fn bare(text: &str, level: u32, start: Option<u32>) -> Value {
    let mut v = json!({ "text": text, "list": "number", "level": level });
    if let Some(n) = start {
        v["start"] = json!(n);
    }
    v
}

fn after(block: usize, blocks: Value) -> Value {
    json!({ "op": "insert_blocks", "block": block, "position": "after", "blocks": blocks })
}

fn numbering(bytes: &[u8]) -> String {
    part_text(bytes, NUMBERING)
}

#[test]
fn each_list_begins_at_its_own_number() {
    let input = doc(&plain("Đầu."));
    let e = run(
        &input,
        append(json!([
            num("a", 0, Some(1)),
            num("b", 0, None),
            "đoạn",
            num("c", 0, Some(1)),
            num("d", 0, None),
            "đoạn",
            num("e", 0, Some(3)),
            num("f", 0, None)
        ])),
    );
    assert_eq!(shown(&e.bytes), "Đầu.1.a2.bđoạn1.c2.dđoạn3.e4.f");
    // Two new lists on the document's definition, and 3 goes on with the second. List 8 says the
    // same and nothing uses it, but it was so before the edit: it stays alone.
    assert_eq!(e.scope.lists.nums.len(), 2);
    assert!(e.scope.lists.definitions.is_empty());
    assert!(e.scope.lists.nums.iter().all(|n| n.abstract_id == "11"));
    assert_eq!(changed(&input, &e.bytes), ["word/document.xml", NUMBERING]);
    // What the numbering had stands as it was, with the new lists behind it.
    let old = numbering(&input);
    let kept = old.trim_end_matches("</w:numbering>");
    let new = numbering(&e.bytes);
    assert!(
        new.contains(&kept[kept.find("<w:abstractNum").unwrap()..]),
        "{new}"
    );
}

#[test]
fn items_that_go_on_with_a_list_add_nothing() {
    let input = doc(&(styled("a") + &styled("b")));
    // Bullets under an item, and a number that goes on from the list above.
    let e = run(
        &input,
        append(json!([
            num("c", 0, Some(3)),
            dot("x", 1),
            dot("y", 1),
            num("d", 0, None),
            "đoạn",
            num("e", 0, Some(5))
        ])),
    );
    assert_eq!(shown(&e.bytes), "1.a2.b3.coxoy4.dđoạn5.e");
    assert_eq!(changed(&input, &e.bytes), ["word/document.xml"]);
}

#[test]
fn lists_in_lists_keep_their_levels_and_begin_again() {
    let input = doc(&plain("Đầu."));
    let e = run(
        &input,
        append(json!([
            num("a", 0, Some(1)),
            num("x", 1, Some(1)),
            num("y", 1, None),
            num("b", 0, None),
            num("z", 1, Some(1)),
            num("w", 1, Some(4)),
            num("c", 0, None)
        ])),
    );
    assert_eq!(shown(&e.bytes), "Đầu.1.a1.1.x1.2.y2.b2.1.z2.4.w3.c");
    // Under bullets no item above starts the inner list again.
    let e = run(
        &doc(&plain("Đầu.")),
        append(json!([
            dot("X", 0),
            num("a", 1, Some(1)),
            num("b", 1, None),
            dot("Y", 0),
            num("c", 1, Some(1))
        ])),
    );
    let text = shown(&e.bytes);
    assert!(text.contains(".1.a") && text.contains(".2.b"), "{text}");
    assert!(text.contains(".1.c"), "{text}");
}

#[test]
fn lists_behind_the_edit_keep_their_numbers() {
    let input = doc(&(plain("Đầu.") + &styled("a") + &styled("b") + &item(7, 0, "c")));
    assert_eq!(shown(&input), "Đầu.1.a2.b5.c");
    let ops = json!([{ "op": "insert_blocks", "block": 1, "position": "after", "blocks": [
        num("m", 0, Some(1)), num("n", 0, None), "đoạn", num("o", 0, Some(1))
    ] }]);
    let e = run(&input, ops);
    assert_eq!(shown(&e.bytes), "Đầu.1.m2.nđoạn1.o1.a2.b5.c");
    // Both new lists share one copy of the definition, which names no style.
    assert_eq!(e.scope.lists.definitions.len(), 1);
    assert_eq!(e.scope.lists.nums.len(), 2);
}

#[test]
fn an_item_typed_behind_the_list_goes_on() {
    let e = run(
        &doc(&styled("a")),
        append(json!(["đoạn", num("b", 0, Some(1)), num("c", 0, None)])),
    );
    let out = split_paragraph(&e.bytes, 3, "c", 1).unwrap();
    assert_eq!(shown(&out.edited.bytes), "1.ađoạn1.b2.c3.");
}

/// `mini` with one paragraph and without a numbering part.
fn without_numbering() -> Vec<u8> {
    use std::io::Write;
    let mut buf = std::io::Cursor::new(Vec::new());
    let mut z = zip::ZipWriter::new(&mut buf);
    let o = zip::write::SimpleFileOptions::default();
    for (name, bytes) in parts(&mini(&plain("Đầu."))) {
        if name == NUMBERING {
            continue;
        }
        let mut t = String::from_utf8(bytes).unwrap();
        for (part, tag, key) in [
            ("[Content_Types].xml", "<Override ", "numbering.xml"),
            (
                "word/_rels/document.xml.rels",
                "<Relationship ",
                "numbering.xml",
            ),
            ("word/styles.xml", "<w:numPr>", "w:numId"),
        ] {
            let end = if tag == "<w:numPr>" {
                "</w:numPr>"
            } else {
                "/>"
            };
            if name == part {
                let at = t.find(key).unwrap();
                let from = t[..at].rfind(tag).unwrap();
                let to = at + t[at..].find(end).unwrap() + end.len();
                t.replace_range(from..to, "");
            }
        }
        z.start_file(name.as_str(), o).unwrap();
        z.write_all(t.as_bytes()).unwrap();
    }
    z.finish().unwrap();
    buf.into_inner()
}

/// `mini` with an item in `ListBullet`, the sign of that list replaced by `sign`.
fn with_sign(sign: &str) -> Vec<u8> {
    use std::io::Write;
    let item = r#"<w:p><w:pPr><w:pStyle w:val="ListBullet"/></w:pPr><w:r><w:t>a</w:t></w:r></w:p>"#;
    let mut buf = std::io::Cursor::new(Vec::new());
    let mut z = zip::ZipWriter::new(&mut buf);
    let o = zip::write::SimpleFileOptions::default();
    for (name, bytes) in parts(&mini(item)) {
        let mut t = String::from_utf8(bytes).unwrap();
        if name == NUMBERING {
            let was = r#"<w:lvlText w:val="•"/>"#;
            assert!(t.contains(was), "{t}");
            t = t.replacen(was, sign, 1);
        }
        z.start_file(name.as_str(), o).unwrap();
        z.write_all(t.as_bytes()).unwrap();
    }
    z.finish().unwrap();
    buf.into_inner()
}

#[test]
fn a_bullet_joins_its_list_when_the_list_has_a_sign() {
    let item = json!({ "style": "ListBullet", "text": "b", "list": "bullet" });
    let written = |sign: &str| {
        let input = with_sign(sign);
        let out = run(&input, append(json!([item]))).bytes;
        (changed(&input, &out), count(&out, "<w:num "))
    };
    for sign in [
        r#"<w:lvlText w:val="•"/>"#,
        r#"<w:lvlText w:val=""/><w:lvlPicBulletId w:val="0"/>"#,
    ] {
        assert_eq!(
            written(sign),
            (vec!["word/document.xml".to_string()], 2),
            "{sign}"
        );
    }
    // Nobody would see a bullet there: the new item gets a list that shows one.
    for sign in ["", r#"<w:lvlText w:val=""/>"#] {
        let (parts, nums) = written(sign);
        assert!(parts.contains(&NUMBERING.to_string()), "{sign}");
        assert_eq!(nums, 3, "{sign}");
    }
}

#[test]
fn a_document_without_numbering_gets_real_lists() {
    let input = without_numbering();
    let e = run(
        &input,
        append(json!([
            bare("a", 0, Some(1)),
            bare("b", 0, None),
            dot("x", 1),
            "đoạn",
            bare("c", 0, Some(1))
        ])),
    );
    assert_eq!(shown(&e.bytes), "Đầu.1.a2.b◦xđoạn1.c");
    let mut c = changed(&input, &e.bytes);
    c.sort();
    assert_eq!(
        c,
        [
            "[Content_Types].xml",
            "word/_rels/document.xml.rels",
            "word/document.xml",
            NUMBERING
        ]
    );
}

#[test]
fn a_list_in_a_cell_begins_at_its_number() {
    let cell = json!({ "blocks": [{ "runs": ["Gồm:"] }, num("x", 0, Some(1)), num("y", 0, None)] });
    let e = run(
        &doc(&(styled("a") + &styled("b"))),
        append(json!([{ "table": [["Mục", cell.clone()], ["Khác", cell]] }, num("c", 0, Some(3))])),
    );
    assert_eq!(shown(&e.bytes), "1.a2.bMụcGồm:1.x2.yKhácGồm:1.x2.y3.c");
}

#[test]
fn tracked_changes_have_the_same_lists() {
    let body = plain("Đầu.") + &styled("a") + &styled("b") + &plain("Cuối.");
    let input = doc(&body);
    // `run_t` holds "accept all" against the same edit without tracking.
    let e = run_t(
        &input,
        json!([
            { "op": "delete_blocks", "block": 2, "count": 2 },
            { "op": "insert_blocks", "block": 1, "position": "after", "blocks": [num("m", 0, Some(1)), "đoạn", num("n", 0, Some(1))] }
        ]),
        true,
    );
    let untracked = e.untracked.as_deref().unwrap();
    assert_eq!(shown(untracked), "Đầu.1.mđoạn1.nCuối.");
    let e = run_t(
        &input,
        json!([{ "op": "replace_body", "blocks": [num("m", 0, Some(1)), num("n", 0, None)] }]),
        true,
    );
    assert_eq!(shown(e.untracked.as_deref().unwrap()), "1.m2.n");
}

#[test]
fn no_numbering_is_written_that_no_paragraph_uses() {
    let input = doc(&styled("a"));
    let one = |t: &str| json!(["đoạn", num(t, 0, Some(1))]);
    let insert = |t: &str| json!({ "op": "insert_blocks", "position": "end", "blocks": one(t) });
    let e = run(
        &input,
        json!([insert("b"), insert("c"), insert("d"), { "op": "delete_blocks", "block": 7 }]),
    );
    assert_eq!(shown(&e.bytes), "1.ađoạn1.bđoạn1.cđoạn");
    assert_eq!(e.scope.lists.nums.len(), 2);
    assert_eq!(count(&e.bytes, "<w:num "), count(&input, "<w:num ") + 2);
}

#[test]
fn the_gate_takes_the_declared_lists_only() {
    let input = doc(&styled("a"));
    let ops = append(json!(["đoạn", num("b", 0, Some(4))]));
    let ops = crate::docx::ops::parse_ops(&ops).unwrap();
    type Change = fn(&mut El);
    fn first_level(root: &mut El) -> &mut El {
        let def = root.els_mut().find(|e| e.local() == "abstractNum").unwrap();
        def.els_mut().find(|e| e.local() == "lvl").unwrap()
    }
    fn last_num(root: &mut El) -> &mut El {
        root.els_mut()
            .filter(|e| e.local() == "num")
            .last()
            .unwrap()
    }
    let cases: [(&str, Change); 5] = [
        ("nothing", |_| {}),
        ("an old definition", |r| first_level(r).children.clear()),
        ("an old list", |r| {
            let n = r.els_mut().find(|e| e.local() == "num").unwrap();
            n.child_mut("abstractNumId").unwrap().set("w:val", "11");
        }),
        ("the number of the new list", |r| {
            let o = last_num(r).child_mut("lvlOverride").unwrap();
            o.child_mut("startOverride").unwrap().set("w:val", "7");
        }),
        ("a list nobody declared", |r| {
            let mut n = last_num(r).clone();
            n.set("w:numId", "99");
            r.children.push(Node::El(n));
        }),
    ];
    for (what, change) in cases {
        let e = edit_with(&input, &ops, false, None, false, |d| {
            change(&mut d.doc(NUMBERING)?.root);
            Ok(())
        })
        .unwrap();
        let gate = verify_docx_edit(&input, &e.bytes, &e.scope, None);
        assert_eq!(gate.ok, what == "nothing", "{what}: {:?}", gate.problems);
    }
}

#[test]
fn a_number_to_begin_with_needs_a_numbered_list() {
    let blocks = json!([{ "text": "x", "list": "bullet", "start": 3 }]);
    let err = try_run(&doc(&plain("Đầu.")), append(blocks), false)
        .err()
        .unwrap();
    assert!(err.contains("'start' needs a numbered list"), "{err}");
}

#[test]
fn a_list_behind_the_edit_with_its_own_start_keeps_it() {
    // Word's "Restart at 1" writes such a list; it is the one the document uses most.
    let input = doc(&(plain("Đầu.") + &item(8, 0, "c") + &item(8, 0, "d")));
    for start in [Some(1), None] {
        let new = json!([bare("m", 0, start), bare("n", 0, None)]);
        let e = run(&input, json!([after(1, new)]));
        assert_eq!(shown(&e.bytes), "Đầu.1.m2.n1.c2.d", "{start:?}");
    }
    // One an earlier edit wrote.
    let e = run(
        &doc(&(plain("Đầu.") + &styled("a"))),
        append(json!(["đoạn", bare("c", 0, Some(1)), bare("d", 0, None)])),
    );
    let new = json!([bare("m", 0, Some(1)), bare("n", 0, None)]);
    let e = run(&e.bytes, json!([after(3, new)]));
    assert_eq!(shown(&e.bytes), "Đầu.1.ađoạn1.m2.n1.c2.d");
}

#[test]
fn items_without_a_start_leave_the_lists_behind_them() {
    let input = doc(&(plain("Đầu.") + &styled("a") + &styled("b")));
    let e = run(&input, json!([after(1, json!([bare("x", 0, None)]))]));
    assert_eq!(shown(&e.bytes), "Đầu.1.x1.a2.b");
    // Put behind an item they belong to its list, and that goes on.
    let e = run(&input, json!([after(2, json!([bare("x", 0, None)]))]));
    assert_eq!(shown(&e.bytes), "Đầu.1.a2.x3.b");
}

#[test]
fn two_list_steps_in_one_batch() {
    let end = |blocks: Value| json!({ "op": "insert_blocks", "position": "end", "blocks": blocks });
    let e = run(
        &without_numbering(),
        json!([
            end(json!([bare("a", 0, Some(1)), bare("b", 0, None)])),
            { "op": "insert_blocks", "position": "start", "blocks": [bare("c", 0, Some(1))] }
        ]),
    );
    assert_eq!(shown(&e.bytes), "1.cĐầu.1.a2.b");
    // The first step's list begins at an inner level only, so the second one needs a copy of
    // the definition; it is declared as what it says, not as a copy of a new one.
    let e = run(
        &without_numbering(),
        json!([
            end(json!([bare("a", 1, Some(1))])),
            { "op": "insert_blocks", "position": "start", "blocks": [bare("c", 0, Some(1))] }
        ]),
    );
    assert_eq!(shown(&e.bytes), "1.cĐầu.a.a");
    let from: Vec<_> = e.scope.lists.definitions.iter().map(|d| &d.1).collect();
    assert_eq!(from, [&NewDefinition::Numbers, &NewDefinition::Numbers]);

    let input = doc(&(plain("A") + &plain("B") + &styled("c")));
    let e = run(
        &input,
        json!([
            after(2, json!([num("m", 0, Some(1)), num("n", 0, None)])),
            after(1, json!([num("o", 0, Some(1))]))
        ]),
    );
    assert_eq!(shown(&e.bytes), "A1.oB1.m2.n1.c");
    assert_eq!(e.scope.lists.definitions.len(), 1);
}

#[test]
fn repeated_edits_do_not_pile_up_lists() {
    let head = |t: &str| {
        plain(t).replace(
            "<w:p>",
            r#"<w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr>"#,
        )
    };
    let blocks = json!([num("m", 0, Some(1)), "đoạn", num("n", 0, Some(1))]);
    let section = json!([{ "op": "replace_section", "heading": "Một", "blocks": blocks.clone() }]);
    let body = json!([{ "op": "replace_body", "blocks": blocks }]);
    let input = doc(&(head("Một") + &plain("x") + &head("Hai") + &styled("a")));
    for (ops, want) in [(section, "Một1.mđoạn1.nHai1.a"), (body, "1.mđoạn1.n")] {
        let first = run(&input, ops.clone()).bytes;
        assert_eq!(shown(&first), want);
        let mut last = first.clone();
        for _ in 0..3 {
            last = run(&last, ops.clone()).bytes;
            assert_eq!(shown(&last), want);
        }
        assert_eq!(numbering(&last), numbering(&first));
        // Tracked, the deleted paragraphs still have the old lists: the new ones are others.
        let e = run_t(&last, ops, true);
        assert_eq!(shown(e.untracked.as_deref().unwrap()), want);
    }
}

#[test]
fn an_item_with_its_own_list_style_keeps_its_level_and_list() {
    let second = json!({ "style": "List Number 2", "text": "x", "list": "number" });
    let blocks = json!([num("a", 0, Some(1)), second, num("b", 0, None)]);
    let e = run(&doc(&plain("Đầu.")), append(blocks.clone()));
    assert_eq!(shown(&e.bytes), "Đầu.1.a1.1.x2.b");
    // Here the two styles have lists of their own.
    let input = host_corpus!("templates/docx/python-docx-default.docx");
    let e = run(&input, json!([{ "op": "replace_body", "blocks": blocks }]));
    assert_eq!(shown(&e.bytes), "1.a1.x2.b");
}

#[test]
fn the_gate_checks_the_place_of_new_lists() {
    let input = doc(&(plain("Đầu.") + &styled("a")));
    let ops = json!([after(1, json!([num("m", 0, Some(1))]))]);
    let ops = crate::docx::ops::parse_ops(&ops).unwrap();
    for (name, to_front) in [("num", true), ("abstractNum", false)] {
        let e = edit_with(&input, &ops, false, None, false, |d| {
            // The last of the kind is the new one.
            let c = &mut d.doc(NUMBERING)?.root.children;
            let is = |n: &Node| matches!(n, Node::El(e) if e.local() == name);
            let at = c.iter().rposition(is).unwrap();
            let el = c.remove(at);
            let to = if to_front { 0 } else { c.len() };
            c.insert(to, el);
            Ok(())
        })
        .unwrap();
        let gate = verify_docx_edit(&input, &e.bytes, &e.scope, None);
        let found = gate.problems.iter().any(|p| p.contains("wrong place"));
        assert!(!gate.ok && found, "{name}: {:?}", gate.problems);
    }
}

#[test]
fn undoing_an_earlier_step_brings_its_list_back_as_it_was() {
    let input = doc(&(plain("A") + &item(8, 0, "c") + &item(8, 0, "d") + &plain("B")));
    assert_eq!(shown(&input), "A1.c2.dB");
    let gone = run(
        &input,
        json!([{ "op": "delete_blocks", "block": 2, "count": 2 }]),
    );
    let new = json!([bare("m", 0, Some(1)), bare("n", 0, None)]);
    let now = run(
        &gone.bytes,
        json!([{ "op": "insert_blocks", "position": "start", "blocks": new }]),
    );
    assert_eq!(shown(&now.bytes), "1.m2.nAB");
    let first = Job {
        pre: &input,
        post: &gone.bytes,
        keys: None,
    };
    let back = undo(&now.bytes, &[first]).unwrap();
    assert_eq!(shown(&back.edited.bytes), "1.m2.nA1.c2.dB");
}

#[test]
fn an_item_by_its_style_alone_goes_on_with_the_new_list() {
    let blocks = json!([num("a", 0, Some(1)), ["List Number", "b"]]);
    let input = doc(&(plain("Đầu.") + &styled("c")));
    let e = run(&input, json!([after(1, blocks)]));
    assert_eq!(shown(&e.bytes), "Đầu.1.a2.b1.c");
    // Without a new list before it, it keeps the list of its style.
    let e = run(&input, append(json!([["List Number", "d"]])));
    assert_eq!(shown(&e.bytes), "Đầu.1.c2.d");
}

#[test]
fn an_item_without_a_start_opens_a_list_at_1() {
    // The only list around begins at 5, and the edit replaces its last item.
    let input = doc(&item(7, 0, "c"));
    assert_eq!(shown(&input), "5.c");
    let e = run(
        &input,
        json!([{ "op": "replace_body", "blocks": [bare("x", 0, None), bare("y", 0, None)] }]),
    );
    assert_eq!(shown(&e.bytes), "1.x2.y");
}

#[test]
fn a_start_beyond_what_word_takes_is_refused() {
    let input = doc(&plain("Đầu."));
    let e = run(&input, append(json!([bare("x", 0, Some(32_767))])));
    assert_eq!(shown(&e.bytes), "Đầu.32767.x");
    let cell = json!([{ "table": [[{ "blocks": [bare("x", 0, Some(32_768))] }]] }]);
    for blocks in [json!([bare("x", 0, Some(32_768))]), cell] {
        let err = try_run(&input, append(blocks), false).err().unwrap();
        assert!(err.contains("'start' must be 0–32767"), "{err}");
    }
}
