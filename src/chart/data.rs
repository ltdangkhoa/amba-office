//! Series data from a chart part's caches (`c:numCache`, `c:strCache`, literals), with an
//! optional fallback to the stored cells of the workbook the chart lives in.

use crate::verifier::xml::El;

use crate::numfmt::{self, FormatOptions, Value};

/// Most points read per series.
const MAX_POINTS: usize = 100_000;

/// A cell of a referenced range, as stored (no formula is evaluated).
#[derive(Clone, Debug, PartialEq)]
pub enum SourceCell {
    /// A number with the cell's number format code.
    Number(f64, String),
    /// Text (also a boolean or an error, as shown).
    Text(String),
    /// An empty cell.
    Empty,
}

/// Stored cell values for series whose part has no cache (charts written without one). The
/// chart renderer never evaluates formulas: it asks for the values the file already holds.
pub trait DataSource {
    /// The cells of a reference such as `Sheet1!$B$2:$B$5`, in row-major order; `None`
    /// when it cannot be read.
    fn cells(&self, reference: &str) -> Option<Vec<SourceCell>>;

    /// Whether these cells win over a part's cache: true for the workbook a chart lives in
    /// (Excel always draws a sheet chart from its cells, and a cache written earlier may be
    /// stale), false for a copy such as a slide chart's embedded workbook (PowerPoint draws
    /// the cache).
    fn preferred(&self) -> bool {
        false
    }
}

/// The points of a data source element (`c:cat`, `c:val`, `c:tx`), with the format code of
/// the cache (or of the first numeric cell). Numbers stay numbers; text stays text.
pub(crate) fn points(src: Option<&El>, data: Option<&dyn DataSource>) -> (Vec<SourceCell>, String) {
    let Some(src) = src else {
        return (Vec::new(), String::new());
    };
    for c in src.els() {
        match c.local() {
            "numRef" | "strRef" | "multiLvlStrRef" => {
                let f = c.child("f").map(|f| f.text());
                // Preferred cells that are all empty (formulas not yet calculated) leave the
                // cache in charge.
                if let (Some(f), Some(d)) = (&f, data.filter(|d| d.preferred())) {
                    if let Some(found) = source_points(d, f)
                        .filter(|(c, _)| c.iter().any(|c| *c != SourceCell::Empty))
                    {
                        return found;
                    }
                }
                // A cache without points (some writers leave it empty) is no cache: the
                // stored cells, when the caller has them, are read instead.
                let cache = c
                    .els()
                    .find(|e| e.local().ends_with("Cache"))
                    .filter(|c| has_points(c));
                if let Some(cache) = cache {
                    // The innermost level of a multi-level category cache.
                    let pts = match cache.local() {
                        "multiLvlStrCache" => cache.child("lvl").unwrap_or(cache),
                        _ => cache,
                    };
                    return cache_points(cache, pts, c.local() == "numRef");
                }
                if let (Some(f), Some(d)) = (&f, data) {
                    if let Some(found) = source_points(d, f) {
                        return found;
                    }
                }
                return (Vec::new(), String::new());
            }
            "numLit" => return cache_points(c, c, true),
            "strLit" => return cache_points(c, c, false),
            _ => {}
        }
    }
    (Vec::new(), String::new())
}

/// The cells of reference `f`, with the format code of the first number.
fn source_points(d: &dyn DataSource, f: &str) -> Option<(Vec<SourceCell>, String)> {
    let mut cells = d.cells(f.trim())?;
    let code = cells
        .iter()
        .find_map(|c| match c {
            SourceCell::Number(_, code) => Some(code.clone()),
            _ => None,
        })
        .unwrap_or_default();
    cells.truncate(MAX_POINTS);
    Some((cells, code))
}

/// Whether a cache holds at least one point (a multi-level cache in any level).
fn has_points(cache: &El) -> bool {
    cache.els().any(|e| match e.local() {
        "pt" => true,
        "lvl" => e.els().any(|p| p.local() == "pt"),
        _ => false,
    })
}

/// Whether some series reference (`c:numRef`, `c:strRef`, `c:multiLvlStrRef`) of a chart part
/// has no cached point, so a [`DataSource`] is needed to draw it.
pub(crate) fn needs_source(root: &El) -> bool {
    let Some(plot) = root.child("chart").and_then(|c| c.child("plotArea")) else {
        return false;
    };
    plot.els()
        .filter(|g| g.local().ends_with("Chart"))
        .flat_map(|g| g.els().filter(|s| s.local() == "ser"))
        .flat_map(|s| {
            s.els().filter(|e| {
                matches!(
                    e.local(),
                    "tx" | "cat" | "val" | "xVal" | "yVal" | "bubbleSize"
                )
            })
        })
        .flat_map(|src| src.els())
        .filter(|r| matches!(r.local(), "numRef" | "strRef" | "multiLvlStrRef"))
        .any(|r| {
            !r.els()
                .any(|e| e.local().ends_with("Cache") && has_points(e))
        })
}

/// Points of a cache: `cache` holds `c:ptCount` and `c:formatCode`, `pts_of` the `c:pt`s.
fn cache_points(cache: &El, pts_of: &El, numeric: bool) -> (Vec<SourceCell>, String) {
    let code = cache
        .child("formatCode")
        .map(|f| f.text())
        .unwrap_or_default();
    let n: usize = cache
        .child("ptCount")
        .and_then(|p| p.get("val"))
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    let pts: Vec<&El> = pts_of.els().filter(|e| e.local() == "pt").collect();
    let max_idx = pts
        .iter()
        .filter_map(|p| p.get("idx").and_then(|v| v.parse::<usize>().ok()))
        .max()
        .map_or(0, |m| m + 1);
    let mut out = vec![SourceCell::Empty; n.max(max_idx).min(MAX_POINTS)];
    for pt in pts {
        let Some(i) = pt.get("idx").and_then(|v| v.parse::<usize>().ok()) else {
            continue;
        };
        if i >= out.len() {
            continue;
        }
        let text = pt.child("v").map(|v| v.text()).unwrap_or_default();
        out[i] = match text.trim().parse::<f64>() {
            Ok(v) if numeric && v.is_finite() => {
                SourceCell::Number(v, pt.get("formatCode").unwrap_or(&code).to_string())
            }
            _ => SourceCell::Text(text),
        };
    }
    (out, code)
}

/// Numeric values of points (text and empty points are `None`).
pub(crate) fn values(cells: &[SourceCell]) -> Vec<Option<f64>> {
    cells
        .iter()
        .map(|c| match c {
            SourceCell::Number(v, _) => Some(*v),
            SourceCell::Text(t) => t.trim().parse::<f64>().ok().filter(|v| v.is_finite()),
            SourceCell::Empty => None,
        })
        .collect()
}

/// Labels of points: numbers formatted with their format code.
pub(crate) fn labels(cells: &[SourceCell], opts: &FormatOptions) -> Vec<String> {
    cells
        .iter()
        .map(|c| match c {
            SourceCell::Number(v, code) => format_number(*v, code, opts),
            SourceCell::Text(t) => t.clone(),
            SourceCell::Empty => String::new(),
        })
        .collect()
}

/// A number formatted with a code (`General` when empty).
pub(crate) fn format_number(v: f64, code: &str, opts: &FormatOptions) -> String {
    let code = if code.trim().is_empty() {
        "General"
    } else {
        code
    };
    numfmt::format(Value::Number(v), code, opts).text
}
