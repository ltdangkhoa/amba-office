//! Chart data labels (`c:dLbls` on every series): which values to show, position and
//! number format; positions are checked against what each chart type accepts.

use crate::verifier::xml::{El, Node};
use serde::Deserialize;

use super::chart::plot_charts;
use super::EResult;

/// Data label settings for every series of a chart (`set_data_labels`). Each `show_*`
/// field: `None` keeps the current setting (off when the series had no labels).
#[derive(Debug, Clone, Default, Deserialize)]
pub struct LabelSpec {
    /// Show the value.
    #[serde(default)]
    pub show_value: Option<bool>,
    /// Show the category name.
    #[serde(default)]
    pub show_category: Option<bool>,
    /// Show the series name.
    #[serde(default)]
    pub show_series: Option<bool>,
    /// Show the percentage (pie and doughnut charts).
    #[serde(default)]
    pub show_percent: Option<bool>,
    /// Show the legend key next to the label.
    #[serde(default)]
    pub show_legend_key: Option<bool>,
    /// `outEnd`, `inEnd`, `ctr`, `inBase`, `bestFit`, `t`, `b`, `l`, `r`.
    #[serde(default)]
    pub position: Option<String>,
    /// Excel number format, e.g. `0.0` or `0%`.
    #[serde(default)]
    pub number_format: Option<String>,
    /// Remove the labels.
    #[serde(default)]
    pub delete: bool,
}

type Getter = fn(&LabelSpec) -> Option<bool>;

const SHOW: &[(&str, Getter)] = &[
    ("showLegendKey", |s| s.show_legend_key),
    ("showVal", |s| s.show_value),
    ("showCatName", |s| s.show_category),
    ("showSerName", |s| s.show_series),
    ("showPercent", |s| s.show_percent),
    ("showBubbleSize", |_| None),
];

fn allowed_positions(plot: &El) -> &'static [&'static str] {
    let stacked = plot
        .child("grouping")
        .and_then(|g| g.get("val"))
        .is_some_and(|v| v.contains("tacked"));
    match plot.local() {
        "barChart" if stacked => &["ctr", "inEnd", "inBase"],
        "barChart" => &["ctr", "inEnd", "inBase", "outEnd"],
        "lineChart" | "scatterChart" => &["ctr", "l", "r", "t", "b"],
        "pieChart" => &["bestFit", "ctr", "inEnd", "outEnd"],
        _ => &[],
    }
}

fn prefix_of(e: &El) -> String {
    e.name
        .split_once(':')
        .map(|(p, _)| format!("{p}:"))
        .unwrap_or_default()
}

fn build(old: Option<&El>, spec: &LabelSpec, p: &str) -> El {
    let mut d = El::new(&format!("{p}dLbls"));
    let keep = |name: &str| old.and_then(|o| o.child(name)).cloned();
    if let Some(o) = old {
        for c in o.els().filter(|c| c.local() == "dLbl") {
            d.children.push(Node::El(c.clone()));
        }
    }
    if spec.delete {
        d.children.push(Node::El(
            El::new(&format!("{p}delete")).with_attr("val", "1"),
        ));
        return d;
    }
    match &spec.number_format {
        Some(f) => d.children.push(Node::El(
            El::new(&format!("{p}numFmt"))
                .with_attr("formatCode", f)
                .with_attr("sourceLinked", "0"),
        )),
        None => {
            if let Some(n) = keep("numFmt") {
                d.children.push(Node::El(n));
            }
        }
    }
    for k in ["spPr", "txPr"] {
        if let Some(e) = keep(k) {
            d.children.push(Node::El(e));
        }
    }
    match &spec.position {
        Some(pos) => d.children.push(Node::El(
            El::new(&format!("{p}dLblPos")).with_attr("val", pos),
        )),
        None => {
            if let Some(e) = keep("dLblPos") {
                d.children.push(Node::El(e));
            }
        }
    }
    for (name, get) in SHOW {
        let v = get(spec)
            .map(|b| if b { "1" } else { "0" }.to_string())
            .or_else(|| keep(name).map(|e| e.get("val").unwrap_or("1").to_string()))
            .unwrap_or_else(|| "0".into());
        d.children.push(Node::El(
            El::new(&format!("{p}{name}")).with_attr("val", &v),
        ));
    }
    for k in ["separator", "showLeaderLines", "leaderLines", "extLst"] {
        if let Some(e) = keep(k) {
            d.children.push(Node::El(e));
        }
    }
    d
}

