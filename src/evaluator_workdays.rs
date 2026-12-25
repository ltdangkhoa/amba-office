//! `WORKDAY`, `NETWORKDAYS` and those with `.INTL`: days counted without weekends and holidays.
//!
//! Without a value: a start on day 0 of the calendar, a logical, a text among the holidays that is no
//! date with its year first, and no days to go from a start that is no working day.

use super::super::dates::{dow, MAX_SERIAL};
use super::super::math_fns::steps;
use super::super::{FnArg, Val};
use super::{Arg, Parser, MAX_RANGE_CELLS};

/// The days of a week that are off, from Sunday.
type Off = [bool; 7];

/// The days off of a weekend number; `None` when there is no such number.
fn weekend(code: f64) -> Option<Off> {
    let mut off = [false; 7];
    match code as i64 {
        // Two days, from Saturday and Sunday on.
        c @ 1..=7 => {
            off[(c as usize + 5) % 7] = true;
            off[(c as usize + 6) % 7] = true;
        }
        c @ 11..=17 => off[c as usize - 11] = true,
        _ => return None,
    }
    Some(off)
}

/// The days off of a text like `0000011`, from Monday.
fn weekend_text(t: &str) -> Option<Off> {
    let mut off = [false; 7];
    if t.len() != 7 || !t.bytes().all(|b| b == b'0' || b == b'1') {
        return None;
    }
    for (i, b) in t.bytes().enumerate() {
        off[(i + 1) % 7] = b == b'1';
    }
    Some(off)
}

fn is_off(off: &Off, day: i64) -> bool {
    off[dow(day) as usize]
}

/// The `n`-th working day (1 or more) after `day`, or before it with `step` -1; no holidays.
fn nth(off: &Off, day: i64, n: i64, step: i64) -> i64 {
    let per_week = off.iter().filter(|o| !**o).count() as i64;
    let weeks = (n - 1) / per_week;
    let mut left = n - weeks * per_week;
    let mut at = day + step * 7 * weeks;
    while left > 0 {
        at += step;
        left -= i64::from(!is_off(off, at));
    }
    at
}

/// Working days from `a` to `b`, both included.
fn between(off: &Off, a: i64, b: i64, holidays: &[i64]) -> i64 {
    let (lo, hi, sign) = if a <= b { (a, b, 1) } else { (b, a, -1) };
    let per_week = off.iter().filter(|o| !**o).count() as i64;
    let weeks = (hi - lo + 1) / 7;
    let rest = (lo + weeks * 7..=hi).filter(|d| !is_off(off, *d)).count() as i64;
    let free = holidays.iter().filter(|d| (lo..=hi).contains(*d)).count() as i64;
    sign * (weeks * per_week + rest - free)
}

