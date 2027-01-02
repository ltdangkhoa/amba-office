//! Conditional-format rules that look at their whole range (X2P-F3): colour scales, data
//! bars, icon sets, `top10`, `aboveAverage` and duplicate or unique values.
//!
//! [`RangeStats`] holds the values of one `<conditionalFormatting>` block, gathered once per
//! sheet read (an edit reads the sheet again, so the statistics follow the new values).
//! [`cell_match`] decides every rule of the blocks that hold a cell and returns the
//! differential formats, the colour-scale fill and the data bar or icon to draw. The value
//! helpers of the single-cell text, error and `timePeriod` rules live here too.

use crate::evaluator::decimal::same_number;
use std::collections::HashMap;
use std::sync::OnceLock;

use chrono::{Datelike, NaiveDate};

use crate::verifier::xml::El;
use serde::{Deserialize, Serialize};

use crate::color::{indexed, Rgba};
use crate::evaluator::Val;
use crate::xlsx::cond_format::{CellLookup, CfKind, CfRule, ConditionalFormat};
use crate::xlsx::rule_cells::eval;
use crate::xlsx::style_table::Theme;
use crate::xlsx::tile_extras::Graphic;

/// Icon set names in tile code order (tile section 9), with their icon count. The viewer's
/// `cellDecor.ts` keeps the same list.
pub const ICON_SETS: [(&str, u32); 17] = [
    ("3Arrows", 3),
    ("3ArrowsGray", 3),
    ("3Flags", 3),
    ("3TrafficLights1", 3),
    ("3TrafficLights2", 3),
    ("3Signs", 3),
    ("3Symbols", 3),
    ("3Symbols2", 3),
    ("4Arrows", 4),
    ("4ArrowsGray", 4),
    ("4RedToBlack", 4),
    ("4Rating", 4),
    ("4TrafficLights", 4),
    ("5Arrows", 5),
    ("5ArrowsGray", 5),
    ("5Rating", 5),
    ("5Quarters", 5),
];

/// What a threshold (`<cfvo>`) measures.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CfvoKind {
    /// The lowest number of the range.
    Min,
    /// The highest number of the range.
    Max,
    /// A number (or a formula giving one).
    Num,
    /// A percentage of the way from the lowest to the highest number.
    Percent,
    /// A percentile of the range's numbers.
    Percentile,
    /// A formula.
    Formula,
}

/// One threshold of a colour scale, data bar or icon set.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Cfvo {
    /// What the threshold measures.
    pub kind: CfvoKind,
    /// The `val` attribute (a number or a formula), empty when absent.
    pub val: String,
    /// `gte`: an icon applies from the threshold on (true) or above it (false).
    pub gte: bool,
}

/// A colour as a rule stores it, resolved with the workbook theme when painted.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CfColor {
    /// `rgb`.
    pub rgb: Option<Rgba>,
    /// `theme` slot.
    pub theme: Option<u32>,
    /// `indexed` palette entry.
    pub indexed: Option<u32>,
    /// `tint`, -1 to 1.
    pub tint: f64,
}

impl CfColor {
    /// Reads a `<color>`-like element.
    pub fn parse(e: &El) -> CfColor {
        CfColor {
            rgb: e.get("rgb").and_then(Rgba::from_hex),
            theme: e.get("theme").and_then(|v| v.parse().ok()),
            indexed: e.get("indexed").and_then(|v| v.parse().ok()),
            tint: e.get("tint").and_then(|v| v.parse().ok()).unwrap_or(0.0),
        }
    }

    /// The colour, with `theme` for theme slots.
    pub fn resolve(&self, theme: &Theme) -> Option<Rgba> {
        let base = self
            .rgb
            .or_else(|| self.theme.and_then(|t| theme.color(t)))
            .or_else(|| self.indexed.and_then(indexed))?;
        Some(base.tinted(self.tint))
    }
}

/// The settings of a colour scale, data bar or icon set rule.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CfScale {
    /// The thresholds, lowest first.
    pub cfvos: Vec<Cfvo>,
    /// Colours of a colour scale (one per threshold) or the data bar colour.
    pub colors: Vec<CfColor>,
    /// Icon set name (`3TrafficLights1` by default).
    pub icon_set: String,
    /// Icons in reverse order.
    pub reverse: bool,
    /// `showValue`: the cell text is shown next to the bar or icon.
    pub show_value: bool,
    /// Shortest and longest data bar, percent of the cell width.
    pub length: (u32, u32),
}