/// Elements that follow `c:dLbls` inside a series (schema order).
const AFTER_DLBLS: &[&str] = &[
    "trendline",
    "errBars",
    "cat",
    "val",
    "xVal",
    "yVal",
    "shape",
    "smooth",
    "bubbleSize",
    "bubble3D",
    "extLst",
];

/// Rewrites `c:dLbls` of every series; returns the number of series. Errors when a
/// position is not valid for a plot type or the chart has no series.
pub fn set_labels(root: &mut El, spec: &LabelSpec) -> EResult<usize> {
    if let Some(pos) = &spec.position {
        for pc in plot_charts(root) {
            let ok = allowed_positions(pc);
            if !ok.contains(&pos.as_str()) {
                return Err(format!(
                    "label position '{pos}' is not available for {}{}",
                    pc.local(),
                    if ok.is_empty() {
                        String::new()
                    } else {
                        format!(" (use {})", ok.join(", "))
                    }
                ));
            }
        }
    }
    let plot = root
        .child_mut("chart")
        .and_then(|c| c.child_mut("plotArea"))
        .ok_or("chart has no plot area")?;
    let mut n = 0;
    for pc in plot.els_mut().filter(|e| e.local().ends_with("Chart")) {
        for ser in pc.els_mut().filter(|e| e.local() == "ser") {
            let p = prefix_of(ser);
            let old = ser.child("dLbls").cloned();
            ser.children
                .retain(|c| !matches!(c, Node::El(e) if e.local() == "dLbls"));
            let new = build(old.as_ref(), spec, &p);
            let at = ser
                .children
                .iter()
                .position(|c| matches!(c, Node::El(e) if AFTER_DLBLS.contains(&e.local())))
                .unwrap_or(ser.children.len());
            ser.children.insert(at, Node::El(new));
            n += 1;
        }
    }
    if n == 0 {
        return Err("the chart has no series".into());
    }
    Ok(n)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::verifier::xml;

    #[test]
    fn labels_go_before_cat_and_positions_are_checked() {
        let x = r#"<c:chartSpace xmlns:c="c"><c:chart><c:plotArea><c:barChart><c:barDir val="col"/><c:grouping val="clustered"/><c:ser><c:idx val="0"/><c:cat/><c:val/></c:ser></c:barChart></c:plotArea></c:chart></c:chartSpace>"#;
        let mut root = xml::parse(x.as_bytes()).unwrap().root;
        let spec = LabelSpec {
            show_value: Some(true),
            position: Some("outEnd".into()),
            number_format: Some("0.0".into()),
            ..Default::default()
        };
        assert_eq!(set_labels(&mut root, &spec).unwrap(), 1);
        let ser = root.find_all("ser")[0].clone();
        let names: Vec<&str> = ser.els().map(|e| e.local()).collect();
        assert_eq!(names, vec!["idx", "dLbls", "cat", "val"]);
        let d = ser.child("dLbls").unwrap();
        assert_eq!(d.child("showVal").unwrap().get("val"), Some("1"));
        assert_eq!(d.child("numFmt").unwrap().get("formatCode"), Some("0.0"));
        let bad = LabelSpec {
            position: Some("t".into()),
            ..Default::default()
        };
        assert!(set_labels(&mut root, &bad).is_err());
    }
}
