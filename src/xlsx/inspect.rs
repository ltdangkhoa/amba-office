//! `spreadsheet_inspect`: a bounded structural summary of a workbook (what an agent needs
//! to plan `spreadsheet_edit` ops) and an optional cell preview of one range.

use std::collections::BTreeMap;

use crate::verifier::refs::{self, RefEdit};
use crate::verifier::xml;
use serde_json::{json, Value};

use super::{cells::find_cell, parse_range, rid_attr, shared, EResult, Workbook, WORKBOOK};

const MAX_FORMULA_RUNS: usize = 60;
const MAX_LIST: usize = 50;
/// Most cells one preview returns.
pub const MAX_PREVIEW_CELLS: usize = 500;

fn chart_summary(wb: &mut Workbook, part: &str) -> EResult<Value> {
    let d = wb.doc(part)?;
    let mut types = vec![];
    let mut series = vec![];
    if let Some(pa) = d.root.find_all("plotArea").first() {
        for ch in pa.els().filter(|e| e.local().ends_with("Chart")) {
            types.push(ch.local().trim_end_matches("Chart").to_string());
            for s in ch.els().filter(|e| e.local() == "ser") {
                let f = |n: &str| {
                    s.child(n)
                        .and_then(|x| x.find_all("f").first().map(|f| f.text()))
                        .unwrap_or_default()
                };
                series.push(json!({ "name": f("tx"), "categories": f("cat"), "values": f("val") }));
            }
        }
    }
    let title = d
        .root
        .child("chart")
        .and_then(|c| c.child("title"))
        .map(|t| t.find_all("t").iter().map(|x| x.text()).collect::<String>())
        .unwrap_or_default();
    let count = series.len();
    Ok(json!({ "types": types, "title": title, "series_count": count, "series": series }))
}

/// The anchors of a drawing part: each one's cell range (`E2:K16`, or the top-left cell of a
/// one-cell anchor) and, for a chart frame, its relationship id; pictures, shapes and groups
/// have none.
fn drawing_anchors(wb: &mut Workbook, part: &str) -> EResult<Vec<(String, Option<String>)>> {
    let d = wb.doc(part)?;
    let cell = |e: Option<&xml::El>| {
        let e = e?;
        let n = |tag: &str| e.child(tag)?.text().trim().parse::<u32>().ok();
        Some(super::cell_name(n("row")?, n("col")?))
    };
    let mut out = Vec::new();
    for a in d.root.els().filter(|e| e.local().ends_with("Anchor")) {
        let from = cell(a.child("from")).unwrap_or_else(|| "A1".into());
        let range = match cell(a.child("to")) {
            Some(to) => format!("{from}:{to}"),
            None => from,
        };
        let chart = a
            .find_all("graphicData")
            .into_iter()
            .filter(|g| g.get("uri").is_some_and(|u| u.ends_with("/chart")))
            .find_map(|g| g.els().next())
            .and_then(|c| {
                c.attrs
                    .iter()
                    .find(|(k, _)| k.ends_with(":id"))
                    .map(|(_, v)| v.clone())
            });
        out.push((range, chart));
    }
    Ok(out)
}

/// Runs of formulas down a column that are the same formula copied (translated) row by row.
fn formula_runs(sheet: &str, formulas: &BTreeMap<(u32, u32), String>) -> Vec<Value> {
    let mut by_col: BTreeMap<u32, Vec<(u32, &String)>> = BTreeMap::new();
    for ((r, c), f) in formulas {
        by_col.entry(*c).or_default().push((*r, f));
    }
    let mut out = vec![];
    for (col, cells) in by_col {
        let mut i = 0;
        while i < cells.len() {
            let (r0, f0) = cells[i];
            let mut j = i + 1;
            while j < cells.len()
                && cells[j].0 == cells[j - 1].0 + 1
                && *cells[j].1
                    == refs::edit_formula(
                        cells[j - 1].1,
                        &RefEdit::Translate { drow: 1, dcol: 0 },
                        None,
                    )
            {
                j += 1;
            }
            let r1 = cells[j - 1].0;
            let range = if r0 == r1 {
                super::cell_name(r0, col)
            } else {
                format!(
                    "{}:{}",
                    super::cell_name(r0, col),
                    super::cell_name(r1, col)
                )
            };
            out.push(json!({ "sheet": sheet, "range": range, "cells": j - i, "first_formula": format!("={f0}") }));
            i = j;
        }
    }
    out
}