impl CfScale {
    /// Reads the `<colorScale>`, `<dataBar>` or `<iconSet>` child of a rule.
    pub fn parse(rule: &El) -> CfScale {
        let Some(e) = rule
            .els()
            .find(|e| matches!(e.local(), "colorScale" | "dataBar" | "iconSet"))
        else {
            return CfScale::default();
        };
        let flag = |k: &str, default: bool| {
            e.get(k)
                .map_or(default, |v| v == "1" || v.eq_ignore_ascii_case("true"))
        };
        let cfvos = e
            .els()
            .filter(|c| c.local() == "cfvo")
            .map(|c| Cfvo {
                kind: match c.get("type").unwrap_or("num") {
                    "min" | "autoMin" => CfvoKind::Min,
                    "max" | "autoMax" => CfvoKind::Max,
                    "percent" => CfvoKind::Percent,
                    "percentile" => CfvoKind::Percentile,
                    "formula" => CfvoKind::Formula,
                    _ => CfvoKind::Num,
                },
                val: c.get("val").unwrap_or("").to_string(),
                gte: c.get("gte").is_none_or(|v| v != "0" && v != "false"),
            })
            .collect();
        let num = |k: &str, d: u32| e.get(k).and_then(|v| v.parse().ok()).unwrap_or(d);
        CfScale {
            cfvos,
            colors: e
                .els()
                .filter(|c| c.local() == "color")
                .map(CfColor::parse)
                .collect(),
            icon_set: e.get("iconSet").unwrap_or("3TrafficLights1").to_string(),
            reverse: flag("reverse", false),
            show_value: flag("showValue", true),
            length: (num("minLength", 10), num("maxLength", 90)),
        }
    }
}

/// The values of one block's ranges.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RangeStats {
    /// The numbers, ascending.
    nums: Vec<f64>,
    mean: f64,
    /// Population standard deviation of the numbers.
    std_dev: f64,
    /// How often each non-empty value occurs (text without case).
    counts: HashMap<String, u32>,
}

/// A value as a duplicate key: numbers by their bits, text in lower case.
fn key(v: &Val) -> Option<String> {
    match v {
        Val::Empty => None,
        Val::Num(n) => Some(format!("n{}", n.to_bits())),
        Val::Bool(b) => Some(format!("b{b}")),
        Val::Text(t) => Some(format!("t{}", t.to_lowercase())),
    }
}

impl RangeStats {
    /// Gathers the values of every range of `format`.
    pub fn of(format: &ConditionalFormat, cells: &dyn CellLookup) -> RangeStats {
        let mut s = RangeStats::default();
        for r in &format.ranges {
            cells.for_each_in(r, &mut |v| {
                if let Val::Num(n) = v {
                    s.nums.push(n);
                }
                if let Some(k) = key(&v) {
                    *s.counts.entry(k).or_default() += 1;
                }
            });
        }
        s.nums.sort_by(f64::total_cmp);
        if !s.nums.is_empty() {
            let n = s.nums.len() as f64;
            s.mean = s.nums.iter().sum::<f64>() / n;
            s.std_dev = (s.nums.iter().map(|x| (x - s.mean).powi(2)).sum::<f64>() / n).sqrt();
        }
        s
    }

    /// How many numbers the range holds.
    pub(crate) fn nums_len(&self) -> usize {
        self.nums.len()
    }

    /// Estimated bytes of the value counts.
    pub(crate) fn counts_bytes(&self) -> usize {
        self.counts.keys().map(|k| k.len() + 40).sum()
    }

    fn min(&self) -> Option<f64> {
        self.nums.first().copied()
    }

    fn max(&self) -> Option<f64> {
        self.nums.last().copied()
    }

