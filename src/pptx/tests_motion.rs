//! The agent's edits of a deck with animations: they follow the shapes and paragraphs, and the
//! answer says when they could not.

use serde_json::{json, Value};

use super::motion_deck::{motion_deck, MotionDeck};
use super::test_support::{part_text, parts, png, run, try_run_with};
use crate::gate_pptx::verify_pptx_edit;
use crate::verifier::package::Package;

/// The deck with `from` replaced by `to` in its first slide.
fn altered(d: &MotionDeck, bytes: &[u8], from: &str, to: &str) -> Vec<u8> {
    let xml = part_text(bytes, &d.slides[0]);
    assert!(xml.contains(from), "no {from}");
    let mut p = Package::open(bytes.to_vec()).unwrap();
    p.write(&d.slides[0], xml.replacen(from, to, 1).into_bytes());
    p.save().unwrap()
}

fn set_text(d: &MotionDeck, paragraphs: &[&str]) -> Value {
    json!([{ "op": "set_text", "slide": 1, "shape_id": d.body, "text": paragraphs.join("\n") }])
}

fn delete(id: u32) -> Value {
    json!({ "op": "delete_shape", "slide": 1, "shape_id": id })
}

#[test]
fn an_animated_paragraph_keeps_its_animation_when_the_text_is_set_anew() {
    let d = motion_deck(false);
    let cases: [(&[&str], Option<u32>); 4] = [
        (&["Mới", "Một", "Hai", "Ba"], Some(3)),
        (&["Ba"], Some(0)),
        (&["Một", "Hai", "Bốn"], Some(2)),
        (&["Một", "Hai"], None),
    ];
    for (paragraphs, want) in cases {
        let e = run(&d.bytes, set_text(&d, paragraphs));
        let xml = part_text(&e.bytes, &d.slides[0]);
        let range = |n| format!(r#"<p:pRg st="{n}" end="{n}"/>"#);
        assert_eq!(xml.contains("<p:pRg "), want.is_some(), "{paragraphs:?}");
        assert!(
            want.is_none_or(|n| xml.contains(&range(n))),
            "{paragraphs:?}"
        );
    }
}

#[test]
fn a_new_shape_in_the_batch_that_deletes_one_gets_another_id() {
    let d = motion_deck(false);
    let picture = json!({ "op": "add_picture", "slide": 1, "image": "a.png" });
    let media = [("a.png".to_string(), png())];
    let (e, gate) = try_run_with(&d.bytes, json!([delete(d.film), picture]), &media).unwrap();
    assert!(gate.ok, "{:?}", gate.problems);
    let xml = part_text(&e.bytes, &d.slides[0]);
    assert!(!xml.contains(&format!(r#"<p:cNvPr id="{}""#, d.film)));
    assert!(xml.contains(&format!(r#"<p:cNvPr id="{}""#, d.film + 1)));
    assert!(!parts(&e.bytes).contains_key(super::motion_deck::FILM));
}

#[test]
fn an_edit_is_made_and_says_so_when_the_animations_are_not_known() {
    let d = motion_deck(false);
    let odd = r#"<p:childTnLst><p14:new xmlns:p14="p14"/>"#;
    let input = altered(&d, &d.bytes, "<p:childTnLst>", odd);
    let e = run(&input, json!([delete(d.picture)]));
    assert!(
        e.applied[0].contains("p14:new is not known"),
        "{:?}",
        e.applied
    );
    let e = run(&d.bytes, json!([delete(d.picture)]));
    assert!(!e.applied[0].contains("animations"), "{:?}", e.applied);
}

/// The film starts with a click on the picture. Without the picture nothing starts it.
#[test]
fn the_answer_names_the_shapes_that_lost_an_effect_with_its_trigger() {
    let d = motion_deck(false);
    let click = format!(
        r#"<p:cond evt="onClick" delay="0"><p:tgtEl><p:spTgt spid="{}"/></p:tgtEl></p:cond>"#,
        d.picture
    );
    let start = r#"display="0"><p:stCondLst>"#;
    let own = r#"<p:cond delay="indefinite"/>"#;
    let input = altered(
        &d,
        &d.bytes,
        &format!("{start}{own}"),
        &format!("{start}{click}"),
    );
    let e = run(&input, json!([delete(d.picture)]));
    let named = format!("effects on shape {} went too", d.film);
    assert!(e.applied[0].contains(&named), "{:?}", e.applied);
    let xml = part_text(&e.bytes, &d.slides[0]);
    assert!(!xml.contains("<p:video>") && xml.contains("<p:pRg "));

    let e = run(&input, json!([delete(d.film)]));
    assert!(!e.applied[0].contains("effects on"), "{:?}", e.applied);
}

/// The gate works the animations out itself: a tree that is not the one it gets is refused.
#[test]
fn animations_the_edit_did_not_declare_are_refused() {
    let d = motion_deck(false);
    let refused = |bytes: &[u8], scope: &_, what: &str| {
        let gate = verify_pptx_edit(&d.bytes, bytes, scope);
        let named = gate.problems.iter().any(|p| p.contains(what));
        assert!(named, "{what}: {:?}", gate.problems);
    };
    let e = run(&d.bytes, json!([delete(d.picture)]));
    let slower = altered(&d, &e.bytes, r#"dur="1""#, r#"dur="2""#);
    refused(&slower, &e.scope, "outside its shapes");

    // The step is not declared, or one that did not happen is.
    let mut silent = e.scope.clone();
    silent.motion.clear();
    refused(&e.bytes, &silent, "outside its shapes");
    let still = run(&d.bytes, set_text(&d, &["Một", "Hai", "Bốn"]));
    let mut wrong = still.scope.clone();
    wrong.motion = e.scope.motion.clone();
    refused(&still.bytes, &wrong, "is declared as gone but is there");
}
