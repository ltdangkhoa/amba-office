//! Edits of a chart already on a worksheet (the owner's chart tools): its title, its type,
//! one series' ranges, its legend and an axis title. The chart is named by its sheet and the
//! index of its anchor in the sheet's drawing part (`SheetChart::anchor`, the index
//! `move_drawing` takes). Each op rewrites the chart part in place and keeps what it does not
//! change (colours, labels, number formats). New references get their caches from the stored
//! cells, so every reader draws the change without recalculating.

use crate::verifier::xml::{self, El, Node};

use super::scope::{EditScope, Obj};
use super::{EResult, Workbook};

/// The chart families `set_chart_type` writes (JSON `type`).
pub const CHART_TYPES: &[&str] = &[
    "column",
    "column_stacked",
    "column_percent",
    "bar",
    "bar_stacked",
    "bar_percent",
    "line",
    "line_stacked",
    "line_percent",
    "area",
    "area_stacked",
    "area_percent",
    "pie",
    "doughnut",
    "scatter",
];

/// Plot groups whose series `set_chart_type` can carry over.
const GROUPS: &[&str] = &[
    "barChart",
    "bar3DChart",
    "lineChart",
    "line3DChart",
    "areaChart",
    "area3DChart",
    "pieChart",
    "pie3DChart",
    "doughnutChart",
    "scatterChart",
    "radarChart",
];

/// Every plot group element of a plot area.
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

const NS_C: &str = "http://schemas.openxmlformats.org/drawingml/2006/chart";
const NS_A: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";

/// Legend positions (`c:legendPos`), with the words the op also takes.
fn legend_pos(p: &str) -> Option<&'static str> {
    Some(match p.trim().to_ascii_lowercase().as_str() {
        "r" | "right" => "r",
        "l" | "left" => "l",
        "t" | "top" => "t",
        "b" | "bottom" => "b",
        "tr" | "top_right" | "topright" | "corner" => "tr",
        _ => return None,
    })
}