pub(super) fn cell_value(c: &xml::El, sst: &[String]) -> Value {
    let v = c.child("v").map(|v| v.text()).unwrap_or_default();
    match c.get("t") {
        Some("s") => v
            .parse::<usize>()
            .ok()
            .and_then(|i| sst.get(i))
            .map(|s| json!(s))
            .unwrap_or(Value::Null),
        Some("b") => json!(v == "1"),
        Some("e") => json!(v),
        Some("str") => json!(v),
        Some("inlineStr") => json!(c.find_all("t").iter().map(|t| t.text()).collect::<String>()),
        _ if v.is_empty() => Value::Null,
        _ => v.parse::<f64>().map(|n| json!(n)).unwrap_or(json!(v)),
    }
}

impl Workbook {
    /// JSON summary of the workbook: `sheets`, `tables`, `defined_names`, `charts`,
    /// `pivot_tables`, `pivot_caches`, `formulas` (counts and formula runs) and `styles`.
    /// `preview` is `(sheet name, A1 range)`; when given, a `cells` field holds up to
    /// [`MAX_PREVIEW_CELLS`] cells of that range.
    pub fn inspect(&mut self, preview: Option<(&str, &str)>) -> EResult<Value> {
        let sst: Vec<String> = if self.has_part("xl/sharedStrings.xml") {
            self.doc("xl/sharedStrings.xml")?
                .root
                .els()
                .map(|si| si.find_all("t").iter().map(|t| t.text()).collect())
                .collect()
        } else {
            vec![]
        };
        let mut sheets_out = vec![];
        let mut tables = vec![];
        let mut charts = vec![];
        let mut runs = vec![];
        let (mut total_f, mut shared_f, mut array_f, mut uncached) =
            (0usize, 0usize, 0usize, 0usize);
        let mut used_xfs: BTreeMap<u32, usize> = BTreeMap::new();
        let sheet_list = self.sheets()?;
        for (idx, s) in sheet_list.iter().enumerate() {
            if s.part.is_empty() || !self.has_part(&s.part) {
                sheets_out.push(json!({ "name": s.name, "index": idx, "kind": "chartsheet" }));
                continue;
            }
            let d = self.doc(&s.part)?;
            let formulas: BTreeMap<(u32, u32), String> =
                shared::expanded_formulas(&d.root).into_iter().collect();
            let (mut rows, mut cells, mut max_r, mut max_c) = (0usize, 0usize, 0u32, 0u32);
            if let Some(sd) = d.root.child("sheetData") {
                for row in sd.els() {
                    rows += 1;
                    for c in row.els() {
                        cells += 1;
                        if let Some(p) = c.get("r").and_then(refs::parse_cell) {
                            max_r = max_r.max(p.row);
                            max_c = max_c.max(p.col);
                        }
                        *used_xfs
                            .entry(c.get("s").and_then(|x| x.parse().ok()).unwrap_or(0))
                            .or_default() += 1;
                        if let Some(f) = c.child("f") {
                            match f.get("t") {
                                Some("shared") => shared_f += 1,
                                Some("array") => array_f += 1,
                                _ => {}
                            }
                            if c.child("v").is_none() {
                                uncached += 1;
                            }
                        }
                    }
                }
            }
            total_f += formulas.len();
            let cf: Vec<String> = d
                .root
                .els()
                .filter(|e| e.local() == "conditionalFormatting")
                .filter_map(|e| e.get("sqref").map(String::from))
                .take(MAX_LIST)
                .collect();
            let dv: Vec<String> = d
                .root
                .child("dataValidations")
                .map(|x| {
                    x.els()
                        .filter_map(|e| e.get("sqref").map(String::from))
                        .take(MAX_LIST)
                        .collect()
                })
                .unwrap_or_default();
            let merges = d
                .root
                .child("mergeCells")
                .map(|m| m.els().count())
                .unwrap_or(0);
            let freeze = d
                .root
                .find_all("pane")
                .first()
                .and_then(|p| p.get("topLeftCell"))
                .map(String::from);
            let dims = d
                .root
                .child("dimension")
                .and_then(|x| x.get("ref"))
                .map(String::from);
            let has_drawing = d.root.child("drawing").and_then(rid_attr);
            runs.extend(formula_runs(&s.name, &formulas));
            let mut sheet_tables = vec![];
            let mut sheet_charts = 0;
            let mut sheet_shapes = 0;
            for rel in self.rels_of(&s.part)? {
                match rel.kind.as_str() {
                    "table" => {
                        let t = self.doc(&rel.target)?;
                        let name = t
                            .root
                            .get("displayName")
                            .or(t.root.get("name"))
                            .unwrap_or("")
                            .to_string();
                        let cols: Vec<String> = t
                            .root
                            .child("tableColumns")
                            .map(|c| {
                                c.els()
                                    .map(|x| x.get("name").unwrap_or("").to_string())
                                    .collect()
                            })
                            .unwrap_or_default();
                        tables.push(json!({ "name": name, "sheet": s.name, "ref": t.root.get("ref"), "columns": cols, "totals_row": t.root.get("totalsRowCount").is_some_and(|v| v != "0") }));
                        sheet_tables.push(name);
                    }
                    "drawing" if has_drawing.is_some() => {
                        let drawing_rels = self.rels_of(&rel.target)?;
                        let anchors = drawing_anchors(self, &rel.target)?;
                        sheet_shapes += anchors.iter().filter(|a| a.1.is_none()).count();
                        for crel in drawing_rels.iter().filter(|r| r.kind == "chart") {
                            let mut c = chart_summary(self, &crel.target)?;
                            c["sheet"] = json!(s.name);
                            if let Some((range, _)) =
                                anchors.iter().find(|a| a.1.as_deref() == Some(&crel.id))
                            {
                                c["anchor"] = json!(range);
                            }
                            if charts.len() < MAX_LIST {
                                charts.push(c);
                            }
                            sheet_charts += 1;
                        }
                    }
                    _ => {}
                }
            }
            sheets_out.push(json!({
                "name": s.name,
                "index": idx,
                "visible": !s.hidden,
                "dimension": dims,
                "used_range": if cells == 0 { Value::Null } else { json!(format!("A1:{}", super::cell_name(max_r, max_c))) },
                "rows_with_data": rows,
                "cells": cells,
                "formulas": formulas.len(),
                "merged_ranges": merges,
                "freeze_top_left": freeze,
                "tables": sheet_tables,
                "charts": sheet_charts,
                "shapes": sheet_shapes,
                "conditional_formats": cf,
                "data_validations": dv,
            }));
        }
        let mut names = vec![];
        let wbd = self.doc(WORKBOOK)?;
        if let Some(dn) = wbd.root.child("definedNames") {
            for e in dn.els().take(MAX_LIST * 2) {
                let scope = e
                    .get("localSheetId")
                    .and_then(|i| i.parse::<usize>().ok())
                    .and_then(|i| sheet_list.get(i))
                    .map(|s| s.name.clone());
                names.push(json!({ "name": e.get("name"), "sheet": scope, "refers_to": format!("={}", e.text()), "hidden": e.get("hidden") == Some("1") }));
            }
        }
        let mut caches = vec![];
        for rel in self
            .rels_of(WORKBOOK)?
            .into_iter()
            .filter(|r| r.kind == "pivotCacheDefinition")
        {
            let d = self.doc(&rel.target)?;
            if let Some(w) = d.root.find_all("worksheetSource").first() {
                caches.push(json!({ "source_sheet": w.get("sheet"), "source_ref": w.get("ref"), "source_name": w.get("name") }));
            }
        }
        // Each pivot names its source, fields, aggregations and layout (X2P-P1).
        let mut pivots = self.describe_pivots()?;
        pivots.extend(self.describe_legacy_pivots()?);
        let styles = self.styles_summary(&used_xfs)?;
        let omitted = runs.len().saturating_sub(MAX_FORMULA_RUNS);
        runs.truncate(MAX_FORMULA_RUNS);
        let mut out = json!({
            "sheets": sheets_out,
            "tables": tables,
            "defined_names": names,
            "charts": charts,
            "pivot_tables": pivots,
            "pivot_caches": caches,
            "formulas": {
                "total": total_f,
                "shared": shared_f,
                "array": array_f,
                "without_cached_value": uncached,
                "runs": runs,
                "runs_omitted": omitted,
            },
            "styles": styles,
        });
        if let Some((sheet, range)) = preview {
            out["cells"] = self.preview(sheet, range, &sst)?;
        }
        Ok(out)
    }

