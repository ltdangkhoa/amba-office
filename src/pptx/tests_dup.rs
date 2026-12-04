//! Duplicating a shape: a picture, a table and a chart get a copy with new ids; placeholders
//! are refused; the gate accepts the result.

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

fn with_three_objects() -> Vec<u8> {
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
    e.bytes
}

#[test]
fn a_picture_a_table_and_a_chart_are_duplicated_with_new_ids() {
    let base = with_three_objects();
    let before = ids(&base, 2);
    let ops: Vec<Value> = before[before.len() - 3..]
        .iter()
        .map(|id| json!({ "op": "duplicate_shape", "slide": 2, "shape_id": id }))
        .collect();
    let e = run(&base, json!(ops));
    let after = ids(&e.bytes, 2);
    assert_eq!(after.len(), before.len() + 3);
    let mut unique = after.clone();
    unique.sort();
    unique.dedup();
    assert_eq!(unique.len(), after.len(), "ids stay unique: {after:?}");
    for kind in ["picture", "table", "chart"] {
        assert_eq!(
            count(&e.bytes, 2, kind),
            2 * count(&base, 2, kind),
            "{kind}"
        );
    }
    assert_eq!(
        parts_with(&e.bytes, "ppt/media/"),
        parts_with(&base, "ppt/media/"),
        "the copy shares the image"
    );
    assert_eq!(
        parts_with(&e.bytes, "ppt/charts/chart"),
        parts_with(&base, "ppt/charts/chart") + 1,
        "the chart copy has its own part"
    );
}

#[test]
fn a_placeholder_is_not_duplicated() {
    let r = try_run_with(
        &fixture("deck_filled.pptx"),
        json!([{ "op": "duplicate_shape", "slide": 2, "placeholder": "title" }]),
        &[],
    );
    let err = r.err().expect("refused");
    assert!(err.contains("placeholder"), "{err}");
}

#[test]
fn the_copy_moves_back_when_it_would_leave_the_slide() {
    let media = vec![("/p/input/logo.png".to_string(), png())];
    let right = 12_190_000i64;
    let (a, _) = try_run_with(
        &fixture("deck_filled.pptx"),
        json!([{ "op": "add_picture", "slide": 2, "image": "input/logo.png", "x": right, "y": 10, "cx": 1000, "cy": 500 }]),
        &media,
    )
    .unwrap();
    let id = *ids(&a.bytes, 2).last().unwrap();
    let e = run(
        &a.bytes,
        json!([{ "op": "duplicate_shape", "slide": 2, "shape_id": id, "dx": 5000, "dy": 5000 }]),
    );
    let s = shapes_of(&e.bytes, 2);
    let (src, copy) = (&s[s.len() - 2]["frame"], &s[s.len() - 1]["frame"]);
    assert_eq!(
        src["x"].as_i64().unwrap() - copy["x"].as_i64().unwrap(),
        5000,
        "{src} {copy}"
    );
    assert_eq!(
        copy["y"].as_i64().unwrap() - src["y"].as_i64().unwrap(),
        5000
    );
}
