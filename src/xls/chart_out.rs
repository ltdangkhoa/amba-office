//! A [`BiffChart`] as a DrawingML chart part (`xl/charts/chartN.xml`) of the xlsx twin
//! (X2P-F4c). Series keep their sheet references (`c:f`), so the grid reads the workbook's
//! cells; the `.xls` cache is written next to them. Automatic colours follow Excel 97–2003:
//! the chart fill and line colours of the workbook palette (indexes 24–31 and 32–39), a
//! silver plot area. A chart with no type drawn here keeps an empty `c:surfaceChart`, which
//! the renderer shows as a framed stand-in with the chart title.

use std::fmt::Write as _;

use super::chart::{
    Axis, BiffChart, Cached, Data, DataLabels, Fill, Group, Grouping, Kind, Label, Line, Series,
};
use crate::xlsx_pack::esc;

const C_NS: &str = "http://schemas.openxmlformats.org/drawingml/2006/chart";
const A_NS: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";

/// The BIFF palette (`icv` 8 onwards) colour at `icv`.
fn icv(palette: &[u32], icv: usize) -> u32 {
    palette.get(icv.wrapping_sub(8)).copied().unwrap_or(0)
}

fn solid(rgb: u32) -> String {
    format!("<a:solidFill><a:srgbClr val=\"{rgb:06X}\"/></a:solidFill>")
}

fn fill_xml(f: Fill, auto: u32) -> String {
    match f {
        Fill::None => "<a:noFill/>".into(),
        Fill::Solid(c) => solid(c.unwrap_or(auto)),
    }
}

fn line_xml(l: &Line, auto: u32) -> String {
    if l.none {
        return "<a:ln><a:noFill/></a:ln>".into();
    }
    let w = match l.weight {
        -1 => 3175,
        1 => 19050,
        2 => 28575,
        _ => 9525,
    };
    let dash = match l.dash {
        1 => "<a:prstDash val=\"dash\"/>",
        2 => "<a:prstDash val=\"sysDot\"/>",
        3 => "<a:prstDash val=\"dashDot\"/>",
        4 => "<a:prstDash val=\"lgDashDotDot\"/>",
        _ => "",
    };
    format!(
        "<a:ln w=\"{w}\">{}{dash}</a:ln>",
        solid(l.color.unwrap_or(auto))
    )
}

fn rich(text: &str) -> String {
    let paras: String = text
        .split(['\n', '\r'])
        .filter(|l| !l.is_empty())
        .map(|l| format!("<a:p><a:r><a:t>{}</a:t></a:r></a:p>", esc(l)))
        .collect();
    format!("<c:rich><a:bodyPr/><a:lstStyle/>{paras}</c:rich>")
}

/// `c:title`: literal, from a cell, or automatic.
fn title(l: &Label) -> String {
    let tx = match (&l.text, &l.formula) {
        (Some(t), _) if !t.is_empty() => format!("<c:tx>{}</c:tx>", rich(t)),
        (_, Some(f)) => format!("<c:tx><c:strRef><c:f>{}</c:f></c:strRef></c:tx>", esc(f)),
        _ => String::new(),
    };
    format!("<c:title>{tx}<c:overlay val=\"0\"/></c:title>")
}

fn cache(points: &[Option<Cached>], numbers: bool) -> String {
    let mut s = String::new();
    if numbers {
        s.push_str("<c:formatCode>General</c:formatCode>");
    }
    let _ = write!(s, "<c:ptCount val=\"{}\"/>", points.len());
    for (i, p) in points.iter().enumerate() {
        let v = match p {
            Some(Cached::Num(n)) if numbers => n.to_string(),
            Some(Cached::Num(n)) => super::formula::number_text(*n),
            Some(Cached::Text(t)) if !numbers => esc(t),
            _ => continue,
        };
        let _ = write!(s, "<c:pt idx=\"{i}\"><c:v>{v}</c:v></c:pt>");
    }
    s
}

