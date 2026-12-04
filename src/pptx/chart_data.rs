//! Chart data edits on a slide: the chart part (via `chart`) and its embedded workbook,
//! written through the xlsx engine (`set_cells`), with the workbook's Excel table (which
//! PowerPoint's "Edit Data" uses) resized to the new data block.

use std::collections::BTreeMap;

use crate::verifier::xml::{self, El, Node};
use serde_json::{json, Value};

use super::chart::{self, CellPlan, CellVal, SeriesIn};
use super::{Deck, EResult};
use crate::opc::rid_attr;
use crate::xlsx::ops::{apply_ops, parse_ops};
use crate::xlsx::{cell_name, parse_range, Workbook};

/// Chart part referenced by a chart graphic frame on `slide_part`.
pub fn chart_part(deck: &mut Deck, slide_part: &str, frame: &El) -> EResult<String> {
    let c = frame
        .find_all("chart")
        .into_iter()
        .find(|e| rid_attr(e).is_some())
        .ok_or("this shape is not a chart")?;
    let rid = rid_attr(c).unwrap_or_default();
    deck.rels_of(slide_part)?
        .into_iter()
        .find(|r| r.id == rid && !r.external)
        .map(|r| r.target)
        .ok_or_else(|| "the chart's part is missing".into())
}

/// The embedded workbook of a chart, if it has one inside the package.
pub fn embedding(deck: &mut Deck, chart: &str) -> EResult<Option<String>> {
    Ok(deck
        .rels_of(chart)?
        .into_iter()
        .find(|r| {
            r.kind == "package" && !r.external && r.target.to_ascii_lowercase().ends_with(".xlsx")
        })
        .map(|r| r.target))
}

/// Applies a cell plan to a workbook through engine A and resizes its Excel tables.
pub fn apply_plan(bytes: Vec<u8>, plan: &CellPlan) -> EResult<Vec<u8>> {
    let mut by_sheet: BTreeMap<String, Vec<Value>> = BTreeMap::new();
    for (s, r, c, v) in &plan.cells {
        let value = match v {
            CellVal::Text(t) => json!(t),
            CellVal::Num(n) => json!(n),
            CellVal::Clear => Value::Null,
        };
        by_sheet
            .entry(s.clone())
            .or_default()
            .push(json!({ "ref": cell_name(*r, *c), "value": value }));
    }
    if by_sheet.is_empty() {
        return Ok(bytes);
    }
    let ops: Vec<Value> = by_sheet
        .iter()
        .map(|(s, cells)| json!({ "op": "set_cells", "sheet": s, "cells": cells }))
        .collect();
    let mut wb = Workbook::open(bytes).map_err(|e| format!("embedded workbook: {e}"))?;
    let ops = parse_ops(&Value::Array(ops))?;
    apply_ops(&mut wb, &ops).map_err(|e| format!("embedded workbook: {e}"))?;
    for sheet in by_sheet.keys() {
        resize_tables(&mut wb, sheet, plan)?;
    }
    wb.save()
}

