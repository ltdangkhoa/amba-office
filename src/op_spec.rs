//! Typed op tables for multi-op tools (TASK-548, M108 T3). One table per op vocabulary
//! generates every model-facing artefact of it: the JSON Schema (the legacy flat field bag
//! or a closed per-op union), the compact shape hints with an example (the TASK-545
//! `OP_SHAPES`), tool-level `input_examples`, the tolerant alias normalizer and the
//! validation messages.

use serde_json::{json, Map, Value};

/// The type of a field. `Any` is untyped (no `type` keyword: the legacy flat schemas use it
/// for values that take several shapes); the union form overrides it per op where a
/// precise type is known.
#[derive(Debug, Clone, Copy)]
pub enum Ty {
    /// A JSON string.
    Str,
    /// A JSON integer.
    Int,
    /// A JSON number (integer or fraction).
    Num,
    /// A JSON boolean.
    Bool,
    /// Any JSON value (the schema has no `type` keyword).
    Any,
    /// A cell or rule value: `string | number | boolean | null`.
    Scalar,
    /// A row/column given as a number or as text (`'auto'`, a column letter).
    IntOrStr,
    /// `{key: number}`, e.g. column letter → width.
    NumMap,
    /// `{key: ty}`, e.g. cell reference → value.
    Map(&'static Ty),
    /// One of the listed strings.
    Enum(&'static [&'static str]),
    /// An array whose items have the given type.
    List(&'static Ty),
    /// An object with the listed fields.
    Obj(&'static [Field]),
    /// `ty` with its own description (an array item's).
    Desc(&'static Ty, &'static str),
}

/// A named field with its type and description (empty: no `description` keyword).
#[derive(Debug, Clone, Copy)]
pub struct Field {
    /// JSON property name.
    pub name: &'static str,
    /// Its type.
    pub ty: Ty,
    /// The schema `description`; empty for none.
    pub desc: &'static str,
    /// Whether the property is listed under `required` where the field appears.
    pub required: bool,
}

impl Field {
    /// An optional field.
    pub const fn opt(name: &'static str, ty: Ty, desc: &'static str) -> Self {
        Self {
            name,
            ty,
            desc,
            required: false,
        }
    }
    /// A required field.
    pub const fn req(name: &'static str, ty: Ty, desc: &'static str) -> Self {
        Self {
            name,
            ty,
            desc,
            required: true,
        }
    }
}

/// A field an op takes: its name in the table's catalog, whether the op requires it, and
/// an optional type that replaces the catalog's in the union form.
#[derive(Debug, Clone, Copy)]
pub struct OpField {
    /// Name of a field in the table's [`OpTable::catalog`] (or [`OpTable::union_only`]).
    pub name: &'static str,
    /// Whether this op requires the field.
    pub required: bool,
    /// A type that replaces the catalog's in the union form; `None` keeps the catalog type.
    pub ty: Option<Ty>,
}

/// A required [`OpField`] with the catalog's type.
pub const fn req(name: &'static str) -> OpField {
    OpField {
        name,
        required: true,
        ty: None,
    }
}
/// An optional [`OpField`] with the catalog's type.
pub const fn opt(name: &'static str) -> OpField {
    OpField {
        name,
        required: false,
        ty: None,
    }
}
/// A required [`OpField`] typed as `ty` in the union form.
pub const fn req_as(name: &'static str, ty: Ty) -> OpField {
    OpField {
        name,
        required: true,
        ty: Some(ty),
    }
}
/// An optional [`OpField`] typed as `ty` in the union form.
pub const fn opt_as(name: &'static str, ty: Ty) -> OpField {
    OpField {
        name,
        required: false,
        ty: Some(ty),
    }
}

/// Rewrites an op's near-miss field shapes in place.
pub type Fixup = fn(&mut Map<String, Value>);
/// A semantic check of an op: the problem, if any.
pub type Check = fn(&Map<String, Value>) -> Option<&'static str>;

/// One op of a vocabulary.
#[derive(Debug, Clone, Copy)]
pub struct OpSpec {
    /// Canonical op name, the value of the `op` property.
    pub name: &'static str,
    /// Names models reach for that mean this op (read as it by [`OpTable::normalize`]).
    pub aliases: &'static [&'static str],
    /// The compact field line shown in descriptions and errors, e.g. `{sheet, range}`.
    pub shape: &'static str,
    /// The fields the op takes.
    pub fields: &'static [OpField],
    /// One or two complete ops as JSON text; the first is the one shown in hints.
    pub examples: &'static [&'static str],
    /// Rewrites near-miss field shapes of this op into the canonical ones (after the
    /// alias of the op name is resolved).
    pub fixup: Option<Fixup>,
    /// A check serde cannot express (an op that would only fail when applied).
    pub check: Option<Check>,
}