/// A series' categories, values or sizes in `tag`; `numbers` for values.
fn data(tag: &str, d: &Data, numbers: bool) -> String {
    let numbers = numbers
        || (!d.cache.is_empty()
            && d.cache
                .iter()
                .flatten()
                .all(|c| matches!(c, Cached::Num(_))));
    let (kind, has_cache) = (if numbers { "num" } else { "str" }, !d.cache.is_empty());
    let inner = match &d.formula {
        Some(f) => {
            let c = if has_cache {
                format!(
                    "<c:{kind}Cache>{}</c:{kind}Cache>",
                    cache(&d.cache, numbers)
                )
            } else {
                String::new()
            };
            format!("<c:{kind}Ref><c:f>{}</c:f>{c}</c:{kind}Ref>", esc(f))
        }
        None if has_cache => format!("<c:{kind}Lit>{}</c:{kind}Lit>", cache(&d.cache, numbers)),
        None => return String::new(),
    };
    format!("<c:{tag}>{inner}</c:{tag}>")
}

/// One `c:ser`; `n` is its index among the drawn series.
/// `c:dLbls` of a series; a position the plot type does not allow is left to the default.
fn labels_xml(l: &DataLabels, kind: &Kind) -> String {
    let allowed: &[&str] = match kind {
        Kind::Pie { hole, .. } if *hole > 0 => &[],
        Kind::Pie { .. } => &["bestFit", "ctr", "inEnd", "outEnd"],
        Kind::Bar { grouping, .. } if *grouping != Grouping::Standard => {
            &["ctr", "inBase", "inEnd"]
        }
        Kind::Bar { .. } => &["ctr", "inBase", "inEnd", "outEnd"],
        Kind::Line(_) | Kind::Scatter { .. } => &["b", "ctr", "l", "r", "t"],
        _ => &[],
    };
    let pos = l
        .position
        .filter(|p| allowed.contains(p))
        .map(|p| format!("<c:dLblPos val=\"{p}\"/>"))
        .unwrap_or_default();
    let b = |v: bool| u8::from(v);
    format!(
        "<c:dLbls><c:spPr><a:noFill/><a:ln><a:noFill/></a:ln></c:spPr>{pos}<c:showLegendKey val=\"0\"/><c:showVal val=\"{}\"/><c:showCatName val=\"{}\"/><c:showSerName val=\"{}\"/><c:showPercent val=\"{}\"/><c:showBubbleSize val=\"0\"/></c:dLbls>",
        b(l.value),
        b(l.category),
        b(l.series),
        b(l.percent && matches!(kind, Kind::Pie { .. })),
    )
}