    /// `PERCENTILE.INC` of the numbers, `p` in 0–1.
    fn percentile(&self, p: f64) -> Option<f64> {
        let n = self.nums.len();
        if n == 0 {
            return None;
        }
        let at = p.clamp(0.0, 1.0) * (n - 1) as f64;
        let (i, f) = (at.floor() as usize, at.fract());
        let next = self.nums.get(i + 1).copied().unwrap_or(self.nums[i]);
        Some(self.nums[i] + (next - self.nums[i]) * f)
    }

    /// Whether `v` is one of the top (or bottom) `rank` values, or `rank` percent of them.
    pub(crate) fn top(&self, v: f64, rank: u32, percent: bool, bottom: bool) -> bool {
        let n = self.nums.len();
        if n == 0 {
            return false;
        }
        let k = if percent {
            (n as f64 * rank as f64 / 100.0).floor().max(1.0) as usize
        } else {
            rank.max(1) as usize
        }
        .min(n);
        if bottom {
            v <= self.nums[k - 1]
        } else {
            v >= self.nums[n - k]
        }
    }

    /// `aboveAverage`: above (or below) the mean, or `std_dev` deviations from it.
    pub(crate) fn beyond_mean(&self, v: f64, above: bool, equal: bool, std_dev: u32) -> bool {
        if self.nums.is_empty() {
            return false;
        }
        let shift = self.std_dev * std_dev as f64;
        let t = if above {
            self.mean + shift
        } else {
            self.mean - shift
        };
        (equal && same_number(v, t)) || (if above { v > t } else { v < t })
    }

    /// How often `v` occurs in the range (0 for an empty cell).
    pub(crate) fn count(&self, v: &Val) -> u32 {
        key(v)
            .and_then(|k| self.counts.get(&k).copied())
            .unwrap_or(0)
    }
}

/// The value of threshold `c`, or `None` when it cannot be decided.
fn threshold(c: &Cfvo, s: &RangeStats, anchor: (u32, u32), cells: &dyn CellLookup) -> Option<f64> {
    let number = || match c.val.trim().parse::<f64>() {
        Ok(n) => Some(n),
        Err(_) => match eval(&c.val, anchor, anchor.0, anchor.1, cells)? {
            Val::Num(n) => Some(n),
            _ => None,
        },
    };
    let (lo, hi) = (s.min()?, s.max()?);
    match c.kind {
        CfvoKind::Min => Some(lo),
        CfvoKind::Max => Some(hi),
        CfvoKind::Num | CfvoKind::Formula => number(),
        CfvoKind::Percent => Some(lo + (hi - lo) * number()? / 100.0),
        CfvoKind::Percentile => s.percentile(number()? / 100.0),
    }
}

fn mix(a: Rgba, b: Rgba, t: f64) -> Rgba {
    let t = t.clamp(0.0, 1.0);
    let m = |x: u8, y: u8| (x as f64 + (y as f64 - x as f64) * t).round() as u8;
    Rgba::rgb(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()))
}

/// The colour of `v` on a two- or three-point colour scale.
fn scale_color(
    sc: &CfScale,
    v: f64,
    s: &RangeStats,
    anchor: (u32, u32),
    cells: &dyn CellLookup,
    theme: &Theme,
) -> Option<Rgba> {
    let n = sc.cfvos.len().min(sc.colors.len());
    if n < 2 {
        return None;
    }
    let points: Vec<(f64, Rgba)> = (0..n)
        .map(|i| {
            Some((
                threshold(&sc.cfvos[i], s, anchor, cells)?,
                sc.colors[i].resolve(theme)?,
            ))
        })
        .collect::<Option<_>>()?;
    if v <= points[0].0 {
        return Some(points[0].1);
    }
    for w in points.windows(2) {
        let ((a, ca), (b, cb)) = (w[0], w[1]);
        if v <= b {
            let t = if b > a { (v - a) / (b - a) } else { 1.0 };
            return Some(mix(ca, cb, t));
        }
    }
    points.last().map(|p| p.1)
}

