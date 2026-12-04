//! Chart part model shared by the pptx verifier (TASK-460): every series (name, categories,
//! values and their sheet refs), the *effective* data-label settings per series (group-level
//! `c:dLbls` overridden by series-level `c:dLbls`) and a canonical remainder, so an edit of
//! one series or of the labels can be checked without hiding any other chart change.

use std::collections::BTreeMap;

use serde::Serialize;

use crate::verifier::xml::{self, Doc, El, Node};

#[derive(Clone, Debug, Serialize, PartialEq, Default)]
pub struct ChartSeries {
    pub name: String,
    pub name_ref: String,
    pub cats: Vec<String>,
    pub cat_ref: String,
    pub vals: Vec<String>,
    pub val_ref: String,
    /// Effective data-label settings (`showVal` -> "1", `dLblPos` -> "outEnd", `numFmt` -> code).
    pub labels: BTreeMap<String, String>,
    /// Canonical series XML without tx/cat/val/dLbls (fill, markers, order, ...).
    pub fmt: String,
}

#[derive(Clone, Debug, Serialize, PartialEq, Default)]
pub struct ChartModel {
    pub types: Vec<String>,
    pub series: Vec<ChartSeries>,
    /// Canonical chart XML with every `c:ser` and `c:dLbls` removed (axes, legend, title, style).
    pub other: String,
    /// Embedded workbook part (`ppt/embeddings/…xlsx`), when the chart has one.
    pub workbook: Option<String>,
}

/// Numbers compare by value ("2.0" == "2"), text as is.
pub fn norm_num(s: &str) -> String {
    match s.trim().parse::<f64>() {
        Ok(f) if s.trim().chars().any(|c| c.is_ascii_digit()) => format!("{f}"),
        _ => s.to_string(),
    }
}

fn pts(e: Option<&El>) -> (String, Vec<String>) {
    let Some(e) = e else {
        return (String::new(), vec![]);
    };
    let f = e
        .find_all("f")
        .first()
        .map(|f| f.text())
        .unwrap_or_default();
    let mut v: Vec<(usize, String)> = e
        .find_all("pt")
        .iter()
        .map(|p| {
            (
                p.get("idx").and_then(|i| i.parse().ok()).unwrap_or(0),
                p.child("v")
                    .map(|v| norm_num(&v.text()))
                    .unwrap_or_default(),
            )
        })
        .collect();
    v.sort_by_key(|x| x.0);
    // A literal or cache without points (`c:v` directly under `c:tx`)
    if v.is_empty() {
        if let Some(x) = e.child("v") {
            return (f, vec![x.text()]);
        }
    }
    (f, v.into_iter().map(|x| x.1).collect())
}

fn labels(d: Option<&El>, into: &mut BTreeMap<String, String>) {
    let Some(d) = d else { return };
    for c in d.els() {
        match c.local() {
            "dLbl" | "spPr" | "txPr" | "extLst" | "separator" => {}
            "numFmt" => {
                into.insert(
                    "numFmt".into(),
                    c.get("formatCode").unwrap_or("").to_string(),
                );
            }
            "delete" => {
                if c.get("val").unwrap_or("1") != "0" {
                    into.insert("delete".into(), "1".into());
                }
            }
            other => {
                into.insert(
                    other.to_string(),
                    c.get("val")
                        .unwrap_or("1")
                        .replace("true", "1")
                        .replace("false", "0"),
                );
            }
        }
    }
}

fn strip(e: &mut El, names: &[&str]) {
    e.children
        .retain(|n| !matches!(n, Node::El(c) if names.contains(&c.local())));
    for c in e.els_mut() {
        strip(c, names);
    }
}

pub fn load_chart(doc: &Doc, workbook: Option<String>) -> ChartModel {
    let mut m = ChartModel {
        workbook,
        ..Default::default()
    };
    if let Some(pa) = doc.root.find_all("plotArea").first() {
        for g in pa.els().filter(|e| e.local().ends_with("Chart")) {
            m.types.push(g.local().to_string());
            let mut group = BTreeMap::new();
            labels(g.child("dLbls"), &mut group);
            for s in g.els().filter(|e| e.local() == "ser") {
                let (name_ref, name) = pts(s.child("tx"));
                let (cat_ref, cats) = pts(s.child("cat").or_else(|| s.child("xVal")));
                let (val_ref, vals) = pts(s.child("val").or_else(|| s.child("yVal")));
                let mut l = group.clone();
                labels(s.child("dLbls"), &mut l);
                let mut f = s.clone();
                f.children
                    .retain(|n| !matches!(n, Node::El(c) if matches!(c.local(), "tx" | "cat" | "val" | "xVal" | "yVal" | "dLbls")));
                m.series.push(ChartSeries {
                    name: name.join(""),
                    name_ref,
                    cats,
                    cat_ref,
                    vals,
                    val_ref,
                    labels: l,
                    fmt: crate::verifier::model_doc::props(Some(&f)),
                });
            }
        }
    }
    let mut rest = doc.clone();
    strip(&mut rest.root, &["ser", "dLbls"]);
    m.other = xml::canonical(&rest);
    m
}
