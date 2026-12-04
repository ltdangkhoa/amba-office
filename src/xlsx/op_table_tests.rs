//! The workbook op table against what it replaced (TASK-548): byte-equal schemas and hints,
//! the same normalizer, a union form every example satisfies, and the serde parser agreeing
//! with the table on every op's fields.

use super::super::op_table_legacy as legacy;
use super::*;
use serde_json::json;

fn table() -> &'static OpTable {
    &WORKBOOK_OPS
}

#[test]
fn the_shapes_and_examples_are_task_545s_byte_for_byte() {
    let ours: Vec<(&str, &str, &str)> = table()
        .ops
        .iter()
        .map(|o| (o.name, o.shape, o.examples[0]))
        .collect();
    assert_eq!(ours, legacy::OP_SHAPES.to_vec());
    let legacy_guide = legacy::OP_SHAPES
        .iter()
        .map(|(name, fields, example)| format!("- {name} {fields} e.g. {example}"))
        .collect::<Vec<_>>()
        .join("\n");
    assert_eq!(table().guide(), legacy_guide);
    for (name, fields, example) in legacy::OP_SHAPES {
        assert_eq!(
            table().shape_of(name),
            Some(format!("{name} {fields}; example: {example}"))
        );
    }
}

/// Inputs models send, the TASK-545 regression shapes and edge cases of every rewrite.
fn corpus() -> Vec<Value> {
    let mut v = vec![
        json!({"op": "set_column_widths", "sheet": "S", "widths": {"A": 12, "B": 30}}),
        json!({"op": "set_column_width", "sheet": "S", "col": "A", "width": 12}),
        json!({"op": "set_col_widths", "sheet": "S", "column": "B", "width": 9}),
        json!({"op": "column_widths", "sheet": "S", "columns": [{"col": "A", "width": 9}, {"column": "B", "width": 11}]}),
        json!({"op": "set_widths", "sheet": "S", "column_widths": {"C": 20}}),
        json!({"op": "set_col_width", "sheet": "S", "cols": "A", "width": 12}),
        json!({"op": "set_col_width", "sheet": "S", "cols": {"A": 12}}),
        json!({"op": "set_col_width", "sheet": "S", "cols": [{"col": "A", "width": 3}]}),
        json!({"op": "set_col_width", "sheet": "S", "width": 12}),
        json!({"op": "set_col_width", "sheet": "S", "widths": [{"col": "A"}], "width": 7}),
        json!({"op": "set_col_width", "sheet": "S", "widths": "wide"}),
        json!({"op": "set_format", "sheet": "S", "range": "C2:C9", "format": "#,##0"}),
        json!({"op": "set_number_format", "sheet": "S", "range": "C2", "num_format": "0%", "style": {"bold": true}}),
        json!({"op": "set_num_format", "sheet": "S", "cells": "C2:C9", "number_format": "0.0"}),
        json!({"op": "format_cells", "sheet": "S", "ref": "D4", "format": "#,##0", "style": {"num_format": "0"}}),
        json!({"op": "set_style", "sheet": "S", "cells": ["C2"], "ref": "C3", "style": {"fill": "FFFF00"}}),
        json!({"op": "set_format", "sheet": "S", "range": "A1", "cells": "B1", "format": 3}),
        json!({"op": "set_format", "sheet": "S", "range": "A1"}),
        json!({"op": "merge", "sheet": "S", "range": "A1:B1"}),
        json!({"op": "unmerge", "sheet": "S", "range": "A1:B1"}),
        json!({"op": "autofit", "sheet": "S"}),
        json!({"op": 7}),
        json!({"sheet": "S"}),
        json!("set_cells"),
        json!(null),
    ];
    v.extend(table().examples());
    v
}

#[test]
fn the_normalizer_reads_every_shape_exactly_as_task_545_did() {
    for input in corpus() {
        assert_eq!(
            table().normalize(&input),
            legacy::normalize(&input),
            "{input}"
        );
        assert_eq!(
            table().semantic_error(&table().normalize(&input)),
            legacy::semantic_error(&legacy::normalize(&input)),
            "{input}"
        );
    }
}

#[test]
fn every_op_field_is_in_the_catalog_and_in_its_shape_line() {
    let known: Vec<&str> = CATALOG.iter().chain(UNION_ONLY).map(|f| f.name).collect();
    for o in table().ops {
        for f in o.fields {
            assert!(
                known.contains(&f.name),
                "{}: {} not in the catalog",
                o.name,
                f.name
            );
            assert!(
                o.shape.contains(f.name),
                "{}: shape '{}' does not mention {}",
                o.name,
                o.shape,
                f.name
            );
        }
    }
    for f in CATALOG {
        assert!(
            table()
                .ops
                .iter()
                .any(|o| o.fields.iter().any(|x| x.name == f.name)),
            "catalog field {} used by no op",
            f.name
        );
    }
}

#[test]
fn required_fields_match_the_parser() {
    // Dropping a required field must fail serde; dropping an optional one must not.
    for o in table().ops {
        let example: Value = serde_json::from_str(o.examples[0]).unwrap();
        for f in o.fields {
            if example.get(f.name).is_none() {
                continue;
            }
            let mut without = example.clone();
            without.as_object_mut().unwrap().remove(f.name);
            let parsed = super::super::ops::parse_ops(&json!([without]));
            let needs_one = table().semantic_error(&without).is_some();
            assert_eq!(
                parsed.is_err(),
                f.required || needs_one,
                "{}: dropping {} (required: {})",
                o.name,
                f.name,
                f.required
            );
        }
    }
}
