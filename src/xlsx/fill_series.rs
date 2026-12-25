//! The fill handle's rules: what Excel's AutoFill writes when a selection is
//! dragged by its corner. The source block is repeated along the drag, line by line (a column
//! for a vertical fill, a row for a horizontal one), and each line extends a series when it
//! holds one:
//!
//! - numbers: two or more extend their linear trend (1, 2 → 3, 4; least squares, as Excel's
//!   AutoFill); a single number is copied;
//! - dates: a single date steps by a day; dates on the same day of the month that step by
//!   whole months keep stepping by months (31/01 → 28/02 is clamped to the month's end);
//! - text with a trailing number (`Item 1` → `Item 2`, `A009` → `A010`, zero padding kept);
//! - weekday and month names, English and Vietnamese (`Monday`, `Mon`, `January`, `Jan`,
//!   `Thứ Hai`, `Chủ Nhật`, `Tháng 1`), cycling, with the source's case;
//! - formulas: always copied with their relative references moved (`$` parts stay);
//! - anything else is copied.
//!
//! `toggle` is Excel's Ctrl (⌥ on a Mac) during the drag: a single number then counts up by
//! one, and every series is copied instead.
//!
//! A line mixing kinds (`Item 1`, `x`) repeats per period: names and numbered texts advance
//! by one each time the block repeats, the rest is copied.

use crate::evaluator::decimal::{add, digits15};
use crate::verifier::refs::{self, RefEdit};
use chrono::{Datelike, Duration, NaiveDate};

/// The value of a source cell (formula cells carry their formula besides).
#[derive(Debug, Clone, PartialEq)]
pub enum FillValue {
    /// No value.
    Empty,
    /// A number or date serial.
    Number(f64),
    /// Text.
    Text(String),
    /// `TRUE` / `FALSE`.
    Bool(bool),
    /// An error literal such as `#N/A`.
    Error(String),
}

/// One source cell: its value, its formula (without `=`) and whether its format is a date.
#[derive(Debug, Clone, PartialEq)]
pub struct FillSource {
    /// The stored value (a formula cell's cached result).
    pub value: FillValue,
    /// Formula without the leading `=`.
    pub formula: Option<String>,
    /// Whether the cell's number format is a date.
    pub date: bool,
}

impl FillSource {
    /// A plain value cell.
    pub fn value(value: FillValue) -> Self {
        Self {
            value,
            formula: None,
            date: false,
        }
    }
}

/// What a filled cell receives.
#[derive(Debug, Clone, PartialEq)]
pub enum FillOut {
    /// A value.
    Value(FillValue),
    /// Formula text without the leading `=`.
    Formula(String),
}

/// A 0-based inclusive cell rectangle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    /// First row.
    pub first_row: u32,
    /// Last row.
    pub last_row: u32,
    /// First column.
    pub first_col: u32,
    /// Last column.
    pub last_col: u32,
}

impl Rect {
    fn contains(&self, row: u32, col: u32) -> bool {
        (self.first_row..=self.last_row).contains(&row)
            && (self.first_col..=self.last_col).contains(&col)
    }
    fn cells(&self) -> u64 {
        (self.last_row - self.first_row + 1) as u64 * (self.last_col - self.first_col + 1) as u64
    }
}

/// One cell the fill writes, with the source cell whose format it takes.
#[derive(Debug, Clone, PartialEq)]
pub struct FilledCell {
    /// Row written, 0-based.
    pub row: u32,
    /// Column written, 0-based.
    pub col: u32,
    /// Row of the source cell it repeats.
    pub src_row: u32,
    /// Column of the source cell it repeats.
    pub src_col: u32,
    /// What it receives.
    pub out: FillOut,
}

/// Cells one fill may write.
pub const MAX_FILL_TARGET: u64 = 50_000;

