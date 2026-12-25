//! Native charts: read series (names, categories, values from the caches) and rewrite
//! series data in the chart part — caches, `c:f` ranges, added series cloned from the last
//! one (formatting kept), removed series dropped — plus the plan of cells the embedded
//! workbook needs so cached values and workbook stay consistent (`chart_data`).

use crate::verifier::xml::{El, Node};
use serde::Deserialize;

use super::text::{set_paragraphs, ParaSpec};
use super::EResult;
use crate::xlsx::{cell_name, fmt_num, parse_range};
use crate::xml_chars::clean;

/// Plot types whose series have `c:cat` / `c:val` (scatter and bubble charts use x/y
/// values and are not edited here).
pub const EDITABLE: &[&str] = &[
    "barChart",
    "bar3DChart",
    "lineChart",
    "line3DChart",
    "pieChart",
    "pie3DChart",
    "doughnutChart",
    "ofPieChart",
    "areaChart",
    "area3DChart",
    "radarChart",
    "stockChart",
];

/// One series as read from the chart part's caches.
#[derive(Debug, Clone, Default, serde::Serialize)]
pub struct SeriesData {
    /// Series name (`c:tx`); empty when the series has none.
    pub name: String,
    /// Category labels (or x values) from the cache, in point order.
    pub categories: Vec<String>,
    /// Values (or y values) from the cache; `None` for points without a value.
    pub values: Vec<Option<f64>>,
    /// The values' source range (`c:f`, e.g. `Sheet1!$B$2:$B$5`) in the embedded workbook.
    pub values_ref: Option<String>,
}

/// What a chart part shows (see [`read`]).
#[derive(Debug, Clone, Default, serde::Serialize)]
pub struct ChartData {
    /// Local names of the plot types, e.g. `barChart`, `lineChart` (several for combo charts).
    pub types: Vec<String>,
    /// Title text; `None` when the chart has no title text.
    pub title: Option<String>,
    /// Every series of every plot, in document order.
    pub series: Vec<SeriesData>,
}

/// A series given by the caller; `values` omitted keeps the series' current values.
#[derive(Debug, Clone, Deserialize)]
pub struct SeriesIn {
    /// New series name; `None` keeps the current name.
    #[serde(default)]
    pub name: Option<String>,
    /// New values, one per category (`null` = no value); `None` keeps the current values.
    #[serde(default)]
    pub values: Option<Vec<Option<f64>>>,
}

/// A value the embedded workbook must hold after the edit.
#[derive(Debug, Clone, PartialEq)]
pub enum CellVal {
    /// A text cell.
    Text(String),
    /// A numeric cell.
    Num(f64),
    /// An empty cell.
    Clear,
}

/// Cells the embedded workbook must hold so it matches the rewritten chart caches.
#[derive(Debug, Clone, Default)]
pub struct CellPlan {
    /// (sheet, row, col) 0-based → value; clears for cells of shrunk/removed ranges.
    pub cells: Vec<(String, u32, u32, CellVal)>,
}

fn cache_points(cache: &El) -> Vec<Option<String>> {
    let n: usize = cache
        .child("ptCount")
        .and_then(|p| p.get("val"))
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    let mut out = vec![None; n.min(100_000)];
    for pt in cache.els().filter(|e| e.local() == "pt") {
        let i: usize = pt
            .get("idx")
            .and_then(|v| v.parse().ok())
            .unwrap_or(usize::MAX);
        if i < out.len() {
            out[i] = pt.child("v").map(|v| v.text());
        }
    }
    out
}

fn data_points(src: Option<&El>) -> Vec<Option<String>> {
    let Some(src) = src else { return vec![] };
    for c in src.els() {
        match c.local() {
            "strRef" | "numRef" => {
                if let Some(cache) = c.els().find(|e| e.local().ends_with("Cache")) {
                    return cache_points(cache);
                }
            }
            "strLit" | "numLit" => return cache_points(c),
            "multiLvlStrRef" => {
                if let Some(lvl) = c.child("multiLvlStrCache").and_then(|m| m.child("lvl")) {
                    let mut out = cache_points(c.child("multiLvlStrCache").unwrap());
                    for pt in lvl.els().filter(|e| e.local() == "pt") {
                        let i: usize = pt
                            .get("idx")
                            .and_then(|v| v.parse().ok())
                            .unwrap_or(usize::MAX);
                        if i < out.len() {
                            out[i] = pt.child("v").map(|v| v.text());
                        }
                    }
                    return out;
                }
            }
            _ => {}
        }
    }
    vec![]
}

