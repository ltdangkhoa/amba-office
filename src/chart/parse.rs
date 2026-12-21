//! `c:chartSpace` → [`Chart`].

use crate::verifier::xml::El;

use super::data::{labels, points, values, DataSource, SourceCell};
use super::model::*;
use super::style::{flag, num, val, Paint};
use super::{ChartError, ChartTheme};
use crate::color::Rgba;
use crate::numfmt::FormatOptions;

/// Plot types drawn as their 2D equivalent.
fn kind_name(local: &str) -> Option<&'static str> {
    Some(match local {
        "barChart" | "bar3DChart" => "bar",
        "lineChart" | "line3DChart" => "line",
        "areaChart" | "area3DChart" => "area",
        "pieChart" | "pie3DChart" => "pie",
        "doughnutChart" => "doughnut",
        "scatterChart" => "scatter",
        "bubbleChart" => "bubble",
        "radarChart" => "radar",
        "stockChart" => "stock",
        // A 3D surface is drawn as its top view, the contour map.
        "surfaceChart" | "surface3DChart" => "surface",
        _ => return None,
    })
}

/// Plot types that can share one plot area: scatter with bubble, radar alone, surface alone,
/// and bars, lines and areas together (a pie drawn over them, see [`super::frame`]).
fn family(k: &Kind) -> u8 {
    match k {
        Kind::Pie { .. } => 0,
        Kind::Scatter | Kind::Bubble { .. } => 1,
        Kind::Radar { .. } => 2,
        Kind::Bar { .. } | Kind::Line | Kind::Area | Kind::Stock { .. } => 3,
        Kind::Surface { .. } => 4,
    }
}

/// The OOXML default width of a line, scatter or radar series line that does not set one,
/// points (what PowerPoint draws for parts without Office 2013's explicit
/// styling).
pub(crate) const SERIES_LINE: f32 = 3.75;

/// What a series of a group shows when its own elements do not say.
#[derive(Clone, Copy)]
struct Defaults {
    markers: bool,
    line: bool,
    smooth: bool,
}

struct Ctx<'t> {
    paint: Paint<'t>,
    base: TextStyle,
    opts: FormatOptions,
    data: Option<&'t dyn DataSource>,
}

