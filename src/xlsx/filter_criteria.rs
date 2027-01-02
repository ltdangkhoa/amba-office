//! AutoFilter criteria other than a value list: custom filters
//! (`<customFilters>`, one or two comparisons joined by And/Or, text wildcards `*` `?` with
//! `~` as escape), top/bottom N or percent (`<top10>`) and dynamic filters
//! (`<dynamicFilter>`: date buckets relative to today, quarters and months of any year,
//! above/below the column average).
//!
//! A filter is evaluated through [`FilterEval`], built once per filter with the column
//! statistics a criterion needs (the top-N threshold, the average) and an injected "today"
//! ([`EvalContext`]), so date buckets are testable.

use crate::color::Rgba;
use crate::evaluator::decimal::same_number;
use crate::verifier::xml::El;
use crate::xlsx::cf_graphics::ICON_SETS;
use chrono::{Datelike, Duration, NaiveDate};
use serde::{Deserialize, Serialize};

use super::auto_filter::{AutoFilter, FilterColumn};
use super::sort::compare_text;

/// A comparison of a custom filter (the XML `operator` names).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CustomOp {
    /// `=` (text with wildcards).
    #[default]
    Equal,
    /// `<>` (text with wildcards).
    NotEqual,
    /// `>`.
    GreaterThan,
    /// `>=`.
    GreaterThanOrEqual,
    /// `<`.
    LessThan,
    /// `<=`.
    LessThanOrEqual,
}

impl CustomOp {
    const ALL: [CustomOp; 6] = [
        Self::Equal,
        Self::NotEqual,
        Self::GreaterThan,
        Self::GreaterThanOrEqual,
        Self::LessThan,
        Self::LessThanOrEqual,
    ];

    /// The XML name.
    pub fn name(self) -> &'static str {
        match self {
            Self::Equal => "equal",
            Self::NotEqual => "notEqual",
            Self::GreaterThan => "greaterThan",
            Self::GreaterThanOrEqual => "greaterThanOrEqual",
            Self::LessThan => "lessThan",
            Self::LessThanOrEqual => "lessThanOrEqual",
        }
    }

    fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|o| o.name() == s)
    }
}

/// One comparison: `op` against `val` (a number, a date serial or a text with wildcards).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomCond {
    /// The comparison.
    #[serde(default)]
    pub op: CustomOp,
    /// What the cell is compared with.
    #[serde(default)]
    pub val: String,
}

/// `<customFilters>`: one or two comparisons; both must hold when `and`, else either.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomFilters {
    /// Both comparisons must hold (else either).
    #[serde(default)]
    pub and: bool,
    /// One or two comparisons.
    pub conds: Vec<CustomCond>,
}

fn yes() -> bool {
    true
}

/// `<top10>`: the `val` largest (`top`) or smallest numbers, or that percent of them.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Top10 {
    /// Largest (else smallest).
    #[serde(default = "yes")]
    pub top: bool,
    /// `val` is a percent of the numbers (else a count).
    #[serde(default)]
    pub percent: bool,
    /// How many, or what percent.
    pub val: f64,
    /// The threshold last worked out (written for Excel; recomputed on evaluation).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filter_val: Option<f64>,
}

/// The dynamic filter types AMBA evaluates.
pub const DYNAMIC_KINDS: &[&str] = &[
    "today",
    "yesterday",
    "tomorrow",
    "thisWeek",
    "lastWeek",
    "nextWeek",
    "thisMonth",
    "lastMonth",
    "nextMonth",
    "thisQuarter",
    "lastQuarter",
    "nextQuarter",
    "thisYear",
    "lastYear",
    "nextYear",
    "yearToDate",
    "Q1",
    "Q2",
    "Q3",
    "Q4",
    "M1",
    "M2",
    "M3",
    "M4",
    "M5",
    "M6",
    "M7",
    "M8",
    "M9",
    "M10",
    "M11",
    "M12",
    "aboveAverage",
    "belowAverage",
];

