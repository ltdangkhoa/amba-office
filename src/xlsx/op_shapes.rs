//! The exact shape of every workbook edit op, one example each, and the tolerant reading of
//! the shapes models reach for first (TASK-545). Since TASK-548 everything here comes from
//! the typed op table ([`super::op_table::WORKBOOK_OPS`]), so the tool descriptions, the
//! schemas and the validation errors cannot drift apart.

use serde_json::Value;

use crate::op_spec::OpTable;

/// The workbook op vocabulary.
pub fn table() -> &'static OpTable {
    &super::op_table::WORKBOOK_OPS
}

/// Every op name, in table order.
pub fn op_names() -> Vec<&'static str> {
    table().names()
}

/// The shape line of `op` (`None` for an unknown op).
pub fn shape_of(op: &str) -> Option<String> {
    table().shape_of(op)
}

/// Every op with its fields and one example, for tool descriptions.
pub fn ops_guide() -> String {
    table().guide()
}

/// Rewrites the shapes models commonly send into the canonical one: op aliases
/// (`set_column_widths` → `set_col_width`), `widths`/`columns`/`col`+`width` → `cols` map,
/// and a number format given as `format`/`num_format` → `style.num_format`.
pub fn normalize(op: &Value) -> Value {
    table().normalize(op)
}

/// Checks serde cannot express: an op that would only fail when applied.
pub fn semantic_error(op: &Value) -> Option<&'static str> {
    table().semantic_error(op)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn every_op_has_a_shape_and_a_parsing_example() {
        for spec in table().ops {
            assert!(!spec.examples.is_empty(), "{}: no example", spec.name);
            for example in spec.examples {
                let v: Value =
                    serde_json::from_str(example).unwrap_or_else(|e| panic!("{}: {e}", spec.name));
                assert_eq!(v["op"], spec.name);
                super::super::ops::parse_ops(&json!([v]))
                    .unwrap_or_else(|e| panic!("{}: {e}", spec.name));
            }
        }
    }

    #[test]
    fn common_shapes_are_read_as_the_canonical_op() {
        let n = normalize(
            &json!({"op": "set_column_widths", "sheet": "S", "widths": {"A": 12, "B": 30}}),
        );
        assert_eq!(
            n,
            json!({"op": "set_col_width", "sheet": "S", "cols": {"A": 12, "B": 30}})
        );
        let n = normalize(&json!({"op": "set_col_width", "sheet": "S", "col": "A", "width": 12}));
        assert_eq!(
            n,
            json!({"op": "set_col_width", "sheet": "S", "cols": {"A": 12}})
        );
        let n = normalize(&json!({"op": "set_col_width", "sheet": "S", "cols": "A", "width": 12}));
        assert_eq!(
            n,
            json!({"op": "set_col_width", "sheet": "S", "cols": {"A": 12}})
        );
        let n = normalize(
            &json!({"op": "set_col_width", "sheet": "S", "widths": [{"col": "A", "width": 9}]}),
        );
        assert_eq!(n["cols"], json!({"A": 9}));
        let n = normalize(
            &json!({"op": "set_format", "sheet": "S", "range": "C2:C9", "format": "#,##0"}),
        );
        assert_eq!(
            n,
            json!({"op": "set_format", "sheet": "S", "range": "C2:C9", "style": {"num_format": "#,##0"}})
        );
        let n = normalize(
            &json!({"op": "set_format", "sheet": "S", "range": "C2", "num_format": "0%", "style": {"bold": true}}),
        );
        assert_eq!(n["style"], json!({"bold": true, "num_format": "0%"}));
    }
}
