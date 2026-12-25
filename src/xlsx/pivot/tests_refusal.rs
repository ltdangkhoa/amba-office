//! The refusals against the list the viewer checks itself against, and read back from errors.

use serde_json::{json, Value};

use super::*;

/// Every refusal, its values with the characters that are hard to read back.
fn all() -> Vec<PivotRefusal> {
    let value = |name: &str| {
        Some(match name {
            "range" => "A1:C5".to_string(),
            _ => format!("<{name}> \"a\" (b) — {{cell}} ]: c"),
        })
    };
    TABLE
        .iter()
        .map(|e| PivotRefusal::build(e.code, value).expect(e.code))
        .collect()
}

#[test]
fn the_codes_writes_and_fields_are_those_of_the_list() {
    let list: Value =
        serde_json::from_str(include_str!("../../../schema/pivot-refusals.v1.json")).unwrap();
    let listed: Vec<Value> = list["refusals"].as_array().unwrap().clone();
    let ours: Vec<Value> = PivotRefusal::codes()
        .map(|(code, writes, fields)| {
            let writes: Vec<_> = writes.into_iter().map(PivotWrite::word).collect();
            json!({ "code": code, "writes": writes, "fields": fields })
        })
        .collect();
    let only = |a: &[Value], b: &[Value]| -> Vec<String> {
        let missing = a.iter().filter(|x| !b.contains(x));
        missing.map(|x| x.to_string()).collect()
    };
    let none: Vec<String> = vec![];
    assert_eq!(only(&ours, &listed), none, "not in the list like this");
    assert_eq!(only(&listed, &ours), none, "only in the list");
    assert_eq!(ours.len(), listed.len(), "a code is there twice");
}

#[test]
fn a_refusal_is_read_back_from_its_error() {
    for r in all() {
        for (write, _) in r.entry().says {
            let e = r.message(*write);
            let start = format!("pivot_{}_refused[{}]: ", write.word(), r.short_code());
            assert!(e.starts_with(&start), "{e}");
            for (_, value) in r.values() {
                assert!(e.contains(value), "{e}");
            }
            let back = PivotRefusal::read(&format!("ops[0]: Pivot 1: {e}"));
            assert_eq!(back, Some((*write, r.clone())), "{e}");
        }
    }
    for other in [
        "",
        "busy",
        "pivot_edit_refused[layout]",
        "pivot_edit_refused[layout]: else",
        "pivot_create_refused[new]: x",
    ] {
        assert_eq!(PivotRefusal::read(other), None, "{other}");
    }
}

#[test]
fn a_viewer_gets_the_code_and_its_parameters() {
    let to = |r: PivotRefusal| serde_json::to_value(r).unwrap();
    let r = PivotRefusal::OverlapPivot {
        pivot: "P (2)".into(),
        range: "A1:C5".into(),
    };
    let params = json!({"pivot": "P (2)", "range": "A1:C5"});
    assert_eq!(to(r), json!({"code": "overlap_pivot", "params": params}));
    let r = PivotRefusal::UnknownField {
        name: "Area".into(),
    };
    let notice = "Không có cột \"Area\" trong vùng nguồn";
    assert_eq!(r.notice(PivotWrite::Edit), notice);
    assert_eq!(to(r), json!({"code": "unknown_field", "params": {}}));
    // Two sentences behind one code in the brackets.
    let (a, b) = (PivotRefusal::Layout, PivotRefusal::LayoutEdit);
    assert_eq!(a.short_code(), b.short_code());
}

#[test]
#[allow(deprecated)]
fn the_former_refusal_says_what_it_did() {
    let r = crate::xlsx::pivot::Refusal::new("calc_field", "trường tính toán");
    assert_eq!(
        r.message(),
        "pivot_refresh_refused[calc_field]: Pivot này dùng trường tính toán — chưa làm mới được"
    );
}
