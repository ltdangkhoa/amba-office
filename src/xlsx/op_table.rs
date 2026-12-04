//! The workbook edit ops as one typed table (TASK-548). It generates the `spreadsheet_edit`
//! op schema, the `excel_write` template-ops guide, the TASK-545 shape hints and examples,
//! the tolerant normalizer and the validation hints. The accepted inputs are still those of
//! [`super::ops::Op`] (serde); `op_table_tests` keeps the two in step.

use serde_json::{json, Map, Value};

use crate::op_spec::{opt, opt_as, req, req_as, Field, OpSpec, OpTable, Ty};

const STR: Ty = Ty::Str;
const ANY: Ty = Ty::Any;

const CELL_FIELDS: &[Field] = &[
    Field::req("ref", STR, "Cell, e.g. 'B5'"),
    Field::opt("value", ANY, "Number, text, boolean, or null to clear"),
    Field::opt("formula", STR, "Formula, e.g. '=SUM(B2:B4)'"),
    Field::opt(
        "date",
        STR,
        "ISO date 'YYYY-MM-DD' (stored as an Excel date)",
    ),
    Field::opt("style_from", STR, "Reuse the format of this cell"),
];

const STYLE_FIELDS: &[Field] = &[
    Field::opt("bold", Ty::Bool, ""),
    Field::opt("italic", Ty::Bool, ""),
    Field::opt("size", Ty::Num, ""),
    Field::opt("font_color", STR, "RRGGBB"),
    Field::opt("fill", STR, "RRGGBB"),
    Field::opt(
        "num_format",
        STR,
        "Excel format code, e.g. '#,##0' or '0.0%'",
    ),
    Field::opt("align", STR, "left | center | right"),
    Field::opt("wrap", Ty::Bool, ""),
];

const SERIES_FIELDS: &[Field] = &[
    Field::opt("name", STR, "Legend name or a cell like 'Data'!$B$1"),
    Field::opt("categories", STR, "e.g. 'Data'!$A$2:$A$13"),
    Field::req("values", STR, "e.g. 'Data'!$B$2:$B$13"),
];

/// A block row: values, `'=formula'`, `{formula|date|value}` objects or null.
const ROW: Ty = Ty::List(&Ty::Any);

