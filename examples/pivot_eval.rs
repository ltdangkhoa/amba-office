//! Engine of `pnpm run eval:pivot` (X2P-E2): what amba-office does today with one workbook that
//! holds pivot tables. Prints one JSON line.
//!
//! ```text
//! cargo run -p amba-office --example pivot_eval -- FILE [LOCATIONS_JSON]
//! ```
//!
//! `LOCATIONS_JSON` (`[{"sheet": 0 or "Name", "ref": "A3:C9"}]`) gives the pivot ranges of an .xls, .xlsb
//! or .ods, whose pivot records the twin does not carry; an .xlsx names its own. Fields:
//! - `read`: `ok` or the conversion refusal;
//! - `agent`: how many pivot tables the agent's workbook read (`Workbook::inspect`) reports;
//! - per pivot, `display` (non-empty cells our grid shows in the pivot range / cells in the
//!   range), `shown_text` (their text, for the x2t comparison) and, for an .xlsx with cached
//!   records, `refresh`: a group-by over `pivotCacheRecords` (every row/column field prefix,
//!   so subtotals and grand totals too) and how many shown data-area numbers it reproduces;
//! - per .xlsx pivot, `engine` (X2P-P1): `unchanged` refreshes the file as saved (`same` when
//!   every pivot cell comes back equal, else the refusal code or gate finding) and `changed`
//!   bumps one source value of the first data field, refreshes, and checks every shown data
//!   number against a pure group-by over the rewritten cache records;
//! - `noop`, `edit` (a cell right of the used range) and `insert` (a row above the pivot):
//!   the save result and whether the pivot parts or records came back byte-equal.

use std::collections::{BTreeMap, HashMap};
use std::io::{Cursor, Read};

use amba_office::a1::{col_idx_to_letters, parse_range_ref};
use amba_office::numfmt::Locale;
use amba_office::xlsx::paint::paint_cell;
use amba_office::xlsx::view::{CellValue, ViewWorkbook};
use quick_xml::events::Event;
use serde_json::{json, Value as Json};