/// `<dynamicFilter type>`; `val`/`maxVal` are the bounds (or average) last worked out,
/// written for Excel and recomputed on evaluation.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DynamicFilter {
    /// One of [`DYNAMIC_KINDS`].
    #[serde(rename = "type")]
    pub kind: String,
    /// The first serial of a date bucket, or the average.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub val: Option<f64>,
    /// The serial after a date bucket.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_val: Option<f64>,
}

/// The [`ColorFilter::color`] of cells without a fill, or with a text in the automatic colour.
pub const NO_COLOR: &str = "none";

/// Cells pass by the colour they show (`<colorFilter>`), a conditional format's too, not a table style's.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ColorFilter {
    /// The colour of the fill; otherwise that of the text.
    pub cell: bool,
    /// The colour as `FFEB9C`, or [`NO_COLOR`]. The file keeps it in its styles, so it is `None` where
    /// those were not read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    /// The differential format of the file that holds the colour; `None` until it is written.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dxf: Option<u32>,
}

impl ColorFilter {
    /// The colour a cell must have (`Some(None)`: none), when it is known.
    fn wanted(&self) -> Option<Option<Rgba>> {
        match self.color.as_deref()? {
            NO_COLOR => Some(None),
            hex => Some(Some(Rgba::from_hex(hex)?)),
        }
    }

    /// Whether its colour is one that can be looked for.
    pub fn is_known(&self) -> bool {
        self.wanted().is_some()
    }
}

/// Cells pass by the icon that a conditional format shows in them (`<iconFilter>`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IconFilter {
    /// The set of icons, one of [`ICON_SETS`].
    pub set: String,
    /// The icon of it, from 0 for the lowest band.
    pub index: u32,
}

impl IconFilter {
    /// The icon as a cell shows it; `None` when there is none such.
    pub fn code(&self) -> Option<(u32, u32)> {
        let set = ICON_SETS.iter().position(|(name, _)| *name == self.set)?;
        (self.index < ICON_SETS[set].1).then_some((set as u32, self.index))
    }

    /// The icon `index` of the set with the number `set`, as a cell shows it.
    pub fn of_code((set, index): (u32, u32)) -> Option<Self> {
        let (name, _) = ICON_SETS.get(set as usize)?;
        Some(Self {
            set: name.to_string(),
            index,
        })
    }
}

/// A stretch of dates that passes a value list (`<dateGroupItem>`): a year, a month of it, and so on
/// down to a second. The parts from the first `None` on are open.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DateGroup {
    /// The year, such as 2026.
    pub year: i32,
    /// The month, from 1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub month: Option<u32>,
    /// The day of the month, from 1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub day: Option<u32>,
    /// The hour, from 0.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hour: Option<u32>,
    /// The minute.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub minute: Option<u32>,
    /// The second.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub second: Option<u32>,
}

/// The parts of a [`DateGroup`] after the year, as the file names them.
const DATE_PARTS: [&str; 5] = ["month", "day", "hour", "minute", "second"];

impl DateGroup {
    /// The day of serial `n`, or its second when it has a time of day.
    pub fn of(n: f64, ctx: &EvalContext) -> Option<Self> {
        let (date, [hour, minute, second]) = ctx.moment(n)?;
        let time = (hour, minute, second) != (0, 0, 0);
        Some(Self {
            year: date.year(),
            month: Some(date.month()),
            day: Some(date.day()),
            hour: time.then_some(hour),
            minute: time.then_some(minute),
            second: time.then_some(second),
        })
    }

    fn parts(&self) -> [Option<u32>; 5] {
        [self.month, self.day, self.hour, self.minute, self.second]
    }

    /// Whether serial `n` is in it.
    pub fn holds(&self, n: f64, ctx: &EvalContext) -> bool {
        let Some((date, [h, m, s])) = ctx.moment(n) else {
            return false;
        };
        date.year() == self.year
            && self
                .parts()
                .iter()
                .map_while(|p| *p)
                .zip([date.month(), date.day(), h, m, s])
                .all(|(want, is)| want == is)
    }