fn series(s: &Series, n: usize, kind: &Kind, palette: &[u32]) -> String {
    let auto_fill = icv(palette, 24 + n % 8);
    let auto_line = icv(palette, 32 + n % 8);
    let mut x = format!("<c:ser><c:idx val=\"{n}\"/><c:order val=\"{n}\"/>");
    if let Some(f) = &s.name.formula {
        let _ = write!(x, "<c:tx><c:strRef><c:f>{}</c:f></c:strRef></c:tx>", esc(f));
    } else if let Some(t) = &s.name_text {
        let _ = write!(x, "<c:tx><c:v>{}</c:v></c:tx>", esc(t));
    }
    let lined = matches!(
        kind,
        Kind::Line(_) | Kind::Scatter { bubble: false } | Kind::Radar { filled: false }
    );
    let sp = if lined {
        let l = s.line.unwrap_or(Line {
            none: false,
            dash: 0,
            weight: 1,
            color: None,
        });
        line_xml(&l, auto_line)
    } else {
        let border = s.line.map_or_else(
            || {
                "<a:ln w=\"9525\"><a:solidFill><a:srgbClr val=\"000000\"/></a:solidFill></a:ln>"
                    .into()
            },
            |l| line_xml(&l, 0),
        );
        let fill = if matches!(kind, Kind::Pie { .. }) && s.fill.is_none() {
            String::new()
        } else {
            fill_xml(s.fill.unwrap_or(Fill::Solid(None)), auto_fill)
        };
        format!("{fill}{border}")
    };
    let _ = write!(x, "<c:spPr>{sp}</c:spPr>");
    if lined && s.markers == Some(false) {
        x.push_str("<c:marker><c:symbol val=\"none\"/></c:marker>");
    }
    if matches!(kind, Kind::Bar { .. }) {
        x.push_str("<c:invertIfNegative val=\"0\"/>");
    }
    for (i, f) in &s.points {
        let auto = icv(palette, 24 + usize::from(*i) % 8);
        let _ = write!(
            x,
            "<c:dPt><c:idx val=\"{i}\"/><c:spPr>{}</c:spPr></c:dPt>",
            fill_xml(*f, auto)
        );
    }
    if let Some(l) = &s.labels {
        x.push_str(&labels_xml(l, kind));
    }
    match kind {
        Kind::Scatter { bubble } => {
            x.push_str(&data("xVal", &s.categories, true));
            x.push_str(&data("yVal", &s.values, true));
            if *bubble {
                x.push_str(&data("bubbleSize", &s.bubbles, true));
                x.push_str("<c:bubble3D val=\"0\"/>");
            } else {
                x.push_str("<c:smooth val=\"0\"/>");
            }
        }
        _ => {
            x.push_str(&data("cat", &s.categories, false));
            x.push_str(&data("val", &s.values, true));
            if matches!(kind, Kind::Line(_)) {
                x.push_str("<c:smooth val=\"0\"/>");
            }
        }
    }
    x.push_str("</c:ser>");
    x
}

fn grouping(g: Grouping, bar: bool) -> &'static str {
    match g {
        Grouping::Standard if bar => "clustered",
        Grouping::Standard => "standard",
        Grouping::Stacked => "stacked",
        Grouping::Percent => "percentStacked",
    }
}

/// The axis ids of a group: primary 1/2, secondary 3/4.
fn ax_ids(g: &Group) -> (u32, u32) {
    if g.secondary {
        (3, 4)
    } else {
        (1, 2)
    }
}

/// One chart group with its series (`n0` = index of its first drawn series).
fn group(g: &Group, ser: &[&Series], n0: usize, palette: &[u32]) -> String {
    let vary = format!("<c:varyColors val=\"{}\"/>", u8::from(g.varied));
    let body: String = ser
        .iter()
        .enumerate()
        .map(|(i, s)| series(s, n0 + i, &g.kind, palette))
        .collect();
    let (a, b) = ax_ids(g);
    let axes = format!("<c:axId val=\"{a}\"/><c:axId val=\"{b}\"/>");
    match &g.kind {
        Kind::Bar {
            horizontal,
            grouping: gr,
            gap,
            overlap,
        } => {
            let overlap = match gr {
                Grouping::Standard => *overlap,
                _ => 100,
            };
            format!(
                "<c:barChart><c:barDir val=\"{}\"/><c:grouping val=\"{}\"/>{vary}{body}<c:gapWidth val=\"{gap}\"/><c:overlap val=\"{overlap}\"/>{axes}</c:barChart>",
                if *horizontal { "bar" } else { "col" },
                grouping(*gr, true)
            )
        }
        Kind::Line(gr) => format!(
            "<c:lineChart><c:grouping val=\"{}\"/>{vary}{body}<c:marker val=\"1\"/>{axes}</c:lineChart>",
            grouping(*gr, false)
        ),
        Kind::Area(gr) => format!(
            "<c:areaChart><c:grouping val=\"{}\"/>{vary}{body}{axes}</c:areaChart>",
            grouping(*gr, false)
        ),
        Kind::Pie { start, hole } if *hole > 0 => format!(
            "<c:doughnutChart>{vary}{body}<c:firstSliceAng val=\"{start}\"/><c:holeSize val=\"{}\"/></c:doughnutChart>",
            (*hole).clamp(10, 90)
        ),
        Kind::Pie { start, .. } => format!(
            "<c:pieChart>{vary}{body}<c:firstSliceAng val=\"{start}\"/></c:pieChart>"
        ),
        Kind::Scatter { bubble: true } => format!(
            "<c:bubbleChart>{vary}{body}<c:bubbleScale val=\"100\"/>{axes}</c:bubbleChart>"
        ),
        Kind::Scatter { bubble: false } => format!(
            "<c:scatterChart><c:scatterStyle val=\"lineMarker\"/>{vary}{body}{axes}</c:scatterChart>"
        ),
        Kind::Radar { filled } => format!(
            "<c:radarChart><c:radarStyle val=\"{}\"/>{vary}{body}{axes}</c:radarChart>",
            if *filled { "filled" } else { "marker" }
        ),
        Kind::Other => "<c:surfaceChart/>".into(),
    }
}