/// The cells of `target` outside `source`, filled from it. `target` must contain `source`
/// and extend it in one direction only (down, up, right or left). `get` reads a source cell.
pub fn plan_fill(
    source: Rect,
    target: Rect,
    get: impl Fn(u32, u32) -> FillSource,
    toggle: bool,
    date1904: bool,
) -> Result<Vec<FilledCell>, String> {
    let ok_rect = |r: &Rect| r.first_row <= r.last_row && r.first_col <= r.last_col;
    if !ok_rect(&source) || !ok_rect(&target) {
        return Err("empty fill range".into());
    }
    let same_cols = source.first_col == target.first_col && source.last_col == target.last_col;
    let same_rows = source.first_row == target.first_row && source.last_row == target.last_row;
    let vertical = same_cols
        && target.first_row <= source.first_row
        && target.last_row >= source.last_row
        && !same_rows;
    let horizontal = same_rows
        && target.first_col <= source.first_col
        && target.last_col >= source.last_col
        && !same_cols;
    if !vertical && !horizontal {
        return Err("the fill range must extend the source in one direction".into());
    }
    if target.cells() - source.cells() > MAX_FILL_TARGET {
        return Err(format!("fill at most {MAX_FILL_TARGET} cells at once"));
    }
    let mut out = Vec::new();
    // Lines run along the fill; `across` picks the line, `along` the place on it.
    let (lines, src_first, src_len, t_first, t_last) = if vertical {
        (
            source.first_col..=source.last_col,
            source.first_row,
            source.last_row - source.first_row + 1,
            target.first_row,
            target.last_row,
        )
    } else {
        (
            source.first_row..=source.last_row,
            source.first_col,
            source.last_col - source.first_col + 1,
            target.first_col,
            target.last_col,
        )
    };
    for across in lines {
        let at = |along: u32| {
            if vertical {
                (along, across)
            } else {
                (across, along)
            }
        };
        let line: Vec<FillSource> = (0..src_len)
            .map(|i| {
                let (r, c) = at(src_first + i);
                get(r, c)
            })
            .collect();
        let plan = LinePlan::new(&line, toggle, date1904);
        for along in t_first..=t_last {
            let (row, col) = at(along);
            if source.contains(row, col) {
                continue;
            }
            let k = along as i64 - src_first as i64;
            let i = k.rem_euclid(src_len as i64) as usize;
            let (src_row, src_col) = at(src_first + i as u32);
            let delta = k - i as i64;
            let out_value = match &line[i].formula {
                Some(f) => {
                    let (drow, dcol) = if vertical { (delta, 0) } else { (0, delta) };
                    FillOut::Formula(refs::edit_formula(
                        f,
                        &RefEdit::Translate { drow, dcol },
                        None,
                    ))
                }
                None => FillOut::Value(plan.value(&line, k)),
            };
            out.push(FilledCell {
                row,
                col,
                src_row,
                src_col,
                out: out_value,
            });
        }
    }
    Ok(out)
}

// ─── Names ───

const EN_DAYS: [&str; 7] = [
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
    "Sunday",
];
const EN_DAYS_SHORT: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
const EN_MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];
const EN_MONTHS_SHORT: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];
const VI_DAYS: [&str; 7] = [
    "Thứ Hai",
    "Thứ Ba",
    "Thứ Tư",
    "Thứ Năm",
    "Thứ Sáu",
    "Thứ Bảy",
    "Chủ Nhật",
];
const VI_MONTHS: [&str; 12] = [
    "Tháng 1",
    "Tháng 2",
    "Tháng 3",
    "Tháng 4",
    "Tháng 5",
    "Tháng 6",
    "Tháng 7",
    "Tháng 8",
    "Tháng 9",
    "Tháng 10",
    "Tháng 11",
    "Tháng 12",
];
const LISTS: [&[&str]; 6] = [
    &EN_DAYS,
    &EN_DAYS_SHORT,
    &EN_MONTHS,
    &EN_MONTHS_SHORT,
    &VI_DAYS,
    &VI_MONTHS,
];

#[derive(Debug, Clone, Copy, PartialEq)]
enum Case {
    Upper,
    Lower,
    Listed,
}

/// The list and position of a weekday or month name, and how it is written.
fn name_of(text: &str) -> Option<(usize, usize, Case)> {
    let t = text.trim();
    let lower = t.to_lowercase();
    for (li, list) in LISTS.iter().enumerate() {
        if let Some(pos) = list.iter().position(|n| n.to_lowercase() == lower) {
            let case = if t == list[pos] {
                Case::Listed
            } else if t == t.to_uppercase() {
                Case::Upper
            } else if t == lower {
                Case::Lower
            } else {
                Case::Listed
            };
            return Some((li, pos, case));
        }
    }
    None
}

fn name_at(list: usize, pos: i64, case: Case) -> String {
    let l = LISTS[list];
    let n = l[pos.rem_euclid(l.len() as i64) as usize];
    match case {
        Case::Upper => n.to_uppercase(),
        Case::Lower => n.to_lowercase(),
        Case::Listed => n.to_string(),
    }
}