    /// Reads a `<dateGroupItem>`; `None` when it lacks a part its grouping needs.
    pub(crate) fn read(e: &El) -> Option<Self> {
        let whole = |k: &str| e.get(k)?.parse::<u32>().ok();
        let depth = match e.get("dateTimeGrouping")? {
            "year" => 0,
            k => DATE_PARTS.iter().position(|p| *p == k)? + 1,
        };
        let mut parts = [None; 5];
        for (slot, name) in parts.iter_mut().zip(DATE_PARTS).take(depth) {
            *slot = Some(whole(name)?);
        }
        let [month, day, hour, minute, second] = parts;
        Some(Self {
            year: whole("year")?.try_into().ok()?,
            month,
            day,
            hour,
            minute,
            second,
        })
    }

    /// The `<dateGroupItem>` of it.
    pub(crate) fn el(&self) -> El {
        let mut e = El::new("dateGroupItem").with_attr("year", &self.year.to_string());
        let mut grouping = "year";
        for (part, name) in self.parts().iter().map_while(|p| *p).zip(DATE_PARTS) {
            e.set(name, &part.to_string());
            grouping = name;
        }
        e.with_attr("dateTimeGrouping", grouping)
    }
}

/// What the evaluator knows of the moment and the workbook.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EvalContext {
    /// The day date buckets are relative to.
    pub today: NaiveDate,
    /// The workbook counts dates from 1904.
    pub date1904: bool,
}

impl EvalContext {
    fn epoch(&self) -> NaiveDate {
        if self.date1904 {
            NaiveDate::from_ymd_opt(1904, 1, 1).expect("date")
        } else {
            NaiveDate::from_ymd_opt(1899, 12, 30).expect("date")
        }
    }

    /// The serial number of `d`.
    pub fn serial(&self, d: NaiveDate) -> f64 {
        (d - self.epoch()).num_days() as f64
    }

    /// The date of serial `n`, and its hour, minute and second.
    fn moment(&self, n: f64) -> Option<(NaiveDate, [u32; 3])> {
        // Of a whole second: 10:00 is kept as a little less than it.
        let seconds = (n * 86_400.0).round();
        let date = self.date(seconds / 86_400.0)?;
        let s = (seconds % 86_400.0) as u32;
        Some((date, [s / 3600, s / 60 % 60, s % 60]))
    }

    /// The date of serial `n` (time of day dropped).
    pub fn date(&self, n: f64) -> Option<NaiveDate> {
        if !n.is_finite() || n < 0.0 || n > 2_958_465.0 {
            return None;
        }
        self.epoch()
            .checked_add_signed(Duration::days(n.floor() as i64))
    }
}

/// A cell as a criterion sees it: the shown text and its number (dates are serials).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FilterCell {
    /// What the cell shows (`""` when empty).
    pub text: String,
    /// Its number, when it holds one.
    pub number: Option<f64>,
    /// The colour of its fill, when it has one.
    pub fill: Option<Rgba>,
    /// The colour of its text, when that is not the automatic one.
    pub ink: Option<Rgba>,
    /// The icon a conditional format shows in it: the number of its set and of the icon.
    pub icon: Option<(u32, u32)>,
}

/// `pattern` (Excel wildcards: `*` any run, `?` one character, `~` escapes) against `text`,
/// ignoring case.
pub fn wildcard_match(pattern: &str, text: &str) -> bool {
    #[derive(Clone, Copy, PartialEq)]
    enum T {
        Any,
        One,
        Ch(char),
    }
    let mut toks = vec![];
    let mut it = pattern.chars().flat_map(char::to_lowercase).peekable();
    while let Some(c) = it.next() {
        toks.push(match c {
            '~' => match it.peek() {
                Some('*' | '?' | '~') => T::Ch(it.next().unwrap_or('~')),
                _ => T::Ch('~'),
            },
            '*' => T::Any,
            '?' => T::One,
            c => T::Ch(c),
        });
    }
    let s: Vec<char> = text.chars().flat_map(char::to_lowercase).collect();
    // Iterative glob match with one backtrack point.
    let (mut p, mut i) = (0usize, 0usize);
    let mut star: Option<(usize, usize)> = None;
    while i < s.len() {
        match toks.get(p) {
            Some(T::Any) => {
                star = Some((p, i));
                p += 1;
            }
            Some(T::One) => {
                p += 1;
                i += 1;
            }
            Some(T::Ch(c)) if *c == s[i] => {
                p += 1;
                i += 1;
            }
            _ => match star {
                Some((sp, si)) => {
                    p = sp + 1;
                    i = si + 1;
                    star = Some((sp, si + 1));
                }
                None => return false,
            },
        }
    }
    toks[p..].iter().all(|t| *t == T::Any)
}