fn main() {
    let mut args = std::env::args().skip(1);
    let file = args
        .next()
        .expect("usage: pivot_eval FILE [LOCATIONS_JSON]");
    let given: Vec<Json> = args
        .next()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    let input = std::fs::read(&file).expect("read the input file");
    let ext = file.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    let mut out = json!({ "file": file });
    let twin = match ext.as_str() {
        "xls" => amba_office::xls::to_xlsx(&input).map_err(|e| e.to_string()),
        "xlsb" => amba_office::xlsb::to_xlsx(&input).map_err(|e| e.to_string()),
        "ods" => amba_office::ods::to_xlsx(&input).map_err(|e| e.to_string()),
        _ => Ok(input.clone()),
    };
    let twin = match twin {
        Ok(t) => t,
        Err(e) => {
            out["read"] = json!(format!("refused: {e}"));
            println!("{out}");
            return;
        }
    };
    out["read"] = json!("ok");
    let inspected =
        amba_office::xlsx::Workbook::open(twin.clone()).and_then(|mut w| w.inspect(None));
    let listed = inspected
        .as_ref()
        .map(|v| v["pivot_tables"].as_array().cloned().unwrap_or_default())
        .unwrap_or_default();
    out["agent"] = match &inspected {
        Ok(_) if listed.is_empty() => json!("cells only"),
        Ok(_) => json!(format!("{} pivot(s) with location", listed.len())),
        Err(e) => json!(format!("error: {e}")),
    };
    let view = ViewWorkbook::from_bytes(twin.clone()).ok();
    let names = view.as_ref().map(|v| v.sheet_names()).unwrap_or_default();
    let locations: Vec<(String, String, Option<String>)> = if ext == "xlsx" || ext == "xlsm" {
        pivot_parts(&input)
            .into_iter()
            .map(|(part, sheet, loc)| (sheet, loc, Some(part)))
            .collect()
    } else {
        given
            .iter()
            .filter_map(|g| {
                let sheet = match g["sheet"].as_str() {
                    Some(name) => name.to_string(),
                    None => names.get(g["sheet"].as_u64()? as usize)?.clone(),
                };
                Some((sheet, g["ref"].as_str()?.to_string(), None))
            })
            .collect()
    };
    let mut pivots = vec![];
    for (sheet, loc, part) in &locations {
        let mut p = json!({ "sheet": sheet, "location": loc });
        if let Some(view) = &view {
            let (display, texts) = shown(view, sheet, loc);
            p["display"] = json!(display);
            p["shown_text"] = json!(texts);
            if let Some(part) = part {
                p["refresh"] = json!(refresh(&input, part, loc));
                let name = listed
                    .iter()
                    .find(|l| l["sheet"] == json!(sheet) && l["location"] == json!(loc))
                    .cloned()
                    .unwrap_or_default();
                p["engine"] = engine_refresh(&input, &name, part);
            }
        }
        pivots.push(p);
    }
    out["pivots"] = json!(pivots);
    let first = locations.first().cloned();
    // Without a known pivot range (.xlsb), the edits go to the first sheet.
    let sheet = first
        .as_ref()
        .map(|l| l.0.clone())
        .or_else(|| names.first().cloned())
        .unwrap_or_default();
    let top = first
        .as_ref()
        .and_then(|l| parse_range_ref(&l.1))
        .map(|((_, r), _)| r)
        .unwrap_or(1);
    let right = view
        .as_ref()
        .and_then(|v| v.sheet(&sheet).ok())
        .and_then(|s| s.used_range())
        .map(|u| u.last_col as usize + 3)
        .unwrap_or(30);
    let cell = format!("{}1", col_idx_to_letters(right));
    let edit_ops =
        json!([{ "op": "set_cells", "sheet": sheet, "cells": [{ "ref": cell, "value": "AMBA" }] }]);
    let insert_ops = json!([{ "op": "insert_rows", "sheet": sheet, "before": top, "count": 1 }]);
    match ext.as_str() {
        "xlsx" | "xlsm" => {
            out["noop"] = json!(save_xlsx(&input, json!([]), None));
            out["edit"] = json!(save_xlsx(&input, edit_ops, None));
            out["insert"] = json!(save_xlsx(&input, insert_ops, first.map(|l| l.1)));
        }
        "xls" | "xlsb" => {
            out["noop"] = json!(save_bin(&ext, &input, json!([])));
            out["edit"] = json!(save_bin(&ext, &input, edit_ops));
            let mut insert = save_bin(&ext, &input, insert_ops);
            if insert == "ok, pivot records CHANGED" {
                insert = moved_down(&ext, &input, &sheet, top);
            }
            out["insert"] = json!(insert);
        }
        _ => {}
    }
    println!("{out}");
}

/// `(display, texts)` of the pivot range as our grid paints it.
fn shown(view: &ViewWorkbook, sheet: &str, loc: &str) -> (String, Vec<String>) {
    let (Ok(s), Ok(styles), Some(((c0, r0), (c1, r1)))) = (
        view.sheet(sheet),
        view.style_table(Locale::EnUs),
        parse_range_ref(loc),
    ) else {
        return ("no range".into(), vec![]);
    };
    let area = (r1 + 1 - r0) * (c1 + 1 - c0);
    let tile = s.tile(r0 as u32 - 1..r1 as u32, c0 as u32 - 1..c1 as u32);
    let mut texts = vec![];
    for cell in &tile.cells {
        let painted = paint_cell(&styles, &s, cell);
        let text = painted
            .formatted
            .as_ref()
            .map_or("", |f| f.text.as_str())
            .trim();
        if !text.is_empty() {
            texts.push(text.to_string());
        }
    }
    let n = texts.len();
    texts.truncate(60);
    (format!("{n}/{area}"), texts)
}

