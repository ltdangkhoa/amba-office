//! Times of the day (`TIME`, `HOUR`, `MINUTE`, `SECOND`) and parts of a year (`ISOWEEKNUM`, `DAYS360`,
//! `YEARFRAC`).
//!
//! Left without a value, as it is not certain what a spreadsheet answers:
//!
//! - the hour, minute or second of a time so close before the next one that rounding decides;
//! - `DAYS360` with a last day of February, with the last day of a month of 30 days as its end, and
//!   backwards with a day 31, by the method of the United States;
//! - `YEARFRAC` by that method from the last day of February;
//! - weeks and parts of a year before March 1900, where the calendar of spreadsheets has a day too many.

use super::dates::{days_in_month, is_leap, iso_week, serial, ymd, MAX_SERIAL};
use super::math_fns::steps;
use super::{FnArg, Parser, Val};

/// The first day of March 1900.
const REAL_DAYS: i64 = 61;

/// Whole days of 12 months of 30 between two dates, as year, month and day.
fn of_360(a: (i64, i64, i64), b: (i64, i64, i64)) -> i64 {
    (b.0 - a.0) * 360 + (b.1 - a.1) * 30 + (b.2 - a.2)
}

/// Whether a date is the last day of its month.
fn is_last((y, m, d): (i64, i64, i64)) -> bool {
    d == days_in_month(y, m)
}

/// `YEARFRAC` between two dates in order; `None` where it is not certain.
fn year_part(a: i64, b: i64, basis: i64) -> Option<f64> {
    let days = (b - a) as f64;
    let (from, to) = (ymd(a), ymd(b));
    Some(match basis {
        0 => {
            if from.1 == 2 && is_last(from) {
                return None;
            }
            let (mut d1, mut d2) = (from.2, to.2);
            if d1 >= 30 {
                d1 = 30;
                d2 = d2.min(30);
            }
            of_360((from.0, from.1, d1), (to.0, to.1, d2)) as f64 / 360.0
        }
        1 => {
            let day = |d: (i64, i64, i64)| (d.1, d.2);
            let year = from.0 == to.0 || (to.0 == from.0 + 1 && day(from) >= day(to));
            let length = if year {
                // Whether the 29th of a February is between them.
                let march = |y: i64| is_leap(y) && (a + 1..=b).contains(&serial(y, 3, 1));
                let leap = match from.0 == to.0 {
                    true => is_leap(from.0),
                    false => march(from.0) || march(to.0) || day(to) == (2, 29),
                };
                if leap {
                    366.0
                } else {
                    365.0
                }
            } else {
                let all = serial(to.0 + 1, 1, 1) - serial(from.0, 1, 1);
                all as f64 / (to.0 - from.0 + 1) as f64
            };
            days / length
        }
        2 => days / 360.0,
        3 => days / 365.0,
        _ => {
            let to_30 = |d: (i64, i64, i64)| (d.0, d.1, d.2.min(30));
            of_360(to_30(from), to_30(to)) as f64 / 360.0
        }
    })
}

/// `DAYS360`; `None` where it is not certain.
fn days_360(a: i64, b: i64, european: bool) -> Option<i64> {
    let (from, to) = (ymd(a), ymd(b));
    let to_30 = |d: (i64, i64, i64)| (d.0, d.1, d.2.min(30));
    if european {
        return Some(of_360(to_30(from), to_30(to)));
    }
    let february = |d: (i64, i64, i64)| d.1 == 2 && is_last(d);
    let backwards = b < a && (from.2 == 31 || to.2 == 31);
    // The documentation and what is known of it differ for these.
    let open = to.2 == 30 && is_last(to) && from.2 < 30;
    if february(from) || february(to) || backwards || open {
        return None;
    }
    // The 31st is the first day of the next month behind a day before the 30th.
    let to = if from.2 >= 30 { to_30(to) } else { to };
    Some(of_360(to_30(from), to))
}