/// Whether `pattern` has a wildcard: a `*` or `?` that no `~` escapes.
fn has_wildcard(pattern: &str) -> bool {
    let mut it = pattern.chars().peekable();
    while let Some(c) = it.next() {
        match c {
            '*' | '?' => return true,
            '~' if matches!(it.peek(), Some('*' | '?' | '~')) => {
                it.next();
            }
            _ => {}
        }
    }
    false
}

fn parse_num(s: &str) -> Option<f64> {
    s.trim().parse::<f64>().ok().filter(|n| n.is_finite())
}

impl CustomCond {
    /// Whether `cell` meets this comparison.
    pub fn passes(&self, cell: &FilterCell) -> bool {
        let text = cell.text.trim();
        let val = parse_num(&self.val);
        let equal = || {
            if text.is_empty() {
                return self.val.trim().is_empty();
            }
            match (cell.number, val) {
                (Some(n), Some(v)) => same_number(n, v),
                // A pattern is a text criterion and never matches a number, as in Excel:
                // "contains 5" leaves 500 out and "does not contain 5" keeps it.
                (Some(_), None) if has_wildcard(&self.val) => false,
                // The cell's text is trimmed, so is what it is compared with.
                _ => wildcard_match(self.val.trim(), text),
            }
        };
        let order = || -> Option<std::cmp::Ordering> {
            if text.is_empty() {
                return None;
            }
            match (cell.number, val) {
                (Some(n), Some(v)) => n.partial_cmp(&v),
                (None, None) => Some(compare_text(text, self.val.trim())),
                _ => None,
            }
        };
        use std::cmp::Ordering::*;
        match self.op {
            CustomOp::Equal => equal(),
            CustomOp::NotEqual => !equal(),
            CustomOp::GreaterThan => order() == Some(Greater),
            CustomOp::GreaterThanOrEqual => matches!(order(), Some(Greater | Equal)),
            CustomOp::LessThan => order() == Some(Less),
            CustomOp::LessThanOrEqual => matches!(order(), Some(Less | Equal)),
        }
    }
}

impl CustomFilters {
    /// Whether `cell` meets the comparisons.
    pub fn passes(&self, cell: &FilterCell) -> bool {
        if self.and {
            self.conds.iter().all(|c| c.passes(cell))
        } else {
            self.conds.iter().any(|c| c.passes(cell))
        }
    }
}

/// What a criterion needs beyond the cell, worked out once per filter.
#[derive(Clone, Debug, PartialEq)]
pub enum Prepared {
    /// Nothing (value lists, custom filters, criteria kept but not evaluated).
    None,
    /// Top/bottom N: numbers at or beyond this pass (`None`: the column has no numbers).
    Threshold(Option<f64>),
    /// Above/below the column average (`None`: no numbers).
    Average(Option<f64>),
    /// Dates in `[from, to)`, as serials.
    Range(f64, f64),
    /// The colour that passes (`None`: cells without one).
    Color(Option<Rgba>),
    /// Dates in these months (bit `m - 1`), of any year.
    Months(u16),
}

fn first_of_month(y: i32, m: i32) -> NaiveDate {
    // Months outside 1..=12 roll into the neighbouring years.
    let total = y * 12 + m - 1;
    NaiveDate::from_ymd_opt(total.div_euclid(12), total.rem_euclid(12) as u32 + 1, 1).expect("date")
}