/// The data bar of `v`: from the left edge, its length between the rule's shortest and
/// longest bar.
fn data_bar(
    sc: &CfScale,
    v: f64,
    s: &RangeStats,
    anchor: (u32, u32),
    cells: &dyn CellLookup,
    theme: &Theme,
) -> Option<Graphic> {
    let lo = threshold(sc.cfvos.first()?, s, anchor, cells)?;
    let hi = threshold(sc.cfvos.get(1)?, s, anchor, cells)?;
    let t = if hi > lo {
        ((v - lo) / (hi - lo)).clamp(0.0, 1.0)
    } else {
        1.0
    };
    let (short, long) = (sc.length.0.min(100) as f64, sc.length.1.min(100) as f64);
    let end = (short + (long - short).max(0.0) * t) / 100.0;
    let color = sc
        .colors
        .first()
        .and_then(|c| c.resolve(theme))
        .unwrap_or(Rgba::rgb(0x63, 0x8E, 0xC6));
    Some(Graphic::DataBar {
        start: 0.0,
        end: end as f32,
        color,
    })
}

/// The icon of `v`: the band of the highest threshold it reaches.
fn icon(
    sc: &CfScale,
    v: f64,
    s: &RangeStats,
    anchor: (u32, u32),
    cells: &dyn CellLookup,
) -> Option<Graphic> {
    let set = ICON_SETS
        .iter()
        .position(|(n, _)| *n == sc.icon_set)
        .unwrap_or(3);
    let count = ICON_SETS[set].1 as usize;
    let mut band = 0;
    for (i, c) in sc.cfvos.iter().enumerate().take(count).skip(1) {
        let t = threshold(c, s, anchor, cells)?;
        if v > t || (c.gte && same_number(v, t)) {
            band = i;
        }
    }
    let index = if sc.reverse { count - 1 - band } else { band };
    Some(Graphic::Icon {
        set: set as u32,
        index: index as u32,
    })
}

/// What the conditional formats do to one cell.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CellMatch {
    /// Differential formats applied, highest priority first.
    pub dxfs: Vec<u32>,
    /// A colour-scale fill.
    pub fill: Option<Rgba>,
    /// How many of `dxfs` count before the colour scale: a fill of theirs hides its own.
    pub before_fill: usize,
    /// A data bar or icon; the icon when the cell has both.
    pub graphic: Option<Graphic>,
    /// The data bar under the icon of `graphic`.
    pub bar: Option<Graphic>,
    /// The bar or icon replaces the cell text (`showValue="0"`).
    pub hide_value: bool,
}

/// Statistics of each block of a sheet, gathered on first use.
pub type StatsCache = Vec<OnceLock<RangeStats>>;

/// A cache for `formats`.
pub fn stats_cache(formats: &[ConditionalFormat]) -> StatsCache {
    formats.iter().map(|_| OnceLock::new()).collect()
}

/// Every rule of the blocks holding the 1-based cell (`row`, `col`), in priority order,
/// honouring `stopIfTrue`. `stats` comes from [`stats_cache`] for the same `formats`.
pub fn cell_match(
    formats: &[ConditionalFormat],
    stats: &[OnceLock<RangeStats>],
    theme: &Theme,
    row: u32,
    col: u32,
    cells: &dyn CellLookup,
) -> CellMatch {
    let mut rules: Vec<(&CfRule, usize)> = formats
        .iter()
        .enumerate()
        .filter(|(_, f)| f.contains(row, col))
        .flat_map(|(i, f)| f.rules.iter().map(move |r| (r, i)))
        .collect();
    if rules.is_empty() {
        return CellMatch::default();
    }
    rules.sort_by_key(|(r, _)| r.priority);
    let mut out = CellMatch::default();
    let mut bar = None;
    for (r, i) in rules {
        let f = &formats[i];
        let anchor = f.anchor();
        let s = || match stats.get(i) {
            Some(c) => std::borrow::Cow::Borrowed(c.get_or_init(|| RangeStats::of(f, cells))),
            None => std::borrow::Cow::Owned(RangeStats::of(f, cells)),
        };
        let scale_value = || match cells.value(row, col) {
            Val::Num(n) => Some(n),
            _ => None,
        };
        let hit = match &r.kind {
            CfKind::ColorScale { scale } => {
                if out.fill.is_none() {
                    out.fill = scale_value()
                        .and_then(|v| scale_color(scale, v, &s(), anchor, cells, theme));
                    out.before_fill = out.dxfs.len();
                }
                continue;
            }
            CfKind::DataBar { scale } => {
                if bar.is_none() {
                    bar =
                        scale_value().and_then(|v| data_bar(scale, v, &s(), anchor, cells, theme));
                    out.hide_value |= bar.is_some() && !scale.show_value;
                }
                continue;
            }
            CfKind::IconSet { scale } => {
                if out.graphic.is_none() {
                    out.graphic = scale_value().and_then(|v| icon(scale, v, &s(), anchor, cells));
                    out.hide_value |= out.graphic.is_some() && !scale.show_value;
                }
                continue;
            }
            k if k.needs_range() => r.evaluate_in(anchor, row, col, cells, Some(&s())),
            _ => r.evaluate(anchor, row, col, cells),
        };
        if hit == Some(true) {
            if let Some(d) = r.dxf_id {
                out.dxfs.push(d);
            }
            if r.stop_if_true {
                break;
            }
        }
    }
    if out.graphic.is_some() {
        out.bar = bar;
    } else {
        out.graphic = bar;
    }
    out
}

