//! Z-order moves and paste across slides: order inside the shape tree, new ids, the image
//! relationship on the target slide, a chart's own part, cut as paste then delete; the gate
//! accepts each result.

use serde_json::{json, Value};

use super::test_support::*;

fn shapes_of(bytes: &[u8], slide: usize) -> Vec<Value> {
    inspect(bytes)["slides"][slide - 1]["shapes"]
        .as_array()
        .unwrap()
        .clone()
}

fn ids(bytes: &[u8], slide: usize) -> Vec<u64> {
    shapes_of(bytes, slide)
        .iter()
        .filter_map(|s| s["id"].as_u64())
        .collect()
}

fn count(bytes: &[u8], slide: usize, kind: &str) -> usize {
    shapes_of(bytes, slide)
        .iter()
        .filter(|s| s["kind"] == kind)
        .count()
}

fn parts_with(bytes: &[u8], prefix: &str) -> usize {
    parts(bytes)
        .keys()
        .filter(|p| p.starts_with(prefix))
        .count()
}

/// Deck with a picture, a table and a chart added to slide 2; returns it and their ids.
fn with_three_objects() -> (Vec<u8>, [u64; 3]) {
    let media = vec![("/p/input/logo.png".to_string(), png())];
    let (e, g) = try_run_with(
        &fixture("deck_filled.pptx"),
        json!([
            { "op": "add_picture", "slide": 2, "image": "input/logo.png", "x": 100, "y": 100, "cx": 400, "cy": 200 },
            { "op": "add_table", "slide": 2, "rows": [["a", "b"], [1, 2]], "x": 100, "y": 400, "cx": 400, "cy": 200 },
            { "op": "add_chart", "slide": 2, "categories": ["x", "y"], "series": [{ "name": "s", "values": [1, 2] }], "x": 600, "y": 100, "cx": 400, "cy": 300 }
        ]),
        &media,
    )
    .unwrap();
    assert!(g.ok, "{:?}", g.problems);
    let all = ids(&e.bytes, 2);
    let n = all.len();
    (e.bytes, [all[n - 3], all[n - 2], all[n - 1]])
}

fn order(base: &[u8], id: u64, to: &str) -> Vec<u8> {
    run(
        base,
        json!([{ "op": "set_shape_order", "slide": 2, "shape_id": id, "to": to }]),
    )
    .bytes
}

#[test]
fn a_shape_moves_in_the_z_order_and_the_gate_accepts_it() {
    let (base, [pic, table, chart]) = with_three_objects();
    let start = ids(&base, 2);
    let n = start.len();

    let front = ids(&order(&base, pic, "front"), 2);
    assert_eq!(&front[n - 3..], &[table, chart, pic]);
    assert_eq!(front.len(), n);

    let back = ids(&order(&base, chart, "back"), 2);
    assert_eq!(back[0], chart);
    assert_eq!(back.len(), n);

    let forward = ids(&order(&base, pic, "forward"), 2);
    assert_eq!(&forward[n - 3..], &[table, pic, chart]);

    let backward = ids(&order(&base, chart, "backward"), 2);
    assert_eq!(&backward[n - 3..], &[pic, chart, table]);
}

#[test]
fn a_shape_already_at_the_end_is_refused() {
    let (base, [pic, _, chart]) = with_three_objects();
    for (id, to, word) in [(chart, "front", "top"), (chart, "forward", "top")] {
        let err = try_run_with(
            &base,
            json!([{ "op": "set_shape_order", "slide": 2, "shape_id": id, "to": to }]),
            &[],
        )
        .err()
        .expect("refused");
        assert!(err.contains(word), "{err}");
    }
    let first = ids(&base, 2)[0];
    let err = try_run_with(
        &base,
        json!([{ "op": "set_shape_order", "slide": 2, "shape_id": first, "to": "back" }]),
        &[],
    )
    .err()
    .expect("refused");
    assert!(err.contains("bottom"), "{err}");
    assert_ne!(pic, first);
}

#[test]
fn a_picture_and_a_chart_are_pasted_on_another_slide() {
    let (base, [pic, _, chart]) = with_three_objects();
    let before_other = ids(&base, 3);
    let e = run(
        &base,
        json!([{ "op": "paste_shapes", "slide": 3, "from_slide": 2, "shape_ids": [pic, chart] }]),
    );
    let after = ids(&e.bytes, 3);
    assert_eq!(after.len(), before_other.len() + 2);
    assert_eq!(
        count(&e.bytes, 3, "picture"),
        count(&base, 3, "picture") + 1
    );
    assert_eq!(count(&e.bytes, 3, "chart"), count(&base, 3, "chart") + 1);
    assert_eq!(
        ids(&e.bytes, 2),
        ids(&base, 2),
        "the source slide is untouched"
    );
    assert_eq!(
        parts_with(&e.bytes, "ppt/media/"),
        parts_with(&base, "ppt/media/"),
        "the picture shares the image part"
    );
    assert_eq!(
        parts_with(&e.bytes, "ppt/charts/chart"),
        parts_with(&base, "ppt/charts/chart") + 1,
        "the chart copy has its own part"
    );
    let rels = part_text(&e.bytes, "ppt/slides/_rels/slide3.xml.rels");
    assert!(rels.contains("../media/"), "{rels}");
    assert!(rels.contains("../charts/"), "{rels}");
    let copy = &shapes_of(&e.bytes, 3)[after.len() - 2];
    let orig = shapes_of(&base, 2)
        .into_iter()
        .find(|s| s["id"].as_u64() == Some(pic))
        .unwrap();
    assert_eq!(copy["frame"], orig["frame"], "no offset on another slide");
}

#[test]
fn paste_on_the_same_slide_is_offset_with_new_ids() {
    let (base, [pic, ..]) = with_three_objects();
    let e = run(
        &base,
        json!([{ "op": "paste_shapes", "slide": 2, "shape_ids": [pic] }]),
    );
    let all = ids(&e.bytes, 2);
    assert_eq!(all.len(), ids(&base, 2).len() + 1);
    let mut unique = all.clone();
    unique.sort();
    unique.dedup();
    assert_eq!(unique.len(), all.len());
    let s = shapes_of(&e.bytes, 2);
    let (src, copy) = (
        s.iter().find(|x| x["id"].as_u64() == Some(pic)).unwrap(),
        s.last().unwrap(),
    );
    assert_ne!(src["frame"]["x"], copy["frame"]["x"]);
}

#[test]
fn cut_is_paste_then_delete_and_keeps_the_image() {
    let (base, [pic, ..]) = with_three_objects();
    let e = run(
        &base,
        json!([
            { "op": "paste_shapes", "slide": 3, "from_slide": 2, "shape_ids": [pic] },
            { "op": "delete_shape", "slide": 2, "shape_id": pic }
        ]),
    );
    assert_eq!(
        count(&e.bytes, 2, "picture"),
        count(&base, 2, "picture") - 1
    );
    assert_eq!(
        count(&e.bytes, 3, "picture"),
        count(&base, 3, "picture") + 1
    );
    assert_eq!(
        parts_with(&e.bytes, "ppt/media/"),
        parts_with(&base, "ppt/media/"),
        "the image survives on the new slide"
    );
}

#[test]
fn a_shape_that_is_not_there_is_refused() {
    let err = try_run_with(
        &fixture("deck_filled.pptx"),
        json!([{ "op": "paste_shapes", "slide": 3, "from_slide": 2, "shape_ids": [9999] }]),
        &[],
    )
    .err()
    .expect("refused");
    assert!(err.contains("not found"), "{err}");
}