fn esc(s: &str) -> String {
    crate::xml_chars::clean(s)
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// The prefixes (`c:`, `a:`, or empty) a chart part uses for the chart and DrawingML
/// namespaces; the DrawingML one is declared on the root when the part has none.
struct Prefixes {
    c: String,
    a: String,
}

fn prefixes(root: &mut El) -> Prefixes {
    let c = root
        .name
        .split_once(':')
        .map(|(p, _)| format!("{p}:"))
        .unwrap_or_default();
    let declared = root.attrs.iter().find_map(|(k, v)| {
        (v == NS_A).then(|| match k.strip_prefix("xmlns:") {
            Some(p) => format!("{p}:"),
            None => String::new(),
        })
    });
    let a = match declared {
        Some(a) => a,
        None => {
            root.set("xmlns:a", NS_A);
            "a:".into()
        }
    };
    Prefixes { c, a }
}

impl Prefixes {
    /// Elements from `xml` written with `c:` and `a:` prefixes, in the part's prefixes.
    fn frag(&self, xml: &str) -> EResult<Vec<El>> {
        let fix = |s: &str, from: &str, to: &str| {
            s.replace(&format!("<{from}"), &format!("<{to}"))
                .replace(&format!("</{from}"), &format!("</{to}"))
        };
        let mut body = xml.replace("<c:", "<\u{1}").replace("</c:", "</\u{1}");
        body = fix(&body, "a:", &self.a);
        body = fix(&body, "\u{1}", &self.c);
        let wrapped = format!(r#"<w xmlns:c="{NS_C}" xmlns:a="{NS_A}" xmlns="{NS_C}">{body}</w>"#);
        let doc = xml::parse(wrapped.as_bytes())?;
        Ok(doc.root.els().cloned().collect())
    }

    fn one(&self, xml: &str) -> EResult<El> {
        self.frag(xml)?
            .into_iter()
            .next()
            .ok_or_else(|| "empty chart fragment".to_string())
    }

    fn el(&self, local: &str) -> El {
        El::new(&format!("{}{local}", self.c))
    }

    fn val(&self, local: &str, v: &str) -> El {
        self.el(local).with_attr("val", v)
    }
}

/// The position of the first child of `parent` whose local name is in `after` (counting
/// from the end): the new child goes after the last such one, else first.
fn insert_after(parent: &mut El, child: El, after: &[&str]) {
    let at = parent
        .children
        .iter()
        .rposition(|n| matches!(n, Node::El(e) if after.contains(&e.local())))
        .map_or(0, |i| i + 1);
    parent.children.insert(at, Node::El(child));
}

fn remove_children(parent: &mut El, names: &[&str]) {
    parent
        .children
        .retain(|n| !matches!(n, Node::El(e) if names.contains(&e.local())));
}

/// A rich-text title (`c:title`) with `text`, keeping the run and paragraph properties of
/// `old` when it had rich text.
fn title_el(p: &Prefixes, text: &str, old: Option<&El>, size: u32) -> EResult<El> {
    let rich = old
        .and_then(|t| t.child("tx"))
        .and_then(|t| t.child("rich"));
    let mut title = p.one(&format!(
        r#"<c:title><c:tx><c:rich><a:bodyPr/><a:lstStyle/><a:p><a:pPr><a:defRPr sz="{size}" b="1"/></a:pPr><a:r><a:rPr lang="en-US"/><a:t>{}</a:t></a:r></a:p></c:rich></c:tx><c:overlay val="0"/></c:title>"#,
        esc(text)
    ))?;
    if let Some(rich) = rich {
        // Keep the old body, list style and the first paragraph's and run's properties.
        let mut kept = rich.clone();
        let para = rich.child("p");
        let ppr = para.and_then(|p| p.child("pPr")).cloned();
        let rpr = para
            .and_then(|p| p.els().find(|e| e.local() == "r"))
            .and_then(|r| r.child("rPr"))
            .cloned();
        kept.children
            .retain(|n| !matches!(n, Node::El(e) if e.local() == "p"));
        let mut new_p = El::new(&format!("{}p", p.a));
        if let Some(ppr) = ppr {
            new_p.children.push(Node::El(ppr));
        }
        let mut run = El::new(&format!("{}r", p.a));
        if let Some(rpr) = rpr {
            run.children.push(Node::El(rpr));
        }
        run.children
            .push(Node::El(El::new(&format!("{}t", p.a)).with_text(text)));
        new_p.children.push(Node::El(run));
        kept.children.push(Node::El(new_p));
        if let Some(tx) = title.child_mut("tx") {
            tx.children = vec![Node::El(kept)];
        }
    }
    // Keep the old layout, overlay, shape and text properties, in the schema's order.
    if let Some(old) = old {
        let mut kids: Vec<Node> = title
            .child("tx")
            .cloned()
            .map(Node::El)
            .into_iter()
            .collect();
        for keep in ["layout", "overlay", "spPr", "txPr"] {
            if let Some(e) = old.child(keep).or_else(|| title.child(keep)) {
                kids.push(Node::El(e.clone()));
            }
        }
        title.children = kids;
    }
    Ok(title)
}

/// Every `ser` of the plot area, in document order.
fn series_mut(plot: &mut El) -> Vec<&mut El> {
    let mut out = Vec::new();
    for g in plot.els_mut() {
        if ALL_GROUPS.contains(&g.local()) {
            out.extend(g.els_mut().filter(|e| e.local() == "ser"));
        }
    }
    out
}

/// Child order of a series of each group kind (`CT_BarSer`, `CT_LineSer`, …).
fn series_order(group: &str) -> &'static [&'static str] {
    match group {
        "barChart" => &[
            "idx",
            "order",
            "tx",
            "spPr",
            "invertIfNegative",
            "pictureOptions",
            "dPt",
            "dLbls",
            "trendline",
            "errBars",
            "cat",
            "val",
            "shape",
            "extLst",
        ],
        "lineChart" => &[
            "idx",
            "order",
            "tx",
            "spPr",
            "marker",
            "dPt",
            "dLbls",
            "trendline",
            "errBars",
            "cat",
            "val",
            "smooth",
            "extLst",
        ],
        "areaChart" => &[
            "idx",
            "order",
            "tx",
            "spPr",
            "pictureOptions",
            "dPt",
            "dLbls",
            "trendline",
            "errBars",
            "cat",
            "val",
            "extLst",
        ],
        "scatterChart" => &[
            "idx",
            "order",
            "tx",
            "spPr",
            "marker",
            "dPt",
            "dLbls",
            "trendline",
            "errBars",
            "xVal",
            "yVal",
            "smooth",
            "extLst",
        ],
        // pie and doughnut
        _ => &[
            "idx",
            "order",
            "tx",
            "spPr",
            "explosion",
            "dPt",
            "dLbls",
            "cat",
            "val",
            "extLst",
        ],
    }
}

/// `ser` rebuilt for a group of kind `group`: categories and values renamed between the
/// category (`cat`, `val`) and the scatter (`xVal`, `yVal`) forms, children the new kind does
/// not hold dropped, the rest in its order.
fn convert_series(p: &Prefixes, ser: &El, group: &str) -> El {
    let scatter = group == "scatterChart";
    let order = series_order(group);
    let mut kids: Vec<El> = ser
        .els()
        .map(|e| {
            let mut e = e.clone();
            let rename = match (e.local(), scatter) {
                ("cat", true) => Some("xVal"),
                ("val", true) => Some("yVal"),
                ("xVal", false) => Some("cat"),
                ("yVal", false) => Some("val"),
                _ => None,
            };
            if let Some(n) = rename {
                let prefix = e
                    .name
                    .split_once(':')
                    .map(|(x, _)| format!("{x}:"))
                    .unwrap_or_default();
                e.name = format!("{prefix}{n}");
            }
            e
        })
        .filter(|e| order.contains(&e.local()))
        .collect();
    // A scatter's dLbls and dPt hold the same as the others'; trendlines and error bars do
    // not fit a pie. A bar without `invertIfNegative` inverts negative bars in some readers.
    if group == "barChart" && !kids.iter().any(|e| e.local() == "invertIfNegative") {
        kids.push(p.val("invertIfNegative", "0"));
    }
    if matches!(group, "lineChart" | "scatterChart") && !kids.iter().any(|e| e.local() == "smooth")
    {
        kids.push(p.val("smooth", "0"));
    }
    kids.sort_by_key(|e| {
        order
            .iter()
            .position(|n| *n == e.local())
            .unwrap_or(usize::MAX)
    });
    let mut out = El::new(&ser.name);
    out.attrs = ser.attrs.clone();
    out.children = kids.into_iter().map(Node::El).collect();
    out
}

/// Removes the children of an axis that its new kind does not hold (`catAx` ↔ `valAx`).
fn retag_axis(p: &Prefixes, ax: &mut El, to: &str, scatter: bool) {
    if ax.local() == to {
        return;
    }
    let prefix = ax
        .name
        .split_once(':')
        .map(|(x, _)| format!("{x}:"))
        .unwrap_or_default();
    ax.name = format!("{prefix}{to}");
    if to == "valAx" {
        remove_children(
            ax,
            &[
                "auto",
                "lblAlgn",
                "lblOffset",
                "tickLblSkip",
                "tickMarkSkip",
                "noMultiLvlLbl",
                "baseTimeUnit",
                "majorTimeUnit",
                "minorTimeUnit",
            ],
        );
        let between = if scatter { "midCat" } else { "between" };
        let after = [
            "axId",
            "scaling",
            "delete",
            "axPos",
            "majorGridlines",
            "minorGridlines",
            "title",
            "numFmt",
            "majorTickMark",
            "minorTickMark",
            "tickLblPos",
            "spPr",
            "txPr",
            "crossAx",
            "crosses",
            "crossesAt",
        ];
        insert_after(ax, p.val("crossBetween", between), &after);
    } else {
        remove_children(ax, &["crossBetween", "majorUnit", "minorUnit", "dispUnits"]);
    }
}

fn set_ax_pos(ax: &mut El, pos: &str) {
    if let Some(e) = ax.child_mut("axPos") {
        e.set("val", pos);
    }
}

fn ax_id(ax: &El) -> Option<String> {
    ax.child("axId")
        .and_then(|e| e.get("val"))
        .map(str::to_string)
}

/// The XML of a default axis pair (`ids`): a category (or, for a scatter, an X value) axis
/// and a value axis.
fn default_axes(ids: (&str, &str), scatter: bool, horizontal: bool) -> String {
    let (x_pos, y_pos) = if horizontal { ("l", "b") } else { ("b", "l") };
    let x = if scatter {
        format!(
            r#"<c:valAx><c:axId val="{0}"/><c:scaling><c:orientation val="minMax"/></c:scaling><c:delete val="0"/><c:axPos val="{x_pos}"/><c:numFmt formatCode="General" sourceLinked="1"/><c:majorTickMark val="out"/><c:minorTickMark val="none"/><c:tickLblPos val="nextTo"/><c:crossAx val="{1}"/><c:crosses val="autoZero"/><c:crossBetween val="midCat"/></c:valAx>"#,
            ids.0, ids.1
        )
    } else {
        format!(
            r#"<c:catAx><c:axId val="{0}"/><c:scaling><c:orientation val="minMax"/></c:scaling><c:delete val="0"/><c:axPos val="{x_pos}"/><c:numFmt formatCode="General" sourceLinked="1"/><c:majorTickMark val="none"/><c:minorTickMark val="none"/><c:tickLblPos val="nextTo"/><c:crossAx val="{1}"/><c:crosses val="autoZero"/><c:auto val="1"/><c:lblAlgn val="ctr"/><c:lblOffset val="100"/><c:noMultiLvlLbl val="0"/></c:catAx>"#,
            ids.0, ids.1
        )
    };
    let y = format!(
        r#"<c:valAx><c:axId val="{1}"/><c:scaling><c:orientation val="minMax"/></c:scaling><c:delete val="0"/><c:axPos val="{y_pos}"/><c:majorGridlines/><c:numFmt formatCode="General" sourceLinked="1"/><c:majorTickMark val="none"/><c:minorTickMark val="none"/><c:tickLblPos val="nextTo"/><c:crossAx val="{0}"/><c:crosses val="autoZero"/><c:crossBetween val="{2}"/></c:valAx>"#,
        ids.0,
        ids.1,
        if scatter { "midCat" } else { "between" }
    );
    format!("{x}{y}")
}

/// Splits a chart type into its plot group element, `c:grouping`, `c:barDir`.
fn family(kind: &str) -> Option<(&'static str, &'static str, Option<&'static str>)> {
    let (base, grouping) = match kind.split_once('_') {
        Some((b, "stacked")) => (b, "stacked"),
        Some((b, "percent")) => (b, "percentStacked"),
        Some(_) => return None,
        None => (kind, "standard"),
    };
    Some(match base {
        "column" => (
            "barChart",
            if grouping == "standard" {
                "clustered"
            } else {
                grouping
            },
            Some("col"),
        ),
        "bar" => (
            "barChart",
            if grouping == "standard" {
                "clustered"
            } else {
                grouping
            },
            Some("bar"),
        ),
        "line" => ("lineChart", grouping, None),
        "area" => ("areaChart", grouping, None),
        "pie" if grouping == "standard" => ("pieChart", "", None),
        "doughnut" if grouping == "standard" => ("doughnutChart", "", None),
        "scatter" if grouping == "standard" => ("scatterChart", "", None),
        _ => return None,
    })
}

/// What an axis op names: the category (X) or the value (Y) axis.
fn axis_role(axis: &str) -> EResult<bool> {
    match axis.trim().to_ascii_lowercase().as_str() {
        "category" | "cat" | "x" | "horizontal" => Ok(true),
        "value" | "val" | "y" | "vertical" => Ok(false),
        other => Err(format!("unknown axis '{other}' (use category or value)")),
    }
}

impl Workbook {
    /// The chart part of the `anchor`-th object of `sheet`'s drawing.
    fn chart_part_at(&mut self, sheet: &str, anchor: u32) -> EResult<String> {
        let drawing = super::drawing_edit::drawing_part(self, sheet)?;
        let rid = {
            let doc = self.doc(&drawing)?;
            let at = super::drawing_edit::anchor_at(&doc.root, sheet, anchor)?;
            let Node::El(a) = &doc.root.children[at] else {
                unreachable!("anchor_at returns an element")
            };
            let mut rid = None;
            a.walk(&mut |e| {
                if rid.is_none() && e.local() == "chart" {
                    rid = e
                        .attrs
                        .iter()
                        .find(|(k, _)| k.ends_with(":id") || k == "id")
                        .map(|(_, v)| v.clone());
                }
            });
            rid.ok_or_else(|| format!("drawing object {anchor} on sheet '{sheet}' is not a chart"))?
        };
        self.rels_of(&drawing)?
            .into_iter()
            .find(|r| r.id == rid && !r.external)
            .map(|r| r.target)
            .filter(|t| self.has_part(t))
            .ok_or_else(|| {
                format!("the chart of drawing object {anchor} on sheet '{sheet}' is missing")
            })
    }

    /// Runs `edit` on the root of the chart at (`sheet`, `anchor`), fills the caches of new
    /// references and declares the sheet's charts changed.
    fn edit_chart(
        &mut self,
        sheet: &str,
        anchor: u32,
        scope: &mut EditScope,
        edit: impl FnOnce(&mut El, &Prefixes) -> EResult<()>,
    ) -> EResult<String> {
        let name = self.sheet(sheet)?.name;
        let part = self.chart_part_at(&name, anchor)?;
        let mut root = self.doc(&part)?.root.clone();
        if root.local() != "chartSpace" {
            return Err(format!("{part} is not a chart"));
        }
        let p = prefixes(&mut root);
        edit(&mut root, &p)?;
        self.fill_chart_caches(&mut root)?;
        self.doc(&part)?.root = root;
        self.touch(&part);
        scope.object(&name, Obj::Charts);
        Ok(name)
    }

    /// `set_chart_title`: the chart's title text, or none (`text` null).
    pub(super) fn set_chart_title_op(
        &mut self,
        sheet: &str,
        anchor: u32,
        text: Option<&str>,
        scope: &mut EditScope,
    ) -> EResult<String> {
        let name = self.edit_chart(sheet, anchor, scope, |root, p| {
            let chart = root
                .child_mut("chart")
                .ok_or("the chart part has no c:chart")?;
            let old = chart.child("title").cloned();
            remove_children(chart, &["title", "autoTitleDeleted"]);
            match text {
                Some(t) => {
                    chart
                        .children
                        .insert(0, Node::El(title_el(p, t, old.as_ref(), 1400)?));
                    insert_after(chart, p.val("autoTitleDeleted", "0"), &["title"]);
                }
                None => chart
                    .children
                    .insert(0, Node::El(p.val("autoTitleDeleted", "1"))),
            }
            Ok(())
        })?;
        Ok(match text {
            Some(t) => format!("{name}: chart {anchor} titled '{t}'"),
            None => format!("{name}: chart {anchor} title removed"),
        })
    }

    /// `set_chart_legend`: the legend at `position` (`r`, `l`, `t`, `b`, `tr`), or none.
    pub(super) fn set_chart_legend_op(
        &mut self,
        sheet: &str,
        anchor: u32,
        position: Option<&str>,
        scope: &mut EditScope,
    ) -> EResult<String> {
        let pos = match position {
            Some(s) => Some(legend_pos(s).ok_or_else(|| {
                format!("unknown legend position '{s}' (use right, left, top, bottom or top_right)")
            })?),
            None => None,
        };
        let name = self.edit_chart(sheet, anchor, scope, |root, p| {
            let chart = root
                .child_mut("chart")
                .ok_or("the chart part has no c:chart")?;
            match pos {
                None => remove_children(chart, &["legend"]),
                Some(pos) => {
                    if let Some(l) = chart.child_mut("legend") {
                        match l.child_mut("legendPos") {
                            Some(lp) => lp.set("val", pos),
                            None => l.children.insert(0, Node::El(p.val("legendPos", pos))),
                        }
                        // Excel drops a manual layout when the position changes.
                        remove_children(l, &["layout"]);
                    } else {
                        let legend = p
                            .el("legend")
                            .with_child(p.val("legendPos", pos))
                            .with_child(p.val("overlay", "0"));
                        insert_after(
                            chart,
                            legend,
                            &[
                                "title",
                                "autoTitleDeleted",
                                "pivotFmts",
                                "view3D",
                                "floor",
                                "sideWall",
                                "backWall",
                                "plotArea",
                            ],
                        );
                    }
                }
            }
            Ok(())
        })?;
        Ok(match pos {
            Some(pos) => format!("{name}: chart {anchor} legend at {pos}"),
            None => format!("{name}: chart {anchor} legend removed"),
        })
    }

    /// `set_axis_title`: the title of the chart's category or value axis, or none.
    pub(super) fn set_axis_title_op(
        &mut self,
        sheet: &str,
        anchor: u32,
        axis: &str,
        text: Option<&str>,
        scope: &mut EditScope,
    ) -> EResult<String> {
        let category = axis_role(axis)?;
        let name = self.edit_chart(sheet, anchor, scope, |root, p| {
            let plot = root
                .child_mut("chart")
                .and_then(|c| c.child_mut("plotArea"))
                .ok_or("the chart part has no plot area")?;
            let scatter =
                plot.child("scatterChart").is_some() || plot.child("bubbleChart").is_some();
            // The primary pair: the first group's axis ids.
            let ids: Vec<String> = plot
                .els()
                .find(|g| ALL_GROUPS.contains(&g.local()) && g.child("axId").is_some())
                .map(|g| {
                    g.els()
                        .filter(|e| e.local() == "axId")
                        .filter_map(|e| e.get("val").map(str::to_string))
                        .collect()
                })
                .unwrap_or_default();
            let target = plot
                .els_mut()
                .filter(|e| {
                    AXES.contains(&e.local()) && ax_id(e).is_some_and(|id| ids.contains(&id))
                })
                .find(|ax| {
                    if scatter {
                        // The X axis is the first of the pair.
                        (ax_id(ax).as_deref() == ids.first().map(String::as_str)) == category
                    } else {
                        (ax.local() != "valAx") == category
                    }
                })
                .ok_or_else(|| {
                    format!(
                        "the chart has no {} axis",
                        if category { "category" } else { "value" }
                    )
                })?;
            let old = target.child("title").cloned();
            remove_children(target, &["title"]);
            if let Some(t) = text {
                insert_after(
                    target,
                    title_el(p, t, old.as_ref(), 1000)?,
                    &[
                        "axId",
                        "scaling",
                        "delete",
                        "axPos",
                        "majorGridlines",
                        "minorGridlines",
                    ],
                );
            }
            Ok(())
        })?;
        let which = if category { "category" } else { "value" };
        Ok(match text {
            Some(t) => format!("{name}: chart {anchor} {which} axis titled '{t}'"),
            None => format!("{name}: chart {anchor} {which} axis title removed"),
        })
    }

    /// `set_chart_series_range`: series `series` (0-based, in plot order) reads `values`,
    /// and `categories` / `name` when given.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn set_chart_series_range_op(
        &mut self,
        sheet: &str,
        anchor: u32,
        series: u32,
        values: &str,
        categories: Option<&str>,
        series_name: Option<&str>,
        scope: &mut EditScope,
    ) -> EResult<String> {
        let sheet_name = self.sheet(sheet)?.name;
        let qualify = |wb: &mut Workbook, r: &str| -> EResult<String> {
            let r = r.trim().trim_start_matches('=');
            if r.is_empty() {
                return Err("an empty series reference".into());
            }
            let full = if r.contains('!') {
                r.to_string()
            } else {
                format!("'{}'!{}", sheet_name.replace('\'', "''"), r)
            };
            let full = wb.canonical_sheet_refs(&full)?;
            let (_, range) = full.rsplit_once('!').unwrap_or(("", &full));
            super::parse_range(&range.replace('$', ""))
                .map_err(|e| format!("bad series reference '{r}': {e}"))?;
            Ok(full)
        };
        let values = qualify(self, values)?;
        let categories = categories.map(|c| qualify(self, c)).transpose()?;
        let tx = match series_name {
            Some(n) if n.contains('!') => Some((true, qualify(self, n)?)),
            Some(n) => Some((false, n.to_string())),
            None => None,
        };
        let name = self.edit_chart(sheet, anchor, scope, |root, p| {
            let plot = root
                .child_mut("chart")
                .and_then(|c| c.child_mut("plotArea"))
                .ok_or("the chart part has no plot area")?;
            let mut all = series_mut(plot);
            let count = all.len();
            let ser = all
                .get_mut(series as usize)
                .ok_or_else(|| format!("the chart has {count} series; no series {series}"))?;
            let xy = ser.child("yVal").is_some() || ser.child("xVal").is_some();
            let (cat_tag, val_tag) = if xy { ("xVal", "yVal") } else { ("cat", "val") };
            let order: Vec<String> = ser.els().map(|e| e.local().to_string()).collect();
            let group_order: &[&str] = if xy {
                series_order("scatterChart")
            } else if order.iter().any(|n| n == "marker" || n == "smooth") {
                series_order("lineChart")
            } else {
                series_order("barChart")
            };
            let put = |ser: &mut El, tag: &str, el: El| {
                let at = ser
                    .children
                    .iter()
                    .position(|n| matches!(n, Node::El(e) if e.local() == tag));
                match at {
                    Some(i) => ser.children[i] = Node::El(el),
                    None => {
                        let pos = group_order.iter().position(|n| *n == tag).unwrap_or(0);
                        let before: Vec<&str> = group_order[..pos].to_vec();
                        insert_after(ser, el, &before);
                    }
                }
            };
            put(
                ser,
                val_tag,
                p.one(&format!(
                    "<c:{val_tag}><c:numRef><c:f>{}</c:f></c:numRef></c:{val_tag}>",
                    esc(&values)
                ))?,
            );
            if let Some(c) = &categories {
                // A numRef over text cells becomes a strRef when its cache is filled.
                put(
                    ser,
                    cat_tag,
                    p.one(&format!(
                        "<c:{cat_tag}><c:numRef><c:f>{}</c:f></c:numRef></c:{cat_tag}>",
                        esc(c)
                    ))?,
                );
            }
            if let Some((is_ref, n)) = &tx {
                let el = if *is_ref {
                    p.one(&format!(
                        "<c:tx><c:strRef><c:f>{}</c:f></c:strRef></c:tx>",
                        esc(n)
                    ))?
                } else {
                    p.one(&format!("<c:tx><c:v>{}</c:v></c:tx>", esc(n)))?
                };
                put(ser, "tx", el);
            }
            Ok(())
        })?;
        Ok(format!(
            "{name}: chart {anchor} series {series} reads {values}"
        ))
    }

    /// `set_chart_type`: every series of the chart in one plot group of `kind`
    /// ([`CHART_TYPES`]), with the axes that kind needs.
    pub(super) fn set_chart_type_op(
        &mut self,
        sheet: &str,
        anchor: u32,
        kind: &str,
        scope: &mut EditScope,
    ) -> EResult<String> {
        let (group, grouping, bar_dir) = family(kind).ok_or_else(|| {
            format!(
                "unknown chart type '{kind}' (use {})",
                CHART_TYPES.join(", ")
            )
        })?;
        let name = self.edit_chart(sheet, anchor, scope, |root, p| {
            let plot = root
                .child_mut("chart")
                .and_then(|c| c.child_mut("plotArea"))
                .ok_or("the chart part has no plot area")?;
            let groups: Vec<El> = plot
                .els()
                .filter(|e| ALL_GROUPS.contains(&e.local()))
                .cloned()
                .collect();
            if let Some(g) = groups.iter().find(|g| !GROUPS.contains(&g.local())) {
                return Err(format!(
                    "the type of a chart with a {} cannot be changed",
                    g.local()
                ));
            }
            let first = groups.first().ok_or("the chart has no plot")?;
            let series: Vec<El> = groups
                .iter()
                .flat_map(|g| g.els().filter(|e| e.local() == "ser"))
                .map(|s| convert_series(p, s, group))
                .collect();
            if series.is_empty() {
                return Err("the chart has no series".into());
            }
            let labels = first.child("dLbls").cloned();
            let old_ids: Vec<String> = first
                .els()
                .filter(|e| e.local() == "axId")
                .filter_map(|e| e.get("val").map(str::to_string))
                .collect();
            let scatter = group == "scatterChart";
            let horizontal = bar_dir == Some("bar");
            let needs_axes = !matches!(group, "pieChart" | "doughnutChart");

            // Axes: keep the first group's pair, retagged and placed for the new kind.
            let mut axes: Vec<El> = Vec::new();
            if needs_axes {
                let pair: Vec<El> = old_ids
                    .iter()
                    .filter_map(|id| {
                        plot.els()
                            .find(|a| AXES.contains(&a.local()) && ax_id(a).as_deref() == Some(id))
                            .cloned()
                    })
                    .collect();
                let usable = pair.len() == 2 && pair.iter().all(|a| a.local() != "serAx");
                if usable {
                    // The category-like one is X: for a pair of value axes, the first.
                    let xi = pair.iter().position(|a| a.local() != "valAx").unwrap_or(0);
                    let mut x = pair[xi].clone();
                    let mut y = pair[1 - xi].clone();
                    retag_axis(p, &mut x, if scatter { "valAx" } else { "catAx" }, scatter);
                    retag_axis(p, &mut y, "valAx", scatter);
                    if let Some(cb) = y.child_mut("crossBetween") {
                        cb.set("val", if scatter { "midCat" } else { "between" });
                    }
                    let (xp, yp) = if horizontal { ("l", "b") } else { ("b", "l") };
                    set_ax_pos(&mut x, xp);
                    set_ax_pos(&mut y, yp);
                    axes = vec![x, y];
                } else {
                    axes = p.frag(&default_axes(("50010001", "50010002"), scatter, horizontal))?;
                }
            }
            let ids: Vec<String> = axes.iter().filter_map(ax_id).collect();

            let mut g = p.el(group);
            if let Some(dir) = bar_dir {
                g.children.push(Node::El(p.val("barDir", dir)));
            }
            if matches!(group, "barChart" | "lineChart" | "areaChart") {
                g.children.push(Node::El(p.val("grouping", grouping)));
            }
            if scatter {
                g.children
                    .push(Node::El(p.val("scatterStyle", "lineMarker")));
            }
            let vary = matches!(group, "pieChart" | "doughnutChart");
            g.children
                .push(Node::El(p.val("varyColors", if vary { "1" } else { "0" })));
            g.children.extend(series.into_iter().map(Node::El));
            if let Some(l) = labels {
                g.children.push(Node::El(l));
            }
            match group {
                "barChart" => {
                    g.children.push(Node::El(p.val("gapWidth", "150")));
                    if grouping != "clustered" {
                        g.children.push(Node::El(p.val("overlap", "100")));
                    }
                }
                "lineChart" => g.children.push(Node::El(p.val("marker", "1"))),
                "pieChart" => g.children.push(Node::El(p.val("firstSliceAng", "0"))),
                "doughnutChart" => {
                    g.children.push(Node::El(p.val("firstSliceAng", "0")));
                    g.children.push(Node::El(p.val("holeSize", "50")));
                }
                _ => {}
            }
            for id in &ids {
                g.children.push(Node::El(p.val("axId", id)));
            }

            // The new group where the first one was; old groups and axes go.
            let at = plot
                .children
                .iter()
                .position(|n| matches!(n, Node::El(e) if ALL_GROUPS.contains(&e.local())))
                .unwrap_or(plot.children.len());
            remove_children(plot, ALL_GROUPS);
            remove_children(plot, AXES);
            let at = at.min(plot.children.len());
            let new: Vec<Node> = std::iter::once(g).chain(axes).map(Node::El).collect();
            plot.children.splice(at..at, new);
            Ok(())
        })?;
        Ok(format!("{name}: chart {anchor} is now {kind}"))
    }
}
