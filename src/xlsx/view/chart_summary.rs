//! What a chart on a sheet is set to, in the vocabulary of the chart edit ops
//! ([`crate::xlsx::chart_edit`]): its title, type, legend, axis titles and series ranges.
//! A host fills its chart prompts and ticks its type and legend menus from it, and every
//! field goes back into the op that sets it unchanged.

use serde::Serialize;

use crate::verifier::xml::{self, El};

/// Every plot group element of a plot area (the order `set_chart_series_range` counts
/// series in).
const ALL_GROUPS: &[&str] = &[
    "barChart",
    "bar3DChart",
    "lineChart",
    "line3DChart",
    "areaChart",
    "area3DChart",
    "pieChart",
    "pie3DChart",
    "doughnutChart",
    "ofPieChart",
    "scatterChart",
    "radarChart",
    "bubbleChart",
    "stockChart",
    "surfaceChart",
    "surface3DChart",
];

const AXES: &[&str] = &["catAx", "valAx", "dateAx", "serAx"];

/// The `type` of a chart [`crate::xlsx::chart_edit::CHART_TYPES`] has no name for: a combo
/// (more than one plot group), a 3-D chart, bubble, stock, surface, radar, bar of pie.
pub const OTHER_CHART_TYPE: &str = "other";

/// A chart's title, type, legend, axis titles and series, each in the form the chart edit
/// op that sets it takes (`set_chart_title`, `set_chart_type`, `set_chart_legend`,
/// `set_axis_title`, `set_chart_series_range`). JSON (camelCase):
/// `{"title", "type", "legend", "axisTitles": {"category", "value"},
/// "series": [{"name", "nameRef", "categories", "values"}]}`.
#[non_exhaustive]
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChartSummary {
    /// The title the chart shows (an automatic title is the single series' name, else
    /// `Chart Title`, as drawn); `None` without one.
    pub title: Option<String>,
    /// One of [`crate::xlsx::chart_edit::CHART_TYPES`], [`OTHER_CHART_TYPE`] for a chart
    /// those do not name, `None` for a chart with no plot.
    #[serde(rename = "type")]
    pub kind: Option<String>,
    /// `right`, `left`, `top`, `bottom` or `top_right` (what `set_chart_legend` takes);
    /// `None` when the chart has no legend.
    pub legend: Option<String>,
    /// The titles of the category and value axes.
    pub axis_titles: ChartAxisTitles,
    /// One entry per series, in plot order (the `series` index `set_chart_series_range`
    /// takes).
    pub series: Vec<ChartSeriesSummary>,
}

/// The titles of a chart's primary axes, keyed as `set_axis_title` names them (`category`,
/// `value`); `None` for an axis without a title or a chart without that axis. A title
/// element without text is `Axis Title`, as drawn.
#[non_exhaustive]
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChartAxisTitles {
    /// The category axis (a scatter chart's X axis).
    pub category: Option<String>,
    /// The value axis (a scatter chart's Y axis).
    pub value: Option<String>,
}

/// One series of a chart. The references are the part's formulas as written
/// (`'Sheet 1'!$B$2:$B$5`), the form `set_chart_series_range` takes; `None` for data typed
/// into the chart rather than read from cells.
#[non_exhaustive]
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChartSeriesSummary {
    /// The series' name as shown (its cached cell text for a reference); `None` without one.
    pub name: Option<String>,
    /// The cell the name reads, when it reads one. Send it as the op's `name` to keep the
    /// link (a name with `!` is a reference), else `name`.
    pub name_ref: Option<String>,
    /// The categories (a scatter series' X values).
    pub categories: Option<String>,
    /// The values (a scatter series' Y values).
    pub values: Option<String>,
}

impl ChartSummary {
    /// The summary of a chart part (`xl/charts/chartN.xml`); `None` when it is not a chart.
    pub fn from_xml(bytes: &[u8]) -> Option<ChartSummary> {
        let doc = xml::parse(bytes).ok()?;
        if doc.root.local() != "chartSpace" {
            return None;
        }
        let chart = doc.root.child("chart")?;
        let plot = chart.child("plotArea");
        let groups: Vec<&El> = plot
            .map(|p| {
                p.els()
                    .filter(|e| ALL_GROUPS.contains(&e.local()))
                    .collect()
            })
            .unwrap_or_default();
        let series: Vec<ChartSeriesSummary> = groups
            .iter()
            .flat_map(|g| g.els().filter(|e| e.local() == "ser"))
            .map(series_of)
            .collect();
        let title = match chart.child("title") {
            Some(t) => Some(title_text(t).unwrap_or_else(|| match series.as_slice() {
                [one] => one.name.clone().unwrap_or_default(),
                _ => "Chart Title".into(),
            })),
            None if !flag(chart, "autoTitleDeleted") && series.len() == 1 => series[0].name.clone(),
            None => None,
        }
        .filter(|t| !t.is_empty());
        Some(ChartSummary {
            title,
            kind: type_of(&groups).map(str::to_string),
            legend: chart.child("legend").map(|l| {
                let pos = l.child("legendPos").and_then(|p| p.get("val"));
                legend_word(pos.unwrap_or("r")).to_string()
            }),
            axis_titles: plot.map(axis_titles).unwrap_or_default(),
            series,
        })
    }
}