fn ref_f(src: Option<&El>) -> Option<String> {
    src?.els()
        .find(|c| c.local().ends_with("Ref"))?
        .child("f")
        .map(|f| f.text())
}

fn series_name(ser: &El) -> String {
    let Some(tx) = ser.child("tx") else {
        return String::new();
    };
    if let Some(v) = tx.child("v") {
        return v.text();
    }
    data_points(Some(tx))
        .into_iter()
        .flatten()
        .next()
        .unwrap_or_default()
}

/// The plot-type elements (`c:barChart`, `c:lineChart`, …) of a chart part's plot area.
pub fn plot_charts(root: &El) -> Vec<&El> {
    root.child("chart")
        .and_then(|c| c.child("plotArea"))
        .map(|p| p.els().filter(|e| e.local().ends_with("Chart")).collect())
        .unwrap_or_default()
}

/// Reads type(s), title and series of a chart part (`c:chartSpace` root).
pub fn read(root: &El) -> ChartData {
    let mut d = ChartData {
        title: root
            .child("chart")
            .and_then(|c| c.child("title"))
            .map(|t| t.find_all("t").iter().map(|x| x.text()).collect::<String>())
            .filter(|t| !t.is_empty()),
        ..Default::default()
    };
    for pc in plot_charts(root) {
        d.types.push(pc.local().to_string());
        for ser in pc.els().filter(|e| e.local() == "ser") {
            let cat = ser.child("cat").or_else(|| ser.child("xVal"));
            let val = ser.child("val").or_else(|| ser.child("yVal"));
            d.series.push(SeriesData {
                name: series_name(ser),
                categories: data_points(cat)
                    .into_iter()
                    .map(|v| v.unwrap_or_default())
                    .collect(),
                values: data_points(val)
                    .into_iter()
                    .map(|v| v.and_then(|s| s.parse().ok()))
                    .collect(),
                values_ref: ref_f(val),
            });
        }
    }
    d
}

/// A parsed `Sheet!$A$2:$A$5` reference.
#[derive(Debug, Clone)]
struct Area {
    sheet_raw: String,
    sheet: String,
    r0: u32,
    c0: u32,
    r1: u32,
    c1: u32,
}

impl Area {
    fn parse(f: &str) -> Option<Area> {
        let (s, r) = f.rsplit_once('!')?;
        let (a, b) = parse_range(r).ok()?;
        let sheet = s
            .trim_start_matches('=')
            .trim_matches('\'')
            .replace("''", "'");
        Some(Area {
            sheet_raw: s.trim_start_matches('=').to_string(),
            sheet,
            r0: a.row,
            c0: a.col,
            r1: b.row,
            c1: b.col,
        })
    }
    fn horizontal(&self) -> bool {
        self.r0 == self.r1 && self.c1 > self.c0
    }
    fn cells(&self) -> Vec<(u32, u32)> {
        let mut v = vec![];
        for r in self.r0..=self.r1 {
            for c in self.c0..=self.c1 {
                v.push((r, c));
            }
        }
        v
    }
    /// `n` cells from the same start in the same direction (a 1-cell area runs down).
    fn resized(&self, n: usize, horizontal: bool) -> Area {
        let n = n.max(1) as u32 - 1;
        let mut a = self.clone();
        if horizontal {
            a.r1 = a.r0;
            a.c1 = a.c0 + n;
        } else {
            a.c1 = a.c0;
            a.r1 = a.r0 + n;
        }
        a
    }
    fn shifted(&self, horizontal: bool) -> Area {
        let mut a = self.clone();
        if horizontal {
            a.r0 += 1;
            a.r1 += 1;
        } else {
            a.c0 += 1;
            a.c1 += 1;
        }
        a
    }
    fn fmt(&self) -> String {
        let abs = |r: u32, c: u32| {
            let n = cell_name(r, c);
            let split = n.find(|ch: char| ch.is_ascii_digit()).unwrap_or(n.len());
            format!("${}${}", &n[..split], &n[split..])
        };
        if (self.r0, self.c0) == (self.r1, self.c1) {
            format!("{}!{}", self.sheet_raw, abs(self.r0, self.c0))
        } else {
            format!(
                "{}!{}:{}",
                self.sheet_raw,
                abs(self.r0, self.c0),
                abs(self.r1, self.c1)
            )
        }
    }
}

