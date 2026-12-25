//! The `workbook` tool's op vocabulary: one discriminated union for
//! creating and editing workbooks, offered in the closed union form. Every op lowers to the
//! engine-A [`Op`] the other workbook tools use, so the verification gate, recalculation and
//! revisions are shared. Op names from `spreadsheet_edit` / `excel_write` are aliases, and
//! engine ops this vocabulary does not list (`clear_cells`, `set_cf_range`,
//! `delete_defined_name`, `resize_table`) are still accepted, so old transcripts keep working.
//!
//! Field descriptions are written once, in the catalog, and only where the name is not
//! enough: the schema stays small (≤ 6 KB with the tool's own fields, `size` test below).

use serde_json::{json, Map, Value};

use super::ops::Op;
use crate::op_spec::{opt, opt_as, req, req_as, Field, OpSpec, OpTable, Ty};

const S: Ty = Ty::Str;
const ROWS: Ty = Ty::List(&Ty::List(&Ty::Scalar));

/// Fields of a `style` object, as in [`super::ops::StyleSpec`].
pub const STYLE_FIELDS: &[Field] = &[
    Field::opt("bold", Ty::Bool, ""),
    Field::opt("italic", Ty::Bool, ""),
    Field::opt("strike", Ty::Bool, ""),
    Field::opt("size", Ty::Num, ""),
    Field::opt("font_color", S, ""),
    Field::opt("fill", S, ""),
    Field::opt("num_format", S, ""),
    Field::opt("align", S, ""),
    Field::opt("wrap", Ty::Bool, ""),
    Field::opt("border_edges", Ty::Map(&S), "thin|medium|thick|double|none"),
    Field::opt("cell_style", S, ""),
];

const CF_STYLE_FIELDS: &[Field] = &[
    Field::opt("fill", S, ""),
    Field::opt("font_color", S, ""),
    Field::opt("bold", Ty::Bool, ""),
];

const SERIES_FIELDS: &[Field] = &[
    Field::opt("name", S, ""),
    Field::opt("categories", S, ""),
    Field::req("values", S, "e.g. 'Data'!$B$2:$B$13"),
];

/// The `pivot` object's description: the grouping and aggregate spellings.
pub const PIVOT_HINT: &str = "'Date:months' row, 'count:Amount' value";

/// Fields of `create_pivot`'s `pivot` object, as in [`super::pivot::PivotSpec`]: typed, so
/// strict providers accept it; the one hint ([`PIVOT_HINT`]) sits on the object.
pub const PIVOT_FIELDS: &[Field] = &[
    Field::opt("rows", Ty::List(&S), ""),
    Field::opt("cols", Ty::List(&S), ""),
    Field::opt("values", Ty::List(&S), ""),
    Field::opt("filters", Ty::List(&S), ""),
    Field::opt("layout", S, ""),
];

const CATALOG: &[Field] = &[
    Field::opt("sheet", S, ""),
    Field::opt("name", S, ""),
    Field::opt("range", S, ""),
    Field::opt("start", S, ""),
    Field::opt("rows", ROWS, ""),
    Field::opt("cells", Ty::Map(&Ty::Scalar), ""),
    Field::opt("note", S, ""),
    Field::opt("done", Ty::Bool, ""),
    Field::opt("style", Ty::Obj(STYLE_FIELDS), ""),
    Field::opt("cols", Ty::NumMap, ""),
    Field::opt("before", Ty::Int, ""),
    Field::opt("from", Ty::Int, ""),
    Field::opt("to", S, ""),
    Field::opt("count", Ty::Int, ""),
    Field::opt("type", S, ""),
    Field::opt("operator", S, ""),
    Field::opt("value", Ty::Scalar, ""),
    Field::opt("value2", Ty::Scalar, ""),
    Field::opt("formula", S, ""),
    Field::opt("values", Ty::List(&Ty::Scalar), ""),
    Field::opt("source", S, ""),
    Field::opt("min", Ty::Scalar, ""),
    Field::opt("max", Ty::Scalar, ""),
    Field::opt("refers_to", S, ""),
    Field::opt("title", S, ""),
    Field::opt("anchor", S, ""),
    Field::opt("series", Ty::List(&Ty::Obj(SERIES_FIELDS)), ""),
    Field::opt("after_last_row_of", S, ""),
    Field::opt("color", S, ""),
    Field::opt("sql", S, ""),
    Field::opt("header", Ty::Bool, ""),
    Field::opt("pivot", Ty::Obj(PIVOT_FIELDS), PIVOT_HINT),
];