/// The prepared form of dynamic filter `kind`; `numbers` are the column's numbers.
pub fn prepare_dynamic(kind: &str, ctx: &EvalContext, numbers: &[f64]) -> Option<Prepared> {
    let t = ctx.today;
    let range = |a: NaiveDate, b: NaiveDate| Some(Prepared::Range(ctx.serial(a), ctx.serial(b)));
    let months = |first: i32, n: i32| {
        let a = first_of_month(t.year(), first);
        range(a, first_of_month(a.year(), a.month() as i32 + n))
    };
    let month = |shift: i32| months(t.month() as i32 + shift, 1);
    let quarter = |shift: i32| months((t.month() as i32 - 1) / 3 * 3 + 1 + shift * 3, 3);
    let year = |shift: i32| {
        let a = NaiveDate::from_ymd_opt(t.year() + shift, 1, 1).expect("date");
        range(
            a,
            NaiveDate::from_ymd_opt(t.year() + shift + 1, 1, 1).expect("date"),
        )
    };
    let week = |shift: i64| {
        let a = t - Duration::days(i64::from(t.weekday().num_days_from_sunday()))
            + Duration::days(7 * shift);
        range(a, a + Duration::days(7))
    };
    let day = |shift: i64| {
        let a = t + Duration::days(shift);
        range(a, a + Duration::days(1))
    };
    let avg = || (!numbers.is_empty()).then(|| numbers.iter().sum::<f64>() / numbers.len() as f64);
    match kind {
        "today" => day(0),
        "yesterday" => day(-1),
        "tomorrow" => day(1),
        "thisWeek" => week(0),
        "lastWeek" => week(-1),
        "nextWeek" => week(1),
        "thisMonth" => month(0),
        "lastMonth" => month(-1),
        "nextMonth" => month(1),
        "thisQuarter" => quarter(0),
        "lastQuarter" => quarter(-1),
        "nextQuarter" => quarter(1),
        "thisYear" => year(0),
        "lastYear" => year(-1),
        "nextYear" => year(1),
        "yearToDate" => range(
            NaiveDate::from_ymd_opt(t.year(), 1, 1).expect("date"),
            t + Duration::days(1),
        ),
        "aboveAverage" | "belowAverage" => Some(Prepared::Average(avg())),
        k => {
            if let Some(q) = k.strip_prefix('Q').and_then(|q| q.parse::<u32>().ok()) {
                return (1..=4)
                    .contains(&q)
                    .then(|| Prepared::Months(0b111 << ((q - 1) * 3)));
            }
            let m = k.strip_prefix('M').and_then(|m| m.parse::<u32>().ok())?;
            (1..=12)
                .contains(&m)
                .then(|| Prepared::Months(1 << (m - 1)))
        }
    }
}

/// The top/bottom-N threshold of `numbers`.
pub fn top10_threshold(t: &Top10, numbers: &[f64]) -> Option<f64> {
    if numbers.is_empty() {
        return None;
    }
    let mut v: Vec<f64> = numbers.to_vec();
    v.sort_by(|a, b| {
        if t.top {
            b.total_cmp(a)
        } else {
            a.total_cmp(b)
        }
    });
    let n = v.len() as f64;
    let k = if t.percent {
        (n * t.val / 100.0).floor()
    } else {
        t.val.floor()
    };
    let k = (k.max(1.0) as usize).min(v.len());
    Some(v[k - 1])
}

/// A filter ready to test rows.
#[derive(Clone, Debug)]
pub struct FilterEval {
    cols: Vec<(FilterColumn, Prepared)>,
    ctx: EvalContext,
}