/// Parses a chart part's root (see [`super::parse`]).
pub(crate) fn parse(
    root: &El,
    theme: &dyn ChartTheme,
    data: Option<&dyn DataSource>,
    opts: &FormatOptions,
) -> Result<Chart, ChartError> {
    // A chartex part (`cx:chartSpace`: waterfall, treemap, …) has `cx:chartData`.
    if root.local() != "chartSpace" || root.child("chartData").is_some() {
        return Err(ChartError::Unsupported("not a DrawingML chart part".into()));
    }
    let chart = root
        .child("chart")
        .ok_or_else(|| ChartError::Malformed("no c:chart".into()))?;
    let plot = chart
        .child("plotArea")
        .ok_or_else(|| ChartError::Malformed("no c:plotArea".into()))?;
    let paint = Paint { theme };
    // What the part does not say follows the OOXML defaults, which PowerPoint and other
    // readers use for parts written without Office 2013's explicit styling (python-pptx,
    // generators): text in `tx1`, bold titles, mid-grey axes and gridlines, cycling markers.
    let base = paint.text(
        root.child("txPr"),
        &TextStyle {
            family: theme.font("+mn-lt"),
            size: 10.0,
            bold: false,
            italic: false,
            color: theme.scheme_color("tx1").unwrap_or(Rgba::BLACK),
        },
    );
    let cx = Ctx {
        paint,
        base,
        opts: *opts,
        data,
    };

    let mut groups = Vec::new();
    for g in plot.els().filter(|e| e.local().ends_with("Chart")) {
        let Some(kind) = kind_name(g.local()) else {
            return Err(ChartError::Unsupported(g.local().to_string()));
        };
        groups.push(cx.group(g, kind));
    }
    if groups.is_empty() {
        return Err(ChartError::Malformed("no plot".into()));
    }
    if groups.iter().all(|g| {
        g.series
            .iter()
            .all(|s| s.values.iter().all(Option::is_none))
    }) {
        return Err(ChartError::Empty);
    }
    let is_pie = |g: &PlotGroup| matches!(g.kind, Kind::Pie { .. });
    let pie = groups.iter().all(is_pie);
    // Pies combined with bars, lines or areas ignore the axes, as in PowerPoint: the pie is
    // drawn over the plot area.
    let others: Vec<&PlotGroup> = groups.iter().filter(|g| !is_pie(g)).collect();
    if let Some(first) = others.first() {
        if others
            .iter()
            .any(|g| family(&g.kind) != family(&first.kind))
            || (others.len() < groups.len() && family(&first.kind) != 3)
        {
            return Err(ChartError::Unsupported(
                "scatter, bubble, radar or surface combined with another type".into(),
            ));
        }
        if family(&first.kind) != 3 && others.iter().any(|g| g.axes != first.axes) {
            return Err(ChartError::Unsupported(
                "scatter, bubble, radar or surface on a secondary axis".into(),
            ));
        }
    }
    let axes: Vec<Axis> = if pie {
        Vec::new()
    } else {
        plot.els()
            .filter(|e| matches!(e.local(), "catAx" | "valAx" | "dateAx"))
            .map(|a| cx.axis(a))
            .collect()
    };
    if !pie {
        for g in groups.iter().filter(|g| !is_pie(g)) {
            // Scatter and bubble charts measure x on a value axis too.
            let is = |id: i64, value: bool| {
                axes.iter()
                    .any(|a| a.id == id && (a.kind == AxisKind::Value) == value)
            };
            let ok = g
                .axes
                .is_some_and(|(c, v)| is(c, g.kind.is_xy()) && is(v, true));
            if !ok {
                return Err(ChartError::Unsupported(
                    "series without a category and value axis".into(),
                ));
            }
        }
    }

    let series_count: usize = groups.iter().map(|g| g.series.len()).sum();
    let title = match chart.child("title") {
        Some(t) => cx.title(t, cx.base.size * 1.4, || {
            if series_count == 1 {
                groups[0].series[0].name.clone()
            } else {
                "Chart Title".to_string()
            }
        }),
        None if flag(chart, "autoTitleDeleted") != Some(true) && series_count == 1 => {
            let name = groups[0].series[0].name.clone();
            (!name.is_empty()).then(|| Title {
                text: name,
                overlay: false,
                style: TextStyle {
                    size: cx.base.size * 1.4,
                    bold: true,
                    ..cx.base.clone()
                },
            })
        }
        None => None,
    };
    let legend = chart.child("legend").map(|l| Legend {
        pos: match val(l, "legendPos") {
            Some("l") => LegendPos::Left,
            Some("t") => LegendPos::Top,
            Some("b") => LegendPos::Bottom,
            Some("tr") => LegendPos::TopRight,
            _ => LegendPos::Right,
        },
        overlay: flag(l, "overlay").unwrap_or(false),
        style: cx.paint.text(l.child("txPr"), &cx.base),
        hidden: l
            .els()
            .filter(|e| e.local() == "legendEntry" && flag(e, "delete") == Some(true))
            .filter_map(|e| num(e, "idx").map(|i| i as usize))
            .collect(),
    });
    let plot_sp = plot.child("spPr");
    let area_sp = root.child("spPr");
    let style = ChartStyle {
        area_fill: cx.paint.fill(area_sp).unwrap_or(None),
        area_line: cx.paint.line(area_sp, 0.75).unwrap_or(None),
        plot_fill: cx.paint.fill(plot_sp).unwrap_or(None),
        plot_line: cx.paint.line(plot_sp, 0.75).unwrap_or(None),
        text: cx.base.clone(),
    };
    Ok(Chart {
        title,
        groups,
        axes,
        legend,
        plot_layout: plot.child("layout").and_then(manual_layout),
        style,
        blanks: match val(chart, "dispBlanksAs") {
            Some("zero") => Blanks::Zero,
            Some("span") => Blanks::Span,
            _ => Blanks::Gap,
        },
    })
}

/// An axis id (`c:axId`, `c:crossAx`). The schema says unsigned, but python-pptx and other
/// writers store negative ids, so ids are read as signed and only compared for equality.
fn axis_id(e: &El) -> Option<i64> {
    e.get("val")?.trim().parse().ok()
}