// ─── Values the single-cell rules test ───

/// Error literals, as cells hold them.
const ERRORS: &[&str] = &[
    "#NULL!",
    "#DIV/0!",
    "#VALUE!",
    "#REF!",
    "#NAME?",
    "#NUM!",
    "#N/A",
    "#GETTING_DATA",
    "#SPILL!",
    "#CALC!",
];

pub(crate) fn is_error(v: &Val) -> bool {
    matches!(v, Val::Text(t) if ERRORS.contains(&t.as_str()))
}

/// The first and last day (inclusive) of a `timePeriod` around `today`.
pub(crate) fn period_days(period: &str, today: NaiveDate) -> Option<(NaiveDate, NaiveDate)> {
    use chrono::Days;
    let day = |d: i64| {
        if d >= 0 {
            today.checked_add_days(Days::new(d as u64))
        } else {
            today.checked_sub_days(Days::new(d.unsigned_abs()))
        }
    };
    let week = |w: i64| {
        let start = day(w * 7 - today.weekday().num_days_from_sunday() as i64)?;
        Some((start, start.checked_add_days(Days::new(6))?))
    };
    let month = |m: i32| {
        let first_of =
            |n: i32| NaiveDate::from_ymd_opt(n.div_euclid(12), n.rem_euclid(12) as u32 + 1, 1);
        let n = today.year() * 12 + today.month0() as i32 + m;
        Some((first_of(n)?, first_of(n + 1)?.pred_opt()?))
    };
    match period {
        "today" => Some((today, today)),
        "yesterday" => day(-1).map(|d| (d, d)),
        "tomorrow" => day(1).map(|d| (d, d)),
        "last7Days" => Some((day(-6)?, today)),
        "thisWeek" => week(0),
        "lastWeek" => week(-1),
        "nextWeek" => week(1),
        "thisMonth" => month(0),
        "lastMonth" => month(-1),
        "nextMonth" => month(1),
        _ => None,
    }
}

/// The date of a 1900-system serial number.
pub(crate) fn serial_date(n: f64) -> Option<NaiveDate> {
    NaiveDate::from_ymd_opt(1899, 12, 30)?
        .checked_add_days(chrono::Days::new(n.floor().max(0.0) as u64))
}

/// Excel's text for a number literal: shortest round-trip digits, `E+nn` for big or small.
pub(crate) fn number_text(v: f64) -> String {
    let plain = format!("{v}");
    if plain.len() <= 16 {
        return plain;
    }
    let sci = format!("{v:E}");
    match sci.split_once('E') {
        Some((m, e)) if !e.starts_with('-') => format!("{m}E+{e}"),
        Some((m, e)) => format!("{m}E{e}"),
        None => sci,
    }
}

/// A value as the text rules see it.
pub(crate) fn text_of(v: &Val) -> String {
    match v {
        Val::Empty => String::new(),
        Val::Num(n) => number_text(*n),
        Val::Bool(b) => if *b { "TRUE" } else { "FALSE" }.to_string(),
        Val::Text(t) => t.clone(),
    }
}

#[cfg(test)]
#[path = "cf_graphics_tests.rs"]
mod tests;