impl AutoFilter {
    /// Prepares the filter for rows; `numbers_of(col)` lists the numbers of a column's data
    /// rows (asked only for top-N and average criteria).
    pub fn evaluator(&self, ctx: EvalContext, numbers_of: impl Fn(u32) -> Vec<f64>) -> FilterEval {
        let cols = self
            .columns
            .iter()
            .map(|c| {
                let p = if c.other {
                    Prepared::None
                } else if let Some(k) = &c.color {
                    k.wanted().map_or(Prepared::None, Prepared::Color)
                } else if let Some(t) = &c.top10 {
                    Prepared::Threshold(top10_threshold(t, &numbers_of(c.col)))
                } else if let Some(d) = &c.dynamic {
                    let needs = matches!(d.kind.as_str(), "aboveAverage" | "belowAverage");
                    let nums = if needs { numbers_of(c.col) } else { vec![] };
                    prepare_dynamic(&d.kind, &ctx, &nums).unwrap_or(Prepared::None)
                } else {
                    Prepared::None
                };
                (c.clone(), p)
            })
            .collect();
        FilterEval { cols, ctx }
    }
}

impl FilterEval {
    fn column_passes(&self, c: &FilterColumn, p: &Prepared, cell: &FilterCell) -> bool {
        if c.other {
            return true;
        }
        if let Some(k) = &c.color {
            return match p {
                Prepared::Color(want) => *want == if k.cell { cell.fill } else { cell.ink },
                _ => true,
            };
        }
        if let Some(k) = &c.icon {
            return k.code() == cell.icon;
        }
        if let Some(cf) = &c.custom {
            return cf.passes(cell);
        }
        if let Some(t) = &c.top10 {
            return match (p, cell.number) {
                (Prepared::Threshold(Some(th)), Some(n)) => {
                    if t.top {
                        n >= *th
                    } else {
                        n <= *th
                    }
                }
                _ => false,
            };
        }
        if let Some(d) = &c.dynamic {
            let Some(n) = cell.number else { return false };
            return match p {
                Prepared::Average(Some(a)) => {
                    if d.kind == "aboveAverage" {
                        n > *a
                    } else {
                        n < *a
                    }
                }
                Prepared::Average(None) => false,
                Prepared::Range(lo, hi) => {
                    let day = n.floor();
                    *lo <= day && day < *hi
                }
                Prepared::Months(mask) => self
                    .ctx
                    .date(n)
                    .is_some_and(|d| mask & (1 << (d.month() - 1)) != 0),
                _ => true,
            };
        }
        c.passes(&cell.text)
            || cell
                .number
                .is_some_and(|n| c.dates.iter().any(|d| d.holds(n, &self.ctx)))
    }

    /// Whether a row passes every column; `cell_of(col)` is the row's cell in that column.
    pub fn passes(&self, cell_of: impl Fn(u32) -> FilterCell) -> bool {
        self.cols
            .iter()
            .all(|(c, p)| self.column_passes(c, p, &cell_of(c.col)))
    }

    /// Whether a row passes every column but `col` (the checklist of `col` lists such rows).
    pub fn passes_except(&self, col: u32, cell_of: impl Fn(u32) -> FilterCell) -> bool {
        self.cols
            .iter()
            .filter(|(c, _)| c.col != col)
            .all(|(c, p)| self.column_passes(c, p, &cell_of(c.col)))
    }

    /// Column `col` as it is written: the worked-out bounds, average or threshold filled in.
    pub fn written(&self, col: u32) -> Option<FilterColumn> {
        let (c, p) = self.cols.iter().find(|(c, _)| c.col == col)?;
        let mut c = c.clone();
        if let (Some(t), Prepared::Threshold(th)) = (c.top10.as_mut(), p) {
            t.filter_val = *th;
        }
        if let Some(d) = c.dynamic.as_mut() {
            match p {
                Prepared::Range(lo, hi) => {
                    d.val = Some(*lo);
                    d.max_val = Some(*hi);
                }
                Prepared::Average(a) => {
                    d.val = *a;
                    d.max_val = None;
                }
                _ => {
                    d.val = None;
                    d.max_val = None;
                }
            }
        }
        Some(c)
    }
}

fn num_text(n: f64) -> String {
    format!("{n}")
}

fn flag(e: &El, k: &str) -> Option<bool> {
    e.get(k).map(|v| matches!(v, "1" | "true"))
}

