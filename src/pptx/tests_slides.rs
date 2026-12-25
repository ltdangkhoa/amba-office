//! Slide structure tests: add from layout, duplicate, delete (no orphans), move, notes,
//! template conversion, and the local-only robustness run over real decks.

use serde_json::json;

use super::test_support::*;
use crate::pptx::Deck;

#[test]
fn add_slides_from_layouts_with_bullets_table_and_chart() {
    let input = fixture("deck_template.pptx");
    let e = run(
        &input,
        json!([
            { "op": "add_slide", "layout": "Title and Content", "title": "Highlights", "body": ["Revenue +18% YoY", "EBIT margin 14%", { "text": "Two new markets live", "level": 1 }] },
            { "op": "add_slide", "layout": "Title Only", "title": "Regional performance" },
            { "op": "add_table", "slide": 3, "rows": [["Region", "Revenue"], ["Việt Nam", 3.1], ["日本", 1.6]] },
            { "op": "add_slide", "layout": "title only", "title": "Quarterly revenue", "notes": "Q4 up 32%" },
            { "op": "add_chart", "slide": 4, "type": "column", "categories": ["Q1", "Q2", "Q3", "Q4"], "series": [{ "name": "Revenue", "values": [2.1, 2.4, 2.2, 2.9] }] }
        ]),
    );
    assert_eq!(e.slides_after, 4);
    let m = inspect(&e.bytes);
    let s2 = &m["slides"][1];
    assert_eq!(s2["layout"], "Title and Content");
    assert_eq!(
        s2["shapes"][1]["text"],
        json!([
            "Revenue +18% YoY",
            "EBIT margin 14%",
            "Two new markets live"
        ])
    );
    let s3 = &m["slides"][2]["shapes"];
    assert_eq!(
        s3.as_array().unwrap().len(),
        2,
        "title + table, no empty placeholders: {s3}"
    );
    assert_eq!(s3[1]["table"]["cells"][1], json!(["Việt Nam", "3.1"]));
    let s4 = &m["slides"][3];
    assert_eq!(s4["notes"], "Q4 up 32%");
    assert_eq!(
        s4["shapes"][1]["chart"]["series"][0]["values"],
        json!([2.1, 2.4, 2.2, 2.9])
    );
    assert_eq!(s4["shapes"][1]["chart"]["embedded_workbook"], true);
    // Masters, layouts, theme and slide 1 untouched.
    for p in changed(&input, &e.bytes) {
        assert!(
            p == "ppt/presentation.xml"
                || p == "[Content_Types].xml"
                || p.starts_with("ppt/_rels/")
                || p.starts_with("ppt/slides/") && !p.ends_with("slide1.xml")
                || p.starts_with("ppt/charts/")
                || p.starts_with("ppt/embeddings/")
                || p.starts_with("ppt/notesSlides/"),
            "unexpected change {p}"
        );
    }
}

