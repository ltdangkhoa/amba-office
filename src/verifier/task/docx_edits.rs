//! docx task expectations for template work (TASK-460): fill fields by text replacement
//! keeping run formatting (body, table cells, headers/footers), set (empty) table cells,
//! delete table rows, replace the whole body of a template with new styled content (headings,
//! lists, captions, TOC field marked dirty, tables), set headers/footers, keep given text
//! (licence attribution), no leftover prompt text.
//!
//! Spec (inside `expect`, all optional; applied after `replace_section` / `table_insert_row`):
//! - `table_delete_row`: `{"table", "at"}` or a list (indexes after any insertion);
//! - `replace_text`: `[{"find", "replace", "in"?: "body"|"headers_footers"|"all", "min"?}]`;
//! - `table_cells`: `[{"table", "row", "col", "para"?: 0, "text"}]`;
//! - `replace_body`: `{"blocks": [["Heading1", "text"] | {"style", "text", "list", "field", "dirty"} | {"table": [[..]], "style"}]}`;
//! - `headers_footers`: `[{"kind": "header"|"footer", "type"?: "default", "text"?, "contains"?: [..], "fields"?: ["PAGE"]}]`;
//! - `keep_text`: `["…free to use under CC BY 4.0"]`;
//! - `no_placeholder_text`: as for pptx.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;

use super::TaskResult;
use crate::verifier::integrity;
use crate::verifier::model_doc::{Block, DocxModel, Para};
use crate::verifier::xml;

type Parts = BTreeMap<String, Vec<u8>>;
type Hf = Vec<(String, Vec<Para>)>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Pos {
    Body(usize),
    Cell(usize, usize, usize, usize),
    Hf(usize, usize),
}

impl std::fmt::Display for Pos {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Pos::Body(b) => write!(f, "paragraph (block {b})"),
            Pos::Cell(b, r, c, p) => write!(f, "table (block {b}) row {r} col {c} paragraph {p}"),
            Pos::Hf(h, p) => write!(f, "header/footer {h} paragraph {p}"),
        }
    }
}

fn strs(v: &Value) -> Vec<String> {
    v.as_array()
        .into_iter()
        .flatten()
        .filter_map(|x| x.as_str().map(String::from))
        .collect()
}

fn positions(blocks: &[Block], hf: &Hf) -> Vec<Pos> {
    let mut v = vec![];
    for (bi, b) in blocks.iter().enumerate() {
        match b {
            Block::P(_) => v.push(Pos::Body(bi)),
            Block::Table { rows, .. } => {
                for (ri, row) in rows.iter().enumerate() {
                    for (ci, cell) in row.iter().enumerate() {
                        v.extend((0..cell.1.len()).map(|pi| Pos::Cell(bi, ri, ci, pi)));
                    }
                }
            }
            Block::Other(_) => {}
        }
    }
    for (hi, h) in hf.iter().enumerate() {
        v.extend((0..h.1.len()).map(|pi| Pos::Hf(hi, pi)));
    }
    v
}

fn get<'a>(blocks: &'a [Block], hf: &'a Hf, p: Pos) -> Option<&'a Para> {
    match p {
        Pos::Body(b) => match blocks.get(b)? {
            Block::P(x) => Some(x),
            _ => None,
        },
        Pos::Cell(b, r, c, i) => match blocks.get(b)? {
            Block::Table { rows, .. } => rows.get(r)?.get(c)?.1.get(i),
            _ => None,
        },
        Pos::Hf(h, i) => hf.get(h)?.1.get(i),
    }
}

fn get_mut<'a>(blocks: &'a mut [Block], hf: &'a mut Hf, p: Pos) -> Option<&'a mut Para> {
    match p {
        Pos::Body(b) => match blocks.get_mut(b)? {
            Block::P(x) => Some(x),
            _ => None,
        },
        Pos::Cell(b, r, c, i) => match blocks.get_mut(b)? {
            Block::Table { rows, .. } => rows.get_mut(r)?.get_mut(c)?.1.get_mut(i),
            _ => None,
        },
        Pos::Hf(h, i) => hf.get_mut(h)?.1.get_mut(i),
    }
}