fn write_cache(cache: &mut El, vals: &[Option<String>]) {
    let keep: Vec<Node> = cache
        .children
        .iter()
        .filter(|n| matches!(n, Node::El(e) if e.local() == "formatCode"))
        .cloned()
        .collect();
    let ext: Vec<Node> = cache
        .children
        .iter()
        .filter(|n| matches!(n, Node::El(e) if e.local() == "extLst"))
        .cloned()
        .collect();
    let prefix = cache
        .name
        .split(':')
        .next()
        .filter(|_| cache.name.contains(':'))
        .map(|p| format!("{p}:"))
        .unwrap_or_default();
    cache.children = keep;
    // A numeric cache always names its format (readers fall back to General otherwise, but
    // some refuse a cache without one).
    if matches!(cache.local(), "numCache" | "numLit") && cache.child("formatCode").is_none() {
        cache.children.push(Node::El(
            El::new(&format!("{prefix}formatCode")).with_text("General"),
        ));
    }
    cache.children.push(Node::El(
        El::new(&format!("{prefix}ptCount")).with_attr("val", &vals.len().to_string()),
    ));
    for (i, v) in vals.iter().enumerate() {
        if let Some(v) = v {
            cache.children.push(Node::El(
                El::new(&format!("{prefix}pt"))
                    .with_attr("idx", &i.to_string())
                    .with_child(El::new(&format!("{prefix}v")).with_text(v)),
            ));
        }
    }
    cache.children.extend(ext);
}

/// Rewrites a `c:cat` / `c:val` / `c:tx` source: cache, and its range when it has one.
/// Returns the old and new areas.
fn write_source(
    src: &mut El,
    vals: &[Option<String>],
    numeric: bool,
    len_area: Option<usize>,
    horizontal: Option<bool>,
    base: Option<&Area>,
) -> (Option<Area>, Option<Area>) {
    let reff = src
        .els_mut()
        .find(|c| c.local().ends_with("Ref") && c.local() != "multiLvlStrRef");
    if let Some(r) = reff {
        let old = r.child("f").and_then(|f| Area::parse(&f.text()));
        let start = base.cloned().or(old.clone());
        let new = start.map(|a| {
            let h = horizontal.unwrap_or_else(|| a.horizontal());
            a.resized(len_area.unwrap_or(vals.len()), h)
        });
        if let (Some(n), Some(f)) = (&new, r.child_mut("f")) {
            f.set_text(&n.fmt());
        }
        let want_num = numeric && r.local() == "numRef";
        let cache_name = if want_num { "numCache" } else { "strCache" };
        let ref_name = if want_num { "numRef" } else { "strRef" };
        let prefix = r
            .name
            .split(':')
            .next()
            .filter(|_| r.name.contains(':'))
            .map(|p| format!("{p}:"))
            .unwrap_or_default();
        if r.local() != ref_name {
            r.name = format!("{prefix}{ref_name}");
            r.children
                .retain(|n| matches!(n, Node::El(e) if e.local() == "f"));
        }
        if !r.els().any(|e| e.local() == cache_name) {
            r.children
                .retain(|n| !matches!(n, Node::El(e) if e.local().ends_with("Cache")));
            r.children
                .push(Node::El(El::new(&format!("{prefix}{cache_name}"))));
        }
        let cache = r
            .els_mut()
            .find(|e| e.local() == cache_name)
            .expect("cache");
        write_cache(cache, vals);
        return (old, new);
    }
    let has_lit = src
        .els()
        .any(|c| c.local() == "strLit" || c.local() == "numLit");
    if has_lit {
        if let Some(lit) = src
            .els_mut()
            .find(|c| c.local() == "strLit" || c.local() == "numLit")
        {
            write_cache(lit, vals);
        }
    } else if let Some(v) = src.child_mut("v") {
        v.set_text(vals.first().cloned().flatten().as_deref().unwrap_or(""));
    }
    (None, None)
}

