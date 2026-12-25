//! Grouped pivot fields: date and number ranges (`rangePr`) and item groups (`discretePr`).
//! A group maps the value of its base field to one of its `groupItems`. Refresh moves an
//! automatic range to the new data and writes the group items in the saved labels' style
//! (`<05.01.2015`, `Qtr1`, `10-14`, `>90`).

use crate::verifier::xml::{El, Node};
use chrono::{Datelike, Timelike};

use super::super::fmt_num;
use super::data::{Calendar, Val};
use super::refusal::PivotRefusal;

/// The unit of a range group.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum By {
    Numbers,
    Years,
    Quarters,
    Months,
    Days,
    Hours,
    Minutes,
    Seconds,
}

impl By {
    /// The unit a grouping is asked for by: `years`, `quarters` or `months`.
    pub fn of_word(word: &str) -> Option<Self> {
        match word.to_lowercase().as_str() {
            "years" | "year" => Some(By::Years),
            "quarters" | "quarter" => Some(By::Quarters),
            "months" | "month" => Some(By::Months),
            _ => None,
        }
    }
}

/// A `rangePr`: bounds are numbers or date serials.
#[derive(Clone, Debug, PartialEq)]
pub struct Range {
    pub by: By,
    pub start: f64,
    pub end: f64,
    pub interval: f64,
    pub auto_start: bool,
    pub auto_end: bool,
    pub days: Calendar,
}

impl Range {
    fn year(&self, serial: f64) -> i32 {
        self.days.date_time(serial).year()
    }

    /// Group items between the `<` and `>` items.
    pub fn buckets(&self) -> usize {
        match self.by {
            By::Numbers => (((self.end - self.start) / self.interval).ceil() as usize).max(1),
            By::Years => (self.year(self.end) - self.year(self.start) + 1).max(1) as usize,
            By::Quarters => 4,
            By::Months => 12,
            By::Days => 366,
            By::Hours => 24,
            By::Minutes | By::Seconds => 60,
        }
    }
}

/// How a group places a base value.
#[derive(Clone, Debug, PartialEq)]
pub enum Rule {
    Range(Range),
    /// The group item of every shared item of the base field.
    Discrete(Vec<usize>),
}

/// The `fieldGroup` of one cache field.
#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    /// The cache field whose values are grouped.
    pub base: usize,
    pub rule: Rule,
    /// `groupItems` in order.
    pub items: Vec<Val>,
}

fn flag(e: &El, k: &str) -> bool {
    e.get(k).is_none_or(|v| v == "1" || v == "true")
}

impl Group {
    /// The group of cache field `cf` (index `own`): `Ok(None)` when the field is not grouped
    /// or only links to its parent group (`par`); `Err` for a group refresh cannot place.
    pub fn parse(cf: &El, own: usize, days: Calendar) -> Result<Option<Self>, PivotRefusal> {
        let Some(fg) = cf.child("fieldGroup") else {
            return Ok(None);
        };
        let items: Vec<Val> = fg
            .child("groupItems")
            .map(|g| g.els().filter_map(|e| Val::from_item(e, days)).collect())
            .unwrap_or_default();
        let base = fg.get("base").and_then(|b| b.parse().ok()).unwrap_or(own);
        if let Some(r) = fg.child("rangePr") {
            let by = match r.get("groupBy").unwrap_or("range") {
                "range" => By::Numbers,
                "years" => By::Years,
                "quarters" => By::Quarters,
                "months" => By::Months,
                "days" => By::Days,
                "hours" => By::Hours,
                "minutes" => By::Minutes,
                "seconds" => By::Seconds,
                _ => return Err(PivotRefusal::DateGrouping),
            };
            let date = by != By::Numbers;
            let refusal = if date {
                PivotRefusal::DateGrouping
            } else {
                PivotRefusal::NumberGrouping
            };
            let (ks, ke) = if date {
                ("startDate", "endDate")
            } else {
                ("startNum", "endNum")
            };
            let bound = |k: &str| -> Option<f64> {
                let v = r.get(k)?;
                if date {
                    days.serial(v)
                } else {
                    v.parse().ok()
                }
            };
            let (Some(start), Some(end)) = (bound(ks), bound(ke)) else {
                return Err(refusal);
            };
            let interval: f64 = r
                .get("groupInterval")
                .and_then(|v| v.parse().ok())
                .unwrap_or(1.0);
            if date && interval != 1.0 {
                return Err(PivotRefusal::DateGroupingDays);
            }
            if interval <= 0.0 || end < start {
                return Err(refusal);
            }
            let range = Range {
                by,
                start,
                end,
                interval,
                auto_start: flag(r, "autoStart"),
                auto_end: flag(r, "autoEnd"),
                days,
            };
            if items.len() != range.buckets() + 2 {
                return Err(refusal);
            }
            return Ok(Some(Self {
                base,
                rule: Rule::Range(range),
                items,
            }));
        }
        let refusal = PivotRefusal::ItemGrouping;
        if let Some(d) = fg.child("discretePr") {
            let map: Vec<usize> = d
                .els()
                .map(|x| x.get("v").and_then(|v| v.parse().ok()).unwrap_or(0))
                .collect();
            if base == own || map.iter().any(|&g| g >= items.len()) {
                return Err(refusal);
            }
            return Ok(Some(Self {
                base,
                rule: Rule::Discrete(map),
                items,
            }));
        }
        if items.is_empty() {
            Ok(None)
        } else {
            Err(refusal)
        }
    }