fn table_block(blocks: &[Block], n: usize) -> Option<usize> {
    blocks
        .iter()
        .enumerate()
        .filter(|(_, b)| matches!(b, Block::Table { .. }))
        .nth(n)
        .map(|(i, _)| i)
}

/// All paragraph texts of a document (body, cells, headers/footers).
pub(super) fn all_texts(m: &DocxModel) -> Vec<String> {
    positions(&m.blocks, &m.hf)
        .into_iter()
        .filter_map(|p| get(&m.blocks, &m.hf, p).map(|x| x.text.clone()))
        .filter(|t| !t.is_empty())
        .collect()
}

fn numbered_styles(parts: &Parts) -> BTreeSet<String> {
    let mut based: BTreeMap<String, String> = BTreeMap::new();
    let mut direct = BTreeSet::new();
    if let Some(d) = parts
        .get("word/styles.xml")
        .and_then(|b| xml::parse(b).ok())
    {
        for s in d.root.els().filter(|e| e.local() == "style") {
            let id = s
                .attrs
                .iter()
                .find(|(k, _)| xml::local(k) == "styleId")
                .map(|(_, v)| v.clone())
                .unwrap_or_default();
            if s.child("pPr").and_then(|p| p.child("numPr")).is_some() {
                direct.insert(id.clone());
            }
            if let Some(b) = s.child("basedOn").and_then(|b| {
                b.attrs
                    .iter()
                    .find(|(k, _)| xml::local(k) == "val")
                    .map(|(_, v)| v.clone())
            }) {
                based.insert(id, b);
            }
        }
    }
    let mut out = direct.clone();
    for id in based.keys() {
        let mut cur = id.clone();
        for _ in 0..16 {
            if direct.contains(&cur) {
                out.insert(id.clone());
                break;
            }
            match based.get(&cur) {
                Some(n) => cur = n.clone(),
                None => break,
            }
        }
    }
    out
}