fn num_text(v: Option<f64>) -> Option<String> {
    v.map(fmt_num)
}

/// Sets the chart title (rich text, formatting of the existing title kept).
pub fn set_title(root: &mut El, title: &str) {
    let Some(chart) = root.child_mut("chart") else {
        return;
    };
    if chart.child("title").is_none() {
        let t = El::new("c:title").with_child(
            El::new("c:tx").with_child(
                El::new("c:rich")
                    .with_child(El::new("a:bodyPr"))
                    .with_child(El::new("a:lstStyle"))
                    .with_child(El::new("a:p")),
            ),
        );
        chart.children.insert(
            0,
            Node::El(t.with_child(El::new("c:overlay").with_attr("val", "0"))),
        );
    }
    if let Some(a) = chart.child_mut("autoTitleDeleted") {
        a.set("val", "0");
    }
    let t = chart.child_mut("title").expect("title");
    if t.child("tx").and_then(|x| x.child("rich")).is_none() {
        t.children
            .retain(|n| !matches!(n, Node::El(e) if e.local() == "tx"));
        t.children.insert(
            0,
            Node::El(
                El::new("c:tx").with_child(
                    El::new("c:rich")
                        .with_child(El::new("a:bodyPr"))
                        .with_child(El::new("a:lstStyle"))
                        .with_child(El::new("a:p")),
                ),
            ),
        );
    }
    let rich = t
        .child_mut("tx")
        .and_then(|x| x.child_mut("rich"))
        .expect("rich");
    set_paragraphs(rich, &[ParaSpec::Text(title.to_string())]);
}