/// How a multi-op tool's op array is offered to the model.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpForm {
    /// One open item object with every field of every op (`spreadsheet_edit` today).
    Flat,
    /// Open items plus the shape guide in the array's description (`excel_write` today).
    Guide,
    /// One object per op (`anyOf`, told apart by `op: {const}`), typed fields, `input_examples` (M108 v2 tools).
    Union,
}

/// Which property of a tool's input holds its ops, the vocabulary, and the offered form.
#[derive(Debug, Clone, Copy)]
pub struct OpBinding {
    /// The input property that holds the op array (for example `ops`).
    pub field: &'static str,
    /// The op vocabulary.
    pub table: &'static OpTable,
    /// How the array is offered to the model.
    pub form: OpForm,
}

/// An op vocabulary: the field catalog, the ops and the batch limit. Every model-facing
/// artefact of a multi-op tool (schemas, hints, examples, alias normalization, validation
/// messages) is generated from one table.
#[derive(Debug)]
pub struct OpTable {
    /// Every field of the vocabulary with its type and description; the flat form lists
    /// exactly these.
    pub catalog: &'static [Field],
    /// Fields only the union form lists (accepted by the parser, not in the legacy flat bag).
    pub union_only: &'static [Field],
    /// The ops of the vocabulary.
    pub ops: &'static [OpSpec],
    /// The largest number of ops one batch may hold.
    pub max_ops: usize,
    /// Description of the op array in the flat and union forms.
    pub array_desc: &'static str,
}