impl Parser<'_> {
    /// A day of the calendar, from day 1 on.
    fn work_date(&mut self, name: &str, v: &Val) -> Option<i64> {
        match v {
            Val::Bool(_) => return self.unknown(&format!("{name}: a date that is a logical")),
            Val::Num(n) if *n < 0.0 || *n >= (MAX_SERIAL + 1) as f64 => {
                return self.excel_error_as("#NUM!", &format!("{name}: a date out of range"))
            }
            _ => {}
        }
        match self.serial_arg(Some(&FnArg::Scalar(v.clone())))? {
            // Day 0 counts as a Saturday, so it is never one of these days.
            0 if name != "NETWORKDAYS" => {
                self.unknown(&format!("{name}: a date before the calendar"))
            }
            day => Some(day),
        }
    }

    /// The holidays that are working days otherwise, each once.
    fn holidays(&mut self, name: &str, a: Option<&Arg>, off: &Off) -> Option<Vec<i64>> {
        let mut out = Vec::new();
        match a {
            None | Some(Arg::Omitted) => {}
            Some(Arg::Scalar(v)) => out.push(self.work_date(name, v)?),
            Some(Arg::Range(rect)) => {
                let rows = self.live_rows(rect);
                if rows.saturating_mul(rect.cols) > MAX_RANGE_CELLS {
                    return self.unknown("range too large");
                }
                for r in 0..rows {
                    for c in 0..rect.cols {
                        match self.cell_in(rect, r, c)? {
                            Val::Empty => {}
                            v => out.push(self.work_date(name, &v)?),
                        }
                    }
                }
            }
        }
        out.retain(|d| !is_off(off, *d));
        out.sort_unstable();
        out.dedup();
        Some(out)
    }

    /// The days off by the weekend argument.
    fn days_off(&mut self, name: &str, a: Option<&Arg>) -> Option<Off> {
        let v = match a {
            None | Some(Arg::Omitted) => Val::Num(1.0),
            Some(a) => self.arg_value(a)?,
        };
        match v {
            Val::Num(n) => match weekend(n) {
                Some(off) => Some(off),
                None => self.sure_error("#NUM!", &format!("{name}: no such weekend")),
            },
            Val::Text(t) => match weekend_text(&t) {
                Some(off) => Some(off),
                None => self.excel_error(&format!("{name}: a weekend that is not understood")),
            },
            _ => self.unknown(&format!("{name}: a weekend that is not certain")),
        }
    }

    /// One of the functions of this file, with its arguments already read.
    pub(super) fn workdays(&mut self, name: &str, args: &[Arg]) -> Option<Val> {
        let most = if name.ends_with(".INTL") { 4 } else { 3 };
        if !(2..=most).contains(&args.len()) || args[..2].iter().any(|a| matches!(a, Arg::Omitted))
        {
            return self.unknown(&format!("{name}: wrong number of arguments"));
        }
        let out = self.workdays_value(name, args);
        // Several arguments may have an error, and the first one read here is not certain to be the
        // one that counts.
        let cells = args.iter().filter(|a| matches!(a, Arg::Range(_))).count();
        self.sure &= out.is_none() && cells < 2;
        out
    }

    fn workdays_value(&mut self, name: &str, args: &[Arg]) -> Option<Val> {
        let start = self.arg_value(&args[0])?;
        let start = self.work_date(name, &start)?;
        let second = self.arg_value(&args[1])?;
        let (off, holidays) = match name {
            "WORKDAY" | "NETWORKDAYS" => (self.days_off(name, None)?, args.get(2)),
            _ => (self.days_off(name, args.get(2))?, args.get(3)),
        };
        let all_off = off.iter().all(|o| *o);
        if name.starts_with("NETWORKDAYS") {
            let end = self.work_date(name, &second)?;
            let holidays = self.holidays(name, holidays, &off)?;
            return Some(Val::Num(between(&off, start, end, &holidays) as f64));
        }
        if all_off {
            return self.excel_error(&format!("{name}: a week without a working day"));
        }
        if matches!(second, Val::Bool(_)) {
            return self.unknown(&format!("{name}: days that are a logical"));
        }
        let days = self.num(second)?;
        let Some(days) = steps(days, 1.0) else {
            return self.unknown(&format!("{name}: days that may be the next number"));
        };
        let days = days.trunc();
        let holidays = self.holidays(name, holidays, &off)?;
        let beyond = |p: &mut Self| p.excel_error_as("#NUM!", &format!("{name}: no such date"));
        if days.abs() > MAX_SERIAL as f64 {
            return beyond(self);
        }
        let (count, step) = (days.abs() as i64, if days < 0.0 { -1 } else { 1 });
        if count == 0 {
            if is_off(&off, start) || holidays.contains(&start) {
                return self.unknown(&format!("{name}: no days from a day off"));
            }
            return Some(Val::Num((start - self.grid.epoch()) as f64));
        }
        // One more for each holiday on the way, which may bring others on it.
        let mut n = count;
        let at = loop {
            let at = nth(&off, start, n, step);
            let passed = holidays.iter().filter(|d| match step {
                1 => (start + 1..=at).contains(*d),
                _ => (at..start).contains(*d),
            });
            let all = count + passed.count() as i64;
            if all == n {
                break at;
            }
            n = all;
        };
        match at {
            0 => self.unknown(&format!("{name}: a date before the calendar")),
            at if !(0..=MAX_SERIAL).contains(&at) => beyond(self),
            at if at < self.grid.epoch() => {
                self.unknown(&format!("{name}: a date before the calendar"))
            }
            at => Some(Val::Num((at - self.grid.epoch()) as f64)),
        }
    }
}

#[cfg(test)]
#[path = "evaluator_workdays_tests.rs"]
mod tests;