/// Replaces the chart's data. `categories` None keeps the current categories. Series i
/// takes `series[i]`; series past the list are kept (their values must still fit the
/// categories) unless `remove_others`. Returns the workbook cell plan.
pub fn set_data(
    root: &mut El,
    categories: Option<&[String]>,
    series: &[SeriesIn],
    remove_others: bool,
) -> EResult<CellPlan> {
    let data = read(root);
    if let Some(t) = data.types.iter().find(|t| !EDITABLE.contains(&t.as_str())) {
        return Err(format!("{t} charts are not supported by set_chart_data (bar, column, line, pie, doughnut, area, radar, stock are); use office_script"));
    }
    if data.series.is_empty() {
        return Err("the chart has no series to copy the formatting from".into());
    }
    if series.is_empty() && categories.is_none() {
        return Err("give categories and/or series".into());
    }
    let cats: Vec<String> = match categories {
        // As the chart's part holds them: its workbook has to say the same.
        Some(c) => c.iter().map(|c| clean(c).into_owned()).collect(),
        None => data.series[0].categories.clone(),
    };
    let n_final = if remove_others {
        series.len().max(1)
    } else {
        series.len().max(data.series.len())
    };
    // A stock chart's series are its open/high/low/close: their number is fixed.
    if data.types.iter().any(|t| t == "stockChart") && n_final != data.series.len() {
        return Err(format!(
            "a stock chart keeps its {} series (open, high, low, close)",
            data.series.len()
        ));
    }
    let mut resolved: Vec<(Option<String>, Vec<Option<f64>>)> = vec![];
    for i in 0..n_final {
        let spec = series.get(i);
        let values = match (spec.and_then(|s| s.values.clone()), data.series.get(i)) {
            (Some(v), _) => v,
            (None, Some(old)) => old.values.clone(),
            (None, None) => return Err(format!("series {} is new: give its values", i + 1)),
        };
        if values.len() != cats.len() {
            return Err(format!(
                "series {} has {} values for {} categories{}",
                i + 1,
                values.len(),
                cats.len(),
                if spec.is_none_or(|s| s.values.is_none()) {
                    " (give its values, or remove_other_series: true)"
                } else {
                    ""
                }
            ));
        }
        let name = spec.and_then(|s| s.name.as_deref());
        resolved.push((name.map(|n| clean(n).into_owned()), values));
    }
    let pies = data
        .types
        .iter()
        .all(|t| t.contains("ie") || t.starts_with("doughnut"));
    if pies && resolved.len() > 1 && data.types.len() == 1 && data.types[0] != "doughnutChart" {
        return Err("a pie chart shows one series".into());
    }
    let numeric_cats = !cats.is_empty() && cats.iter().all(|c| c.trim().parse::<f64>().is_ok());
    let mut plan = CellPlan::default();
    let plot = root
        .child_mut("chart")
        .and_then(|c| c.child_mut("plotArea"))
        .ok_or("chart has no plot area")?;
    // Series positions: (plot chart child index, ser child index).
    let mut pos: Vec<(usize, usize)> = vec![];
    for (pi, n) in plot.children.iter().enumerate() {
        if let Node::El(pc) = n {
            if pc.local().ends_with("Chart") {
                for (si, s) in pc.children.iter().enumerate() {
                    if matches!(s, Node::El(e) if e.local() == "ser") {
                        pos.push((pi, si));
                    }
                }
            }
        }
    }
    let n_old = pos.len();
    // Remove surplus series (from the end so indices stay valid).
    for &(pi, si) in pos[n_final.min(n_old)..].iter().rev() {
        if let Node::El(pc) = &mut plot.children[pi] {
            if let Node::El(ser) = pc.children.remove(si) {
                let tx_area = ser
                    .child("tx")
                    .and_then(|t| ref_f(Some(t)))
                    .and_then(|f| Area::parse(&f));
                let val_area = ref_f(ser.child("val")).and_then(|f| Area::parse(&f));
                for a in [tx_area, val_area].into_iter().flatten() {
                    for (r, c) in a.cells() {
                        plan.cells.push((a.sheet.clone(), r, c, CellVal::Clear));
                    }
                }
            }
        }
    }
    // Add series by cloning the last one.
    let mut next_idx = {
        let mut m = 0u32;
        plot.walk(&mut |e| {
            if e.local() == "ser" {
                for c in e.els().filter(|c| matches!(c.local(), "idx" | "order")) {
                    m = m.max(c.get("val").and_then(|v| v.parse().ok()).unwrap_or(0));
                }
            }
        });
        m + 1
    };
    let mut horizontal_series = false;
    let mut cat_area_new: Option<Area> = None;
    for i in 0..n_final {
        let (pi, si) = if i < n_old {
            pos[i]
        } else {
            let (pi, si) = *pos.last().expect("series");
            let Node::El(pc) = &mut plot.children[pi] else {
                unreachable!()
            };
            let last_ser_idx = pc
                .children
                .iter()
                .rposition(|n| matches!(n, Node::El(e) if e.local() == "ser"))
                .unwrap_or(si);
            let Node::El(prev) = &pc.children[last_ser_idx] else {
                unreachable!()
            };
            let mut ser = prev.clone();
            ser.children
                .retain(|n| !matches!(n, Node::El(e) if e.local() == "extLst"));
            for c in ser
                .els_mut()
                .filter(|c| matches!(c.local(), "idx" | "order"))
            {
                c.set("val", &next_idx.to_string());
            }
            next_idx += 1;
            // Ranges move one column (or row) on from the series it was copied from.
            for src in ser.els_mut().filter(|c| matches!(c.local(), "tx" | "val")) {
                if let Some(f) = src
                    .els_mut()
                    .find(|c| c.local().ends_with("Ref"))
                    .and_then(|r| r.child_mut("f"))
                {
                    if let Some(a) = Area::parse(&f.text()) {
                        f.set_text(&a.shifted(horizontal_series).fmt());
                    }
                }
            }
            pc.children.insert(last_ser_idx + 1, Node::El(ser));
            pos.push((pi, last_ser_idx + 1));
            (pi, last_ser_idx + 1)
        };
        let Node::El(pc) = &mut plot.children[pi] else {
            unreachable!()
        };
        let Node::El(ser) = &mut pc.children[si] else {
            unreachable!()
        };
        let (spec_name, spec_values) = &resolved[i];
        if let Some(name) = spec_name {
            if ser.child("tx").is_none() {
                let at = ser
                    .children
                    .iter()
                    .position(|n| matches!(n, Node::El(e) if e.local() == "order"))
                    .map(|p| p + 1)
                    .unwrap_or(0);
                ser.children
                    .insert(at, Node::El(El::new("c:tx").with_child(El::new("c:v"))));
            }
            let tx = ser.child_mut("tx").expect("tx");
            let (_, new) =
                write_source(tx, &[Some(name.clone())], false, Some(1), Some(false), None);
            if let Some(a) = new {
                plan.cells
                    .push((a.sheet.clone(), a.r0, a.c0, CellVal::Text(name.clone())));
            }
        } else if let Some(tx) = ser.child("tx") {
            // Name kept; still make sure the workbook carries it for new series.
            if let Some(a) = ref_f(Some(tx)).and_then(|f| Area::parse(&f)) {
                if i >= n_old {
                    plan.cells
                        .push((a.sheet.clone(), a.r0, a.c0, CellVal::Text(series_name(ser))));
                }
            }
        }
        if let Some(cat) = ser.child_mut("cat") {
            let vals: Vec<Option<String>> = cats.iter().map(|c| Some(c.clone())).collect();
            let (old, new) = write_source(
                cat,
                &vals,
                numeric_cats,
                Some(cats.len()),
                None,
                cat_area_new.as_ref(),
            );
            if let (Some(o), Some(n)) = (&old, &new) {
                if i == 0 {
                    for (r, c) in o.cells() {
                        plan.cells.push((o.sheet.clone(), r, c, CellVal::Clear));
                    }
                    for ((r, c), v) in n.cells().into_iter().zip(&cats) {
                        let val = if numeric_cats {
                            CellVal::Num(v.trim().parse().unwrap_or(0.0))
                        } else {
                            CellVal::Text(v.clone())
                        };
                        plan.cells.push((n.sheet.clone(), r, c, val));
                    }
                    cat_area_new = Some(n.clone());
                }
            }
        }
        if let Some(val) = ser.child_mut("val") {
            let vals: Vec<Option<String>> = spec_values.iter().map(|v| num_text(*v)).collect();
            let h = cat_area_new.as_ref().map(|a| a.horizontal());
            let (old, new) = write_source(val, &vals, true, Some(vals.len()), h, None);
            if let Some(o) = &old {
                horizontal_series = o.horizontal();
                if i < n_old {
                    for (r, c) in o.cells() {
                        plan.cells.push((o.sheet.clone(), r, c, CellVal::Clear));
                    }
                }
            }
            if let Some(n) = &new {
                for ((r, c), v) in n.cells().into_iter().zip(spec_values) {
                    plan.cells.push((
                        n.sheet.clone(),
                        r,
                        c,
                        v.map(CellVal::Num).unwrap_or(CellVal::Clear),
                    ));
                }
            }
        }
    }
    Ok(dedupe(plan))
}