/// `Item 12` → (`Item `, 12, width 0, ``); `A009` keeps its width 3.
fn numbered(text: &str) -> Option<(String, u64, usize)> {
    let digits = text.chars().rev().take_while(char::is_ascii_digit).count();
    if digits == 0 || digits == text.chars().count() || digits > 15 {
        return None;
    }
    let split = text.len() - digits;
    let (prefix, num) = text.split_at(split);
    let width = if num.starts_with('0') && num.len() > 1 {
        num.len()
    } else {
        0
    };
    Some((prefix.to_string(), num.parse().ok()?, width))
}

fn numbered_text(prefix: &str, n: i64, width: usize) -> String {
    format!("{prefix}{:0width$}", n.unsigned_abs(), width = width)
}

// ─── Dates ───

fn epoch(date1904: bool) -> NaiveDate {
    if date1904 {
        NaiveDate::from_ymd_opt(1904, 1, 1).expect("epoch")
    } else {
        NaiveDate::from_ymd_opt(1899, 12, 30).expect("epoch")
    }
}

/// The calendar date of a whole serial (from March 1900 in the 1900 system).
fn date_of(serial: f64, date1904: bool) -> Option<NaiveDate> {
    if serial.fract() != 0.0 || (!date1904 && serial < 61.0) || serial < 0.0 {
        return None;
    }
    epoch(date1904).checked_add_signed(Duration::days(serial as i64))
}

fn serial_of(d: NaiveDate, date1904: bool) -> f64 {
    (d - epoch(date1904)).num_days() as f64
}

fn month_index(d: NaiveDate) -> i64 {
    d.year() as i64 * 12 + d.month0() as i64
}

/// The date `months` after month index `base` on day `day`, clamped to the month's end.
fn add_months(base: i64, day: u32, date1904: bool) -> Option<f64> {
    let y = base.div_euclid(12) as i32;
    let m = base.rem_euclid(12) as u32 + 1;
    let last = (28..=31)
        .rev()
        .find(|d| NaiveDate::from_ymd_opt(y, m, *d).is_some())?;
    NaiveDate::from_ymd_opt(y, m, day.min(last)).map(|d| serial_of(d, date1904))
}

// ─── Lines ───

/// How one line extends.
enum LinePlan {
    Copy,
    /// `a + b·k` for offset `k` from the line's first cell.
    Linear {
        a: f64,
        b: f64,
    },
    /// Month index `base + step·k`, on `day`.
    Months {
        base: i64,
        step: i64,
        day: u32,
        date1904: bool,
    },
    /// Text with a number: `prefix` + `first + step·k`.
    Numbered {
        prefix: String,
        first: i64,
        step: i64,
        width: usize,
    },
    /// A name list position `first + step·k`.
    Names {
        list: usize,
        first: i64,
        step: i64,
        case: Case,
    },
    /// Mixed kinds: names and numbered texts advance by one per period.
    PerPeriod,
}

/// `a + b·k` with the 15 digits a sheet keeps.
fn step(a: f64, b: f64, k: i64) -> f64 {
    digits15(add(a, b * k as f64))
}

/// Least-squares line through `(i, y_i)`.
fn trend(ys: &[f64]) -> (f64, f64) {
    let n = ys.len() as f64;
    let mx = (n - 1.0) / 2.0;
    let my = ys.iter().sum::<f64>() / n;
    let (mut sxy, mut sxx) = (0.0, 0.0);
    for (i, y) in ys.iter().enumerate() {
        let dx = i as f64 - mx;
        sxy += dx * (y - my);
        sxx += dx * dx;
    }
    let b = if sxx == 0.0 { 0.0 } else { sxy / sxx };
    (my - b * mx, b)
}

/// The step between consecutive integers when it is the same everywhere.
fn even_step(xs: &[i64]) -> Option<i64> {
    let s = xs.windows(2).map(|w| w[1] - w[0]).collect::<Vec<_>>();
    match s.first() {
        None => Some(1),
        Some(&d) => s.iter().all(|x| *x == d).then_some(d),
    }
}

