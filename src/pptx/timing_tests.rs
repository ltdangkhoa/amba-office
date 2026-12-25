//! What a timing tree looks like after a shape or a paragraph is gone, and what the gate says to
//! steps and trees that do not fit the slide.

use super::*;
use crate::verifier::xml::{parse, write_el};

/// A slide with shape 2 (three paragraphs), shape 3 (without text) and `timing`.
fn slide(timing: &str) -> El {
    let shape = |id: u32, text: &str| {
        format!(r#"<p:sp><p:nvSpPr><p:cNvPr id="{id}" name="s"/></p:nvSpPr>{text}</p:sp>"#)
    };
    let text = "<p:txBody><a:p/><a:p/><a:p/></p:txBody>";
    let shapes = [shape(2, text), shape(3, "")].concat();
    let xml = format!(
        r#"<p:sld xmlns:p="p" xmlns:a="a" xmlns:mc="mc" xmlns:p14="p14"><p:cSld><p:spTree>{shapes}</p:spTree></p:cSld>{timing}<p:extLst/></p:sld>"#
    );
    parse(xml.as_bytes()).unwrap().root
}

fn whole(id: u32) -> String {
    format!(r#"<p:spTgt spid="{id}"/>"#)
}

fn lines(id: u32, st: u32, end: u32) -> String {
    format!(r#"<p:spTgt spid="{id}"><p:txEl><p:pRg st="{st}" end="{end}"/></p:txEl></p:spTgt>"#)
}

/// An effect on `target`; its time nodes are `n` and `n + 1`.
fn effect(n: u32, target: &str) -> String {
    let own = n + 1;
    format!(
        r#"<p:par><p:cTn id="{n}"><p:childTnLst><p:set><p:cBhvr><p:cTn id="{own}"/><p:tgtEl>{target}</p:tgtEl></p:cBhvr><p:to><p:strVal val="visible"/></p:to></p:set></p:childTnLst></p:cTn></p:par>"#
    )
}

/// Nodes that a click on shape `id` starts.
fn on_click(n: u32, id: u32, nodes: &str) -> String {
    let cond = format!(
        r#"<p:cond evt="onClick" delay="0"><p:tgtEl>{}</p:tgtEl></p:cond>"#,
        whole(id)
    );
    format!(
        r#"<p:seq concurrent="1"><p:cTn id="{n}" nodeType="interactiveSeq"><p:stCondLst>{cond}</p:stCondLst><p:childTnLst>{nodes}</p:childTnLst></p:cTn><p:nextCondLst>{cond}</p:nextCondLst></p:seq>"#
    )
}

fn built(ids: &[u32]) -> String {
    let one = |id: &u32| format!(r#"<p:bldP spid="{id}" grpId="0"/>"#);
    let all: String = ids.iter().map(one).collect();
    format!("<p:bldLst>{all}</p:bldLst>")
}

fn tree(nodes: &str, built: &str) -> String {
    format!(
        r#"<p:timing><p:tnLst><p:par><p:cTn id="1" nodeType="tmRoot"><p:childTnLst>{nodes}</p:childTnLst></p:cTn></p:par></p:tnLst>{built}</p:timing>"#
    )
}

fn gone(ids: &[u32]) -> MotionStep {
    MotionStep::Gone(ids.iter().copied().collect())
}

/// The timing after `step`, and what was not known in it.
fn after(timing: &str, step: &MotionStep) -> (String, Option<String>) {
    let mut root = slide(timing);
    let unknown = apply(&mut root, step);
    let mut out = String::new();
    for h in holders(&root) {
        write_el(h, &mut out);
    }
    (out, unknown)
}

#[test]
fn a_shape_that_is_gone_takes_its_effects_and_what_only_they_were_in() {
    let (a, b) = (effect(3, &whole(2)), effect(5, &whole(3)));
    let main = |inner: &str| {
        let list = format!("<p:childTnLst>{inner}</p:childTnLst>");
        format!(r#"<p:seq><p:cTn id="2" nodeType="mainSeq">{list}</p:cTn></p:seq>"#)
    };
    let film = r#"<p:video><p:cMediaNode vol="80000"><p:cTn id="9"/><p:tgtEl><p:spTgt spid="4"/></p:tgtEl></p:cMediaNode></p:video>"#;
    let all = tree(&(main(&format!("{a}{b}")) + film), &built(&[2, 3]));
    let step = |ids: &[u32]| after(&all, &gone(ids)).0;
    assert_eq!(step(&[7]), all);
    assert_eq!(step(&[3]), tree(&(main(&a) + film), &built(&[2])));
    assert_eq!(step(&[4]), tree(&main(&format!("{a}{b}")), &built(&[2, 3])));
    assert_eq!(step(&[2, 3]), tree(film, ""));
    assert_eq!(step(&[2, 3, 4]), "", "a timing without a node goes");
}

/// The film's own start and stop is such a sequence, too.
#[test]
fn what_a_click_on_the_shape_starts_goes_with_it() {
    let kept = effect(20, &whole(2));
    let clicked = on_click(3, 3, &effect(4, &whole(2)));
    let all = tree(&format!("{kept}{clicked}"), "");
    assert_eq!(after(&all, &gone(&[3])).0, tree(&kept, ""));
}

#[test]
fn what_waits_for_a_node_that_is_gone_goes_with_it() {
    let first = effect(3, &whole(3));
    let second = format!(
        r#"<p:par><p:cTn id="6"><p:stCondLst><p:cond evt="onEnd"><p:tn val="3"/></p:cond></p:stCondLst><p:childTnLst>{}</p:childTnLst></p:cTn></p:par>"#,
        effect(7, &whole(2))
    );
    let kept = effect(20, &whole(2));
    let all = tree(&format!("{first}{second}{kept}"), &built(&[2, 3]));
    assert_eq!(after(&all, &gone(&[3])).0, tree(&kept, &built(&[2])));
}

#[test]
fn paragraphs_move_grow_and_go() {
    let step = |became: &[(u32, u32)], now| MotionStep::Paragraphs {
        shape: 2,
        became: became.to_vec(),
        now,
    };
    let split_first = step(&[(0, 2), (2, 3), (3, 4)], 4);
    let last_joined = step(&[(0, 1), (1, 2), (0, 0)], 2);
    let cases = [
        (&split_first, (2, 2), Some((3, 3))),
        (&split_first, (0, 0), Some((0, 1))),
        (&split_first, (0, 2), Some((0, 3))),
        (&last_joined, (2, 2), None),
        (&last_joined, (1, 2), Some((1, 1))),
        // Never in the text: left alone.
        (&last_joined, (5, 5), Some((5, 5))),
    ];
    let other = effect(20, &lines(3, 2, 2));
    for (step, (st, end), want) in cases {
        let all = tree(&(effect(3, &lines(2, st, end)) + &other), &built(&[2, 3]));
        let left = match want {
            Some((a, b)) => tree(&(effect(3, &lines(2, a, b)) + &other), &built(&[2, 3])),
            None => tree(&other, &built(&[3])),
        };
        assert_eq!(after(&all, step).0, left, "{st} to {end}");
    }
}

#[test]
fn both_trees_of_a_slide_for_old_and_new_programs_follow() {
    let both = |t: &str| {
        format!(
            r#"<mc:AlternateContent><mc:Choice Requires="p14">{t}</mc:Choice><mc:Fallback>{t}</mc:Fallback></mc:AlternateContent>"#
        )
    };
    let (a, b) = (effect(3, &whole(2)), effect(5, &whole(3)));
    let all = both(&tree(&format!("{a}{b}"), ""));
    assert_eq!(after(&all, &gone(&[3])).0, both(&tree(&a, "")));
    assert_eq!(after(&all, &gone(&[2, 3])).0, "");
}

#[test]
fn a_tree_with_something_unknown_is_left_as_it_is() {
    let mark = r#"<p:cond><p:tgtEl><p14:bmkTgt spid="4" bmkName="m"/></p:tgtEl></p:cond>"#;
    let node = effect(3, &whole(3)).replacen(
        "<p:childTnLst>",
        &format!("<p:stCondLst>{mark}</p:stCondLst><p:childTnLst>"),
        1,
    );
    let all = tree(&node, "");
    let left = after(&all, &gone(&[3]));
    assert_eq!(left, (all.clone(), Some("p14:bmkTgt".into())));
    // The gate does not refuse it either.
    let out = slide(&all);
    assert!(problems(&out, &out, &[gone(&[7])]).is_empty());

    let letters = r#"<p:spTgt spid="2"><p:txEl><p:charRg st="0" end="2"/></p:txEl></p:spTgt>"#;
    let all = tree(&effect(3, letters), "");
    let joined = MotionStep::Paragraphs {
        shape: 2,
        became: vec![(0, 1), (0, 0), (1, 2)],
        now: 2,
    };
    assert_eq!(after(&all, &joined), (all.clone(), Some("charRg".into())));
    assert_eq!(after(&all, &gone(&[2])).0, "");
}

#[test]
fn paragraphs_are_paired_by_text_and_between_by_number() {
    let check = |old: &str, new: &str, want: &[Option<u32>]| {
        let split = |t: &str| t.split(' ').map(String::from).collect::<Vec<_>>();
        let got = pair(&split(old), &split(new));
        let got: Vec<_> = got.iter().map(|r| (r.0 < r.1).then_some(r.0)).collect();
        assert_eq!(got, want, "{old} -> {new}");
    };
    check("a b c", "a b c", &[Some(0), Some(1), Some(2)]);
    check("a b c", "x a b c", &[Some(1), Some(2), Some(3)]);
    check("a b c", "a x c", &[Some(0), Some(1), Some(2)]);
    check("a b c", "x a y z c", &[Some(1), Some(2), Some(4)]);
    check("a b c", "x y", &[Some(0), Some(1), None]);
    check("a b c", "c", &[None, None, Some(0)]);
    check("a a b", "a b b", &[Some(0), Some(1), Some(2)]);
}

#[test]
fn a_step_or_a_tree_that_does_not_fit_the_slide_is_named() {
    let all = tree(&(effect(3, &whole(3)) + &effect(5, &lines(2, 2, 2))), "");
    let same = slide(&all);
    assert!(problems(&same, &same, &[]).is_empty());
    let has = |out: &El, steps: &[MotionStep], what: &str| {
        let wrong = problems(&same, out, steps);
        assert!(wrong.iter().any(|w| w.contains(what)), "{what}: {wrong:?}");
    };
    has(&same, &[gone(&[3])], "shape 3 is declared as gone");
    let paragraphs = |became: Vec<(u32, u32)>, now| MotionStep::Paragraphs {
        shape: 2,
        became,
        now,
    };
    has(&same, &[paragraphs(vec![(0, 1)], 3)], "did not have 1");
    let three = vec![(0, 1), (1, 2), (0, 0)];
    has(&same, &[paragraphs(three, 2)], "does not have 2");
    has(&slide(&tree(&effect(3, &whole(8)), "")), &[], "of shape 8");
    let beyond = slide(&tree(&effect(3, &lines(2, 2, 3)), ""));
    has(&beyond, &[], "of shape 2, paragraphs 2 to 3");
    // One that was there before does not block an edit.
    assert!(problems(&beyond, &beyond, &[]).is_empty());
}