/// Later entries win (a clear of an old range followed by the new value).
fn dedupe(plan: CellPlan) -> CellPlan {
    let mut seen = std::collections::BTreeMap::new();
    for (i, (s, r, c, _)) in plan.cells.iter().enumerate() {
        seen.insert((s.clone(), *r, *c), i);
    }
    let mut keep: Vec<usize> = seen.into_values().collect();
    keep.sort_unstable();
    CellPlan {
        cells: keep.into_iter().map(|i| plan.cells[i].clone()).collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::verifier::xml;

    const CHART: &str = r#"<c:chartSpace xmlns:c="c" xmlns:a="a"><c:chart><c:plotArea><c:barChart><c:barDir val="col"/><c:ser><c:idx val="0"/><c:order val="0"/><c:tx><c:strRef><c:f>Sheet1!$B$1</c:f><c:strCache><c:ptCount val="1"/><c:pt idx="0"><c:v>Rev</c:v></c:pt></c:strCache></c:strRef></c:tx><c:cat><c:strRef><c:f>Sheet1!$A$2:$A$3</c:f><c:strCache><c:ptCount val="2"/><c:pt idx="0"><c:v>Q1</c:v></c:pt><c:pt idx="1"><c:v>Q2</c:v></c:pt></c:strCache></c:strRef></c:cat><c:val><c:numRef><c:f>Sheet1!$B$2:$B$3</c:f><c:numCache><c:formatCode>General</c:formatCode><c:ptCount val="2"/><c:pt idx="0"><c:v>1</c:v></c:pt><c:pt idx="1"><c:v>2</c:v></c:pt></c:numCache></c:numRef></c:val></c:ser><c:axId val="1"/></c:barChart></c:plotArea></c:chart></c:chartSpace>"#;

    #[test]
    fn grows_categories_and_adds_a_series() {
        let mut root = xml::parse(CHART.as_bytes()).unwrap().root;
        let cats: Vec<String> = ["Q1", "Q2", "Q3"].iter().map(|s| s.to_string()).collect();
        let plan = set_data(
            &mut root,
            Some(&cats),
            &[
                SeriesIn {
                    name: None,
                    values: Some(vec![Some(1.0), Some(2.5), Some(3.0)]),
                },
                SeriesIn {
                    name: Some("Chi phí".into()),
                    values: Some(vec![Some(0.5), None, Some(1.0)]),
                },
            ],
            false,
        )
        .unwrap();
        let d = read(&root);
        assert_eq!(d.series.len(), 2);
        assert_eq!(d.series[0].categories, cats);
        assert_eq!(d.series[1].name, "Chi phí");
        assert_eq!(d.series[1].values, vec![Some(0.5), None, Some(1.0)]);
        assert_eq!(d.series[0].values_ref.as_deref(), Some("Sheet1!$B$2:$B$4"));
        assert_eq!(d.series[1].values_ref.as_deref(), Some("Sheet1!$C$2:$C$4"));
        // Plan coordinates are 0-based: A4 = (3, 0).
        assert!(plan
            .cells
            .contains(&("Sheet1".into(), 3, 0, CellVal::Text("Q3".into()))));
        assert!(plan
            .cells
            .contains(&("Sheet1".into(), 0, 2, CellVal::Text("Chi phí".into()))));
        assert!(plan
            .cells
            .contains(&("Sheet1".into(), 2, 2, CellVal::Clear)));
        let axes = root.find_all("axId").len();
        assert_eq!(axes, 1, "axis ids stay after the series");
    }

    #[test]
    fn refuses_scatter_and_count_mismatch() {
        let mut root = xml::parse(CHART.replace("barChart", "scatterChart").as_bytes())
            .unwrap()
            .root;
        assert!(set_data(
            &mut root,
            None,
            &[SeriesIn {
                name: None,
                values: Some(vec![Some(1.0), Some(2.0)])
            }],
            false
        )
        .is_err());
        let mut root = xml::parse(CHART.as_bytes()).unwrap().root;
        assert!(set_data(
            &mut root,
            None,
            &[SeriesIn {
                name: None,
                values: Some(vec![Some(1.0)])
            }],
            false
        )
        .is_err());
        // Renaming only keeps the values.
        let plan = set_data(
            &mut root,
            None,
            &[SeriesIn {
                name: Some("Doanh thu".into()),
                values: None,
            }],
            false,
        )
        .unwrap();
        assert_eq!(read(&root).series[0].values, vec![Some(1.0), Some(2.0)]);
        assert!(plan
            .cells
            .contains(&("Sheet1".into(), 0, 1, CellVal::Text("Doanh thu".into()))));
    }
}