    /// The group item of a base value (`base_item`: its index among the base field's shared
    /// items); `None` when the group cannot place it.
    pub fn bucket(&self, v: &Val, base_item: Option<usize>) -> Option<usize> {
        let r = match &self.rule {
            Rule::Discrete(map) => return map.get(base_item?).copied(),
            Rule::Range(r) => r,
        };
        let x = match v {
            Val::Blank => return Some(0),
            Val::Num(n) | Val::Date(n) => *n,
            _ => return None,
        };
        if x < r.start {
            return Some(0);
        }
        if x > r.end {
            return Some(r.buckets() + 1);
        }
        let t = r.days.date_time(x);
        let k = match r.by {
            By::Numbers => (((x - r.start) / r.interval).floor() as usize).min(r.buckets() - 1),
            By::Years => (t.year() - r.year(r.start)) as usize,
            By::Quarters => t.month0() as usize / 3,
            By::Months => t.month0() as usize,
            // Days of a leap year, so 29-Feb has its own item.
            By::Days => {
                chrono::NaiveDate::from_ymd_opt(2000, t.month(), t.day())?.ordinal0() as usize
            }
            By::Hours => t.hour() as usize,
            By::Minutes => t.minute() as usize,
            By::Seconds => t.second() as usize,
        };
        Some(1 + k)
    }

    /// The group after a refresh over the base field's values `vals` and shared items
    /// `base_shared`, and per old group item its new index (`None`: gone). An automatic range
    /// moves to the data; every new base item of an item group gets its own group. `None`
    /// when the saved labels do not follow a style this can write.
    pub fn refreshed(
        &self,
        vals: &[&Val],
        base_shared: &[Val],
    ) -> Option<(Self, Vec<Option<usize>>)> {
        let same = (0..self.items.len()).map(Some).collect();
        match &self.rule {
            Rule::Discrete(map) => {
                let mut g = self.clone();
                let Rule::Discrete(m) = &mut g.rule else {
                    unreachable!()
                };
                for v in base_shared.iter().skip(map.len()) {
                    m.push(g.items.len());
                    g.items.push(v.clone());
                }
                Some((g, same))
            }
            Rule::Range(r) => {
                let nums: Vec<f64> = vals.iter().filter_map(|v| v.num()).collect();
                let mut r2 = r.clone();
                if r.auto_start && !nums.is_empty() {
                    r2.start = nums.iter().copied().fold(f64::INFINITY, f64::min);
                }
                if r.auto_end && !nums.is_empty() {
                    r2.end = nums.iter().copied().fold(f64::NEG_INFINITY, f64::max);
                }
                if r2 == *r {
                    return Some((self.clone(), same));
                }
                // The saved labels must be exactly what this writes for the saved range.
                if self.labels(r)? != self.items {
                    return None;
                }
                let items = self.labels(&r2)?;
                let (n0, n1) = (self.items.len(), items.len());
                let remap = (0..n0)
                    .map(|i| match i {
                        0 => Some(0),
                        i if i + 1 == n0 => Some(n1 - 1),
                        i => (1..n1 - 1).find(|&j| items[j] == self.items[i]),
                    })
                    .collect();
                Some((
                    Self {
                        base: self.base,
                        rule: Rule::Range(r2),
                        items,
                    },
                    remap,
                ))
            }
        }
    }

    /// Group item labels for range `r`, in the style of the saved labels (which belong to
    /// this group's own range).
    fn labels(&self, r: &Range) -> Option<Vec<Val>> {
        let Rule::Range(old) = &self.rule else {
            return None;
        };
        let texts: Vec<&str> = self
            .items
            .iter()
            .map(|v| match v {
                Val::Text(t) => Some(t.as_str()),
                _ => None,
            })
            .collect::<Option<_>>()?;
        let (first, last) = (texts[0], texts[texts.len() - 1]);
        let date = r.by != By::Numbers;
        let over = |r: &Range| r.start + r.buckets() as f64 * r.interval;
        // A bound label in the saved style; a label not starting with its sign ("(blank)")
        // stays as it is.
        let bound = |sign: char, saved: &str, old_x: f64, x: f64| -> Option<String> {
            let Some(body) = saved.strip_prefix(sign) else {
                return Some(saved.to_string());
            };
            if date {
                let style = DateStyle::detect(r.days.date_time(old_x), body)?;
                return Some(format!("{sign}{}", style.render(r.days.date_time(x))));
            }
            let suffix = body.strip_prefix(&fmt_num(old_x))?;
            Some(format!("{sign}{}{suffix}", fmt_num(x)))
        };
        let (lo_old, hi_old, hi_new) = if date {
            (old.start, old.end, r.end)
        } else {
            (old.start, over(old), over(r))
        };
        let mut out = vec![bound('<', first, lo_old, r.start)?];
        match r.by {
            By::Numbers => {
                if r.start.fract() != 0.0 || r.interval.fract() != 0.0 {
                    return None;
                }
                let n = r.buckets();
                let exact = (r.end - r.start) % r.interval == 0.0;
                for k in 0..n {
                    let lo = r.start + k as f64 * r.interval;
                    let hi = if k + 1 == n && exact {
                        r.end
                    } else {
                        lo + r.interval - 1.0
                    };
                    out.push(format!("{}-{}", fmt_num(lo), fmt_num(hi)));
                }
            }
            By::Years => out.extend((r.year(r.start)..=r.year(r.end)).map(|y| y.to_string())),
            _ => out.extend(texts[1..texts.len() - 1].iter().map(|t| t.to_string())),
        }
        out.push(bound('>', last, hi_old, hi_new)?);
        Some(out.into_iter().map(Val::Text).collect())
    }