impl Parser<'_> {
    /// An argument without its decimals. No value where a calculation left it beside a whole number.
    fn whole_num(&mut self, a: Option<&FnArg>) -> Option<f64> {
        let x = self.one_num(a)?;
        match steps(x, 1.0) {
            Some(n) => Some(n.trunc()),
            None => self.unknown("a number that may be the next one"),
        }
    }

    /// A date as a whole day, from March 1900 on.
    fn real_day(&mut self, name: &str, a: Option<&FnArg>) -> Option<i64> {
        if let Some(FnArg::Scalar(Val::Bool(_)) | FnArg::Range(_)) = a {
            return self.gap_error("#VALUE!", "a value that is no date");
        }
        let day = self.serial_arg(a)?;
        if day < REAL_DAYS {
            return self.unknown(&format!("{name}: a date before March 1900"));
        }
        Some(day)
    }

    /// The value of one of the functions of this file, or `None` when `name` is not one.
    pub(super) fn time_function(&mut self, name: &str, args: &[FnArg]) -> Option<Option<Val>> {
        let (least, most) = match name {
            "HOUR" | "MINUTE" | "SECOND" | "ISOWEEKNUM" => (1, 1),
            "DAYS360" | "YEARFRAC" => (2, 3),
            "TIME" => (3, 3),
            _ => return None,
        };
        if !self.takes(name, args.len(), least, most) {
            return Some(None);
        }
        Some(self.time_value(name, args))
    }

    fn time_value(&mut self, name: &str, args: &[FnArg]) -> Option<Val> {
        match name {
            "TIME" => {
                let mut total = 0.0;
                let mut beyond = false;
                for (a, seconds) in args.iter().zip([3600.0, 60.0, 1.0]) {
                    let n = self.whole_num(Some(a))?;
                    beyond |= n > 32_767.0;
                    total += n * seconds;
                }
                if beyond || total < 0.0 {
                    return self.excel_error_as("#NUM!", "TIME: a number out of range");
                }
                Some(Val::Num(total % 86_400.0 / 86_400.0))
            }
            "HOUR" | "MINUTE" | "SECOND" => {
                let x = self.one_num(args.first())?;
                if x < 0.0 || x >= (MAX_SERIAL + 1) as f64 {
                    return self.excel_error_as("#NUM!", &format!("{name}: no time"));
                }
                let seconds = x.fract() * 86_400.0;
                let part = |s: f64| {
                    let s = s as i64 % 86_400;
                    match name {
                        "HOUR" => s / 3600,
                        "MINUTE" => s / 60 % 60,
                        _ => s % 60,
                    }
                };
                // The second that has begun, and the next: the same but for a rest of a second.
                let (low, high) = ((seconds + 1e-3).floor(), (seconds - 1e-3).ceil());
                match part(low) == part(high) {
                    true => Some(Val::Num(part(low) as f64)),
                    false => self.unknown(&format!("{name}: a part of a second")),
                }
            }
            "ISOWEEKNUM" => {
                let day = self.real_day(name, args.first())?;
                Some(Val::Num(iso_week(day) as f64))
            }
            "DAYS360" => {
                let a = self.real_day(name, args.first())?;
                let b = self.real_day(name, args.get(1))?;
                let european = match args.get(2) {
                    None => false,
                    some => self.one_num(some)? != 0.0,
                };
                match days_360(a, b, european) {
                    Some(n) => Some(Val::Num(n as f64)),
                    None => self.unknown("DAYS360: an end of a month"),
                }
            }
            _ => {
                let a = self.real_day(name, args.first())?;
                let b = self.real_day(name, args.get(1))?;
                let basis = match args.get(2) {
                    Some(FnArg::Scalar(Val::Bool(_))) => {
                        return self.unknown("YEARFRAC: a basis that is a logical")
                    }
                    None => 0.0,
                    some => self.whole_num(some)?,
                };
                if !(0.0..=4.0).contains(&basis) {
                    return self.sure_error("#NUM!", "YEARFRAC: no such basis");
                }
                if a == b {
                    return Some(Val::Num(0.0));
                }
                let (a, b) = (a.min(b), a.max(b));
                if basis == 1.0 && ymd(a).0 == 1900 {
                    return self.unknown("YEARFRAC: a date in 1900");
                }
                match year_part(a, b, basis as i64) {
                    Some(n) => Some(Val::Num(n)),
                    None => self.unknown("YEARFRAC from the last day of February"),
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "evaluator_times_tests.rs"]
mod tests;