/// Returns true when headers/footers are part of the request (the caller then compares
/// section properties without header/footer references). `hf` is the expected
/// header/footer model; edited paragraphs are folded into `expected` / `hf` once accepted.
pub(super) fn apply(
    a: &DocxModel,
    out: &Parts,
    ex: &Value,
    expected: &mut Vec<Block>,
    hf: &mut Hf,
    r: &mut TaskResult,
) -> bool {
    // 1. Row deletions
    let dels: Vec<&Value> = match &ex["table_delete_row"] {
        Value::Array(v) => v.iter().collect(),
        Value::Object(_) => vec![&ex["table_delete_row"]],
        _ => vec![],
    };
    for d in dels {
        let (t, at) = (
            d["table"].as_u64().unwrap_or(0) as usize,
            d["at"].as_u64().unwrap_or(0) as usize,
        );
        match table_block(expected, t).map(|bi| &mut expected[bi]) {
            Some(Block::Table { rows, .. }) if at < rows.len() => {
                rows.remove(at);
            }
            _ => r
                .expectation_failures
                .push(format!("task spec: table {t} row {at} not in the original")),
        }
        let got = table_block(&a.blocks, t).and_then(|bi| {
            if let Block::Table { rows, .. } = &a.blocks[bi] {
                Some(rows.len())
            } else {
                None
            }
        });
        let want = table_block(expected, t).and_then(|bi| {
            if let Block::Table { rows, .. } = &expected[bi] {
                Some(rows.len())
            } else {
                None
            }
        });
        if got != want {
            r.expectation_failures.push(format!(
                "table {t}: {got:?} rows, expected {want:?} after deleting row {at}"
            ));
        }
    }
    // 2. Text edits: expected text + the run formats each paragraph may use.
    let mut edits: BTreeMap<Pos, (String, BTreeSet<String>, bool)> = BTreeMap::new();
    for t in ex["replace_text"].as_array().into_iter().flatten() {
        let (find, repl) = (
            t["find"].as_str().unwrap_or_default(),
            t["replace"].as_str().unwrap_or_default(),
        );
        let scope = t["in"].as_str().unwrap_or("all");
        let mut hits = 0;
        for p in positions(expected, hf) {
            let is_hf = matches!(p, Pos::Hf(..));
            if (scope == "body" && is_hf) || (scope == "headers_footers" && !is_hf) {
                continue;
            }
            let Some(para) = get(expected, hf, p) else {
                continue;
            };
            let e = edits.entry(p).or_insert_with(|| {
                (
                    para.text.clone(),
                    para.runs.iter().map(|x| x.0.clone()).collect(),
                    true,
                )
            });
            let n = if find.is_empty() {
                0
            } else {
                e.0.matches(find).count()
            };
            if n > 0 {
                hits += n;
                e.0 = e.0.replace(find, repl);
            }
        }
        if hits == 0 {
            r.expectation_failures
                .push(format!("task spec: {find:?} not found in the original"));
        } else if t["min"].as_u64().is_some_and(|m| (hits as u64) < m) {
            r.expectation_failures.push(format!(
                "task spec: {find:?} found {hits} time(s), expected ≥ {}",
                t["min"]
            ));
        }
    }
    edits.retain(|p, e| {
        get(expected, hf, *p)
            .map(|x| x.text != e.0)
            .unwrap_or(false)
    });
    for c in ex["table_cells"].as_array().into_iter().flatten() {
        let Some(bi) = table_block(expected, c["table"].as_u64().unwrap_or(0) as usize) else {
            r.expectation_failures.push(format!(
                "task spec: table {} not in the original",
                c["table"]
            ));
            continue;
        };
        let p = Pos::Cell(
            bi,
            c["row"].as_u64().unwrap_or(0) as usize,
            c["col"].as_u64().unwrap_or(0) as usize,
            c["para"].as_u64().unwrap_or(0) as usize,
        );
        let Some(para) = get(expected, hf, p) else {
            r.expectation_failures
                .push(format!("task spec: cell {c} not in the original"));
            continue;
        };
        let check_fmt = !para.runs.is_empty();
        edits.insert(
            p,
            (
                c["text"].as_str().unwrap_or_default().to_string(),
                para.runs.iter().map(|x| x.0.clone()).collect(),
                check_fmt,
            ),
        );
    }
    for (p, (want, allowed, check_fmt)) in &edits {
        let Some(g) = get(&a.blocks, &a.hf, *p) else {
            r.expectation_failures
                .push(format!("{p}: edited paragraph missing in the output"));
            continue;
        };
        let e = get(expected, hf, *p).cloned().unwrap();
        if g.text != *want {
            r.expectation_failures
                .push(format!("{p}: text {:?} expected {want:?}", g.text));
        } else if g.style != e.style || g.ppr != e.ppr {
            r.expectation_failures.push(format!(
                "{p}: paragraph style/properties changed by the edit ({} -> {})",
                e.style, g.style
            ));
        } else if *check_fmt && g.runs.iter().any(|x| !allowed.contains(&x.0)) {
            r.expectation_failures.push(format!(
                "{p}: run formatting not kept in {:?}",
                g.text.chars().take(40).collect::<String>()
            ));
        } else if let Some(slot) = get_mut(expected, hf, *p) {
            *slot = g.clone();
        }
    }
    // 3. Whole body from a template
    if let Some(rb) = ex.get("replace_body") {
        let want = rb["blocks"].as_array().cloned().unwrap_or_default();
        let numbered = numbered_styles(out);
        if want.len() != a.blocks.len() {
            r.expectation_failures.push(format!(
                "body: {} blocks, expected {}",
                a.blocks.len(),
                want.len()
            ));
        }
        for (i, (w, g)) in want.iter().zip(&a.blocks).enumerate() {
            if let Some(t) = w.get("table") {
                let rows: Vec<Vec<String>> = t.as_array().into_iter().flatten().map(strs).collect();
                match g {
                    Block::Table { rows: gr, tblpr } => {
                        let got: Vec<Vec<String>> = gr
                            .iter()
                            .map(|row| {
                                row.iter()
                                    .map(|c| {
                                        c.1.iter()
                                            .map(|p| p.text.clone())
                                            .collect::<Vec<_>>()
                                            .join("\n")
                                    })
                                    .collect()
                            })
                            .collect();
                        if got != rows {
                            r.expectation_failures
                                .push(format!("body block {i}: table {got:?} expected {rows:?}"));
                        }
                        if let Some(s) = w["style"].as_str() {
                            if !tblpr.contains(&format!("(\"val\", {s:?})")) {
                                r.expectation_failures
                                    .push(format!("body block {i}: table style {s} not applied"));
                            }
                        }
                    }
                    _ => r
                        .expectation_failures
                        .push(format!("body block {i}: expected a table")),
                }
                continue;
            }
            let (style, text) = match w {
                Value::Array(x) => (
                    x.first().and_then(|v| v.as_str()),
                    x.get(1).and_then(|v| v.as_str()),
                ),
                _ => (w["style"].as_str(), w["text"].as_str()),
            };
            let Block::P(p) = g else {
                r.expectation_failures
                    .push(format!("body block {i}: expected a paragraph"));
                continue;
            };
            if style.is_some_and(|s| s != p.style) {
                r.expectation_failures.push(format!(
                    "body block {i}: style {} expected {}",
                    p.style,
                    style.unwrap_or("")
                ));
            }
            if text.is_some_and(|t| t != p.text.trim()) {
                r.expectation_failures.push(format!(
                    "body block {i}: text {:?} expected {:?}",
                    p.text,
                    text.unwrap_or("")
                ));
            }
            if w["list"].as_bool() == Some(true)
                && !p.ppr.contains("<numPr")
                && !numbered.contains(&p.style)
            {
                r.expectation_failures.push(format!(
                    "body block {i}: not a list paragraph (no numbering via style or numPr)"
                ));
            }
            if let Some(f) = w["field"].as_str() {
                match p.fields.iter().find(|x| x.starts_with(f)) {
                    None => r.expectation_failures.push(format!("body block {i}: field {f} missing ({:?})", p.fields)),
                    Some(x) if w["dirty"].as_bool() == Some(true) && !x.ends_with("{dirty}") && !a.update_fields => r
                        .expectation_failures
                        .push(format!("body block {i}: field {f} not marked dirty (fldChar w:dirty or settings updateFields)")),
                    _ => {}
                }
            }
        }
        *expected = a.blocks.clone();
    }
    // 4. Headers / footers of the final section
    let mut hf_req = false;
    for h in ex["headers_footers"].as_array().into_iter().flatten() {
        hf_req = true;
        let key = format!(
            "{}Reference:{}",
            h["kind"].as_str().unwrap_or("header"),
            h["type"].as_str().unwrap_or("default")
        );
        let Some((_, paras)) = a.hf.iter().find(|x| x.0 == key) else {
            r.expectation_failures.push(format!("{key} missing"));
            continue;
        };
        let text = paras
            .iter()
            .map(|p| p.text.as_str())
            .filter(|t| !t.is_empty())
            .collect::<Vec<_>>()
            .join("\n");
        if let Some(t) = h["text"].as_str() {
            if text != t {
                r.expectation_failures
                    .push(format!("{key}: text {text:?} expected {t:?}"));
            }
        }
        for c in strs(&h["contains"]) {
            if !text.contains(&c) {
                r.expectation_failures
                    .push(format!("{key}: {c:?} missing in {text:?}"));
            }
        }
        for f in strs(&h["fields"]) {
            if !paras
                .iter()
                .flat_map(|p| &p.fields)
                .any(|x| x.starts_with(&f))
            {
                r.expectation_failures
                    .push(format!("{key}: field {f} missing"));
            }
        }
        match hf.iter_mut().find(|x| x.0 == key) {
            Some(slot) => slot.1 = paras.clone(),
            None => hf.push((key.clone(), paras.clone())),
        }
    }
    // 5. Text that must survive (licence attribution) and leftover prompts
    let texts = all_texts(a);
    let joined = texts.join("\n");
    for k in strs(&ex["keep_text"]) {
        if !joined.contains(&k) {
            r.expectation_failures
                .push(format!("text {k:?} must be kept"));
        }
    }
    let spec = &ex["no_placeholder_text"];
    if !spec.is_null() && spec != &Value::Bool(false) {
        let (extra, ignore) = match spec {
            Value::Array(_) => (strs(spec), vec![]),
            Value::Object(_) => (strs(&spec["extra"]), strs(&spec["ignore"])),
            _ => (vec![], vec![]),
        };
        for l in integrity::leftover_prompts(&texts, &extra, &ignore) {
            r.expectation_failures
                .push(format!("leftover template text {l}"));
        }
    }
    hf_req
}
