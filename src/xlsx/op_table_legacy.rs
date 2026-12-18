//! The code from before the op table, kept verbatim as the parity oracle of the op table: the
//! hand-written `OP_SHAPES`, the normalizer and the `spreadsheet_edit` op schema. Test-only.

#![allow(dead_code)]

use serde_json::{json, Map, Value};

/// `(op, fields, example)` for every op of [`super::ops::Op`].
pub const OP_SHAPES: &[(&str, &str, &str)] = &[
    ("set_cells", "{sheet, cells:[{ref, value | formula | date, style_from?}], style?, style_from?}", r#"{"op":"set_cells","sheet":"Data","cells":[{"ref":"B5","value":1200},{"ref":"B6","formula":"=SUM(B2:B5)"}]}"#),
    ("set_range", "{sheet, start, rows:[[value | '=formula' | null]], style?, style_from?}", r#"{"op":"set_range","sheet":"Data","start":"A2","rows":[["Cash",1200],["Bank","=B2*2"]]}"#),
    ("clear_cells", "{sheet, range}", r#"{"op":"clear_cells","sheet":"Data","range":"A2:F40"}"#),
    ("set_format", "{sheet, range, style:{bold?, italic?, size?, font_color?, fill?, num_format?, align?, wrap?} | style_from}", r##"{"op":"set_format","sheet":"Data","range":"C2:F40","style":{"num_format":"#,##0;(#,##0);\"-\"","align":"right"}}"##),
    ("copy_format", "{sheet, from, to}", r#"{"op":"copy_format","sheet":"Data","from":"B2:B2","to":"B3:B40"}"#),
    ("insert_rows", "{sheet, before, count?}", r#"{"op":"insert_rows","sheet":"Data","before":5,"count":2}"#),
    ("append_rows", "{sheet, after_last_row_of?, rows:[[...]], style_from_row?, totals_row?, fill_formulas?, extend_refs?}", r#"{"op":"append_rows","sheet":"Data","after_last_row_of":"A1:E21","rows":[["Fees",300]]}"#),
    ("delete_rows", "{sheet, from, count?, allow_ref_errors?}", r#"{"op":"delete_rows","sheet":"Data","from":7,"count":1}"#),
    ("insert_cols", "{sheet, before, count?}", r#"{"op":"insert_cols","sheet":"Data","before":"D","count":1}"#),
    ("delete_cols", "{sheet, from, count?, allow_ref_errors?}", r#"{"op":"delete_cols","sheet":"Data","from":"D","count":1}"#),
    ("add_sheet", "{name}", r#"{"op":"add_sheet","name":"Notes"}"#),
    ("rename_sheet", "{from, to}", r#"{"op":"rename_sheet","from":"Sheet1","to":"Summary"}"#),
    ("delete_sheet", "{name, allow_ref_errors?}", r#"{"op":"delete_sheet","name":"Scratch"}"#),
    ("copy_sheet", "{from, name}", r#"{"op":"copy_sheet","from":"Q1","name":"Q2"}"#),
    ("set_col_width", "{sheet, cols:{letter: width}}", r#"{"op":"set_col_width","sheet":"Data","cols":{"A":12,"B":40,"C":16}}"#),
    ("merge_cells", "{sheet, range}", r#"{"op":"merge_cells","sheet":"Data","range":"A1:F1"}"#),
    ("unmerge_cells", "{sheet, range}", r#"{"op":"unmerge_cells","sheet":"Data","range":"A1:F1"}"#),
    ("add_conditional_format", "{sheet, range, type?, operator?, value?, value2?, formula?, fill?, font_color?, bold?, colors?, color?}", r#"{"op":"add_conditional_format","sheet":"Data","range":"F2:F40","type":"cell","operator":"lessThan","value":0,"font_color":"C00000"}"#),
    ("set_cf_range", "{sheet, from, to}", r#"{"op":"set_cf_range","sheet":"Data","from":"F2:F40","to":"F2:F60"}"#),
    ("add_data_validation", "{sheet, range, type, values? | source?, operator?, min?, max?, formula?, allow_blank?, prompt?, error?}", r#"{"op":"add_data_validation","sheet":"Data","range":"C2:C200","type":"list","values":["Open","Closed"]}"#),
    ("set_defined_name", "{name, refers_to, sheet?}", r#"{"op":"set_defined_name","name":"Revenue","refers_to":"=Data!$B$2:$B$13"}"#),
    ("delete_defined_name", "{name, sheet?}", r#"{"op":"delete_defined_name","name":"Revenue"}"#),
    ("resize_table", "{table, ref}", r#"{"op":"resize_table","table":"Orders","ref":"A1:F203"}"#),
    ("refresh_pivot", "{sheet?, name?}", r#"{"op":"refresh_pivot","sheet":"Pivot","name":"PivotTable1"}"#),
    ("create_pivot", "{source, pivot:{rows, values, cols?, filters?, layout?}, to?} or, to edit, {name, pivot:{changes}}", r#"{"op":"create_pivot","source":"Data!A1:D9","pivot":{"rows":["Region"],"values":["Amount"]}}"#),
    ("add_chart", "{sheet, type?, title?, anchor, size?, series:[{name?, categories?, values}]}", r#"{"op":"add_chart","sheet":"Data","type":"column","anchor":"H2","series":[{"categories":"Data!$A$2:$A$13","values":"Data!$B$2:$B$13"}]}"#),
];

fn canonical_op(op: &str) -> &str {
    match op {
        "set_column_widths" | "set_column_width" | "set_col_widths" | "column_widths"
        | "set_widths" => "set_col_width",
        "set_number_format" | "set_num_format" | "format_cells" | "set_style" => "set_format",
        "merge" => "merge_cells",
        "unmerge" => "unmerge_cells",
        other => other,
    }
}

fn width_map(v: &Value) -> Option<Map<String, Value>> {
    match v {
        Value::Object(m) => Some(m.clone()),
        // [{col:'A', width:12}, …]
        Value::Array(items) => items
            .iter()
            .map(|i| {
                Some((
                    i.get("col")
                        .or_else(|| i.get("column"))?
                        .as_str()?
                        .to_string(),
                    i.get("width")?.clone(),
                ))
            })
            .collect(),
        _ => None,
    }
}

/// Rewrites the shapes models commonly send into the canonical one: op aliases
/// (`set_column_widths` → `set_col_width`), `widths`/`columns`/`col`+`width` → `cols` map,
/// and a number format given as `format`/`num_format` → `style.num_format`.
pub fn normalize(op: &Value) -> Value {
    let Value::Object(map) = op else {
        return op.clone();
    };
    let mut m = map.clone();
    let name = m
        .get("op")
        .and_then(Value::as_str)
        .map(canonical_op)
        .map(String::from);
    if let Some(name) = &name {
        m.insert("op".into(), json!(name));
    }
    match name.as_deref() {
        Some("set_col_width") => {
            if !m.get("cols").is_some_and(Value::is_object) {
                let width = m.remove("width");
                let from_list = ["widths", "columns", "column_widths", "cols"]
                    .iter()
                    .find_map(|k| m.get(*k).and_then(width_map));
                let single = m
                    .get("col")
                    .or_else(|| m.get("column"))
                    .or_else(|| m.get("cols"))
                    .and_then(Value::as_str)
                    .map(String::from)
                    .zip(width.clone());
                let cols = from_list.or_else(|| single.map(|(c, w)| Map::from_iter([(c, w)])));
                if let Some(cols) = cols {
                    for k in ["widths", "columns", "column_widths", "col", "column"] {
                        m.remove(k);
                    }
                    m.insert("cols".into(), Value::Object(cols));
                } else if let Some(w) = width {
                    m.insert("width".into(), w);
                }
            }
        }
        Some("set_format") => {
            let fmt = ["num_format", "format", "number_format"]
                .iter()
                .find_map(|k| {
                    m.get(*k)
                        .and_then(Value::as_str)
                        .map(String::from)
                        .map(|f| (k.to_string(), f))
                });
            if let Some((key, f)) = fmt {
                m.remove(&key);
                let style = m.entry("style").or_insert_with(|| json!({}));
                if let Value::Object(s) = style {
                    s.entry("num_format").or_insert(json!(f));
                }
            }
            if !m.contains_key("range") {
                if let Some(r) = m
                    .remove("cells")
                    .filter(Value::is_string)
                    .or_else(|| m.remove("ref"))
                {
                    m.insert("range".into(), r);
                }
            }
        }
        _ => {}
    }
    Value::Object(m)
}

/// Checks serde cannot express: an op that would only fail when applied.
pub fn semantic_error(op: &Value) -> Option<&'static str> {
    match op.get("op").and_then(Value::as_str)? {
        "set_format" if op.get("style").is_none() && op.get("style_from").is_none() => {
            Some("set_format needs 'style' (e.g. {\"num_format\": \"#,##0\"}) or 'style_from'")
        }
        "create_pivot" if op.get("source").is_none() && op.get("name").is_none() => {
            Some("create_pivot needs 'source' (to create) or 'name' (to edit an existing pivot)")
        }
        _ => None,
    }
}

pub fn legacy_ops_schema() -> Value {
    let s = |d: &str| json!({ "type": "string", "description": d });
    let any = |d: &str| json!({ "description": d });
    let cells = json!({
        "type": "array",
        "items": {
            "type": "object",
            "required": ["ref"],
            "properties": {
                "ref": s("Cell, e.g. 'B5'"),
                "value": any("Number, text, boolean, or null to clear"),
                "formula": s("Formula, e.g. '=SUM(B2:B4)'"),
                "date": s("ISO date 'YYYY-MM-DD' (stored as an Excel date)"),
                "style_from": s("Reuse the format of this cell")
            }
        }
    });
    let style = json!({
        "type": "object",
        "properties": {
            "bold": { "type": "boolean" }, "italic": { "type": "boolean" }, "size": { "type": "number" },
            "font_color": s("RRGGBB"), "fill": s("RRGGBB"), "num_format": s("Excel format code, e.g. '#,##0' or '0.0%'"),
            "align": s("left | center | right"), "wrap": { "type": "boolean" }
        }
    });
    let series = json!({
        "type": "array",
        "items": {
            "type": "object",
            "required": ["values"],
            "properties": {
                "name": s("Legend name or a cell like 'Data'!$B$1"),
                "categories": s("e.g. 'Data'!$A$2:$A$13"),
                "values": s("e.g. 'Data'!$B$2:$B$13")
            }
        }
    });
    let ops: Vec<&str> = vec![
        "set_cells",
        "set_range",
        "clear_cells",
        "set_format",
        "copy_format",
        "insert_rows",
        "append_rows",
        "delete_rows",
        "insert_cols",
        "delete_cols",
        "add_sheet",
        "rename_sheet",
        "delete_sheet",
        "copy_sheet",
        "set_col_width",
        "merge_cells",
        "unmerge_cells",
        "add_conditional_format",
        "set_cf_range",
        "add_data_validation",
        "set_defined_name",
        "delete_defined_name",
        "resize_table",
        "refresh_pivot",
        "create_pivot",
        "add_chart",
    ];
    let mut props = serde_json::Map::new();
    let mut put = |k: &str, v: Value| {
        props.insert(k.to_string(), v);
    };
    put("op", json!({ "type": "string", "enum": ops }));
    put("sheet", s("Sheet name"));
    put("cells", cells);
    put("style", style);
    put(
        "style_from",
        s("Cell whose format to reuse, e.g. 'B5' or 'Sheet!B5'"),
    );
    put("range", s("Range, e.g. 'A1:F20'"));
    put(
        "start",
        s("set_range: top-left cell of the block, e.g. 'B5'"),
    );
    put(
        "from",
        any(
            "Source range or sheet; first row number (delete_rows) or column letters (delete_cols)",
        ),
    );
    put("to", s("Target range or new sheet name"));
    put(
        "before",
        any("Row number (insert_rows) or column letters (insert_cols)"),
    );
    put("count", json!({ "type": "integer" }));
    put("allow_ref_errors", json!({ "type": "boolean" }));
    put("name", s("Sheet name (add/copy/delete) or defined name"));
    put(
        "cols",
        json!({ "type": "object", "description": "set_col_width: column letter → width in characters, e.g. {'A': 14, 'B': 40}", "additionalProperties": { "type": "number" } }),
    );
    put("type", s("Conditional format / validation / chart type"));
    put("operator", s("lessThan, lessThanOrEqual, equal, notEqual, greaterThanOrEqual, greaterThan, between, notBetween"));
    put("value", any("Rule value"));
    put("value2", any("Second value for between"));
    put("formula", s("Rule / validation formula"));
    put("fill", s("RRGGBB"));
    put("font_color", s("RRGGBB"));
    put("bold", json!({ "type": "boolean" }));
    put(
        "colors",
        json!({ "type": "array", "items": { "type": "string" } }),
    );
    put("color", s("RRGGBB"));
    put(
        "values",
        json!({ "type": "array", "items": { "description": "List item" } }),
    );
    put("source", s("List source range, e.g. '=$H$2:$H$9'"));
    put("min", any("Minimum"));
    put("max", any("Maximum"));
    put("prompt", s("Input message"));
    put("error", s("Error message"));
    put(
        "refers_to",
        s("Defined name formula, e.g. '=Data!$B$2:$B$13'"),
    );
    put("table", s("Excel table name"));
    put("ref", s("New table range, e.g. 'A1:F203'"));
    put("title", s("Chart title"));
    put("anchor", s("Chart top-left cell"));
    put(
        "size",
        json!({ "type": "array", "items": { "type": "integer" }, "description": "[width in columns, height in rows]" }),
    );
    put("series", series);
    put(
        "after_last_row_of",
        s("append_rows: the block — a range ('A1:E21'), an Excel table name, or 'used' (default)"),
    );
    put(
        "rows",
        json!({ "type": "array", "description": "append_rows / set_range: one array per row, values in column order (number, text, boolean, '=formula', {formula|date|value}; null = blank for append_rows, keep the cell for set_range)", "items": { "type": "array", "items": {} } }),
    );
    put("style_from_row", any("append_rows: row whose formats and formulas the new rows copy (default: the last data row)"));
    put("totals_row", any("append_rows: 'auto' (default: detect a SUM/total row under the block), 'none', or its row number"));
    put(
        "fill_formulas",
        json!({ "type": "boolean", "description": "append_rows: copy the template row's formulas into cells left null (default true)" }),
    );
    put(
        "extend_refs",
        json!({ "type": "boolean", "description": "append_rows: grow ranges that end at the last data row (default true)" }),
    );
    let list = json!({ "type": "array", "items": { "type": "string" } });
    put(
        "pivot",
        json!({ "type": "object", "properties": {
            "rows": list,
            "cols": list,
            "values": list,
            "filters": list,
            "layout": { "type": "string" },
        }, "description": "'Date:months' row, 'count:Amount' value" }),
    );
    json!({
        "type": "array",
        "description": "Operations applied in order (max 500)",
        "items": { "type": "object", "required": ["op"], "properties": Value::Object(props) }
    })
}