/// Every field of the vocabulary, as the flat `spreadsheet_edit` schema lists it.
const CATALOG: &[Field] = &[
    Field::opt("sheet", STR, "Sheet name"),
    Field::opt("cells", Ty::List(&Ty::Obj(CELL_FIELDS)), ""),
    Field::opt("style", Ty::Obj(STYLE_FIELDS), ""),
    Field::opt("style_from", STR, "Cell whose format to reuse, e.g. 'B5' or 'Sheet!B5'"),
    Field::opt("range", STR, "Range, e.g. 'A1:F20'"),
    Field::opt("start", STR, "set_range: top-left cell of the block, e.g. 'B5'"),
    Field::opt("from", ANY, "Source range or sheet; first row number (delete_rows) or column letters (delete_cols)"),
    Field::opt("to", STR, "Target range or new sheet name"),
    Field::opt("before", ANY, "Row number (insert_rows) or column letters (insert_cols)"),
    Field::opt("count", Ty::Int, ""),
    Field::opt("allow_ref_errors", Ty::Bool, ""),
    Field::opt("name", STR, "Sheet name (add/copy/delete) or defined name"),
    Field::opt("cols", Ty::NumMap, "set_col_width: column letter → width in characters, e.g. {'A': 14, 'B': 40}"),
    Field::opt("type", STR, "Conditional format / validation / chart type"),
    Field::opt("operator", STR, "lessThan, lessThanOrEqual, equal, notEqual, greaterThanOrEqual, greaterThan, between, notBetween"),
    Field::opt("value", ANY, "Rule value"),
    Field::opt("value2", ANY, "Second value for between"),
    Field::opt("formula", STR, "Rule / validation formula"),
    Field::opt("fill", STR, "RRGGBB"),
    Field::opt("font_color", STR, "RRGGBB"),
    Field::opt("bold", Ty::Bool, ""),
    Field::opt("colors", Ty::List(&Ty::Str), ""),
    Field::opt("color", STR, "RRGGBB"),
    Field::opt("values", Ty::List(&Ty::Desc(&Ty::Any, "List item")), ""),
    Field::opt("source", STR, "List source range, e.g. '=$H$2:$H$9'"),
    Field::opt("min", ANY, "Minimum"),
    Field::opt("max", ANY, "Maximum"),
    Field::opt("prompt", STR, "Input message"),
    Field::opt("error", STR, "Error message"),
    Field::opt("refers_to", STR, "Defined name formula, e.g. '=Data!$B$2:$B$13'"),
    Field::opt("table", STR, "Excel table name"),
    Field::opt("ref", STR, "New table range, e.g. 'A1:F203'"),
    Field::opt("title", STR, "Chart title"),
    Field::opt("anchor", STR, "Chart top-left cell"),
    Field::opt("size", Ty::List(&Ty::Int), "[width in columns, height in rows]"),
    Field::opt("series", Ty::List(&Ty::Obj(SERIES_FIELDS)), ""),
    Field::opt("after_last_row_of", STR, "append_rows: the block — a range ('A1:E21'), an Excel table name, or 'used' (default)"),
    Field::opt("rows", Ty::List(&ROW), "append_rows / set_range: one array per row, values in column order (number, text, boolean, '=formula', {formula|date|value}; null = blank for append_rows, keep the cell for set_range)"),
    Field::opt("style_from_row", ANY, "append_rows: row whose formats and formulas the new rows copy (default: the last data row)"),
    Field::opt("totals_row", ANY, "append_rows: 'auto' (default: detect a SUM/total row under the block), 'none', or its row number"),
    Field::opt("fill_formulas", Ty::Bool, "append_rows: copy the template row's formulas into cells left null (default true)"),
    Field::opt("extend_refs", Ty::Bool, "append_rows: grow ranges that end at the last data row (default true)"),
    Field::opt("pivot", Ty::Obj(super::op_table_v2::PIVOT_FIELDS), super::op_table_v2::PIVOT_HINT),
];

/// Accepted by the parser but not listed in the legacy flat schema.
const UNION_ONLY: &[Field] = &[Field::opt(
    "allow_blank",
    Ty::Bool,
    "Allow empty cells (default true)",
)];