#[test]
fn level_in_new_bullets_is_written() {
    let input = fixture("deck_template.pptx");
    let e = run(
        &input,
        json!([{ "op": "add_slide", "layout": 2, "title": "T", "body": ["a", { "text": "b", "level": 1 }] }]),
    );
    let x = part_text(&e.bytes, "ppt/slides/slide2.xml");
    assert!(x.contains(r#"<a:pPr lvl="1"/><a:r><a:t>b</a:t>"#), "{x}");
}

#[test]
fn duplicate_then_delete_leaves_no_orphans() {
    let input = fixture("deck_filled.pptx");
    // Slide 1 has notes, slide 4 a chart with an embedded workbook.
    let e = run(
        &input,
        json!([{ "op": "duplicate_slide", "slide": 1 }, { "op": "duplicate_slide", "slide": 5 }]),
    );
    assert_eq!(e.slides_after, 6);
    let m = inspect(&e.bytes);
    assert_eq!(m["slides"][1]["notes"], m["slides"][0]["notes"]);
    let p = parts(&e.bytes);
    assert!(
        p.contains_key("ppt/charts/chart2.xml")
            && p.contains_key("ppt/embeddings/Microsoft_Excel_Sheet2.xlsx")
    );
    assert!(p.contains_key("ppt/notesSlides/notesSlide2.xml"));
    let back = run(
        &e.bytes,
        json!([{ "op": "delete_slide", "slide": 2 }, { "op": "delete_slide", "slide": 5 }]),
    );
    let mut a: Vec<String> = parts(&input).into_keys().collect();
    let mut b: Vec<String> = parts(&back.bytes).into_keys().collect();
    a.sort();
    b.sort();
    assert_eq!(
        a, b,
        "same part set as the original after deleting the copies"
    );
    // Deleting an original slide removes its notes / chart / workbook.
    let d = run(
        &input,
        json!([{ "op": "delete_slide", "slide": 4 }, { "op": "delete_slide", "slide": 1 }]),
    );
    let p = parts(&d.bytes);
    for gone in [
        "ppt/slides/slide4.xml",
        "ppt/charts/chart1.xml",
        "ppt/embeddings/Microsoft_Excel_Sheet1.xlsx",
        "ppt/notesSlides/notesSlide1.xml",
        "ppt/slides/slide1.xml",
    ] {
        assert!(!p.contains_key(gone), "{gone} left");
    }
    assert!(!part_text(&d.bytes, "[Content_Types].xml").contains("/ppt/slides/slide4.xml"));
    assert!(
        p.contains_key("ppt/notesMasters/notesMaster1.xml"),
        "the notes master stays"
    );
}

#[test]
fn move_slide_and_order_is_verified() {
    let input = fixture("deck_filled.pptx");
    let e = run(&input, json!([{ "op": "move_slide", "slide": 4, "to": 2 }]));
    let m = inspect(&e.bytes);
    let ids: Vec<u64> = m["slides"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["slide_id"].as_u64().unwrap())
        .collect();
    assert_eq!(ids, vec![256, 259, 257, 258]);
    assert_eq!(changed(&input, &e.bytes), vec!["ppt/presentation.xml"]);
}

#[test]
fn notes_are_created_and_replaced() {
    let input = fixture("deck_filled.pptx");
    let e = run(
        &input,
        json!([{ "op": "set_notes", "slide": 2, "text": "Nhấn mạnh tăng trưởng\n二行目" }, { "op": "set_notes", "slide": 1, "text": "New opening" }]),
    );
    let m = inspect(&e.bytes);
    assert_eq!(m["slides"][1]["notes"], "Nhấn mạnh tăng trưởng\n二行目");
    assert_eq!(m["slides"][0]["notes"], "New opening");
}

#[test]
fn notes_page_without_a_notes_placeholder_gets_one() {
    // BIN29: some converted decks keep a notes page with only the slide image.
    use std::io::Write;
    let with_notes = run(
        &fixture("deck_filled.pptx"),
        json!([{ "op": "set_notes", "slide": 1, "text": "x" }]),
    )
    .bytes;
    let name = parts(&with_notes)
        .into_keys()
        .find(|n| n.starts_with("ppt/notesSlides/notesSlide") && n.ends_with(".xml"))
        .unwrap();
    let xml = part_text(&with_notes, &name);
    let start = xml
        .find("<p:sp><p:nvSpPr><p:cNvPr id=\"3\"")
        .expect("the body placeholder");
    let end = start + xml[start..].find("</p:sp>").unwrap() + "</p:sp>".len();
    let stripped = format!("{}{}", &xml[..start], &xml[end..]);
    let mut buf = std::io::Cursor::new(Vec::new());
    let mut z = zip::ZipWriter::new(&mut buf);
    for (n, c) in parts(&with_notes) {
        z.start_file(n.as_str(), zip::write::SimpleFileOptions::default())
            .unwrap();
        z.write_all(if n == name { stripped.as_bytes() } else { &c })
            .unwrap();
    }
    z.finish().unwrap();
    let input = buf.into_inner();
    assert!(
        !part_text(&input, &name).contains("type=\"body\""),
        "no notes placeholder left"
    );

    let e = run(
        &input,
        json!([{ "op": "set_notes", "slide": 1, "text": "Ghi chú mới" }]),
    );
    assert_eq!(inspect(&e.bytes)["slides"][0]["notes"], "Ghi chú mới");
}

#[test]
fn template_converts_and_fills_from_its_layouts() {
    let input = host_corpus!("templates/pptx/velis.potx");
    let ops = crate::pptx::ops::parse_ops(&json!([
        { "op": "add_slide", "layout": 1, "title": "Kế hoạch truyền thông 2027" },
        { "op": "add_slide", "layout": 2, "title": "Agenda", "body": ["Results", "Markets"] }
    ]))
    .unwrap();
    let e = crate::edit_pptx::edit_pptx_bytes(&input, &ops, &Default::default(), true).unwrap();
    let g = crate::gate_pptx::verify_pptx_edit(&input, &e.bytes, &e.scope);
    assert!(g.ok, "{:?}", g.problems);
    assert!(
        part_text(&e.bytes, "[Content_Types].xml").contains("presentationml.presentation.main+xml")
    );
    let m = inspect(&e.bytes);
    assert_eq!(m["slide_count"], 2);
    assert_eq!(m["template"], false);
}

#[test]
fn sample_deck_emptied_and_rebuilt_never_reuses_ids_or_parts() {
    let input = host_corpus!("templates/pptx/velis-sample.pptx");
    let mut ops: Vec<serde_json::Value> = (0..13)
        .map(|_| json!({ "op": "delete_slide", "slide": 1 }))
        .collect();
    ops.push(json!({ "op": "add_slide", "layout": "Presentation Title", "placeholders": { "ctrTitle#0": "2026년 하반기", "subTitle#1": ["서울 지사", "전략기획팀"] } }));
    ops.push(json!({ "op": "add_slide", "layout": "Close", "placeholders": { "title#0": "감사합니다", "body#11": "김민준" } }));
    let e = run(&input, json!(ops));
    let m = inspect(&e.bytes);
    assert_eq!(m["slide_count"], 2);
    assert!(
        m["slides"][0]["slide_id"].as_u64().unwrap() > 272,
        "new ids after the deleted ones"
    );
    let p = parts(&e.bytes);
    assert!(
        !p.keys()
            .any(|k| k.starts_with("ppt/charts/") || k.starts_with("ppt/embeddings/")),
        "the sample chart went with its slide"
    );
    assert!(p.contains_key("ppt/slides/slide14.xml") && !p.contains_key("ppt/slides/slide1.xml"));
}

#[test]
fn deleting_a_linked_slide_is_refused() {
    let input = fixture("deck_filled.pptx");
    let mut d = Deck::open(input).unwrap();
    let s1 = d.slide(1).unwrap();
    d.add_rel(&s1.part, "slide", "slide2.xml").unwrap();
    let bytes = d.save().unwrap();
    let err = try_run_with(&bytes, json!([{ "op": "delete_slide", "slide": 2 }]), &[])
        .err()
        .unwrap();
    assert!(err.contains("links to it"), "{err}");
}

#[test]
fn template_strip_removes_slides_that_link_to_each_other_but_not_a_kept_slide_target() {
    // Slide 1 links to slide 2 (as a "go to slide" hyperlink would).
    let mut deck = Deck::open(host_corpus!("templates/pptx/velis-sample.pptx")).unwrap();
    let s = deck.slides().unwrap();
    let target = crate::opc::relative_target(&s[0].part, &s[1].part);
    deck.add_rel(&s[0].part, "slide", &target).unwrap();
    let linked = deck.save().unwrap();

    let all = Deck::open(linked.clone()).unwrap().slides().unwrap().len();
    let e = crate::edit_pptx::edit_with_pre_for_tests(&linked, Some(&[]), &[]).unwrap();
    assert_eq!(e.slides_after, 0);
    assert_eq!(e.scope.steps.len(), all);
    let g = crate::gate_pptx::verify_pptx_edit(&linked, &e.bytes, &e.scope);
    assert!(g.ok, "{:?}", g.problems);
    assert!(!changed(&linked, &e.bytes)
        .iter()
        .any(|p| p.starts_with("ppt/slideLayouts/")
            || p.starts_with("ppt/slideMasters/")
            || p.starts_with("ppt/theme/")));

    // Keeping slide 1 (the link source) and removing its target is refused.
    let keep: Vec<usize> = (1..=all).filter(|n| *n != 2).collect();
    let err = crate::edit_pptx::edit_with_pre_for_tests(&linked, Some(&keep), &[])
        .err()
        .unwrap();
    assert!(err.contains("slide 1 links to it"), "{err}");
    let err = crate::edit_pptx::edit_with_pre_for_tests(&linked, Some(&[99]), &[])
        .err()
        .unwrap();
    assert!(err.contains("no slide 99"), "{err}");
}

#[test]
fn a_deck_whose_slide_ids_reached_the_maximum_still_gets_new_slides() {
    let mut deck = Deck::open(host_corpus!("templates/pptx/velis-sample.pptx")).unwrap();
    let main = deck.main.clone();
    let d = deck.doc(&main).unwrap();
    let list = d.root.child_mut("sldIdLst").unwrap();
    list.els_mut().next().unwrap().set("id", "2147483647");
    deck.touch(&main);
    let maxed = deck.save().unwrap();
    let e = run(
        &maxed,
        json!([{ "op": "add_slide", "layout": "Title and Content", "title": "Mới" }, { "op": "duplicate_slide", "slide": 2 }]),
    );
    let ids: Vec<u32> = Deck::open(e.bytes.clone())
        .unwrap()
        .slides()
        .unwrap()
        .iter()
        .map(|s| s.id)
        .collect();
    let mut uniq = ids.clone();
    uniq.sort();
    uniq.dedup();
    assert_eq!(uniq.len(), ids.len(), "{ids:?}");
    assert!(ids.iter().all(|i| (256..=2_147_483_647).contains(i)));
}

/// A letter typed into the notes leaves the formats of the rest.
#[test]
fn a_letter_typed_into_notes_keeps_their_formats() {
    let input = fixture("deck_template.pptx");
    let notes = json!([{ "runs": ["Speak ", { "text": "slowly", "bold": true }, " here"] }]);
    let before = run(
        &input,
        json!([{ "op": "add_slide", "layout": "Title Only", "title": "T", "notes": notes }]),
    );
    let bold = |bytes: &[u8]| {
        parts(bytes)
            .into_iter()
            .filter(|(name, _)| name.starts_with("ppt/notesSlides/notesSlide"))
            .any(|(_, xml)| String::from_utf8_lossy(&xml).contains(r#"b="1""#))
    };
    assert!(bold(&before.bytes));
    let slide = before.slides_after;
    let set = |text: serde_json::Value| {
        run(
            &before.bytes,
            json!([{ "op": "set_notes", "slide": slide, "text": text }]),
        )
        .bytes
    };
    let after = set(json!("Speak slowly here."));
    assert!(bold(&after), "the bold word became plain");
    assert_eq!(
        inspect(&after)["slides"][slide - 1]["notes"],
        "Speak slowly here."
    );
    // The text that is there already changes nothing.
    assert!(changed(&before.bytes, &set(json!("Speak slowly here"))).is_empty());
}