/// Excel tables starting at the data block's top-left take the block's new extent; their
/// column names follow the header cells (series names).
fn resize_tables(wb: &mut Workbook, sheet: &str, plan: &CellPlan) -> EResult<()> {
    let filled: Vec<(u32, u32, &CellVal)> = plan
        .cells
        .iter()
        .filter(|(s, _, _, v)| s == sheet && *v != CellVal::Clear)
        .map(|(_, r, c, v)| (*r, *c, v))
        .collect();
    if filled.is_empty() {
        return Ok(());
    }
    let r_max = filled.iter().map(|x| x.0).max().unwrap_or(1);
    let c_max = filled.iter().map(|x| x.1).max().unwrap_or(1);
    let part = wb.sheet(sheet)?.part;
    for rel in wb.rels_of(&part)?.into_iter().filter(|r| r.kind == "table") {
        let d = wb.doc(&rel.target)?;
        let Some(old) = d.root.get("ref").map(String::from) else {
            continue;
        };
        let Ok((a, b)) = parse_range(&old) else {
            continue;
        };
        let rb = filled.iter().map(|x| x.0).min().unwrap_or(1);
        let cb = filled.iter().map(|x| x.1).min().unwrap_or(1);
        if !(a.row <= r_max && b.row >= rb && a.col <= c_max && b.col >= cb) {
            continue;
        }
        let new_ref = format!(
            "{}:{}",
            cell_name(a.row, a.col),
            cell_name(r_max.max(a.row + 1), c_max.max(a.col))
        );
        d.root.set("ref", &new_ref);
        if let Some(af) = d.root.child_mut("autoFilter") {
            af.set("ref", &new_ref);
        }
        let ncols = (c_max.max(a.col) - a.col + 1) as usize;
        let header = |c: u32| {
            filled
                .iter()
                .find(|x| x.0 == a.row && x.1 == c)
                .map(|x| match x.2 {
                    CellVal::Text(t) => t.clone(),
                    CellVal::Num(n) => crate::xlsx::fmt_num(*n),
                    CellVal::Clear => String::new(),
                })
        };
        let prefix = d
            .root
            .name
            .split(':')
            .next()
            .filter(|_| d.root.name.contains(':'))
            .map(|p| format!("{p}:"))
            .unwrap_or_default();
        let cols = d
            .root
            .child_mut("tableColumns")
            .ok_or("embedded table without columns")?;
        let mut existing: Vec<El> = cols
            .els()
            .filter(|e| e.local() == "tableColumn")
            .cloned()
            .collect();
        existing.truncate(ncols);
        let mut next_id = existing
            .iter()
            .filter_map(|e| e.get("id").and_then(|v| v.parse::<u32>().ok()))
            .max()
            .unwrap_or(0)
            + 1;
        while existing.len() < ncols {
            existing.push(
                El::new(&format!("{prefix}tableColumn"))
                    .with_attr("id", &next_id.to_string())
                    .with_attr("name", ""),
            );
            next_id += 1;
        }
        let mut used = std::collections::BTreeSet::new();
        for (k, col) in existing.iter_mut().enumerate() {
            let mut name = header(a.col + k as u32)
                .unwrap_or_else(|| col.get("name").unwrap_or("").to_string());
            if name.is_empty() {
                name = format!("Column{}", k + 1);
            }
            let base = name.clone();
            let mut n = 2;
            while !used.insert(name.to_lowercase()) {
                name = format!("{base}{n}");
                n += 1;
            }
            col.set("name", &name);
        }
        cols.set("count", &ncols.to_string());
        cols.children = existing.into_iter().map(Node::El).collect();
        wb.touch(&rel.target);
    }
    Ok(())
}

impl Deck {
    /// Sets the data labels of every series of the chart in `frame`; returns the chart part.
    pub fn set_chart_labels(
        &mut self,
        slide_part: &str,
        frame: &El,
        spec: &super::chart_labels::LabelSpec,
    ) -> EResult<String> {
        let part = chart_part(self, slide_part, frame)?;
        let d = self.doc(&part)?;
        super::chart_labels::set_labels(&mut d.root, spec)?;
        self.touch(&part);
        Ok(part)
    }

    /// Replaces the data of the chart in `frame` on `slide_part`. Returns the chart part
    /// and its embedded workbook (both rewritten).
    pub fn set_chart_data(
        &mut self,
        slide_part: &str,
        frame: &El,
        categories: Option<&[String]>,
        series: &[SeriesIn],
        remove_others: bool,
        title: Option<&str>,
    ) -> EResult<(String, Option<String>)> {
        let part = chart_part(self, slide_part, frame)?;
        let mut d = self.doc(&part)?.clone();
        let plan = if series.is_empty() && categories.is_none() {
            CellPlan::default()
        } else {
            chart::set_data(&mut d.root, categories, series, remove_others)?
        };
        if let Some(t) = title {
            chart::set_title(&mut d.root, t);
        }
        let emb = embedding(self, &part)?;
        if let Some(e) = &emb {
            let bytes = self.read_raw(e)?;
            let out = apply_plan(bytes, &plan)?;
            self.put_raw(e, out);
        }
        if let Some(ext) = d.root.child_mut("externalData") {
            if let Some(a) = ext.child_mut("autoUpdate") {
                a.set("val", "0");
            }
        }
        self.put_doc(
            &part,
            xml::Doc {
                decl: d.decl,
                root: d.root,
            },
        );
        Ok((part, emb))
    }
}