/// One axis element. `kind` 0 category, 1 value; `x_values`: a scatter's X axis (a value axis).
struct AxisSpec<'a> {
    id: u32,
    cross: u32,
    category: bool,
    pos: &'static str,
    deleted: bool,
    max_cross: bool,
    info: Option<&'a Axis>,
}

fn axis(a: &AxisSpec<'_>) -> String {
    let info = a.info;
    let mut scaling = format!(
        "<c:orientation val=\"{}\"/>",
        if info.is_some_and(|i| i.reversed) {
            "maxMin"
        } else {
            "minMax"
        }
    );
    if !a.category {
        if let Some(v) = info.and_then(|i| i.max) {
            let _ = write!(scaling, "<c:max val=\"{v}\"/>");
        }
        if let Some(v) = info.and_then(|i| i.min) {
            let _ = write!(scaling, "<c:min val=\"{v}\"/>");
        }
    }
    let tag = if a.category { "catAx" } else { "valAx" };
    let mut s = format!(
        "<c:{tag}><c:axId val=\"{}\"/><c:scaling>{scaling}</c:scaling><c:delete val=\"{}\"/><c:axPos val=\"{}\"/>",
        a.id,
        u8::from(a.deleted),
        a.pos
    );
    if info.is_some_and(|i| i.gridlines) {
        s.push_str("<c:majorGridlines/>");
    }
    if let Some(t) = info.and_then(|i| i.title.as_ref()) {
        s.push_str(&title(t));
    }
    let labels = match info.map_or(3, |i| i.labels) {
        0 => "none",
        1 => "low",
        2 => "high",
        _ => "nextTo",
    };
    let _ = write!(
        s,
        "<c:numFmt formatCode=\"General\" sourceLinked=\"1\"/><c:majorTickMark val=\"out\"/><c:minorTickMark val=\"none\"/><c:tickLblPos val=\"{labels}\"/><c:crossAx val=\"{}\"/><c:crosses val=\"{}\"/>",
        a.cross,
        if a.max_cross { "max" } else { "autoZero" }
    );
    if a.category {
        s.push_str("<c:auto val=\"1\"/><c:lblAlgn val=\"ctr\"/><c:lblOffset val=\"100\"/>");
    } else {
        s.push_str("<c:crossBetween val=\"between\"/>");
        if let Some(m) = info.and_then(|i| i.major) {
            let _ = write!(s, "<c:majorUnit val=\"{m}\"/>");
        }
    }
    let _ = write!(s, "</c:{tag}>");
    s
}