fn parts(bytes: &[u8]) -> BTreeMap<String, Vec<u8>> {
    let mut out = BTreeMap::new();
    if let Ok(mut z) = zip::ZipArchive::new(Cursor::new(bytes)) {
        for i in 0..z.len() {
            if let Ok(mut f) = z.by_index(i) {
                let mut b = vec![];
                if let (Ok(_), Ok(name)) = (f.read_to_end(&mut b), f.name()) {
                    out.insert(name.to_string(), b);
                }
            }
        }
    }
    out
}

fn text(parts: &BTreeMap<String, Vec<u8>>, name: &str) -> String {
    parts
        .get(name)
        .map(|b| String::from_utf8_lossy(b).into_owned())
        .unwrap_or_default()
}

/// Elements of an XML part in document order: `(depth, local name, attributes)`.
fn elements(xml: &str) -> Vec<(usize, String, HashMap<String, String>)> {
    let mut r = quick_xml::Reader::from_str(xml);
    let mut out = vec![];
    let mut depth = 0;
    loop {
        let (e, open) = match r.read_event() {
            Ok(Event::Start(e)) => (e, true),
            Ok(Event::Empty(e)) => (e, false),
            Ok(Event::End(_)) => {
                depth -= 1;
                continue;
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => continue,
        };
        let name = String::from_utf8_lossy(e.local_name().as_ref().as_bytes()).into_owned();
        let attrs = e
            .attributes()
            .flatten()
            .map(|a| {
                let k =
                    String::from_utf8_lossy(a.key.local_name().as_ref().as_bytes()).into_owned();
                (
                    k,
                    quick_xml::escape::unescape(&a.value)
                        .map(|v| v.into_owned())
                        .unwrap_or_default(),
                )
            })
            .collect();
        out.push((depth, name, attrs));
        if open {
            depth += 1;
        }
    }
    out
}

/// Resolves a relationship target against the part that owns it.
fn resolve(base: &str, target: &str) -> String {
    if let Some(t) = target.strip_prefix('/') {
        return t.to_string();
    }
    let mut segs: Vec<&str> = base.split('/').collect();
    segs.pop();
    for s in target.split('/') {
        match s {
            ".." => {
                segs.pop();
            }
            "." | "" => {}
            s => segs.push(s),
        }
    }
    segs.join("/")
}

fn rels_of(parts: &BTreeMap<String, Vec<u8>>, part: &str) -> HashMap<String, String> {
    let (dir, name) = part.rsplit_once('/').unwrap_or(("", part));
    elements(&text(parts, &format!("{dir}/_rels/{name}.rels")))
        .into_iter()
        .filter(|e| e.1 == "Relationship")
        .map(|e| (e.2["Id"].clone(), resolve(part, &e.2["Target"])))
        .collect()
}

/// `(pivot part, sheet name, location)` of every pivot table of an .xlsx.
fn pivot_parts(bytes: &[u8]) -> Vec<(String, String, String)> {
    let p = parts(bytes);
    let wb_rels = rels_of(&p, "xl/workbook.xml");
    let mut out = vec![];
    for (_, name, a) in elements(&text(&p, "xl/workbook.xml")) {
        if name != "sheet" {
            continue;
        }
        let Some(sheet_part) = a.get("id").and_then(|id| wb_rels.get(id)) else {
            continue;
        };
        for target in rels_of(&p, sheet_part).values() {
            if !target.contains("pivotTables/") {
                continue;
            }
            let loc = elements(&text(&p, target))
                .into_iter()
                .find(|e| e.1 == "location")
                .and_then(|e| e.2.get("ref").cloned())
                .unwrap_or_default();
            out.push((target.clone(), a["name"].clone(), loc));
        }
    }
    out.sort();
    out
}

fn op_batch(ops: Json) -> Vec<amba_office::xlsx::ops::Op> {
    // An empty batch is a no-op save; the parser only accepts 1-500 ops.
    amba_office::xlsx::ops::parse_ops(&ops).unwrap_or_default()
}

/// Saves `ops` into an .xlsx through the gate; reports the pivot parts that changed. With
/// `moved_from`, a row was inserted above the pivot and its location must move down one row.
fn save_xlsx(input: &[u8], ops: Json, moved_from: Option<String>) -> String {
    let edited = match amba_office::edit::edit_xlsx_bytes(input, &op_batch(ops)) {
        Ok(e) => e,
        Err(e) => return format!("refused: {}", short(&e.to_string())),
    };
    let gate = amba_office::gate::verify_xlsx_edit(input, &edited.bytes, &edited.scope);
    if !gate.ok {
        return format!("gate: {}", short(&gate.problems.join("; ")));
    }
    let (a, b) = (parts(input), parts(&edited.bytes));
    let pivot = |n: &&String| n.starts_with("xl/pivotTables/") || n.starts_with("xl/pivotCache/");
    let changed: Vec<&String> = a
        .keys()
        .filter(pivot)
        .filter(|n| a.get(*n) != b.get(*n))
        .collect();
    if let Some(loc) = moved_from {
        let want = parse_range_ref(&loc).map(|((c0, r0), (c1, r1))| {
            format!(
                "{}{}:{}{}",
                col_idx_to_letters(c0),
                r0 + 1,
                col_idx_to_letters(c1),
                r1 + 1
            )
        });
        let now: Vec<String> = pivot_parts(&edited.bytes)
            .into_iter()
            .map(|p| p.2)
            .collect();
        let moved = want.is_some_and(|w| now.contains(&w));
        let others: Vec<_> = changed
            .iter()
            .filter(|n| !n.starts_with("xl/pivotTables/"))
            .collect();
        return format!(
            "ok, location {}, other pivot parts {}",
            if moved { "moved" } else { "NOT moved" },
            if others.is_empty() {
                "same".to_string()
            } else {
                format!("changed {others:?}")
            }
        );
    }
    if changed.is_empty() {
        "ok, pivot parts same".into()
    } else {
        format!("ok, pivot parts changed {changed:?}")
    }
}

/// Pivot bytes of a binary workbook: for .xls every stream but `Workbook` plus the pivot view
/// records of `Workbook`; for .xlsb the pivot parts.
fn pivot_bytes(ext: &str, bytes: &[u8]) -> Vec<u8> {
    if ext == "xlsb" {
        let p = parts(bytes);
        return p
            .iter()
            .filter(|(n, _)| n.starts_with("xl/pivotTables/") || n.starts_with("xl/pivotCache/"))
            .flat_map(|(n, b)| n.as_bytes().iter().chain(b).copied().collect::<Vec<_>>())
            .collect();
    }
    let Ok(cfb) = amba_office::cfb::Compound::open(bytes, &amba_office::cfb::Limits::default())
    else {
        return vec![];
    };
    let mut out = vec![];
    let paths: Vec<String> = cfb.entries().map(|e| e.path.clone()).collect();
    for path in paths {
        let Ok(s) = cfb.stream(&path) else { continue };
        if path.ends_with("Workbook") || path.ends_with("Book") {
            let mut p = 0;
            while p + 4 <= s.len() {
                let t = u16::from_le_bytes([s[p], s[p + 1]]);
                let len = u16::from_le_bytes([s[p + 2], s[p + 3]]) as usize;
                let end = (p + 4 + len).min(s.len());
                // SXVIEW..SXDI, SXEX, SXVDEX, SXFORMULA and the 0x08xx pivot future records.
                if matches!(t, 0xB0..=0xB6 | 0xC5 | 0xF1 | 0x100 | 0x103 | 0xD5 | 0xE3 | 0x80F..=0x812)
                {
                    out.extend_from_slice(&s[p..end]);
                }
                p = end;
            }
        } else if path.contains("_SX_DB_CUR") {
            out.extend_from_slice(path.as_bytes());
            out.extend_from_slice(&s);
        }
    }
    out
}

fn save_bin(ext: &str, input: &[u8], ops: Json) -> String {
    let ops = op_batch(ops);
    let r = if ext == "xls" {
        amba_office::edit::edit_xls_bytes(input, &ops)
    } else {
        amba_office::edit::edit_xlsb_bytes(input, &ops)
    };
    match r {
        Ok(e) if e.bytes == input => "ok, file identical".into(),
        Ok(e) if pivot_bytes(ext, &e.bytes) == pivot_bytes(ext, input) => {
            "ok, pivot records same".into()
        }
        Ok(_) => "ok, pivot records CHANGED".into(),
        Err(e) => format!("refused: {}", short(&format!("{} {}", e.code, e.reason))),
    }
}

/// After a row inserted before row `top` of `sheet` (X2P-P3): the pivots the twin lists
/// from the saved binary are the original's, those on `sheet` at or below `top` one row down.
fn moved_down(ext: &str, input: &[u8], sheet: &str, top: usize) -> String {
    let listed = |bytes: &[u8]| -> Vec<(String, String)> {
        let twin = if ext == "xls" {
            amba_office::xls::to_xlsx(bytes).map_err(|e| e.to_string())
        } else {
            amba_office::xlsb::to_xlsx(bytes).map_err(|e| e.to_string())
        };
        twin.and_then(amba_office::xlsx::Workbook::open)
            .and_then(|mut w| w.inspect(None))
            .map(|v| {
                v["pivot_tables"]
                    .as_array()
                    .cloned()
                    .unwrap_or_default()
                    .iter()
                    .map(|p| {
                        let s = p["sheet"].as_str().unwrap_or("").to_string();
                        (s, p["location"].as_str().unwrap_or("").to_string())
                    })
                    .collect()
            })
            .unwrap_or_default()
    };
    let ops = op_batch(json!([{ "op": "insert_rows", "sheet": sheet, "before": top, "count": 1 }]));
    let saved = if ext == "xls" {
        amba_office::edit::edit_xls_bytes(input, &ops)
    } else {
        amba_office::edit::edit_xlsb_bytes(input, &ops)
    };
    let Ok(saved) = saved else {
        return "refused on the second run".into();
    };
    let want: Vec<(String, String)> = listed(input)
        .into_iter()
        .map(|(s, loc)| match parse_range_ref(&loc) {
            Some(((c0, r0), (c1, r1))) if s == sheet && r0 >= top => {
                let l = format!(
                    "{}{}:{}{}",
                    col_idx_to_letters(c0),
                    r0 + 1,
                    col_idx_to_letters(c1),
                    r1 + 1
                );
                (s, l)
            }
            _ => (s, loc),
        })
        .collect();
    let got = listed(&saved.bytes);
    if !want.is_empty() && got == want {
        "ok, pivot moved down".into()
    } else {
        format!("ok, pivot records CHANGED: want {want:?} got {got:?}")
    }
}

fn short(s: &str) -> String {
    s.chars().take(300).collect()
}

/// A cached item: number or text (dates and booleans as text).
#[derive(Clone)]
enum Item {
    Num(f64),
    Text(String),
    Missing,
}

fn item(name: &str, a: &HashMap<String, String>) -> Item {
    let v = a.get("v").cloned().unwrap_or_default();
    match name {
        "n" => v.parse().map(Item::Num).unwrap_or(Item::Text(v)),
        "m" => Item::Missing,
        _ => Item::Text(v),
    }
}

/// Group-by refresh of a simple pivot from its cache records; `matched/shown` data-area numbers,
/// or `skip: why` for a pivot outside the prototype's scope.
fn refresh(input: &[u8], part: &str, loc: &str) -> String {
    let p = parts(input);
    let def = elements(&text(&p, part));
    let Some(cache) = rels_of(&p, part)
        .into_values()
        .find(|t| t.contains("pivotCacheDefinition"))
    else {
        return "skip: no cache".into();
    };
    let Some(records) = rels_of(&p, &cache)
        .into_values()
        .find(|t| t.contains("pivotCacheRecords"))
    else {
        return "skip: no records".into();
    };
    let cdef = elements(&text(&p, &cache));
    if cdef.iter().any(|e| {
        matches!(e.1.as_str(), "fieldGroup" | "cacheHierarchies") || e.2.contains_key("formula")
    }) {
        return "skip: grouping, OLAP or calculated field".into();
    }
    if def
        .iter()
        .any(|e| e.1 == "filter" || e.1 == "calculatedItem")
        || def
            .iter()
            .any(|e| e.1 == "dataField" && e.2.get("showDataAs").is_some_and(|s| s != "normal"))
        || def
            .iter()
            .any(|e| e.1 == "pageField" && e.2.contains_key("item"))
        || def
            .iter()
            .any(|e| e.1 == "item" && e.2.get("h").is_some_and(|h| h == "1" || h == "true"))
    {
        return "skip: filter, hidden item, show-as or calculated item".into();
    }
    // Shared items per cache field.
    let mut shared: Vec<Vec<Item>> = vec![];
    let mut in_shared = false;
    let mut shared_depth = 0;
    for (d, name, a) in &cdef {
        if name == "cacheField" {
            shared.push(vec![]);
            in_shared = false;
        } else if name == "sharedItems" {
            in_shared = true;
            shared_depth = *d;
        } else if in_shared && *d == shared_depth + 1 {
            if let Some(f) = shared.last_mut() {
                f.push(item(name, a));
            }
        }
    }
    let fields = |list: &str| -> Vec<usize> {
        let mut inside = false;
        let mut out = vec![];
        for (_, name, a) in &def {
            if name == list || name.ends_with("Fields") && name != list {
                inside = name == list;
            } else if inside && name == "field" {
                if let Some(x) = a
                    .get("x")
                    .and_then(|x| x.parse::<i64>().ok())
                    .filter(|x| *x >= 0)
                {
                    out.push(x as usize);
                }
            }
        }
        out
    };
    let (rows, cols) = (fields("rowFields"), fields("colFields"));
    let data: Vec<(usize, String)> = def
        .iter()
        .filter(|e| e.1 == "dataField")
        .filter_map(|e| {
            Some((
                e.2.get("fld")?.parse().ok()?,
                e.2.get("subtotal").cloned().unwrap_or("sum".into()),
            ))
        })
        .collect();
    if data.is_empty() {
        return "skip: no data field".into();
    }
    // Records: one row of items per <r>.
    let rec = elements(&text(&p, &records));
    let mut table: Vec<Vec<Item>> = vec![];
    for (d, name, a) in &rec {
        if name == "r" {
            table.push(vec![]);
        } else if *d == 2 {
            let col = table.last().map_or(0, |r| r.len());
            let v = if name == "x" {
                let i: usize = a.get("v").and_then(|v| v.parse().ok()).unwrap_or(0);
                shared
                    .get(col)
                    .and_then(|f| f.get(i))
                    .cloned()
                    .unwrap_or(Item::Missing)
            } else {
                item(name, a)
            };
            if let Some(r) = table.last_mut() {
                r.push(v);
            }
        }
    }
    let key = |r: &[Item], f: &[usize]| -> String {
        f.iter()
            .map(|&i| match r.get(i) {
                Some(Item::Num(n)) => n.to_string(),
                Some(Item::Text(t)) => t.clone(),
                _ => "(blank)".into(),
            })
            .collect::<Vec<_>>()
            .join("\u{1}")
    };
    let mut expected: Vec<f64> = vec![];
    for (fld, func) in &data {
        for rp in 0..=rows.len() {
            for cp in 0..=cols.len() {
                let mut groups: HashMap<String, Vec<Option<f64>>> = HashMap::new();
                for r in &table {
                    let k = format!("{}\u{2}{}", key(r, &rows[..rp]), key(r, &cols[..cp]));
                    let v = match r.get(*fld) {
                        Some(Item::Num(n)) => Some(Some(*n)),
                        Some(Item::Text(_)) => Some(None),
                        _ => None,
                    };
                    let g = groups.entry(k).or_default();
                    if let Some(v) = v {
                        g.push(v);
                    }
                }
                for vals in groups.values() {
                    let nums: Vec<f64> = vals.iter().flatten().copied().collect();
                    let v = match func.as_str() {
                        "sum" => Some(nums.iter().sum()),
                        "count" => Some(vals.len() as f64),
                        "countNums" => Some(nums.len() as f64),
                        "average" if !nums.is_empty() => {
                            Some(nums.iter().sum::<f64>() / nums.len() as f64)
                        }
                        "max" => nums.iter().copied().reduce(f64::max),
                        "min" => nums.iter().copied().reduce(f64::min),
                        "product" if !nums.is_empty() => Some(nums.iter().product()),
                        _ => None,
                    };
                    expected.extend(v);
                }
            }
        }
    }
    // Shown numbers of the data area (location firstDataRow/firstDataCol).
    let Some(l) = def.iter().find(|e| e.1 == "location") else {
        return "skip: no location".into();
    };
    let fdr: usize =
        l.2.get("firstDataRow")
            .and_then(|v| v.parse().ok())
            .unwrap_or(1);
    let fdc: usize =
        l.2.get("firstDataCol")
            .and_then(|v| v.parse().ok())
            .unwrap_or(1);
    let shown = data_area_numbers(input, part, loc, fdr, fdc);
    if shown.is_empty() {
        return "skip: no numbers shown".into();
    }
    let close = |a: f64, b: f64| (a - b).abs() <= 1e-9 * a.abs().max(b.abs()).max(1.0);
    let matched = shown
        .iter()
        .filter(|s| expected.iter().any(|e| close(**s, *e)))
        .count();
    format!("{matched}/{}", shown.len())
}

/// Numbers in the data area of a pivot, read from the twin's grid.
fn data_area_numbers(input: &[u8], part: &str, loc: &str, fdr: usize, fdc: usize) -> Vec<f64> {
    let Some(sheet) = pivot_parts(input)
        .into_iter()
        .find(|p| p.0 == part)
        .map(|p| p.1)
    else {
        return vec![];
    };
    let Some(((c0, r0), (c1, r1))) = parse_range_ref(loc) else {
        return vec![];
    };
    let Ok(view) = ViewWorkbook::from_bytes(input.to_vec()) else {
        return vec![];
    };
    let Ok(s) = view.sheet(&sheet) else {
        return vec![];
    };
    let (r0, c0) = (r0 - 1 + fdr, c0 - 1 + fdc);
    if r0 >= r1 || c0 >= c1 {
        return vec![];
    }
    s.tile(r0 as u32..r1 as u32, c0 as u32..c1 as u32)
        .cells
        .iter()
        .filter_map(|c| match c.value {
            CellValue::Number(n) => Some(n),
            _ => None,
        })
        .collect()
}

/// Refresh through the engine (`refresh_pivot` op + gate): unchanged data, then one source
/// value changed and checked against a pure recompute of the new cache records.
fn engine_refresh(input: &[u8], pivot: &Json, part: &str) -> Json {
    let (Some(sheet), Some(name)) = (pivot["sheet"].as_str(), pivot["name"].as_str()) else {
        return json!({ "unchanged": "no description" });
    };
    let refresh_op = json!({ "op": "refresh_pivot", "sheet": sheet, "name": name });
    let run = |ops: Json| -> Result<Vec<u8>, String> {
        let edited = amba_office::edit::edit_xlsx_bytes(input, &op_batch(ops)).map_err(|e| {
            let e = e.to_string();
            match e.find("pivot_refresh_refused[") {
                Some(i) => e[i + 22..].split(']').next().unwrap_or("").to_string(),
                None => format!("error: {}", short(&e)),
            }
        })?;
        let gate = amba_office::gate::verify_xlsx_edit(input, &edited.bytes, &edited.scope);
        if !gate.ok {
            return Err(format!("gate: {}", short(&gate.problems.join("; "))));
        }
        Ok(edited.bytes)
    };
    let unchanged = match run(json!([refresh_op.clone()])) {
        Ok(out) => {
            let cells = |b: &[u8]| {
                amba_office::verifier::package::read_all(b)
                    .ok()
                    .and_then(|p| amba_office::verifier::model_xlsx::load(&p).ok())
                    .and_then(|m| m.sheet(sheet).map(|s| s.cells.clone()))
                    .unwrap_or_default()
            };
            let (a, b) = (cells(input), cells(&out));
            let diff: Vec<String> = a
                .keys()
                .chain(b.keys())
                .filter(|k| a.get(k) != b.get(k))
                .take(2)
                .map(|k| {
                    let v = |m: &BTreeMap<(u32, u32), amba_office::verifier::model_xlsx::Cell>| {
                        m.get(k)
                            .map(|c| format!("{}:{}", c.value, c.style))
                            .unwrap_or_default()
                    };
                    format!(
                        "{}{} {} → {}",
                        col_idx_to_letters(k.1 as usize + 1),
                        k.0 + 1,
                        v(&a),
                        v(&b)
                    )
                })
                .collect();
            if diff.is_empty() {
                "same".to_string()
            } else {
                format!("cells differ: {}", diff.join(", "))
            }
        }
        Err(e) => e,
    };
    let mut out = json!({ "unchanged": unchanged });
    if unchanged != "same" && !unchanged.starts_with("cells differ") {
        return out;
    }
    // One source value of the first data field, bumped.
    let src = &pivot["source"];
    let data_field = pivot["values"][0]["field"].as_str().unwrap_or("");
    let bumped = (|| {
        let (ssheet, range) = (src["sheet"].as_str()?, src["range"].as_str()?);
        let ((c0, r0), (c1, r1)) = parse_range_ref(range)?;
        let m = amba_office::verifier::model_xlsx::load(
            &amba_office::verifier::package::read_all(input).ok()?,
        )
        .ok()?;
        let s = m.sheet(ssheet)?;
        // Model cells are 0-based (row, col); the range is 1-based (col, row).
        let get = |r: usize, c: usize| s.cells.get(&(r as u32 - 1, c as u32 - 1));
        let col = (c0..=c1).find(|&c| get(r0, c).is_some_and(|x| x.value == data_field))?;
        let row = (r0 + 1..=r1)
            .find(|&r| get(r, col).is_some_and(|x| x.kind == "n" && x.formula.is_none()))?;
        let n: f64 = get(row, col)?.value.parse().ok()?;
        let at = format!("{}{}", col_idx_to_letters(col), row);
        Some(
            json!({ "op": "set_cells", "sheet": ssheet, "cells": [{ "ref": at, "value": n * 2.0 + 7.0 }] }),
        )
    })();
    out["changed"] = match bumped {
        None => json!("no numeric source cell"),
        Some(op) => match run(json!([op, refresh_op])) {
            Ok(bytes) => {
                let loc = pivot_parts(&bytes)
                    .into_iter()
                    .find(|(p, _, _)| p == part)
                    .map(|x| x.2)
                    .unwrap_or_default();
                json!(refresh(&bytes, part, &loc))
            }
            Err(e) => json!(e),
        },
    };
    out
}