/// A `c:layout/c:manualLayout` in edge mode (factor-mode offsets keep the automatic layout).
fn manual_layout(layout: &El) -> Option<ManualLayout> {
    let m = layout.child("manualLayout")?;
    let edge = |k: &str| val(m, k) == Some("edge");
    if !edge("xMode") || !edge("yMode") {
        return None;
    }
    let (x, y) = (num(m, "x")? as f32, num(m, "y")? as f32);
    let mut w = num(m, "w")? as f32;
    let mut h = num(m, "h")? as f32;
    if edge("wMode") {
        w -= x;
    }
    if edge("hMode") {
        h -= y;
    }
    (w > 0.0 && h > 0.0).then_some(ManualLayout {
        x,
        y,
        w,
        h,
        inner: val(m, "layoutTarget") == Some("inner"),
    })
}

impl Ctx<'_> {
    fn group(&self, g: &El, kind: &str) -> PlotGroup {
        let grouping = match val(g, "grouping") {
            Some("stacked") => Grouping::Stacked,
            Some("percentStacked") => Grouping::PercentStacked,
            _ => Grouping::Standard,
        };
        let k = match kind {
            "bar" => Kind::Bar {
                horizontal: val(g, "barDir") == Some("bar"),
                gap: num(g, "gapWidth").unwrap_or(150.0).clamp(0.0, 500.0) as f32,
                overlap: num(g, "overlap")
                    .unwrap_or(if grouping == Grouping::Standard {
                        0.0
                    } else {
                        100.0
                    })
                    .clamp(-100.0, 100.0) as f32,
            },
            "line" => Kind::Line,
            "stock" => super::stock::kind(g, &self.paint),
            "area" => Kind::Area,
            "scatter" => Kind::Scatter,
            "bubble" => Kind::Bubble {
                scale: num(g, "bubbleScale").unwrap_or(100.0).clamp(0.0, 300.0) as f32,
                show_negative: flag(g, "showNegBubbles").unwrap_or(false),
                size_is_width: val(g, "sizeRepresents") == Some("w"),
            },
            "radar" => Kind::Radar {
                filled: val(g, "radarStyle") == Some("filled"),
            },
            "surface" => Kind::Surface {
                wireframe: flag(g, "wireframe").unwrap_or(false),
            },
            _ => Kind::Pie {
                first_angle: num(g, "firstSliceAng").unwrap_or(0.0) as f32,
                hole: (kind == "doughnut")
                    .then(|| num(g, "holeSize").unwrap_or(50.0).clamp(10.0, 90.0) as f32),
            },
        };
        // A pie or doughnut without `c:varyColors` gives each slice its own colour, as Excel does.
        let vary = flag(g, "varyColors").unwrap_or(matches!(k, Kind::Pie { .. }));
        // What a series shows when it does not say: a line chart's `c:marker`; a scatter
        // chart's `c:scatterStyle` (`lineMarker`, `line`, `marker`, `smooth`,
        // `smoothMarker`); a radar chart's `c:radarStyle` (`standard`, `marker`).
        let style = val(g, "scatterStyle").unwrap_or("lineMarker");
        let defaults = match k {
            Kind::Scatter => Defaults {
                markers: style.ends_with("arker"),
                line: style != "marker",
                smooth: style.starts_with("smooth"),
            },
            Kind::Radar { .. } => Defaults {
                markers: val(g, "radarStyle") == Some("marker"),
                line: true,
                smooth: false,
            },
            _ => Defaults {
                markers: flag(g, "marker").unwrap_or(false),
                line: true,
                smooth: false,
            },
        };
        let group_labels = g.child("dLbls");
        let mut sers: Vec<(f64, &El)> = g
            .els()
            .filter(|e| e.local() == "ser")
            .map(|s| (num(s, "order").unwrap_or(f64::MAX), s))
            .collect();
        sers.sort_by(|a, b| a.0.total_cmp(&b.0));
        let n_series = sers.len();
        let series = sers
            .into_iter()
            .enumerate()
            .map(|(pos, (_, s))| {
                self.series(s, pos, k, vary && n_series == 1, defaults, group_labels)
            })
            .collect();
        let ids: Vec<i64> = g
            .els()
            .filter(|e| e.local() == "axId")
            .filter_map(axis_id)
            .collect();
        PlotGroup {
            kind: k,
            grouping: if matches!(k, Kind::Pie { .. }) {
                Grouping::Standard
            } else {
                grouping
            },
            series,
            axes: (ids.len() >= 2 && !matches!(k, Kind::Pie { .. })).then(|| (ids[0], ids[1])),
            bands: match k {
                Kind::Surface { wireframe } => self.bands(g, wireframe),
                _ => Vec::new(),
            },
        }
    }

    /// A surface chart's band colours: `c:bandFmts` (the fill, or the line of a wireframe)
    /// over Office's automatic colours.
    fn bands(&self, g: &El, wireframe: bool) -> Vec<Rgba> {
        let mut out: Vec<Rgba> = (0..12).map(|i| self.paint.auto_color(i)).collect();
        for b in g.child("bandFmts").into_iter().flat_map(|f| f.els()) {
            let Some(i) = num(b, "idx").map(|v| v as usize).filter(|i| *i < 256) else {
                continue;
            };
            let sp = b.child("spPr");
            let color = if wireframe {
                self.paint.line(sp, 0.75).flatten().map(|l| l.color)
            } else {
                self.paint.fill(sp).flatten()
            };
            if let Some(c) = color {
                while out.len() <= i {
                    out.push(self.paint.auto_color(out.len()));
                }
                out[i] = c;
            }
        }
        out
    }

    fn series(
        &self,
        s: &El,
        pos: usize,
        kind: Kind,
        vary: bool,
        defaults: Defaults,
        group_labels: Option<&El>,
    ) -> Series {
        let idx = num(s, "idx").map(|v| v as usize).unwrap_or(pos);
        let name = {
            let tx = s.child("tx");
            match tx.and_then(|t| t.child("v")) {
                Some(v) => v.text(),
                None => labels(&points(tx, self.data).0, &self.opts)
                    .into_iter()
                    .find(|t| !t.is_empty())
                    .unwrap_or_default(),
            }
        };
        let xy = kind.is_xy();
        // Scatter and bubble series keep x in `c:xVal` and y in `c:yVal` (some writers use
        // `c:cat` and `c:val`).
        let (xs, ys) = if xy { ("xVal", "yVal") } else { ("cat", "val") };
        let (vcells, format) = points(s.child(ys).or(s.child("val")), self.data);
        let vals = values(&vcells);
        let (ccells, _) = points(s.child(xs).or(s.child("cat")), self.data);
        let mut categories = labels(&ccells, &self.opts);
        if categories.is_empty() {
            categories = (1..=vals.len()).map(|i| i.to_string()).collect();
        }
        // X values that are missing or text count 1, 2, 3…, as in Office.
        let numeric_x = !ccells.is_empty()
            && ccells.iter().all(|c| match c {
                SourceCell::Text(t) => t.trim().parse::<f64>().is_ok(),
                _ => true,
            });
        let x_values = match (xy, numeric_x) {
            (false, _) => Vec::new(),
            (true, true) => values(&ccells),
            (true, false) => (1..=vals.len()).map(|i| Some(i as f64)).collect(),
        };
        let sizes = match kind {
            Kind::Bubble { .. } => values(&points(s.child("bubbleSize"), self.data).0),
            _ => Vec::new(),
        };
        let sp = s.child("spPr");
        let pie = matches!(kind, Kind::Pie { .. });
        let auto = self.paint.auto_color(idx);
        let stroked = matches!(
            kind,
            Kind::Line | Kind::Stock { .. } | Kind::Scatter | Kind::Radar { filled: false }
        );
        let (fill, line) = match kind {
            _ if stroked => {
                let default = defaults.line.then(|| super::model::Line {
                    width: SERIES_LINE,
                    color: auto,
                    dash: Vec::new(),
                });
                let line = self.paint.line(sp, SERIES_LINE).unwrap_or(default);
                (line.as_ref().map_or(auto, |l| l.color), line)
            }
            Kind::Bubble { .. } => {
                // Office's default bubbles: the series colour at 75 % opacity, outlined in it.
                let fill = self
                    .paint
                    .fill(sp)
                    .unwrap_or(Some(Rgba((auto.0 & !0xFF) | 0xBF)));
                let line = self
                    .paint
                    .line(sp, 0.75)
                    .unwrap_or(Some(super::model::Line {
                        width: 0.75,
                        color: auto,
                        dash: Vec::new(),
                    }));
                (fill.unwrap_or(Rgba(0)), line)
            }
            _ => {
                let fill = self.paint.fill(sp).unwrap_or(Some(auto));
                let default_line = pie.then(|| super::model::Line {
                    width: 0.75,
                    color: self.paint.theme.scheme_color("bg1").unwrap_or(Rgba::WHITE),
                    dash: Vec::new(),
                });
                let line = self.paint.line(sp, 0.75).unwrap_or(default_line);
                (fill.unwrap_or(Rgba(0)), line)
            }
        };
        let mut point_fills = Vec::new();
        if vary && !stroked && !matches!(kind, Kind::Area | Kind::Radar { .. }) {
            point_fills = (0..vals.len().min(10_000))
                .map(|i| (i, self.paint.auto_color(i)))
                .collect();
        }
        for d in s.els().filter(|e| e.local() == "dPt") {
            let Some(i) = num(d, "idx").map(|v| v as usize) else {
                continue;
            };
            if let Some(c) = self.paint.fill(d.child("spPr")).flatten() {
                point_fills.retain(|(k, _)| *k != i);
                point_fills.push((i, c));
            }
        }
        // Automatic markers cycle through Office's shapes (diamond, square, triangle, …).
        let auto_symbol = Symbol::auto(idx);
        let marker = stroked
            .then(|| self.marker(s, fill, defaults.markers, auto_symbol))
            .flatten();
        let labels = self.labels(s.child("dLbls").or(group_labels), &format);
        let trendlines = s
            .els()
            .filter(|e| e.local() == "trendline")
            .filter_map(|t| self.trendline(t, fill))
            .collect();
        let error_bars = s
            .els()
            .filter(|e| e.local() == "errBars")
            .filter_map(|e| self.error_bars(e, xy))
            .collect();
        Series {
            name,
            categories,
            values: vals,
            x_values,
            sizes,
            format,
            fill,
            line,
            marker,
            point_fills,
            labels,
            smooth: flag(s, "smooth").unwrap_or(defaults.smooth),
            trendlines,
            error_bars,
        }
    }

    /// A `c:trendline`: Office's default line is the series colour, 1.5 pt, dotted.
    fn trendline(&self, t: &El, color: Rgba) -> Option<Trendline> {
        let order = num(t, "order").map_or(2, |v| v.clamp(2.0, 6.0) as u8);
        let period = num(t, "period").map_or(2, |v| v.clamp(2.0, 255.0) as u8);
        let kind = match val(t, "trendlineType").unwrap_or("linear") {
            "exp" => TrendKind::Exponential,
            "log" => TrendKind::Logarithmic,
            "poly" => TrendKind::Polynomial(order),
            "power" => TrendKind::Power,
            "movingAvg" => TrendKind::MovingAverage(period),
            _ => TrendKind::Linear,
        };
        let default = Some(Line {
            width: 1.5,
            color,
            dash: vec![1.0, 1.0],
        });
        let line = self.paint.line(t.child("spPr"), 1.5).unwrap_or(default);
        let ext = |k: &str| {
            num(t, k)
                .filter(|v| v.is_finite() && *v >= 0.0)
                .unwrap_or(0.0)
        };
        Some(Trendline {
            kind,
            name: t.child("name").map(|n| n.text()).filter(|n| !n.is_empty()),
            line,
            forward: ext("forward"),
            backward: ext("backward"),
            intercept: num(t, "intercept").filter(|v| v.is_finite()),
            show_equation: flag(t, "dispEq").unwrap_or(false),
            show_r2: flag(t, "dispRSqr").unwrap_or(false),
            label_style: self.paint.text(
                t.child("trendlineLbl").and_then(|l| l.child("txPr")),
                &self.base,
            ),
        })
    }

    /// A `c:errBars`; Office's default line is 0.75 pt dark grey.
    fn error_bars(&self, e: &El, xy: bool) -> Option<ErrorBars> {
        let dir = match val(e, "errDir") {
            Some("x") if xy => ErrorDir::X,
            Some("x") => return None,
            _ => ErrorDir::Y,
        };
        let ends = match val(e, "errBarType") {
            Some("plus") => ErrorEnds::Plus,
            Some("minus") => ErrorEnds::Minus,
            _ => ErrorEnds::Both,
        };
        let v = num(e, "val").filter(|v| v.is_finite());
        let amount = match val(e, "errValType").unwrap_or("fixedVal") {
            "percentage" => ErrorAmount::Percent(v.unwrap_or(5.0)),
            "stdDev" => ErrorAmount::StdDev(v.unwrap_or(1.0)),
            "stdErr" => ErrorAmount::StdErr,
            "cust" => ErrorAmount::Custom {
                plus: values(&points(e.child("plus"), self.data).0),
                minus: values(&points(e.child("minus"), self.data).0),
            },
            _ => ErrorAmount::Fixed(v.unwrap_or(1.0)),
        };
        let default = Line {
            width: 0.75,
            color: Rgba::rgb(0x40, 0x40, 0x40),
            dash: Vec::new(),
        };
        let line = match self.paint.line(e.child("spPr"), 0.75) {
            Some(None) => return None,
            Some(Some(l)) => l,
            None => default,
        };
        Some(ErrorBars {
            dir,
            ends,
            amount,
            no_end_cap: flag(e, "noEndCap").unwrap_or(false),
            line,
        })
    }

    fn marker(
        &self,
        s: &El,
        color: Rgba,
        group_markers: bool,
        auto_symbol: Symbol,
    ) -> Option<Marker> {
        let m = s.child("marker");
        let symbol = m.and_then(|m| val(m, "symbol"));
        let shown = match symbol {
            Some("none") => false,
            Some(_) => true,
            None => group_markers,
        };
        if !shown {
            return None;
        }
        let sp = m.and_then(|m| m.child("spPr"));
        Some(Marker {
            symbol: match symbol {
                Some("square") => Symbol::Square,
                Some("diamond") => Symbol::Diamond,
                Some("triangle") => Symbol::Triangle,
                Some("circle") => Symbol::Circle,
                Some("x") => Symbol::X,
                Some("star") => Symbol::Star,
                Some("plus") => Symbol::Plus,
                Some("dash") => Symbol::Dash,
                Some("dot") => Symbol::Dot,
                _ => auto_symbol,
            },
            // An automatic marker (no symbol given) is 7 points, a chosen one 5.
            size: m
                .and_then(|m| num(m, "size"))
                .unwrap_or(if symbol.is_none() { 7.0 } else { 5.0 })
                .clamp(2.0, 72.0) as f32,
            fill: self.paint.fill(sp).flatten().unwrap_or(color),
            line: self
                .paint
                .line(sp, 0.75)
                .flatten()
                .map_or(color, |l| l.color),
        })
    }

    fn labels(&self, d: Option<&El>, series_format: &str) -> Option<DataLabels> {
        let d = d?;
        if flag(d, "delete") == Some(true) {
            return None;
        }
        let on = |k: &str| flag(d, k).unwrap_or(false);
        let l = DataLabels {
            value: on("showVal"),
            percent: on("showPercent"),
            category: on("showCatName"),
            series: on("showSerName"),
            format: d
                .child("numFmt")
                .filter(|n| !matches!(n.get("sourceLinked"), Some("1" | "true")))
                .and_then(|n| n.get("formatCode"))
                .map(str::to_string)
                .or_else(|| Some(series_format.to_string()).filter(|f| !f.is_empty())),
            position: val(d, "dLblPos").map(str::to_string),
            separator: d
                .child("separator")
                .map(|s| s.text())
                .unwrap_or_else(|| ", ".into()),
            style: self.paint.text(d.child("txPr"), &self.base),
        };
        l.any().then_some(l)
    }

    fn title(&self, t: &El, size: f32, auto: impl FnOnce() -> String) -> Option<Title> {
        let tx = t.child("tx");
        let rich = tx.and_then(|t| t.child("rich"));
        let text = match (tx, rich) {
            (_, Some(r)) => r
                .els()
                .filter(|p| p.local() == "p")
                .map(|p| {
                    p.els()
                        .filter(|r| matches!(r.local(), "r" | "fld"))
                        .filter_map(|r| r.child("t"))
                        .map(|t| t.text())
                        .collect::<String>()
                })
                .collect::<Vec<_>>()
                .join("\n"),
            (Some(tx), None) => labels(&points(Some(tx), self.data).0, &self.opts).join(" "),
            (None, None) => auto(),
        };
        let text = text.trim().to_string();
        if text.is_empty() {
            return None;
        }
        let base = TextStyle {
            size,
            bold: true,
            ..self.base.clone()
        };
        Some(Title {
            text,
            overlay: flag(t, "overlay").unwrap_or(false),
            style: self.paint.text(rich.or(t.child("txPr")), &base),
        })
    }

    fn axis(&self, a: &El) -> Axis {
        let kind = match a.local() {
            "valAx" => AxisKind::Value,
            "dateAx" => AxisKind::Date,
            _ => AxisKind::Category,
        };
        let scaling = a.child("scaling");
        let sn = |k: &str| scaling.and_then(|s| num(s, k));
        // Office's default axis and gridline grey (RGB 134, 134, 134) on every axis.
        let grey = Rgba::rgb(0x86, 0x86, 0x86);
        let grid = a.child("majorGridlines").map(|g| {
            self.paint.line(g.child("spPr"), 0.75).unwrap_or(Some(Line {
                width: 0.75,
                color: grey,
                dash: Vec::new(),
            }))
        });
        let default_line = Some(Line {
            width: 0.75,
            color: grey,
            dash: Vec::new(),
        });
        Axis {
            id: a.child("axId").and_then(axis_id).unwrap_or(0),
            kind,
            side: match val(a, "axPos") {
                Some("l") => Side::Left,
                Some("r") => Side::Right,
                Some("t") => Side::Top,
                _ => Side::Bottom,
            },
            deleted: flag(a, "delete").unwrap_or(false),
            min: sn("min"),
            max: sn("max"),
            major_unit: num(a, "majorUnit").filter(|u| *u > 0.0),
            reversed: scaling.and_then(|s| val(s, "orientation")) == Some("maxMin"),
            format: a.child("numFmt").and_then(|n| {
                Some((
                    n.get("formatCode")?.to_string(),
                    matches!(n.get("sourceLinked"), Some("1" | "true")),
                ))
            }),
            gridlines: grid.flatten(),
            line: self
                .paint
                .line(a.child("spPr"), 0.75)
                .unwrap_or(default_line),
            labels: match val(a, "tickLblPos") {
                Some("low") => TickLabels::Low,
                Some("high") => TickLabels::High,
                Some("none") => TickLabels::None,
                _ => TickLabels::NextTo,
            },
            text: self.paint.text(a.child("txPr"), &self.base),
            crosses: match (num(a, "crossesAt"), val(a, "crosses")) {
                (Some(v), _) => Crosses::At(v),
                (None, Some("min")) => Crosses::Min,
                (None, Some("max")) => Crosses::Max,
                _ => Crosses::AutoZero,
            },
            cross_axis: a.child("crossAx").and_then(axis_id).unwrap_or(0),
            between: val(a, "crossBetween").map(|v| v != "midCat"),
            title: a
                .child("title")
                .and_then(|t| self.title(t, self.base.size, || "Axis Title".to_string())),
            major_ticks: tick_mark(a, "majorTickMark"),
            log_base: (kind == AxisKind::Value)
                .then(|| sn("logBase"))
                .flatten()
                .filter(|b| (2.0..=1000.0).contains(b)),
            minor_ticks: tick_mark(a, "minorTickMark"),
        }
    }
}

/// An axis' `c:majorTickMark` or `c:minorTickMark`; `cross` when it is missing (the schema
/// default).
fn tick_mark(a: &El, name: &str) -> TickMark {
    match a.child(name).map(|t| t.get("val").unwrap_or("cross")) {
        Some("out") => TickMark::Out,
        Some("in") => TickMark::In,
        Some("none") => TickMark::None,
        _ => TickMark::Cross,
    }
}