impl OpTable {
    /// Canonical names of every op, in table order.
    pub fn names(&self) -> Vec<&'static str> {
        self.ops.iter().map(|o| o.name).collect()
    }

    /// The op called `name` or one of its aliases.
    pub fn find(&self, name: &str) -> Option<&'static OpSpec> {
        let ops: &'static [OpSpec] = self.ops;
        ops.iter()
            .find(|o| o.name == name)
            .or_else(|| ops.iter().find(|o| o.aliases.contains(&name)))
    }

    fn field(&self, name: &str) -> Option<&'static Field> {
        let (catalog, extra): (&'static [Field], &'static [Field]) =
            (self.catalog, self.union_only);
        catalog.iter().chain(extra.iter()).find(|f| f.name == name)
    }

    /// `name {fields}; example: {…}` (`None` for an unknown op).
    pub fn shape_of(&self, op: &str) -> Option<String> {
        let o = self.ops.iter().find(|o| o.name == op)?;
        Some(format!(
            "{} {}; example: {}",
            o.name, o.shape, o.examples[0]
        ))
    }

    /// `name {fields}` without the example (the error contract's `expected`).
    pub fn expected_of(&self, op: &str) -> Option<String> {
        let o = self.ops.iter().find(|o| o.name == op)?;
        Some(format!("{} {}", o.name, o.shape))
    }

    /// The first example of op `op` as JSON (`None` for an unknown op).
    pub fn example_of(&self, op: &str) -> Option<Value> {
        let o = self.ops.iter().find(|o| o.name == op)?;
        serde_json::from_str(o.examples[0]).ok()
    }

    /// Every op with its fields and one example, one per line (tool descriptions).
    pub fn guide(&self) -> String {
        self.ops
            .iter()
            .map(|o| format!("- {} {} e.g. {}", o.name, o.shape, o.examples[0]))
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// The nearest op name (or alias, resolved to its op) to an unknown `name`.
    pub fn did_you_mean(&self, name: &str) -> Option<&'static str> {
        let mut candidates: Vec<(&'static str, &'static str)> = Vec::new();
        for o in self.ops {
            candidates.push((o.name, o.name));
            candidates.extend(o.aliases.iter().map(|a| (*a, o.name)));
        }
        nearest_mapped(name, &candidates)
    }

    /// Reads the shapes models commonly send as the canonical op: the op name's alias,
    /// then the op's own field rewrites. Anything else is returned unchanged.
    pub fn normalize(&self, op: &Value) -> Value {
        let Value::Object(map) = op else {
            return op.clone();
        };
        let mut m = map.clone();
        let Some(name) = m.get("op").and_then(Value::as_str).map(String::from) else {
            return Value::Object(m);
        };
        let Some(spec) = self.find(&name) else {
            return Value::Object(m);
        };
        m.insert("op".into(), json!(spec.name));
        if let Some(fix) = spec.fixup {
            fix(&mut m);
        }
        Value::Object(m)
    }

    /// The op's own semantic check (after [`Self::normalize`]).
    pub fn semantic_error(&self, op: &Value) -> Option<&'static str> {
        let map = op.as_object()?;
        let spec = self
            .ops
            .iter()
            .find(|o| Some(o.name) == map.get("op").and_then(Value::as_str))?;
        spec.check.and_then(|c| c(map))
    }

    /// The legacy flat item schema: `op` enum plus every catalog field, open.
    pub fn flat_array_schema(&self) -> Value {
        let mut props = Map::new();
        props.insert(
            "op".into(),
            json!({ "type": "string", "enum": self.names() }),
        );
        for f in self.catalog {
            props.insert(f.name.into(), schema_of(&f.ty, f.desc));
        }
        json!({
            "type": "array",
            "description": self.array_desc,
            "items": { "type": "object", "required": ["op"], "properties": Value::Object(props) }
        })
    }

    /// Open items, the shape guide in the description (`excel_write`'s template ops).
    pub fn guide_array_schema(&self, lead: &str) -> Value {
        json!({
            "type": "array",
            "description": format!("{lead}\n{}", self.guide()),
            "items": { "type": "object", "required": ["op"], "properties": { "op": { "type": "string", "description": "An op name listed above" } } }
        })
    }

    /// One object per op under `keyword` (`anyOf` by default; `oneOf` where the
    /// endpoint accepts it). Field types come from the op's override, else the catalog.
    pub fn union_array_schema(&self, keyword: &str) -> Value {
        let variants: Vec<Value> = self.ops.iter().map(|o| self.op_schema(o)).collect();
        let mut items = Map::new();
        items.insert(keyword.into(), Value::Array(variants));
        let mut v = json!({ "type": "array", "items": Value::Object(items) });
        if !self.array_desc.is_empty() {
            v["description"] = json!(self.array_desc);
        }
        v
    }

    fn op_schema(&self, o: &OpSpec) -> Value {
        let mut props = Map::new();
        // `const`, and neither `type: object` nor `additionalProperties: false` per op
        // (TASK-572, ≈ 2.2 KB over the three Office tools): the strict lowerings add both.
        props.insert("op".into(), json!({ "const": o.name }));
        let mut required = vec![json!("op")];
        for f in o.fields {
            let base = self
                .field(f.name)
                .unwrap_or_else(|| panic!("op table: {} uses unknown field {}", o.name, f.name));
            props.insert(
                f.name.into(),
                schema_of(&f.ty.unwrap_or(base.ty), base.desc),
            );
            if f.required {
                required.push(json!(f.name));
            }
        }
        json!({ "required": required, "properties": Value::Object(props) })
    }

    /// Every example op of the table, parsed.
    pub fn examples(&self) -> Vec<Value> {
        self.ops
            .iter()
            .flat_map(|o| o.examples.iter())
            .map(|e| {
                serde_json::from_str(e).unwrap_or_else(|err| panic!("op table example {e}: {err}"))
            })
            .collect()
    }
}

/// Is `variant` (one object of an op union) the schema of `op`? Reads `op: {const}` and the
/// older one-value `op: {enum}`.
pub fn variant_is_op(variant: &Value, op: &Value) -> bool {
    variant.pointer("/properties/op/const") == Some(op)
        || variant
            .pointer("/properties/op/enum")
            .and_then(Value::as_array)
            .is_some_and(|e| e.contains(op))
}

/// An op variant closed for validation (`type: object`, `additionalProperties: false`): the
/// offered union leaves both out to stay small (TASK-572), the runtime checks stay exact.
pub fn closed_variant(variant: &Value) -> Value {
    let mut v = variant.clone();
    if let Some(o) = v.as_object_mut() {
        o.entry("type").or_insert_with(|| json!("object"));
        o.entry("additionalProperties")
            .or_insert(Value::Bool(false));
    }
    v
}

/// An op array schema (`{type: array, items: {anyOf}}`) with every variant closed.
pub fn closed_union(array: &Value) -> Value {
    let mut a = array.clone();
    for key in ["anyOf", "oneOf"] {
        if let Some(vs) = a
            .pointer_mut(&format!("/items/{key}"))
            .and_then(Value::as_array_mut)
        {
            for v in vs.iter_mut() {
                *v = closed_variant(v);
            }
        }
    }
    a
}