/// A `CT_Boolean` child of `parent`: present with `val` absent, `1` or `true`.
fn flag(parent: &El, name: &str) -> bool {
    parent
        .child(name)
        .is_some_and(|e| matches!(e.get("val"), None | Some("1" | "true")))
}

/// `c:legendPos` in the words `set_chart_legend` takes.
fn legend_word(pos: &str) -> &'static str {
    match pos {
        "l" => "left",
        "t" => "top",
        "b" => "bottom",
        "tr" => "top_right",
        _ => "right",
    }
}

/// The text of a `c:title` (rich text paragraphs joined by spaces, or a reference's cached
/// text); `None` when it has none.
fn title_text(title: &El) -> Option<String> {
    let tx = title.child("tx")?;
    let joined = |els: Vec<&El>| -> String {
        els.iter()
            .map(|t| t.text())
            .collect::<Vec<_>>()
            .join("")
            .trim()
            .to_string()
    };
    let text = match tx.child("rich") {
        Some(r) => r
            .find_all("p")
            .into_iter()
            .map(|p| joined(p.find_all("t")))
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" "),
        None => joined(tx.find_all("v")),
    };
    Some(text).filter(|t| !t.is_empty())
}

/// The formula of a data source (`c:cat`, `c:val`, `c:tx`, …): its `numRef`, `strRef` or
/// `multiLvlStrRef` `c:f`.
fn formula(source: &El) -> Option<String> {
    source
        .els()
        .find(|e| matches!(e.local(), "numRef" | "strRef" | "multiLvlStrRef"))
        .and_then(|r| r.child("f"))
        .map(|f| f.text().trim().to_string())
        .filter(|f| !f.is_empty())
}

fn series_of(ser: &El) -> ChartSeriesSummary {
    let tx = ser.child("tx");
    let name_ref = tx.and_then(formula);
    let name = tx
        .map(|t| {
            t.find_all("v")
                .into_iter()
                .map(|v| v.text())
                .collect::<Vec<_>>()
                .join(" ")
                .trim()
                .to_string()
        })
        .filter(|n| !n.is_empty());
    let pick = |tags: [&str; 2]| tags.iter().find_map(|t| ser.child(t)).and_then(formula);
    ChartSeriesSummary {
        name,
        name_ref,
        categories: pick(["cat", "xVal"]),
        values: pick(["val", "yVal"]),
    }
}

/// The [`crate::xlsx::chart_edit::CHART_TYPES`] name of a plot made of `groups`.
fn type_of(groups: &[&El]) -> Option<&'static str> {
    let g = match groups {
        [] => return None,
        [g] => *g,
        _ => return Some(OTHER_CHART_TYPE),
    };
    let val = |name: &str| g.child(name).and_then(|e| e.get("val"));
    let suffix = |grouping: Option<&str>| match grouping {
        Some("stacked") => Some("_stacked"),
        Some("percentStacked") => Some("_percent"),
        Some("standard" | "clustered") | None => Some(""),
        Some(_) => None,
    };
    let (base, grouping) = match g.local() {
        "barChart" => (
            if val("barDir") == Some("bar") {
                "bar"
            } else {
                "column"
            },
            val("grouping"),
        ),
        "lineChart" => ("line", val("grouping")),
        "areaChart" => ("area", val("grouping")),
        "pieChart" => return Some("pie"),
        "doughnutChart" => return Some("doughnut"),
        "scatterChart" => return Some("scatter"),
        _ => return Some(OTHER_CHART_TYPE),
    };
    let Some(suffix) = suffix(grouping) else {
        return Some(OTHER_CHART_TYPE);
    };
    let name = format!("{base}{suffix}");
    Some(
        crate::xlsx::chart_edit::CHART_TYPES
            .iter()
            .copied()
            .find(|t| *t == name)
            .unwrap_or(OTHER_CHART_TYPE),
    )
}

/// The titles of the primary axis pair (the first plot group's), found the way
/// `set_axis_title` finds them.
fn axis_titles(plot: &El) -> ChartAxisTitles {
    let scatter = plot.child("scatterChart").is_some() || plot.child("bubbleChart").is_some();
    let ids: Vec<&str> = plot
        .els()
        .find(|g| ALL_GROUPS.contains(&g.local()) && g.child("axId").is_some())
        .map(|g| {
            g.els()
                .filter(|e| e.local() == "axId")
                .filter_map(|e| e.get("val"))
                .collect()
        })
        .unwrap_or_default();
    fn id_of(ax: &El) -> Option<&str> {
        ax.child("axId").and_then(|e| e.get("val"))
    }
    let pair: Vec<&El> = plot
        .els()
        .filter(|e| AXES.contains(&e.local()) && id_of(e).is_some_and(|id| ids.contains(&id)))
        .collect();
    let title = |category: bool| {
        let ax = pair.iter().find(|ax| {
            if scatter {
                (id_of(ax) == ids.first().copied()) == category
            } else {
                (ax.local() != "valAx") == category
            }
        })?;
        let t = ax.child("title")?;
        Some(title_text(t).unwrap_or_else(|| "Axis Title".into()))
    };
    ChartAxisTitles {
        category: title(true),
        value: title(false),
    }
}
