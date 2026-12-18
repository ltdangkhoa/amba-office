//! The JSON form of the ops whose fields are integer-keyed maps (row number → height).

use std::collections::BTreeMap;

use serde_json::json;

use super::ops::Op;

fn op(v: serde_json::Value) -> Op {
    serde_json::from_value(v.clone()).unwrap_or_else(|e| panic!("{v}: {e}"))
}

/// Every op with an integer-keyed map: the map serialized by serde (string keys) reads back.
#[test]
fn integer_keyed_ops_round_trip_through_json() {
    let set: BTreeMap<u32, Option<f64>> = BTreeMap::from([(1, Some(40.0)), (7, None)]);
    let grow: BTreeMap<u32, f64> = BTreeMap::from([(1, 44.0), (12, 30.5)]);
    let text = serde_json::to_string(&set).unwrap();
    assert_eq!(text, r#"{"1":40.0,"7":null}"#);
    let back = op(json!({ "op": "set_row_height", "sheet": "S", "rows": set }));
    match back {
        Op::SetRowHeight { sheet, rows } => assert_eq!((sheet.as_str(), rows), ("S", set)),
        other => panic!("{other:?}"),
    }
    let back = op(json!({ "op": "grow_row_height", "sheet": "S", "rows": grow }));
    match back {
        Op::GrowRowHeight { sheet, rows } => assert_eq!((sheet.as_str(), rows), ("S", grow)),
        other => panic!("{other:?}"),
    }
}

#[test]
fn row_height_json_text_parses_and_bad_keys_are_refused() {
    let ops: Vec<Op> = serde_json::from_str(
        r#"[{"op":"set_row_height","sheet":"S","rows":{"1":40}},
            {"op":"grow_row_height","sheet":"S","rows":{" 3 ":12}}]"#,
    )
    .unwrap();
    assert!(matches!(&ops[0], Op::SetRowHeight { rows, .. } if rows[&1] == Some(40.0)));
    assert!(matches!(&ops[1], Op::GrowRowHeight { rows, .. } if rows[&3] == 12.0));
    for bad in ["x", "-1", "1.5"] {
        let v = json!({ "op": "set_row_height", "sheet": "S", "rows": { bad: 40 } });
        assert!(serde_json::from_value::<Op>(v).is_err(), "{bad}");
    }
}