    fn styles_summary(&mut self, used: &BTreeMap<u32, usize>) -> EResult<Value> {
        if !self.has_part("xl/styles.xml") {
            return Ok(Value::Null);
        }
        let d = self.doc("xl/styles.xml")?;
        let count = |n: &str| d.root.child(n).map(|x| x.els().count()).unwrap_or(0);
        let (xfs, fonts, fills, borders) = (
            count("cellXfs"),
            count("fonts"),
            count("fills"),
            count("borders"),
        );
        let mut formats: BTreeMap<String, usize> = BTreeMap::new();
        for (xf, n) in used {
            *formats.entry(self.num_format_of(*xf)?).or_default() += n;
        }
        let mut fl: Vec<(String, usize)> = formats.into_iter().collect();
        fl.sort_by_key(|x| std::cmp::Reverse(x.1));
        fl.truncate(30);
        Ok(json!({
            "cell_formats": xfs,
            "fonts": fonts,
            "fills": fills,
            "borders": borders,
            "number_formats_in_use": fl.into_iter().map(|(f, n)| json!({ "format": f, "cells": n })).collect::<Vec<_>>(),
        }))
    }

    fn preview(&mut self, sheet: &str, range: &str, sst: &[String]) -> EResult<Value> {
        let name = self.sheet(sheet)?.name;
        let part = self.sheet_part(&name)?;
        let (a, b) = parse_range(&range.to_ascii_uppercase())?;
        let d = self.doc(&part)?;
        let formulas = shared::expanded_formulas(&d.root);
        let mut cells = vec![];
        let mut truncated = false;
        'outer: for r in a.row..=b.row {
            for c in a.col..=b.col {
                let Some(el) = find_cell(&d.root, r, c) else {
                    continue;
                };
                if cells.len() >= MAX_PREVIEW_CELLS {
                    truncated = true;
                    break 'outer;
                }
                cells.push((
                    r,
                    c,
                    cell_value(el, sst),
                    formulas.get(&(r, c)).cloned(),
                    el.get("s").and_then(|s| s.parse::<u32>().ok()).unwrap_or(0),
                ));
            }
        }
        let mut out = vec![];
        for (r, c, v, f, s) in cells {
            let fmt = self.num_format_of(s)?;
            let mut o = json!({ "ref": super::cell_name(r, c), "value": v });
            if let Some(f) = f {
                o["formula"] = json!(format!("={f}"));
            }
            if fmt != "General" {
                o["number_format"] = json!(fmt);
            }
            out.push(o);
        }
        Ok(json!({ "sheet": name, "range": range, "cells": out, "truncated": truncated }))
    }
}