impl LinePlan {
    fn new(line: &[FillSource], toggle: bool, date1904: bool) -> Self {
        let n = line.len();
        let plain: Vec<&FillValue> = line
            .iter()
            .filter(|c| c.formula.is_none())
            .map(|c| &c.value)
            .collect();
        if plain.len() != n {
            // Formulas are shifted on their own; the other cells are copied.
            return LinePlan::Copy;
        }
        let numbers: Option<Vec<f64>> = plain
            .iter()
            .map(|v| match v {
                FillValue::Number(x) => Some(*x),
                _ => None,
            })
            .collect();
        if let Some(ys) = numbers {
            let dates = line.iter().all(|c| c.date);
            // A single number is copied unless toggled; a single date counts by days.
            let series = if n == 1 && !dates { toggle } else { !toggle };
            if !series {
                return LinePlan::Copy;
            }
            if n == 1 {
                return LinePlan::Linear { a: ys[0], b: 1.0 };
            }
            if dates {
                let ds: Option<Vec<NaiveDate>> = ys.iter().map(|y| date_of(*y, date1904)).collect();
                if let Some(ds) = ds {
                    let months: Vec<i64> = ds.iter().map(|d| month_index(*d)).collect();
                    let day = ds[0].day();
                    if ds.iter().all(|d| d.day() == day) {
                        if let Some(step) = even_step(&months).filter(|s| *s != 0) {
                            return LinePlan::Months {
                                base: months[0],
                                step,
                                day,
                                date1904,
                            };
                        }
                    }
                }
            }
            let (a, b) = trend(&ys);
            return LinePlan::Linear { a, b };
        }
        let texts: Option<Vec<&str>> = plain
            .iter()
            .map(|v| match v {
                FillValue::Text(t) => Some(t.as_str()),
                _ => None,
            })
            .collect();
        if toggle {
            return LinePlan::Copy;
        }
        if let Some(ts) = &texts {
            let names: Option<Vec<(usize, usize, Case)>> = ts.iter().map(|t| name_of(t)).collect();
            if let Some(names) = names {
                let list = names[0].0;
                if names.iter().all(|x| x.0 == list) {
                    let pos: Vec<i64> = names.iter().map(|x| x.1 as i64).collect();
                    let step = even_step(&pos).unwrap_or(1);
                    let step = if n > 1 && step == 0 { 0 } else { step };
                    return LinePlan::Names {
                        list,
                        first: pos[0],
                        step,
                        case: names[0].2,
                    };
                }
            }
            let nums: Option<Vec<(String, u64, usize)>> = ts.iter().map(|t| numbered(t)).collect();
            if let Some(nums) = nums {
                let prefix = nums[0].0.clone();
                if nums.iter().all(|x| x.0 == prefix) {
                    let vals: Vec<i64> = nums.iter().map(|x| x.1 as i64).collect();
                    let step = even_step(&vals).unwrap_or(1);
                    return LinePlan::Numbered {
                        prefix,
                        first: vals[0],
                        step,
                        width: nums[0].2,
                    };
                }
            }
        }
        LinePlan::PerPeriod
    }

    /// The value at offset `k` from the line's first source cell (a non-formula cell).
    fn value(&self, line: &[FillSource], k: i64) -> FillValue {
        let n = line.len() as i64;
        let i = k.rem_euclid(n) as usize;
        let src = &line[i].value;
        match self {
            LinePlan::Copy => src.clone(),
            LinePlan::Linear { a, b } => FillValue::Number(step(*a, *b, k)),
            LinePlan::Months {
                base,
                step,
                day,
                date1904,
            } => match add_months(base + step * k, *day, *date1904) {
                Some(s) => FillValue::Number(s),
                None => src.clone(),
            },
            LinePlan::Numbered {
                prefix,
                first,
                step,
                width,
            } => FillValue::Text(numbered_text(prefix, first + step * k, *width)),
            LinePlan::Names {
                list,
                first,
                step,
                case,
            } => FillValue::Text(name_at(*list, first + step * k, *case)),
            LinePlan::PerPeriod => {
                let p = k.div_euclid(n);
                match src {
                    FillValue::Text(t) => {
                        if let Some((list, pos, case)) = name_of(t) {
                            FillValue::Text(name_at(list, pos as i64 + p, case))
                        } else if let Some((prefix, num, width)) = numbered(t) {
                            FillValue::Text(numbered_text(&prefix, num as i64 + p, width))
                        } else {
                            src.clone()
                        }
                    }
                    other => other.clone(),
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "fill_series_tests.rs"]
mod tests;
