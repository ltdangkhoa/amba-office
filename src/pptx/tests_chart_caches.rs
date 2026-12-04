//! Charts the engine writes always carry caches (TASK-808): readers that never open the
//! embedded workbook (PowerPoint's first paint, viewers, AMBA's slide canvas) draw them.

use serde_json::json;

use super::chart::SeriesIn;
use super::chart_new::{chart_xml, KINDS};
use super::test_support::*;

/// Every series reference of a chart part has a cache with a point count and at least one
/// point, and every numeric cache its format code.
pub(crate) fn assert_cached(xml: &[u8], what: &str) {
    let root = crate::verifier::xml::parse(xml).unwrap().root;
    assert!(
        !crate::chart::needs_source(&root),
        "{what}: a reference without cached points"
    );
    let mut refs = 0;
    root.walk(&mut |e| {
        if matches!(e.local(), "numRef" | "strRef") {
            refs += 1;
            let c = e.els().find(|c| c.local().ends_with("Cache")).unwrap();
            assert!(c.child("ptCount").is_some(), "{what}: {}", c.name);
            if c.local() == "numCache" {
                assert!(c.child("formatCode").is_some(), "{what}: no formatCode");
            }
        }
    });
    assert!(refs > 0, "{what}: no references");
}

#[test]
fn every_kind_add_chart_writes_has_caches() {
    let cats = vec!["Q1".to_string(), "Q2".to_string()];
    let series = [
        SeriesIn {
            name: Some("Doanh thu".into()),
            values: Some(vec![Some(1.0), None]),
        },
        SeriesIn {
            name: None,
            values: Some(vec![Some(3.0), Some(4.0)]),
        },
    ];
    for kind in KINDS {
        let s = if *kind == "pie" {
            &series[..1]
        } else {
            &series[..]
        };
        assert_cached(chart_xml(kind, Some("T"), &cats, s).as_bytes(), kind);
    }
}

#[test]
fn set_chart_data_keeps_caches_on_new_and_old_series() {
    let input = fixture("deck_filled.pptx");
    let e = run(
        &input,
        json!([{ "op": "set_chart_data", "slide": 4, "categories": ["Q1", "Q2", "Q3"],
            "series": [{ "values": [2.1, 2.4, 2.2] }, { "name": "Chi phí", "values": [1, 1.1, 1.2] }, { "name": "Lãi", "values": [1, 1.3, 1] }] }]),
    );
    let mut n = 0;
    for (k, v) in parts(&e.bytes) {
        if k.starts_with("ppt/charts/chart") && k.ends_with(".xml") {
            assert_cached(&v, &k);
            n += 1;
        }
    }
    assert!(n > 0);
}