/// The `spreadsheet_edit` / `excel_write` op vocabulary: each engine op with its aliases,
/// shape line, fields and examples, used to build the tool schema and normalize input.
pub static WORKBOOK_OPS: OpTable = OpTable {
    catalog: CATALOG,
    union_only: UNION_ONLY,
    max_ops: super::ops::MAX_OPS,
    array_desc: "Operations applied in order (max 500)",
    ops: &[
        OpSpec {
            name: "set_cells",
            aliases: &[],
            shape: "{sheet, cells:[{ref, value | formula | date, style_from?}], style?, style_from?}",
            fields: &[req("sheet"), req_as("cells", Ty::List(&Ty::Obj(TYPED_CELL_FIELDS))), opt("style"), opt("style_from")],
            examples: &[r#"{"op":"set_cells","sheet":"Data","cells":[{"ref":"B5","value":1200},{"ref":"B6","formula":"=SUM(B2:B5)"}]}"#],
            fixup: None,
            check: None,
        },
        OpSpec {
            name: "set_range",
            aliases: &[],
            shape: "{sheet, start, rows:[[value | '=formula' | null]], style?, style_from?}",
            fields: &[req("sheet"), opt("start"), req("rows"), opt("style"), opt("style_from")],
            examples: &[r#"{"op":"set_range","sheet":"Data","start":"A2","rows":[["Cash",1200],["Bank","=B2*2"]]}"#],
            fixup: None,
            check: None,
        },
        OpSpec {
            name: "clear_cells",
            aliases: &[],
            shape: "{sheet, range}",
            fields: &[req("sheet"), req("range")],
            examples: &[r#"{"op":"clear_cells","sheet":"Data","range":"A2:F40"}"#],
            fixup: None,
            check: None,
        },
        OpSpec {
            name: "set_format",
            aliases: &["set_number_format", "set_num_format", "format_cells", "set_style"],
            shape: "{sheet, range, style:{bold?, italic?, size?, font_color?, fill?, num_format?, align?, wrap?} | style_from}",
            fields: &[req("sheet"), req("range"), opt("style"), opt("style_from")],
            examples: &[r##"{"op":"set_format","sheet":"Data","range":"C2:F40","style":{"num_format":"#,##0;(#,##0);\"-\"","align":"right"}}"##],
            fixup: Some(fix_set_format),
            check: Some(check_set_format),
        },
        OpSpec {
            name: "copy_format",
            aliases: &[],
            shape: "{sheet, from, to}",
            fields: &[req("sheet"), req_as("from", Ty::Str), req("to")],
            examples: &[r#"{"op":"copy_format","sheet":"Data","from":"B2:B2","to":"B3:B40"}"#],
            fixup: None,
            check: None,
        },
        OpSpec {
            name: "insert_rows",
            aliases: &[],
            shape: "{sheet, before, count?}",
            fields: &[req("sheet"), req_as("before", Ty::Int), opt("count")],
            examples: &[r#"{"op":"insert_rows","sheet":"Data","before":5,"count":2}"#],
            fixup: None,
            check: None,
        },
        OpSpec {
            name: "append_rows",
            aliases: &[],
            shape: "{sheet, after_last_row_of?, rows:[[...]], style_from_row?, totals_row?, fill_formulas?, extend_refs?}",
            fields: &[
                req("sheet"),
                opt("after_last_row_of"),
                req("rows"),
                opt_as("style_from_row", Ty::Int),
                opt_as("totals_row", Ty::IntOrStr),
                opt("fill_formulas"),
                opt("extend_refs"),
            ],
            examples: &[r#"{"op":"append_rows","sheet":"Data","after_last_row_of":"A1:E21","rows":[["Fees",300]]}"#],
            fixup: None,
            check: None,
        },
        OpSpec {
            name: "delete_rows",
            aliases: &[],
            shape: "{sheet, from, count?, allow_ref_errors?}",
            fields: &[req("sheet"), req_as("from", Ty::Int), opt("count"), opt("allow_ref_errors")],
            examples: &[r#"{"op":"delete_rows","sheet":"Data","from":7,"count":1}"#],
            fixup: None,
            check: None,
        },
        OpSpec {
            name: "insert_cols",
            aliases: &[],
            shape: "{sheet, before, count?}",
            fields: &[req("sheet"), req_as("before", Ty::Str), opt("count")],
            examples: &[r#"{"op":"insert_cols","sheet":"Data","before":"D","count":1}"#],
            fixup: None,
            check: None,
        },
        OpSpec {
            name: "delete_cols",
            aliases: &[],
            shape: "{sheet, from, count?, allow_ref_errors?}",
            fields: &[req("sheet"), req_as("from", Ty::Str), opt("count"), opt("allow_ref_errors")],
            examples: &[r#"{"op":"delete_cols","sheet":"Data","from":"D","count":1}"#],
            fixup: None,
            check: None,
        },
        OpSpec {
            name: "add_sheet",
            aliases: &[],
            shape: "{name}",
            fields: &[req("name")],
            examples: &[r#"{"op":"add_sheet","name":"Notes"}"#],
            fixup: None,
            check: None,
        },
        OpSpec {
            name: "rename_sheet",
            aliases: &[],
            shape: "{from, to}",
            fields: &[req_as("from", Ty::Str), req("to")],
            examples: &[r#"{"op":"rename_sheet","from":"Sheet1","to":"Summary"}"#],
            fixup: None,
            check: None,
        },
        OpSpec {
            name: "delete_sheet",
            aliases: &[],
            shape: "{name, allow_ref_errors?}",
            fields: &[req("name"), opt("allow_ref_errors")],
            examples: &[r#"{"op":"delete_sheet","name":"Scratch"}"#],
            fixup: None,
            check: None,
        },
        OpSpec {
            name: "copy_sheet",
            aliases: &[],
            shape: "{from, name}",
            fields: &[req_as("from", Ty::Str), req("name")],
            examples: &[r#"{"op":"copy_sheet","from":"Q1","name":"Q2"}"#],
            fixup: None,
            check: None,
        },
        OpSpec {
            name: "set_col_width",
            aliases: &["set_column_widths", "set_column_width", "set_col_widths", "column_widths", "set_widths"],
            shape: "{sheet, cols:{letter: width}}",
            fields: &[req("sheet"), req("cols")],
            examples: &[r#"{"op":"set_col_width","sheet":"Data","cols":{"A":12,"B":40,"C":16}}"#],
            fixup: Some(fix_set_col_width),
            check: None,
        },
        OpSpec {
            name: "merge_cells",
            aliases: &["merge"],
            shape: "{sheet, range}",
            fields: &[req("sheet"), req("range")],
            examples: &[r#"{"op":"merge_cells","sheet":"Data","range":"A1:F1"}"#],
            fixup: None,
            check: None,
        },
        OpSpec {
            name: "unmerge_cells",
            aliases: &["unmerge"],
            shape: "{sheet, range}",
            fields: &[req("sheet"), req("range")],
            examples: &[r#"{"op":"unmerge_cells","sheet":"Data","range":"A1:F1"}"#],
            fixup: None,
            check: None,
        },
        OpSpec {
            name: "add_conditional_format",
            aliases: &[],
            shape: "{sheet, range, type?, operator?, value?, value2?, formula?, fill?, font_color?, bold?, colors?, color?}",
            fields: &[
                req("sheet"),
                req("range"),
                opt("type"),
                opt("operator"),
                opt_as("value", Ty::Scalar),
                opt_as("value2", Ty::Scalar),
                opt("formula"),
                opt("fill"),
                opt("font_color"),
                opt("bold"),
                opt("colors"),
                opt("color"),
            ],
            examples: &[r#"{"op":"add_conditional_format","sheet":"Data","range":"F2:F40","type":"cell","operator":"lessThan","value":0,"font_color":"C00000"}"#],
            fixup: None,
            check: None,
        },
        OpSpec {
            name: "set_cf_range",
            aliases: &[],
            shape: "{sheet, from, to}",
            fields: &[req("sheet"), req_as("from", Ty::Str), req("to")],
            examples: &[r#"{"op":"set_cf_range","sheet":"Data","from":"F2:F40","to":"F2:F60"}"#],
            fixup: None,
            check: None,
        },
        OpSpec {
            name: "add_data_validation",
            aliases: &[],
            shape: "{sheet, range, type, values? | source?, operator?, min?, max?, formula?, allow_blank?, prompt?, error?}",
            fields: &[
                req("sheet"),
                req("range"),
                req("type"),
                opt_as("values", Ty::List(&Ty::Scalar)),
                opt("source"),
                opt("operator"),
                opt_as("min", Ty::Scalar),
                opt_as("max", Ty::Scalar),
                opt("formula"),
                opt("allow_blank"),
                opt("prompt"),
                opt("error"),
            ],
            examples: &[r#"{"op":"add_data_validation","sheet":"Data","range":"C2:C200","type":"list","values":["Open","Closed"]}"#],
            fixup: None,
            check: None,
        },
        OpSpec {
            name: "set_defined_name",
            aliases: &[],
            shape: "{name, refers_to, sheet?}",
            fields: &[req("name"), req("refers_to"), opt("sheet")],
            examples: &[r#"{"op":"set_defined_name","name":"Revenue","refers_to":"=Data!$B$2:$B$13"}"#],
            fixup: None,
            check: None,
        },
        OpSpec {
            name: "delete_defined_name",
            aliases: &[],
            shape: "{name, sheet?}",
            fields: &[req("name"), opt("sheet")],
            examples: &[r#"{"op":"delete_defined_name","name":"Revenue"}"#],
            fixup: None,
            check: None,
        },
        OpSpec {
            name: "resize_table",
            aliases: &[],
            shape: "{table, ref}",
            fields: &[req("table"), req("ref")],
            examples: &[r#"{"op":"resize_table","table":"Orders","ref":"A1:F203"}"#],
            fixup: None,
            check: None,
        },
        OpSpec {
            name: "refresh_pivot",
            aliases: &["refresh_pivots", "refresh_pivot_table"],
            shape: "{sheet?, name?}",
            fields: &[opt("sheet"), opt("name")],
            examples: &[r#"{"op":"refresh_pivot","sheet":"Pivot","name":"PivotTable1"}"#],
            fixup: None,
            check: None,
        },
        OpSpec {
            name: "create_pivot",
            aliases: &["add_pivot", "create_pivot_table"],
            shape: "{source, pivot:{rows, values, cols?, filters?, layout?}, to?} or, to edit, {name, pivot:{changes}}",
            fields: &[opt("source"), req("pivot"), opt("to"), opt("name")],
            examples: &[r#"{"op":"create_pivot","source":"Data!A1:D9","pivot":{"rows":["Region"],"values":["Amount"]}}"#],
            fixup: None,
            check: Some(check_create_pivot),
        },
        OpSpec {
            name: "add_chart",
            aliases: &[],
            shape: "{sheet, type?, title?, anchor, size?, series:[{name?, categories?, values}]}",
            fields: &[req("sheet"), opt("type"), opt("title"), req("anchor"), opt("size"), req("series")],
            examples: &[r#"{"op":"add_chart","sheet":"Data","type":"column","anchor":"H2","series":[{"categories":"Data!$A$2:$A$13","values":"Data!$B$2:$B$13"}]}"#],
            fixup: None,
            check: None,
        },
    ],
};

/// `set_cells.cells[]` in the union form: the value is a scalar.
const TYPED_CELL_FIELDS: &[Field] = &[
    Field::req("ref", STR, "Cell, e.g. 'B5'"),
    Field::opt(
        "value",
        Ty::Scalar,
        "Number, text, boolean, or null to clear",
    ),
    Field::opt("formula", STR, "Formula, e.g. '=SUM(B2:B4)'"),
    Field::opt(
        "date",
        STR,
        "ISO date 'YYYY-MM-DD' (stored as an Excel date)",
    ),
    Field::opt("style_from", STR, "Reuse the format of this cell"),
];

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

/// `widths`/`columns`/`column_widths` maps or `[{col, width}]` lists, or one `col` + `width`
/// → `cols: {letter: width}`.
pub(super) fn fix_set_col_width(m: &mut Map<String, Value>) {
    if m.get("cols").is_some_and(Value::is_object) {
        return;
    }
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

/// A number format given as `format`/`num_format`/`number_format` → `style.num_format`; the
/// target given as `cells` (a string) or `ref` → `range`.
pub(super) fn fix_set_format(m: &mut Map<String, Value>) {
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

pub(super) fn check_set_format(m: &Map<String, Value>) -> Option<&'static str> {
    (m.get("style").is_none() && m.get("style_from").is_none())
        .then_some("set_format needs 'style' (e.g. {\"num_format\": \"#,##0\"}) or 'style_from'")
}

/// `create_pivot` creates from `source` or edits the pivot `name` (X2P-P2B): one is needed.
pub(super) fn check_create_pivot(m: &Map<String, Value>) -> Option<&'static str> {
    (m.get("source").is_none() && m.get("name").is_none())
        .then_some("create_pivot needs 'source' (to create) or 'name' (to edit an existing pivot)")
}

#[cfg(test)]
#[path = "op_table_tests.rs"]
mod tests;