/// The axes of the drawn groups: per axis group, X/category then Y/value.
fn axes(c: &BiffChart, groups: &[&Group]) -> String {
    let mut out = String::new();
    for secondary in [false, true] {
        let Some(g) = groups
            .iter()
            .find(|g| g.secondary == secondary && !matches!(g.kind, Kind::Pie { .. }))
        else {
            continue;
        };
        let find = |kind: u16| {
            c.axes
                .iter()
                .find(|a| a.kind == kind && a.secondary == secondary)
        };
        let (x, y) = ax_ids(g);
        let horizontal = matches!(
            g.kind,
            Kind::Bar {
                horizontal: true,
                ..
            }
        );
        let scatter = matches!(g.kind, Kind::Scatter { .. });
        let (xpos, ypos) = match (horizontal, secondary) {
            (true, false) => ("l", "b"),
            (true, true) => ("r", "t"),
            (false, false) => ("b", "l"),
            (false, true) => ("t", "r"),
        };
        out.push_str(&axis(&AxisSpec {
            id: x,
            cross: y,
            category: !scatter,
            pos: xpos,
            deleted: secondary || find(0).is_none(),
            max_cross: false,
            info: find(0),
        }));
        out.push_str(&axis(&AxisSpec {
            id: y,
            cross: x,
            category: false,
            pos: ypos,
            deleted: find(1).is_none(),
            max_cross: secondary,
            info: find(1),
        }));
    }
    out
}

/// The chart part.
pub fn chart_xml(c: &BiffChart, palette: &[u32]) -> String {
    let mut drawn: Vec<(&Group, Vec<&Series>)> = c
        .groups
        .iter()
        .enumerate()
        .map(|(i, g)| {
            let ser = c.series.iter().filter(|s| !s.aux && s.group == i).collect();
            (g, ser)
        })
        .filter(|(_, s): &(_, Vec<_>)| !s.is_empty())
        .collect();
    // A chart without series (a template filled later) keeps its first group: the grid draws
    // its blank area, as Excel does.
    if drawn.is_empty() {
        drawn.extend(c.groups.iter().take(1).map(|g| (g, Vec::new())));
    }
    // A pie shares its plot with nothing: keep the first group alone.
    if drawn
        .iter()
        .any(|(g, _)| matches!(g.kind, Kind::Pie { .. }))
        && drawn.len() > 1
    {
        drawn.truncate(1);
    }
    let mut plot = String::new();
    let mut n = 0;
    if drawn.iter().any(|(g, _)| g.kind == Kind::Other) || drawn.is_empty() {
        plot.push_str("<c:surfaceChart/>");
    } else {
        for (g, ser) in &drawn {
            plot.push_str(&group(g, ser, n, palette));
            n += ser.len();
        }
        let groups: Vec<&Group> = drawn.iter().map(|(g, _)| *g).collect();
        plot.push_str(&axes(c, &groups));
    }
    let plot_fill = fill_xml(c.plot_fill.unwrap_or(Fill::Solid(None)), icv(palette, 22));
    let head = match &c.title {
        Some(t) => title(t),
        None => "<c:autoTitleDeleted val=\"1\"/>".into(),
    };
    let legend = c.legend.map_or(String::new(), |pos| {
        format!("<c:legend><c:legendPos val=\"{pos}\"/><c:overlay val=\"0\"/></c:legend>")
    });
    let chart_fill = fill_xml(c.chart_fill.unwrap_or(Fill::Solid(None)), 0xFF_FFFF);
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<c:chartSpace xmlns:c=\"{C_NS}\" xmlns:a=\"{A_NS}\"><c:roundedCorners val=\"0\"/><c:chart>{head}<c:plotArea><c:layout/>{plot}<c:spPr>{plot_fill}</c:spPr></c:plotArea>{legend}<c:plotVisOnly val=\"1\"/><c:dispBlanksAs val=\"gap\"/></c:chart><c:spPr>{chart_fill}<a:ln w=\"9525\"><a:solidFill><a:srgbClr val=\"000000\"/></a:solidFill></a:ln></c:spPr></c:chartSpace>"
    )
}