/// The JSON Schema of a field of type `ty` with description `desc`.
pub fn schema_of(ty: &Ty, desc: &str) -> Value {
    let mut v = match ty {
        Ty::Str => json!({ "type": "string" }),
        Ty::Int => json!({ "type": "integer" }),
        Ty::Num => json!({ "type": "number" }),
        Ty::Bool => json!({ "type": "boolean" }),
        Ty::Any => json!({}),
        Ty::Scalar => json!({ "type": ["string", "number", "boolean", "null"] }),
        Ty::IntOrStr => json!({ "type": ["integer", "string"] }),
        Ty::NumMap => json!({ "type": "object", "additionalProperties": { "type": "number" } }),
        Ty::Map(item) => json!({ "type": "object", "additionalProperties": schema_of(item, "") }),
        Ty::Enum(values) => json!({ "type": "string", "enum": values }),
        Ty::List(item) => json!({ "type": "array", "items": schema_of(item, "") }),
        Ty::Desc(inner, d) => schema_of(inner, d),
        Ty::Obj(fields) => {
            let mut props = Map::new();
            let mut required = Vec::new();
            for f in fields.iter() {
                props.insert(f.name.into(), schema_of(&f.ty, f.desc));
                if f.required {
                    required.push(json!(f.name));
                }
            }
            let mut o = json!({ "type": "object", "properties": Value::Object(props) });
            if !required.is_empty() {
                o["required"] = Value::Array(required);
            }
            o
        }
    };
    if !desc.is_empty() {
        v["description"] = json!(desc);
    }
    v
}

/// The nearest of `candidates` to `name` (case-insensitive edit distance, then shared
/// words), or `None` when nothing is close.
pub fn nearest<'a>(name: &str, candidates: &[&'a str]) -> Option<&'a str> {
    let pairs: Vec<(&'a str, &'a str)> = candidates.iter().map(|c| (*c, *c)).collect();
    nearest_mapped(name, &pairs)
}

/// Like [`nearest`], over `(spelling, answer)` pairs: an alias spelling answers its op.
pub fn nearest_mapped<'a>(name: &str, candidates: &[(&'a str, &'a str)]) -> Option<&'a str> {
    let n = name
        .trim()
        .to_ascii_lowercase()
        .replace(['.', '-', ' '], "_");
    if n.is_empty() {
        return None;
    }
    let best = candidates
        .iter()
        .map(|(spelling, answer)| {
            (
                levenshtein(&n, &spelling.to_ascii_lowercase()),
                *spelling,
                *answer,
            )
        })
        .min_by(|a, b| {
            a.0.cmp(&b.0)
                .then(a.1.len().cmp(&b.1.len()))
                .then(a.1.cmp(b.1))
        });
    if let Some((d, spelling, answer)) = best {
        let limit = 2.max(n.len().min(spelling.len()) * 2 / 5);
        if d <= limit {
            return Some(answer);
        }
    }
    // Shared words (`format_range` → `set_format`), ignoring verbs every op starts with.
    const GENERIC: &[&str] = &["set", "add", "get", "new", "the", "to", "of"];
    let words = |s: &str| -> Vec<String> {
        s.to_ascii_lowercase()
            .split(['_', '.', '-'])
            .filter(|w| w.len() >= 3 && !GENERIC.contains(w))
            .map(|w| w.trim_end_matches('s').to_string())
            .collect()
    };
    let mine = words(&n);
    candidates
        .iter()
        .map(|(spelling, answer)| {
            let theirs = words(spelling);
            let shared = mine.iter().filter(|w| theirs.contains(w)).count();
            (shared, levenshtein(&n, spelling), *answer)
        })
        .filter(|(shared, _, _)| *shared > 0)
        .max_by(|a, b| a.0.cmp(&b.0).then(b.1.cmp(&a.1)))
        .map(|(_, _, answer)| answer)
}

fn levenshtein(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.iter().enumerate() {
        let mut cur = vec![i + 1; b.len() + 1];
        for (j, cb) in b.iter().enumerate() {
            let cost = usize::from(ca != cb);
            cur[j + 1] = (prev[j] + cost).min(prev[j + 1] + 1).min(cur[j] + 1);
        }
        prev = cur;
    }
    prev[b.len()]
}