    /// A new range group of field `base` with Excel's default (en-US) labels: `<1/5/2024`,
    /// `Jan`, `Qtr1`, `2024`, `0-9`, `>100`.
    pub fn new_range(base: usize, r: Range) -> Self {
        let date = r.by != By::Numbers;
        let style = DateStyle {
            order: "mdy",
            sep: '/',
            pad_day: false,
            pad_month: false,
        };
        let bound = |x: f64| {
            if date {
                style.render(r.days.date_time(x))
            } else {
                fmt_num(x)
            }
        };
        let hi = if date {
            r.end
        } else {
            r.start + r.buckets() as f64 * r.interval
        };
        let mut out = vec![format!("<{}", bound(r.start))];
        match r.by {
            By::Numbers => {
                let n = r.buckets();
                let exact = (r.end - r.start) % r.interval == 0.0;
                for k in 0..n {
                    let lo = r.start + k as f64 * r.interval;
                    let top = if k + 1 == n && exact {
                        r.end
                    } else {
                        lo + r.interval - 1.0
                    };
                    out.push(format!("{}-{}", fmt_num(lo), fmt_num(top)));
                }
            }
            By::Years => out.extend((r.year(r.start)..=r.year(r.end)).map(|y| y.to_string())),
            By::Quarters => out.extend((1..=4).map(|q| format!("Qtr{q}"))),
            _ => out.extend(MONTHS.iter().map(|m| m.to_string())),
        }
        out.push(format!(">{}", bound(hi)));
        Self {
            base,
            rule: Rule::Range(r),
            items: out.into_iter().map(Val::Text).collect(),
        }
    }

    /// Writes this group's range and items into cache field `cf`.
    pub fn write(&self, cf: &mut El, days: Calendar) {
        let Some(fg) = cf.child_mut("fieldGroup") else {
            return;
        };
        match (&self.rule, fg.child_mut("rangePr")) {
            (Rule::Range(r), Some(rp)) if r.by == By::Numbers => {
                rp.set("startNum", &fmt_num(r.start));
                rp.set("endNum", &fmt_num(r.end));
            }
            (Rule::Range(r), Some(rp)) => {
                rp.set("startDate", &r.days.iso(r.start));
                rp.set("endDate", &r.days.iso(r.end));
            }
            _ => {}
        }
        if let (Rule::Discrete(map), Some(d)) = (&self.rule, fg.child_mut("discretePr")) {
            d.children = map
                .iter()
                .map(|g| Node::El(El::new("x").with_attr("v", &g.to_string())))
                .collect();
            d.set("count", &map.len().to_string());
        }
        if let Some(g) = fg.child_mut("groupItems") {
            g.children = self
                .items
                .iter()
                .map(|v| Node::El(v.to_item(days)))
                .collect();
            g.set("count", &self.items.len().to_string());
        }
    }
}

const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// The date format of a saved bound label (`5/12/2015`, `05.01.2015`, `2015-01-05`).
#[derive(Clone, Copy, Debug)]
struct DateStyle {
    /// Day, month and year positions: `mdy`, `dmy` or `ymd`.
    order: &'static str,
    sep: char,
    pad_day: bool,
    pad_month: bool,
}

impl DateStyle {
    fn render(&self, t: chrono::NaiveDateTime) -> String {
        let part = |c: char| match c {
            'd' if self.pad_day => format!("{:02}", t.day()),
            'd' => t.day().to_string(),
            'm' if self.pad_month => format!("{:02}", t.month()),
            'm' => t.month().to_string(),
            _ => t.year().to_string(),
        };
        let parts: Vec<String> = self.order.chars().map(part).collect();
        parts.join(&self.sep.to_string())
    }

    /// The style that writes `t` as `text`.
    fn detect(t: chrono::NaiveDateTime, text: &str) -> Option<Self> {
        for order in ["mdy", "dmy", "ymd"] {
            for sep in ['/', '.', '-'] {
                for (pad_day, pad_month) in
                    [(false, false), (true, true), (false, true), (true, false)]
                {
                    let s = Self {
                        order,
                        sep,
                        pad_day,
                        pad_month,
                    };
                    if s.render(t) == text {
                        return Some(s);
                    }
                }
            }
        }
        None
    }
}
