//! Text, shape, picture and gate tests on the corpus decks.

use serde_json::json;

use super::test_support::*;
use crate::edit_pptx::edit_with;
use crate::gate_pptx::verify_pptx_edit;
use crate::pptx::apply::Inputs;
use crate::pptx::ops::parse_ops;

#[test]
fn round_trip_without_ops_changes_nothing() {
    for name in ["deck_template.pptx", "deck_filled.pptx"] {
        let input = fixture(name);
        let d = super::Deck::open(input.clone()).unwrap();
        let out = d.save().unwrap();
        assert!(changed(&input, &out).is_empty(), "{name}");
    }
    for name in [
        "velis-sample.pptx",
        "velis.potx",
        "python-pptx-cht-series.pptx",
    ] {
        let input = host_corpus!(&format!("templates/pptx/{name}"));
        let out = super::Deck::open(input.clone()).unwrap().save().unwrap();
        assert!(changed(&input, &out).is_empty(), "{name}");
    }
}

#[test]
fn set_runs_keeps_each_runs_formatting() {
    let input = fixture("deck_template.pptx");
    let e = run(
        &input,
        json!([{ "op": "set_text", "slide": 1, "placeholder": "subTitle", "paragraphs": [
            { "runs": ["Prepared for ", "the Executive Committee", " — November 2026"] }
        ] }]),
    );
    assert_eq!(changed(&input, &e.bytes), vec!["ppt/slides/slide1.xml"]);
    let x = part_text(&e.bytes, "ppt/slides/slide1.xml");
    assert!(
        x.contains(r#"<a:rPr b="1" sz="2400"/><a:t>Prepared for </a:t>"#),
        "{x}"
    );
    assert!(
        x.contains("F2A900\"/></a:solidFill></a:rPr><a:t>the Executive Committee</a:t>"),
        "{x}"
    );
    assert!(x.contains("<a:t> — November 2026</a:t>"));
}

#[test]
fn replace_text_across_runs_and_cjk_vietnamese() {
    let input = fixture("deck_template.pptx");
    // "the Board" sits in its own coloured run; "for the" spans two runs.
    let e = run(
        &input,
        json!([
            { "op": "replace_text", "find": "for the Board", "replace": "cho Hội đồng quản trị" },
            { "op": "set_text", "slide": 1, "placeholder": "title", "text": "四半期レビュー · 분기 검토" }
        ]),
    );
    let m = inspect(&e.bytes);
    let shapes = &m["slides"][0]["shapes"];
    assert_eq!(shapes[0]["text"][0], "四半期レビュー · 분기 검토");
    assert_eq!(
        shapes[1]["text"][0],
        "Prepared cho Hội đồng quản trị — October 2026"
    );
    let x = part_text(&e.bytes, "ppt/slides/slide1.xml");
    assert!(
        x.contains(r#"<a:rPr b="1" sz="2400"/><a:t>Prepared cho Hội đồng quản trị</a:t>"#),
        "{x}"
    );
    assert!(!x.contains("the Board"));
    assert!(try_run_with(
        &input,
        json!([{ "op": "replace_text", "find": "nowhere", "replace": "x" }]),
        &[]
    )
    .is_err());
}

#[test]
fn ambiguous_or_missing_shapes_are_refused() {
    let input = host_corpus!("templates/pptx/velis-sample.pptx");
    let err = try_run_with(
        &input,
        json!([{ "op": "set_text", "slide": 1, "placeholder": "chart", "text": "x" }]),
        &[],
    )
    .err()
    .unwrap();
    assert!(
        err.contains("not found") && err.contains("shapes:"),
        "{err}"
    );
    let err = try_run_with(
        &input,
        json!([{ "op": "set_text", "slide": 99, "shape_id": 2, "text": "x" }]),
        &[],
    )
    .err()
    .unwrap();
    assert!(err.contains("13 slides"), "{err}");
}

#[test]
fn gate_rejects_changes_outside_the_declared_scope() {
    let input = fixture("deck_filled.pptx");
    let ops = parse_ops(&json!([{ "op": "set_text", "slide": 2, "placeholder": "title", "text": "Key highlights" }])).unwrap();
    let inputs = Inputs::default();
    // Undeclared edit of slide 3's title.
    let e = edit_with(&input, &ops, &inputs, false, |deck| {
        let s = deck.slide(3)?;
        let d = deck.doc(&s.part)?;
        d.root.walk_mut(&mut |el| {
            if el.local() == "t" && el.text() == "Regional performance" {
                el.set_text("Tampered");
            }
        });
        deck.touch(&s.part);
        Ok(())
    })
    .unwrap();
    let g = verify_pptx_edit(&input, &e.bytes, &e.scope);
    assert!(!g.ok);
    assert!(
        g.problems
            .iter()
            .any(|p| p.contains("ppt/slides/slide3.xml") || p.contains("slide 258")),
        "{:?}",
        g.problems
    );
    // Undeclared change of another shape on the declared slide.
    let e = edit_with(&input, &ops, &inputs, false, |deck| {
        let s = deck.slide(1)?;
        let d = deck.doc(&s.part)?;
        d.root.walk_mut(&mut |el| {
            if el.local() == "t" && el.text() == "Q3 Business Review" {
                el.set_text("Q9");
            }
        });
        deck.touch(&s.part);
        Ok(())
    })
    .unwrap();
    assert!(!verify_pptx_edit(&input, &e.bytes, &e.scope).ok);
    // A layout edit is never allowed.
    let e = edit_with(&input, &ops, &inputs, false, |deck| {
        let d = deck.doc("ppt/slideLayouts/slideLayout2.xml")?;
        d.root.walk_mut(&mut |el| {
            if el.local() == "t" && el.text() == "Second level" {
                el.set_text("2nd");
            }
        });
        deck.touch("ppt/slideLayouts/slideLayout2.xml");
        Ok(())
    })
    .unwrap();
    let g = verify_pptx_edit(&input, &e.bytes, &e.scope);
    assert!(
        g.problems
            .iter()
            .any(|p| p.contains("slideLayout2.xml changed")),
        "{:?}",
        g.problems
    );
}

#[test]
fn pictures_are_deduplicated_and_replaced() {
    let input = fixture("deck_filled.pptx");
    let media = vec![("/p/input/logo.png".to_string(), png())];
    let (e, g) = try_run_with(
        &input,
        json!([
            { "op": "add_picture", "slide": 2, "image": "input/logo.png", "x": 100, "y": 100, "cx": 400, "cy": 200 },
            { "op": "add_picture", "slide": 3, "image": "input/logo.png" }
        ]),
        &media,
    )
    .unwrap();
    assert!(g.ok, "{:?}", g.problems);
    let added: Vec<String> = changed(&input, &e.bytes)
        .into_iter()
        .filter(|p| p.starts_with("ppt/media/"))
        .collect();
    assert_eq!(
        added.len(),
        1,
        "one media part for both pictures: {added:?}"
    );
    let m = inspect(&e.bytes);
    assert!(m["slides"][1]["shapes"]
        .as_array()
        .unwrap()
        .iter()
        .any(|s| s["kind"] == "picture"));
    // Replacing the picture again with the same image keeps one media part; deleting the
    // only pictures removes it.
    let (e2, g2) = try_run_with(
        &e.bytes,
        json!([
            { "op": "delete_shape", "slide": 2, "shape_name": "Picture 3" },
            { "op": "delete_shape", "slide": 3, "shape_name": "Picture 3" }
        ]),
        &[],
    )
    .unwrap();
    assert!(g2.ok, "{:?}", g2.problems);
    assert!(
        !parts(&e2.bytes).keys().any(|k| k == &added[0]),
        "orphan media removed"
    );
    assert!(try_run_with(
        &input,
        json!([{ "op": "add_picture", "slide": 2, "image": "missing.png" }]),
        &media
    )
    .is_err());
}

#[test]
fn declared_scope_limits_slides_and_structure() {
    use crate::pptx::ops::Limit;
    let input = fixture("deck_filled.pptx");
    let limit = Limit {
        slides: Some(vec![2]),
        structure: None,
    };
    let inputs = Inputs {
        media: &[],
        limit: Some(&limit),
    };
    let ok =
        parse_ops(&json!([{ "op": "set_text", "slide": 2, "placeholder": "title", "text": "x" }]))
            .unwrap();
    assert!(edit_with(&input, &ok, &inputs, false, |_| Ok(())).is_ok());
    let other =
        parse_ops(&json!([{ "op": "set_text", "slide": 3, "placeholder": "title", "text": "x" }]))
            .unwrap();
    assert!(edit_with(&input, &other, &inputs, false, |_| Ok(()))
        .err()
        .unwrap()
        .contains("outside the declared scope"));
    let add =
        parse_ops(&json!([{ "op": "add_slide", "layout": "Title Only", "title": "x" }])).unwrap();
    assert!(edit_with(&input, &add, &inputs, false, |_| Ok(()))
        .err()
        .unwrap()
        .contains("scope.structure"));
}

#[test]
fn inspect_lists_slides_layouts_shapes_tables_charts_notes() {
    let m = inspect(&fixture("deck_filled.pptx"));
    assert_eq!(m["slide_count"], 4);
    assert_eq!(m["slides"][0]["layout"], "Title Slide");
    assert_eq!(
        m["slides"][0]["notes"],
        "Open with the headline: revenue +18% YoY."
    );
    assert_eq!(m["slides"][2]["shapes"][1]["table"]["rows"], 4);
    let ch = &m["slides"][3]["shapes"][1]["chart"];
    assert_eq!(ch["types"][0], "barChart");
    assert_eq!(
        ch["series"][0]["categories"],
        json!(["Q1", "Q2", "Q3", "Q4"])
    );
    assert_eq!(m["layouts"].as_array().unwrap().len(), 11);
    assert_eq!(m["layouts"][1]["placeholders"][1]["type"], "body");
    let v = inspect(&host_corpus!("templates/pptx/velis.potx"));
    assert_eq!(v["template"], true);
    assert_eq!(v["slide_count"], 0);
    assert_eq!(v["masters"], 2);
}