/// Reads a criterion element other than `<filters>` into `c`; false when it is not one AMBA
/// evaluates (the column is then kept as `other`).
pub fn read_criterion(e: &El, c: &mut FilterColumn) -> bool {
    match e.local() {
        "customFilters" => {
            let mut conds = vec![];
            for f in e.els() {
                if f.local() != "customFilter" {
                    return false;
                }
                let Some(op) = CustomOp::parse(f.get("operator").unwrap_or("equal")) else {
                    return false;
                };
                conds.push(CustomCond {
                    op,
                    val: f.get("val").unwrap_or("").to_string(),
                });
            }
            if conds.is_empty() || conds.len() > 2 {
                return false;
            }
            c.custom = Some(CustomFilters {
                and: flag(e, "and").unwrap_or(false),
                conds,
            });
            true
        }
        "colorFilter" => {
            let Some(dxf) = e.get("dxfId").and_then(|v| v.parse().ok()) else {
                return false;
            };
            c.color = Some(ColorFilter {
                cell: flag(e, "cellColor").unwrap_or(true),
                color: None,
                dxf: Some(dxf),
            });
            true
        }
        "iconFilter" => {
            let icon = IconFilter {
                set: e.get("iconSet").unwrap_or_default().to_string(),
                index: e
                    .get("iconId")
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(u32::MAX),
            };
            if icon.code().is_none() {
                return false;
            }
            c.icon = Some(icon);
            true
        }
        "top10" => {
            let Some(val) = e.get("val").and_then(parse_num) else {
                return false;
            };
            c.top10 = Some(Top10 {
                top: flag(e, "top").unwrap_or(true),
                percent: flag(e, "percent").unwrap_or(false),
                val,
                filter_val: e.get("filterVal").and_then(parse_num),
            });
            true
        }
        "dynamicFilter" => {
            let Some(kind) = e.get("type").filter(|k| DYNAMIC_KINDS.contains(k)) else {
                return false;
            };
            c.dynamic = Some(DynamicFilter {
                kind: kind.to_string(),
                val: e.get("val").and_then(parse_num),
                max_val: e.get("maxVal").and_then(parse_num),
            });
            true
        }
        _ => false,
    }
}

/// The criterion element of `c` when it is not a value list.
pub fn criterion_el(c: &FilterColumn) -> Option<El> {
    if let Some(k) = &c.color {
        let mut e = El::new("colorFilter");
        if let Some(dxf) = k.dxf {
            e.set("dxfId", &dxf.to_string());
        }
        if !k.cell {
            e.set("cellColor", "0");
        }
        return Some(e);
    }
    if let Some(k) = &c.icon {
        let e = El::new("iconFilter").with_attr("iconSet", &k.set);
        return Some(e.with_attr("iconId", &k.index.to_string()));
    }
    if let Some(cf) = &c.custom {
        let mut e = El::new("customFilters");
        if cf.and {
            e.set("and", "1");
        }
        for k in &cf.conds {
            let mut f = El::new("customFilter");
            if k.op != CustomOp::Equal {
                f.set("operator", k.op.name());
            }
            f.set("val", &k.val);
            e = e.with_child(f);
        }
        return Some(e);
    }
    if let Some(t) = &c.top10 {
        let mut e = El::new("top10");
        if !t.top {
            e.set("top", "0");
        }
        if t.percent {
            e.set("percent", "1");
        }
        e.set("val", &num_text(t.val));
        if let Some(v) = t.filter_val {
            e.set("filterVal", &num_text(v));
        }
        return Some(e);
    }
    if let Some(d) = &c.dynamic {
        let mut e = El::new("dynamicFilter").with_attr("type", &d.kind);
        if let Some(v) = d.val {
            e.set("val", &num_text(v));
        }
        if let Some(v) = d.max_val {
            e.set("maxVal", &num_text(v));
        }
        return Some(e);
    }
    None
}

#[cfg(test)]
#[path = "filter_criteria_tests.rs"]
mod tests;