const COL: Ty = Ty::Str;

/// The `workbook` tool's ops with their aliases, shapes, fields and examples.
pub static WORKBOOK_V2_OPS: OpTable = OpTable {
    catalog: CATALOG,
    union_only: &[],
    max_ops: super::ops::MAX_OPS,
    array_desc: "",
    ops: &[
        OpSpec {
            name: "create_sheet",
            aliases: &["add_sheet", "new_sheet"],
            shape: "{name}",
            fields: &[req("name")],
            examples: &[r#"{"op":"create_sheet","name":"Summary"}"#],
            fixup: Some(fix_create_sheet),
            check: None,
        },
        OpSpec {
            name: "set_range",
            aliases: &["write_range", "set_values"],
            shape: "{sheet, start?, rows:[[value | '=formula' | null]]}",
            fields: &[req("sheet"), opt("start"), req("rows")],
            examples: &[r#"{"op":"set_range","sheet":"Data","start":"A1","rows":[["Item","Amount"],["Cash",1200]]}"#],
            fixup: Some(fix_set_range),
            check: None,
        },
        OpSpec {
            name: "fill",
            aliases: &["fill_down", "fill_right", "fill_formula"],
            shape: "{sheet, range, formula} (formula of the first cell, filled like Excel fill-down: relative refs follow each cell, $ stays)",
            fields: &[req("sheet"), req("range"), req("formula")],
            examples: &[r#"{"op":"fill","sheet":"Data","range":"F2:F2001","formula":"=D2*E2"}"#],
            fixup: None,
            check: None,
        },
        OpSpec {
            name: "set_cells",
            aliases: &["set_cell", "write_cells"],
            shape: "{sheet, cells:{ref: value | '=formula' | null}, note?, done?} (note: text on every cell given, a reply where one is; '' deletes; done: true resolves, false reopens)",
            fields: &[req("sheet"), req("cells"), opt("note"), opt("done")],
            examples: &[r#"{"op":"set_cells","sheet":"Data","cells":{"B5":1200,"B6":"=SUM(B2:B5)"}}"#],
            fixup: Some(fix_set_cells),
            check: Some(check_set_cells),
        },
        OpSpec {
            name: "append_rows",
            aliases: &["add_rows"],
            shape: "{sheet, rows:[[...]], after_last_row_of?}",
            fields: &[req("sheet"), req("rows"), opt("after_last_row_of")],
            examples: &[r#"{"op":"append_rows","sheet":"Data","rows":[["Fees",300,"=B9*0.1"]]}"#],
            fixup: None,
            check: None,
        },
        OpSpec {
            name: "set_style",
            aliases: &["set_format", "format_cells", "set_number_format", "set_num_format", "format", "style"],
            shape: "{sheet, range, style:{bold?, italic?, size?, font_color?, fill?, num_format?, align?, wrap?, …}}",
            fields: &[req("sheet"), req("range"), req("style")],
            examples: &[r##"{"op":"set_style","sheet":"Data","range":"C2:E40","style":{"num_format":"#,##0","align":"right"}}"##],
            fixup: Some(super::op_table::fix_set_format),
            check: Some(super::op_table::check_set_format),
        },
        OpSpec {
            name: "copy_style",
            aliases: &["copy_format", "copy_formats"],
            shape: "{sheet, from: range, to: range}",
            fields: &[req("sheet"), req_as("from", S), req("to")],
            examples: &[r#"{"op":"copy_style","sheet":"Data","from":"C1:C2","to":"G1:G40"}"#],
            fixup: None,
            check: None,
        },
        OpSpec {
            name: "set_col_width",
            aliases: &["set_column_widths", "set_column_width", "set_col_widths", "column_widths", "set_widths"],
            shape: "{sheet, cols:{letter: width}}",
            fields: &[req("sheet"), req("cols")],
            examples: &[r#"{"op":"set_col_width","sheet":"Data","cols":{"A":12,"B":40}}"#],
            fixup: Some(super::op_table::fix_set_col_width),
            check: None,
        },
        OpSpec {
            name: "merge",
            aliases: &["merge_cells"],
            shape: "{sheet, range}",
            fields: &[req("sheet"), req("range")],
            examples: &[r#"{"op":"merge","sheet":"Data","range":"A1:F1"}"#],
            fixup: None,
            check: None,
        },
        OpSpec {
            name: "unmerge",
            aliases: &["unmerge_cells"],
            shape: "{sheet, range}",
            fields: &[req("sheet"), req("range")],
            examples: &[r#"{"op":"unmerge","sheet":"Data","range":"A1:F1"}"#],
            fixup: None,
            check: None,
        },
        OpSpec {
            name: "add_table",
            aliases: &["create_table", "format_as_table"],
            shape: "{sheet, range (header row first), name?}",
            fields: &[req("sheet"), req("range"), opt("name")],
            examples: &[r#"{"op":"add_table","sheet":"Data","range":"A1:D40","name":"Sales"}"#],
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
            check: Some(super::op_table::check_create_pivot),
        },
        OpSpec {
            name: "add_chart",
            aliases: &["create_chart", "insert_chart"],
            shape: "{sheet, type?, title?, anchor, series:[{name?, categories?, values}]}",
            fields: &[
                req("sheet"),
                opt_as("type", Ty::Enum(&["column", "bar", "line", "area", "pie"])),
                opt("title"),
                req("anchor"),
                req("series"),
            ],
            examples: &[r#"{"op":"add_chart","sheet":"Data","anchor":"H2","series":[{"categories":"Data!$A$2:$A$13","values":"Data!$B$2:$B$13"}]}"#],
            fixup: None,
            check: None,
        },
        OpSpec {
            name: "add_conditional_format",
            aliases: &["conditional_format", "add_cf"],
            shape: "{sheet, range, type?, operator?, value?, value2?, formula?, style?:{fill?, font_color?, bold?}, color?}",
            fields: &[
                req("sheet"),
                req("range"),
                opt_as("type", Ty::Enum(&["cell", "expression", "color_scale", "data_bar"])),
                opt("operator"),
                opt("value"),
                opt("value2"),
                opt("formula"),
                opt_as("style", Ty::Obj(CF_STYLE_FIELDS)),
                opt("color"),
            ],
            examples: &[r#"{"op":"add_conditional_format","sheet":"Data","range":"F2:F40","operator":"lessThan","value":0,"style":{"font_color":"C00000"}}"#],
            fixup: None,
            check: Some(check_cf_style),
        },
        OpSpec {
            name: "add_validation",
            aliases: &["add_data_validation", "data_validation"],
            shape: "{sheet, range, type, values? | source?, operator?, min?, max?}",
            fields: &[
                req("sheet"),
                req("range"),
                req_as("type", Ty::Enum(&["list", "whole", "decimal", "date", "textLength", "custom"])),
                opt("values"),
                opt("source"),
                opt("operator"),
                opt("min"),
                opt("max"),
            ],
            examples: &[r#"{"op":"add_validation","sheet":"Data","range":"C2:C200","type":"list","values":["Open","Closed"]}"#],
            fixup: None,
            check: None,
        },
        OpSpec {
            name: "insert_rows",
            aliases: &[],
            shape: "{sheet, before, count?}",
            fields: &[req("sheet"), req("before"), opt("count")],
            examples: &[r#"{"op":"insert_rows","sheet":"Data","before":5,"count":2}"#],
            fixup: None,
            check: None,
        },
        OpSpec {
            name: "delete_rows",
            aliases: &[],
            shape: "{sheet, from, count?}",
            fields: &[req("sheet"), req("from"), opt("count")],
            examples: &[r#"{"op":"delete_rows","sheet":"Data","from":7}"#],
            fixup: None,
            check: None,
        },
        OpSpec {
            name: "insert_cols",
            aliases: &["insert_columns"],
            shape: "{sheet, before: letter, count?}",
            fields: &[req("sheet"), req_as("before", COL), opt("count")],
            examples: &[r#"{"op":"insert_cols","sheet":"Data","before":"D"}"#],
            fixup: None,
            check: None,
        },
        OpSpec {
            name: "delete_cols",
            aliases: &["delete_columns"],
            shape: "{sheet, from: letter, count?}",
            fields: &[req("sheet"), req_as("from", COL), opt("count")],
            examples: &[r#"{"op":"delete_cols","sheet":"Data","from":"D"}"#],
            fixup: None,
            check: None,
        },
        OpSpec {
            name: "rename_sheet",
            aliases: &[],
            shape: "{from, to}",
            fields: &[req_as("from", S), req("to")],
            examples: &[r#"{"op":"rename_sheet","from":"Sheet1","to":"Summary"}"#],
            fixup: None,
            check: None,
        },
        OpSpec {
            name: "delete_sheet",
            aliases: &["remove_sheet"],
            shape: "{name}",
            fields: &[req("name")],
            examples: &[r#"{"op":"delete_sheet","name":"Scratch"}"#],
            fixup: None,
            check: None,
        },
        OpSpec {
            name: "copy_sheet",
            aliases: &["duplicate_sheet"],
            shape: "{from, name}",
            fields: &[req_as("from", S), req("name")],
            examples: &[r#"{"op":"copy_sheet","from":"Q1","name":"Q2"}"#],
            fixup: None,
            check: None,
        },
        OpSpec {
            name: "set_name",
            aliases: &["set_defined_name", "define_name"],
            shape: "{name, refers_to}",
            fields: &[req("name"), req("refers_to")],
            examples: &[r#"{"op":"set_name","name":"Revenue","refers_to":"=Data!$B$2:$B$13"}"#],
            fixup: None,
            check: None,
        },
        OpSpec {
            name: "write_query",
            aliases: &["export_table", "query_to_range", "write_table"],
            shape: "{sheet, start?, sql, header?}",
            fields: &[req("sheet"), opt("start"), req("sql"), opt("header")],
            examples: &[r#"{"op":"write_query","sheet":"Matched","sql":"SELECT * FROM recon_matched"}"#],
            fixup: Some(fix_write_query),
            check: None,
        },
    ],
};

/// The vocabulary.
pub fn table() -> &'static OpTable {
    &WORKBOOK_V2_OPS
}

/// Engine ops still accepted under their own name (not offered).
pub const LEGACY_PASSTHROUGH: &[&str] = &[
    "clear_cells",
    "set_cf_range",
    "delete_defined_name",
    "resize_table",
];

fn fix_create_sheet(m: &mut Map<String, Value>) {
    if !m.contains_key("name") {
        if let Some(s) = m.remove("sheet") {
            m.insert("name".into(), s);
        }
    }
}

fn fix_set_range(m: &mut Map<String, Value>) {
    for k in ["start_cell", "anchor", "cell"] {
        if !m.contains_key("start") {
            if let Some(v) = m.remove(k) {
                m.insert("start".into(), v);
            }
        }
    }
    if !m.contains_key("start") {
        if let Some(r) = m.get("range").and_then(Value::as_str).map(String::from) {
            m.remove("range");
            m.insert("start".into(), json!(r.split(':').next().unwrap_or(&r)));
        }
    }
    if !m.contains_key("rows") {
        if let Some(v) = m.remove("values").or_else(|| m.remove("data")) {
            m.insert("rows".into(), v);
        }
    }
}

/// `cells: [{ref, value | formula}]` (the `spreadsheet_edit` shape) → `{ref: value}`.
fn fix_set_cells(m: &mut Map<String, Value>) {
    let Some(Value::Array(items)) = m.get("cells") else {
        return;
    };
    let mut out = Map::new();
    for i in items {
        let Some(r) = i
            .get("ref")
            .or_else(|| i.get("cell"))
            .and_then(Value::as_str)
        else {
            return;
        };
        let v = match (i.get("formula").and_then(Value::as_str), i.get("value")) {
            (Some(f), _) => json!(if f.starts_with('=') {
                f.to_string()
            } else {
                format!("={f}")
            }),
            (None, Some(v)) => v.clone(),
            (None, None) => return,
        };
        out.insert(r.to_string(), v);
    }
    m.insert("cells".into(), Value::Object(out));
}

fn check_set_cells(m: &Map<String, Value>) -> Option<&'static str> {
    if m.get("note").is_some_and(|n| !n.is_string()) {
        return Some("set_cells note is the text of the note on every cell given ('' deletes it)");
    }
    if m.get("done").is_some_and(|d| !d.is_boolean()) {
        return Some("set_cells done is true (resolve the note) or false (reopen it)");
    }
    if m.contains_key("done")
        && m.get("note")
            .and_then(Value::as_str)
            .is_some_and(|n| n.trim().is_empty())
    {
        return Some(
            "set_cells done resolves or reopens a note; note '' deletes it: send one of them",
        );
    }
    match m.get("cells") {
        Some(Value::Object(c)) if c.is_empty() => Some("set_cells needs at least one cell"),
        Some(Value::Object(c)) if c.values().any(|v| v.is_object() || v.is_array()) => {
            Some("set_cells values are numbers, text, booleans, '=formula' or null")
        }
        Some(Value::Object(_)) => None,
        _ => Some("set_cells needs 'cells' as a map of cell → value, e.g. {\"B5\": 1200}"),
    }
}

fn check_cf_style(m: &Map<String, Value>) -> Option<&'static str> {
    let style = m.get("style").and_then(Value::as_object)?;
    style
        .keys()
        .any(|k| !matches!(k.as_str(), "fill" | "font_color" | "bold"))
        .then_some("a conditional format's style takes fill, font_color and bold only")
}

fn fix_write_query(m: &mut Map<String, Value>) {
    if !m.contains_key("sql") {
        if let Some(q) = m.remove("query") {
            m.insert("sql".into(), q);
        } else if let Some(t) = m
            .remove("table")
            .or_else(|| m.remove("table_name"))
            .and_then(|t| t.as_str().map(String::from))
        {
            let t = crate::ident::sanitize_identifier(&t);
            m.insert("sql".into(), json!(format!("SELECT * FROM \"{t}\"")));
        }
    }
    if !m.contains_key("sheet") {
        if let Some(s) = m.remove("sheet_name") {
            m.insert("sheet".into(), s);
        }
    }
}

/// One invalid op: index, op name (after normalizing), the problem.
#[derive(Debug, Clone)]
pub struct Issue {
    /// 0-based position of the op in the batch.
    pub index: usize,
    /// Op name after normalizing aliases, or `?` when it has none.
    pub op: String,
    /// Why the op is invalid.
    pub message: String,
    /// `true` when the op name itself is unknown.
    pub unknown: bool,
}

/// The op after aliases and field fixups, and a semantic check.
pub fn normalize(raw: &Value) -> Value {
    table().normalize(raw)
}

/// The engine op JSON of a normalized v2 op (`write_query` is expanded by the tool first).
fn to_engine(o: &Map<String, Value>) -> Value {
    let mut m = o.clone();
    let name = m
        .get("op")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let rename = |m: &mut Map<String, Value>, to: &str| {
        m.insert("op".into(), json!(to));
    };
    match name.as_str() {
        "create_sheet" => rename(&mut m, "add_sheet"),
        "set_style" => rename(&mut m, "set_format"),
        "copy_style" => rename(&mut m, "copy_format"),
        "merge" => rename(&mut m, "merge_cells"),
        "unmerge" => rename(&mut m, "unmerge_cells"),
        "add_validation" => rename(&mut m, "add_data_validation"),
        "set_name" => rename(&mut m, "set_defined_name"),
        "add_table" => {
            if let Some(s) = m.remove("table_style") {
                m.insert("style".into(), s);
            }
        }
        "set_cells" => {
            m.remove("note");
            if let Some(Value::Object(cells)) = m.remove("cells") {
                let list: Vec<Value> = cells
                    .into_iter()
                    .map(|(r, v)| match v {
                        Value::String(s) if s.starts_with('=') && s.len() > 1 => {
                            json!({"ref": r, "formula": s})
                        }
                        other => json!({"ref": r, "value": other}),
                    })
                    .collect();
                m.insert("cells".into(), Value::Array(list));
            }
        }
        // One rule for formulas in every op: a string starting with '=' (append_rows takes
        // them as `{formula}` objects).
        "append_rows" => {
            for row in m
                .get_mut("rows")
                .and_then(Value::as_array_mut)
                .into_iter()
                .flatten()
            {
                for v in row.as_array_mut().into_iter().flatten() {
                    if let Value::String(s) = v {
                        if s.starts_with('=') && s.len() > 1 {
                            *v = json!({ "formula": s.clone() });
                        }
                    }
                }
            }
        }
        "add_conditional_format" => {
            if let Some(Value::Object(style)) = m.remove("style") {
                for (k, v) in style {
                    m.insert(k, v);
                }
            }
        }
        _ => {}
    }
    Value::Object(m)
}

/// The engine ops of `set_cells.note` and `.done` on every cell of `cells` (with either, a null value
/// writes nothing, so `{cells: {B2: null}, note}` only notes B2): the text as a reply (a new thread on a cell
/// without a note), or a delete when the text is empty; then `done` as a resolve or a reopen.
fn note_ops(o: &Map<String, Value>) -> Vec<Value> {
    let sheet = o.get("sheet").cloned().unwrap_or(Value::Null);
    let text = o.get("note").and_then(Value::as_str).unwrap_or_default();
    let Some(Value::Object(cells)) = o.get("cells") else {
        return vec![];
    };
    let done = o.get("done").and_then(Value::as_bool);
    let mut out = Vec::new();
    for cell in cells.keys() {
        match (o.contains_key("note"), text.trim()) {
            (false, _) => {}
            (true, "") => out.push(json!({"op": "delete_comment", "sheet": sheet, "cell": cell})),
            (true, _) => {
                out.push(json!({"op": "reply_comment", "sheet": sheet, "cell": cell, "text": text}))
            }
        }
        if let Some(d) = done {
            out.push(json!({"op": "resolve_comment", "sheet": sheet, "cell": cell, "done": d}));
        }
    }
    out
}

/// Rows of a `write_query` op (header first).
pub type Expand<'a> = dyn FnMut(&Map<String, Value>) -> Result<Vec<Vec<Value>>, String> + 'a;
/// Engine ops with the normalized v2 ops, or every invalid op (`Err(Err)`: a batch problem).
pub type Parsed = Result<(Vec<Op>, Vec<Value>), Result<Vec<Issue>, String>>;

/// Every op of a batch (1–[`MAX_OPS`](super::ops::MAX_OPS)) parsed into engine ops, or
/// every invalid one. `expand` turns a `write_query` op into the rows it writes (header
/// first), so a failing query is reported like any other invalid op and nothing runs;
/// `fill` is lowered to `set_range`.
pub fn parse(ops: &Value, expand: &mut Expand<'_>) -> Parsed {
    let arr = ops
        .as_array()
        .ok_or_else(|| Err("'ops' must be an array of operations".to_string()))?;
    if arr.is_empty() || arr.len() > super::ops::MAX_OPS {
        return Err(Err(format!(
            "'ops' must contain 1–{} operations",
            super::ops::MAX_OPS
        )));
    }
    let mut out = Vec::with_capacity(arr.len());
    let mut normalized = Vec::with_capacity(arr.len());
    let mut issues = Vec::new();
    for (index, raw) in arr.iter().enumerate() {
        let n = normalize(raw);
        let name = n
            .get("op")
            .and_then(Value::as_str)
            .unwrap_or("?")
            .to_string();
        let mut issue = |message: String, unknown: bool| {
            issues.push(Issue {
                index,
                op: name.clone(),
                message,
                unknown,
            })
        };
        let Some(map) = n.as_object() else {
            issue("an op is an object with an 'op' field".into(), false);
            continue;
        };
        let mut engine = if table().find(&name).is_some() {
            if let Some(e) = table().semantic_error(&n) {
                issue(e.into(), false);
                continue;
            }
            if name == "write_query" {
                let Some(sheet) = map.get("sheet").and_then(Value::as_str) else {
                    issue("missing field `sheet`".into(), false);
                    continue;
                };
                if map.get("sql").and_then(Value::as_str).is_none() {
                    issue("missing field `sql`".into(), false);
                    continue;
                }
                match expand(map) {
                    Ok(rows) if rows.is_empty() => {
                        issue("the query returned no rows and no columns".into(), false);
                        continue;
                    }
                    Ok(rows) => {
                        json!({"op": "set_range", "sheet": sheet, "start": map.get("start").cloned().unwrap_or(json!("A1")), "rows": rows})
                    }
                    Err(e) => {
                        issue(e, false);
                        continue;
                    }
                }
            } else if name == "fill" {
                match super::fill::to_set_range(map) {
                    Ok(v) => v,
                    Err(e) => {
                        issue(e, false);
                        continue;
                    }
                }
            } else if name == "set_cells" && (map.contains_key("note") || map.contains_key("done"))
            {
                let mut engines = note_ops(map);
                // With a note or done, a null value writes nothing (it does not clear the cell).
                let mut values = map.clone();
                if let Some(Value::Object(c)) = values.get_mut("cells") {
                    c.retain(|_, v| !v.is_null());
                }
                if values
                    .get("cells")
                    .and_then(Value::as_object)
                    .is_some_and(|c| !c.is_empty())
                {
                    engines.insert(0, to_engine(&values));
                }
                let mut failed = false;
                for mut e in engines {
                    super::ops::clean_names(&mut e);
                    match serde_json::from_value::<Op>(e) {
                        Ok(op) => {
                            out.push(op);
                            normalized.push(n.clone());
                        }
                        Err(e) if !failed => {
                            failed = true;
                            issue(e.to_string(), false);
                        }
                        Err(_) => {}
                    }
                }
                continue;
            } else {
                to_engine(map)
            }
        } else if LEGACY_PASSTHROUGH.contains(&name.as_str()) {
            super::op_shapes::normalize(&n)
        } else {
            issue(format!("unknown op '{name}'"), true);
            continue;
        };
        super::ops::clean_names(&mut engine);
        match serde_json::from_value::<Op>(engine) {
            Ok(op) => {
                out.push(op);
                normalized.push(n);
            }
            Err(e) => issue(e.to_string(), false),
        }
    }
    if issues.is_empty() {
        Ok((out, normalized))
    } else {
        Err(Ok(issues))
    }
}

#[cfg(test)]
#[path = "op_table_v2_tests.rs"]
mod tests;
