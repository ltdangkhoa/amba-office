//! Date functions on Excel's 1900 date system: serial 1 is 1900-01-01 and
//! serial 60 is the 1900-02-29 that never existed (Lotus' leap-year bug, kept by Excel), so
//! serials from 61 on are one day past the real count. `DATE` normalises month and day
//! overflow (`DATE(2026,13,1)` = 2027-01-01, `DATE(2026,3,0)` = 2026-02-28).
//! `TODAY` and `NOW` give the moment the grid was told ([`SheetGrid::set_clock`]); without one they
//! are functions the evaluator does not know. It reads no clock itself.

use super::{numeric_text, FnArg, Parser, Val};

/// 9999-12-31, the last serial Excel accepts.
pub(super) const MAX_SERIAL: i64 = 2_958_465;

/// Days since 1970-01-01 of a proleptic Gregorian date (H. Hinnant's `days_from_civil`).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (
        if m <= 2 {
            yoe + era * 400 + 1
        } else {
            yoe + era * 400
        },
        m,
        d,
    )
}

pub(super) fn is_leap(y: i64) -> bool {
    (y % 4 == 0 && y % 100 != 0) || y % 400 == 0
}

pub(super) fn days_in_month(y: i64, m: i64) -> i64 {
    match m {
        2 if is_leap(y) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// The serial of a real date (1900-03-01 and later are shifted by the phantom 29 Feb).
pub(super) fn serial(y: i64, m: i64, d: i64) -> i64 {
    let n = days_from_civil(y, m, d) - days_from_civil(1899, 12, 31);
    if n >= 60 {
        n + 1
    } else {
        n
    }
}

/// Year, month, day of a serial: 0 is "1900-01-00" and 60 is 1900-02-29, as Excel shows them.
pub(super) fn ymd(s: i64) -> (i64, i64, i64) {
    match s {
        0 => (1900, 1, 0),
        60 => (1900, 2, 29),
        _ => civil_from_days(days_from_civil(1899, 12, 31) + if s > 60 { s - 1 } else { s }),
    }
}

/// `DATE(y, m, d)`: years 0–1899 count from 1900; months and days overflow into the next
/// (or previous) month and year. `None` outside 1900-01-00 … 9999-12-31 (`#NUM!`).
pub(super) fn date(y: f64, m: f64, d: f64) -> Option<i64> {
    let mut y = y.trunc() as i64;
    if !(0..10_000).contains(&y) {
        return None;
    }
    if y < 1900 {
        y += 1900;
    }
    let months = y * 12 + (m.trunc() as i64 - 1);
    let (y, m) = (months.div_euclid(12), months.rem_euclid(12) + 1);
    if !(1900..10_000).contains(&y) {
        return None;
    }
    // The day offset is added in serial space, so DATE(1900,2,29) is serial 60 as in Excel.
    let s = serial(y, m, 1) + d.trunc() as i64 - 1;
    (0..=MAX_SERIAL).contains(&s).then_some(s)
}

/// Day of week of a serial, 0 = Sunday (Excel's: serial 1 is a "Sunday").
pub(super) fn dow(s: i64) -> i64 {
    (s + 6).rem_euclid(7)
}

/// The first day of the week (0 = Sunday) for a `WEEKDAY`/`WEEKNUM` return type.
fn week_start(kind: i64) -> Option<i64> {
    match kind {
        1 | 17 => Some(0),
        2 | 11 => Some(1),
        12..=16 => Some(kind - 10),
        _ => None,
    }
}

/// ISO 8601 week number of a real date.
pub(super) fn iso_week(s: i64) -> i64 {
    // The week belongs to the year of its Thursday.
    let thursday = s - (dow(s) + 6) % 7 + 3;
    (thursday - serial(ymd(thursday).0, 1, 1)) / 7 + 1
}

/// `y-m-d` of a real date plus `months`, the day clamped to the month's end (`EDATE`). Day 0, an
/// empty cell, is the day before a month: a month on it is 31.
fn add_months(s: i64, months: i64, end_of_month: bool) -> Option<i64> {
    let (y, m, d) = ymd(s);
    let total = y * 12 + (m - 1) + months;
    let (y, m) = (total.div_euclid(12), total.rem_euclid(12) + 1);
    if !(1900..10_000).contains(&y) {
        return None;
    }
    let last = days_in_month(y, m);
    let r = match (end_of_month, d) {
        (true, _) => serial(y, m, last),
        (false, 0) => serial(y, m, 1) - 1,
        (false, d) => serial(y, m, d.min(last)),
    };
    (0..=MAX_SERIAL).contains(&r).then_some(r)
}

/// `DATEDIF(start, end, unit)`; `None` for an unknown unit.
fn datedif(a: i64, b: i64, unit: &str) -> Option<i64> {
    let (y1, m1, d1) = ymd(a);
    let (y2, m2, d2) = ymd(b);
    let mut months = (y2 - y1) * 12 + (m2 - m1);
    if d2 < d1 {
        months -= 1;
    }
    Some(match unit.to_ascii_uppercase().as_str() {
        "D" => b - a,
        "M" => months,
        "Y" => months / 12,
        "YM" => months % 12,
        "MD" => {
            if d2 >= d1 {
                d2 - d1
            } else {
                let (py, pm) = if m2 == 1 { (y2 - 1, 12) } else { (y2, m2 - 1) };
                (days_in_month(py, pm) - d1).max(0) + d2
            }
        }
        "YD" => {
            let shifted = |y: i64| serial(y, m1, d1.min(days_in_month(y, m1)));
            let mut s = shifted(y2);
            if s > b {
                s = shifted(y2 - 1);
            }
            b - s
        }
        _ => return None,
    })
}

/// An ISO date text (`2026-09-07`, `2026/09/07`) as a serial.
pub(super) fn iso_text(t: &str) -> Option<i64> {
    let mut parts = t.trim().split(['-', '/']);
    let y: i64 = parts.next()?.parse().ok()?;
    let m: i64 = parts.next()?.parse().ok()?;
    let d: i64 = parts.next()?.parse().ok()?;
    if parts.next().is_some()
        || !(1900..10_000).contains(&y)
        || !(1..=12).contains(&m)
        || !(1..=days_in_month(y, m)).contains(&d)
    {
        return None;
    }
    Some(serial(y, m, d))
}

impl Parser<'_> {
    /// A date argument as a whole serial: a number or an ISO date text.
    pub(super) fn serial_arg(&mut self, a: Option<&FnArg>) -> Option<i64> {
        let n = match a {
            Some(FnArg::Scalar(Val::Text(t))) => {
                match self.grid.day_of(t).or_else(|| numeric_text(t)) {
                    Some(n) => n,
                    None => {
                        let start: String = t.chars().take(24).collect();
                        let why = format!("text \"{start}\" where a date is needed");
                        return self.text_error(t, &why);
                    }
                }
            }
            Some(FnArg::Scalar(v)) => self.num(v.clone())?,
            Some(FnArg::Range(_)) => {
                return self.gap_error("#VALUE!", "a range where one date is needed")
            }
            None => return self.excel_error("a date argument is missing"),
        };
        if n < 0.0 {
            if self.grid.date1904 {
                self.note("a day before 1904");
                return None;
            }
            return self.excel_error("date out of range");
        }
        // The functions count in the 1900 system.
        let s = n.floor() as i64 + self.grid.epoch();
        if !(0..=MAX_SERIAL).contains(&s) {
            return self.excel_error("date out of range");
        }
        Some(s)
    }

    fn number_arg(&mut self, a: Option<&FnArg>, default: Option<f64>) -> Option<f64> {
        match a {
            Some(FnArg::Scalar(v)) => self.num(v.clone()),
            Some(FnArg::Range(_)) => self.gap_error("#VALUE!", "a range where one value is needed"),
            None => match default {
                Some(d) => Some(d),
                None => self.excel_error("an argument is missing"),
            },
        }
    }

    /// The value of a date function, or `None` when `name` is not one.
    pub(super) fn date_function(&mut self, name: &str, args: &[FnArg]) -> Option<Option<Val>> {
        let num = |v: i64| Some(Val::Num(v as f64));
        let epoch = self.grid.epoch();
        let arity = |lo: usize, hi: usize| (lo..=hi).contains(&args.len());
        let ok = match name {
            "DATE" => arity(3, 3),
            "YEAR" | "MONTH" | "DAY" => arity(1, 1),
            "EDATE" | "EOMONTH" | "DAYS" => arity(2, 2),
            "WEEKDAY" | "WEEKNUM" => arity(1, 2),
            "DATEDIF" => arity(3, 3),
            "TODAY" | "NOW" if self.grid.clock.is_some() => arity(0, 0),
            _ => return None,
        };
        if !ok {
            return Some(self.excel_error(&format!("{name}: wrong number of arguments")));
        }
        Some((|| match name {
            "TODAY" | "NOW" => {
                let (clock, date1904) = (self.grid.clock?, self.grid.date1904);
                let value = match name {
                    "TODAY" => clock.today(date1904),
                    _ => clock.now(date1904),
                };
                if value.is_none() {
                    self.note("a day before 1904");
                }
                value.map(Val::Num)
            }
            "DATE" => {
                let (y, m, d) = (
                    self.number_arg(args.first(), None)?,
                    self.number_arg(args.get(1), None)?,
                    self.number_arg(args.get(2), None)?,
                );
                if epoch != 0 && y < 1904.0 {
                    // Whether it counts from 1900 or from 1904 is not known.
                    self.note("DATE of a year before 1904 in a workbook that counts from 1904");
                    return None;
                }
                match date(y, m, d).map(|s| s - epoch) {
                    Some(s) if s >= 0 => num(s),
                    _ => self.excel_error("DATE out of range"),
                }
            }
            "YEAR" | "MONTH" | "DAY" => {
                let (y, m, d) = ymd(self.serial_arg(args.first())?);
                num(match name {
                    "YEAR" => y,
                    "MONTH" => m,
                    _ => d,
                })
            }
            "EDATE" | "EOMONTH" => {
                let s = self.serial_arg(args.first())?;
                let months = self.number_arg(args.get(1), None)?.trunc() as i64;
                let (y, m, d) = ymd(s);
                let month = y * 12 + m + months;
                let february = 1900 * 12 + 2;
                if (month == february && (name == "EOMONTH" || d > 28))
                    || (month == february + 1 && name == "EDATE" && d == 0)
                {
                    self.note(format!("{name}: the end of February 1900"));
                    return None;
                }
                match add_months(s, months, name == "EOMONTH") {
                    Some(r) if r >= epoch => num(r - epoch),
                    _ => self.excel_error("date out of range"),
                }
            }
            "DAYS" => {
                let (end, start) = (
                    self.serial_arg(args.first())?,
                    self.serial_arg(args.get(1))?,
                );
                num(end - start)
            }
            "WEEKDAY" => {
                let s = self.serial_arg(args.first())?;
                let kind = self.number_arg(args.get(1), Some(1.0))?.trunc() as i64;
                let d = dow(s);
                match kind {
                    1 => num(d + 1),
                    3 => num((d + 6) % 7),
                    _ => match week_start(kind) {
                        Some(start) => num((d - start).rem_euclid(7) + 1),
                        None => self.excel_error("WEEKDAY return type"),
                    },
                }
            }
            "WEEKNUM" => {
                let s = self.serial_arg(args.first())?;
                let kind = self.number_arg(args.get(1), Some(1.0))?.trunc() as i64;
                if kind == 21 {
                    return num(iso_week(s));
                }
                let Some(start) = week_start(kind) else {
                    return self.excel_error("WEEKNUM return type");
                };
                if s == 0 {
                    self.note("WEEKNUM of an empty date");
                    return None;
                }
                let jan1 = serial(ymd(s).0, 1, 1);
                num((s - jan1 + (dow(jan1) - start).rem_euclid(7)) / 7 + 1)
            }
            _ => {
                let (a, b) = (
                    self.serial_arg(args.first())?,
                    self.serial_arg(args.get(1))?,
                );
                let unit = match args.get(2) {
                    Some(FnArg::Scalar(Val::Text(t))) => t.clone(),
                    _ => return self.excel_error("DATEDIF unit"),
                };
                if a > b {
                    return self.excel_error("DATEDIF start after end");
                }
                match datedif(a, b, &unit) {
                    Some(v) => num(v),
                    None => self.excel_error("DATEDIF unit"),
                }
            }
        })())
    }
}

#[cfg(test)]
mod tests {
    use super::super::{evaluate_formula, SheetGrid};
    use super::{date, serial, ymd};

    fn f(formula: &str) -> Option<f64> {
        evaluate_formula(formula, &mut SheetGrid::new())
    }

    #[test]
    fn serials_follow_excel_including_the_1900_leap_bug() {
        assert_eq!(serial(1900, 1, 1), 1);
        assert_eq!(serial(1900, 2, 28), 59);
        assert_eq!(serial(1900, 3, 1), 61);
        assert_eq!(serial(2026, 1, 1), 46023);
        assert_eq!(serial(2026, 9, 7), 46272);
        assert_eq!(date(1900.0, 2.0, 29.0), Some(60));
        assert_eq!(ymd(60), (1900, 2, 29));
        assert_eq!(ymd(61), (1900, 3, 1));
        assert_eq!(ymd(46272), (2026, 9, 7));
        assert_eq!(
            date(126.0, 9.0, 7.0),
            Some(46272),
            "years below 1900 count from 1900"
        );
        assert_eq!(date(10000.0, 1.0, 1.0), None);
        assert_eq!(date(1900.0, 1.0, -1.0), None, "before serial 0 is #NUM!");
    }

    #[test]
    fn date_overflows_months_and_days() {
        assert_eq!(f("=DATE(2026,13,1)"), Some(serial(2027, 1, 1) as f64));
        assert_eq!(f("=DATE(2026,0,1)"), Some(serial(2025, 12, 1) as f64));
        assert_eq!(f("=DATE(2026,-1,15)"), Some(serial(2025, 11, 15) as f64));
        assert_eq!(f("=DATE(2026,1,32)"), Some(serial(2026, 2, 1) as f64));
        assert_eq!(f("=DATE(2026,3,0)"), Some(serial(2026, 2, 28) as f64));
        assert_eq!(f("=DATE(2024,2,30)"), Some(serial(2024, 3, 1) as f64));
        assert_eq!(f("=DATE(2026,9,7)+7"), Some(46279.0));
        assert_eq!(f("=IFERROR(DATE(-1,1,1),0)"), Some(0.0), "#NUM! is caught");
    }

    #[test]
    fn parts_and_weekdays() {
        assert_eq!(f("=YEAR(DATE(2026,9,7))"), Some(2026.0));
        assert_eq!(f("=MONTH(46272)"), Some(9.0));
        assert_eq!(
            f("=DAY(\"2026-09-07\")"),
            Some(7.0),
            "ISO text reads as a date"
        );
        assert_eq!(
            f("=WEEKDAY(DATE(2026,9,7))"),
            Some(2.0),
            "Monday, Sunday-first"
        );
        assert_eq!(f("=WEEKDAY(DATE(2026,9,7),2)"), Some(1.0));
        assert_eq!(
            f("=WEEKDAY(DATE(2026,9,6),3)"),
            Some(6.0),
            "Sunday, Monday = 0"
        );
        assert_eq!(
            f("=WEEKDAY(DATE(2026,9,9),12)"),
            Some(2.0),
            "Wednesday, Tuesday-first"
        );
        assert_eq!(
            f("=WEEKDAY(1)"),
            Some(1.0),
            "Excel's 1900-01-01 is a Sunday"
        );
        assert_eq!(f("=WEEKNUM(DATE(2026,1,1))"), Some(1.0));
        assert_eq!(
            f("=WEEKNUM(DATE(2026,1,4))"),
            Some(2.0),
            "2026-01-04 is a Sunday"
        );
        assert_eq!(f("=WEEKNUM(DATE(2026,1,4),2)"), Some(1.0));
        assert_eq!(f("=WEEKNUM(DATE(2026,9,7),2)"), Some(37.0));
        assert_eq!(f("=WEEKNUM(DATE(2026,9,7),21)"), Some(37.0), "ISO");
        assert_eq!(
            f("=WEEKNUM(DATE(2021,1,1),21)"),
            Some(53.0),
            "ISO week of the previous year"
        );
        assert_eq!(f("=WEEKNUM(DATE(2024,12,30),21)"), Some(1.0));
    }

    #[test]
    fn month_arithmetic_and_differences() {
        assert_eq!(
            f("=EDATE(DATE(2026,1,31),1)"),
            Some(serial(2026, 2, 28) as f64)
        );
        assert_eq!(
            f("=EDATE(DATE(2024,3,31),-1)"),
            Some(serial(2024, 2, 29) as f64)
        );
        assert_eq!(
            f("=EOMONTH(DATE(2026,9,7),0)"),
            Some(serial(2026, 9, 30) as f64)
        );
        assert_eq!(
            f("=EOMONTH(DATE(2026,11,15),2)"),
            Some(serial(2027, 1, 31) as f64)
        );
        assert_eq!(f("=DAYS(DATE(2026,10,4),DATE(2026,9,7))"), Some(27.0));
        assert_eq!(
            f("=DATEDIF(DATE(2020,5,15),DATE(2026,9,7),\"Y\")"),
            Some(6.0)
        );
        assert_eq!(
            f("=DATEDIF(DATE(2020,5,15),DATE(2026,9,7),\"M\")"),
            Some(75.0)
        );
        assert_eq!(
            f("=DATEDIF(DATE(2020,5,15),DATE(2026,9,7),\"YM\")"),
            Some(3.0)
        );
        assert_eq!(
            f("=DATEDIF(DATE(2020,5,15),DATE(2026,9,7),\"MD\")"),
            Some(23.0)
        );
        assert_eq!(
            f("=DATEDIF(DATE(2026,9,7),DATE(2026,10,4),\"D\")"),
            Some(27.0)
        );
        assert_eq!(
            f("=DATEDIF(DATE(2020,5,15),DATE(2026,9,7),\"YD\")"),
            Some(115.0)
        );
        assert_eq!(
            f("=IFERROR(DATEDIF(DATE(2026,9,7),DATE(2026,9,1),\"D\"),-1)"),
            Some(-1.0),
            "start after end is #NUM!"
        );
    }

    #[test]
    fn working_days() {
        // 2026-09-07 (Mon) … 2026-10-04 (Sun): four full weeks.
        assert_eq!(
            f("=NETWORKDAYS(DATE(2026,9,7),DATE(2026,10,4))"),
            Some(20.0)
        );
        assert_eq!(
            f("=NETWORKDAYS(DATE(2026,10,4),DATE(2026,9,7))"),
            Some(-20.0)
        );
        assert_eq!(f("=NETWORKDAYS(DATE(2026,9,5),DATE(2026,9,6))"), Some(0.0));
        let mut g = SheetGrid::new();
        g.set_number(1, 1, serial(2026, 9, 2) as f64); // Wednesday, outside
        g.set_number(2, 1, serial(2026, 9, 8) as f64); // Tuesday, inside
        g.set_number(3, 1, serial(2026, 9, 12) as f64); // Saturday, not a working day anyway
        assert_eq!(
            evaluate_formula("=NETWORKDAYS(DATE(2026,9,7),DATE(2026,10,4),A1:A3)", &mut g),
            Some(19.0)
        );
    }

    #[test]
    fn today_is_not_known_without_a_clock() {
        for f in ["TODAY", "NOW"] {
            let mut g = SheetGrid::new();
            assert_eq!(evaluate_formula(&format!("={f}()"), &mut g), None);
            assert!(g.unsupported.contains(f));
        }
    }

    fn at(clock: (i32, u32, u32, u32, u32, u32), date1904: bool) -> SheetGrid {
        let (y, m, d, h, min, s) = clock;
        let mut g = SheetGrid::new();
        g.date1904 = date1904;
        g.set_clock(crate::clock::LocalTime::new(y, m, d, h, min, s));
        g
    }

    #[test]
    fn today_and_now_are_the_moment_of_the_grid() {
        let mut g = at((2026, 3, 15, 18, 0, 0), false);
        let today = serial(2026, 3, 15) as f64;
        g.set_number(1, 1, today - 10.0);
        let mut show = |f: &str| evaluate_formula(f, &mut g);
        assert_eq!(show("=TODAY()"), Some(today));
        assert_eq!(show("=NOW()"), Some(today + 0.75));
        assert_eq!(show("=now()-today()"), Some(0.75));
        assert_eq!(show("=TODAY()-A1"), Some(10.0));
        assert_eq!(show("=YEAR(TODAY())"), Some(2026.0));
        assert_eq!(show("=HOUR(NOW())"), Some(18.0));
        assert_eq!(show("=EOMONTH(TODAY(),0)-TODAY()"), Some(16.0));
        let late = "=IF(A1<TODAY(),\"late\",\"ok\")";
        let late = super::super::evaluate_formula_value(late, &mut g);
        assert_eq!(late, Some(crate::evaluator::Val::Text("late".into())));
        // A spreadsheet does not take them with an argument.
        assert_eq!(evaluate_formula("=TODAY(1)", &mut g), None);
        assert_eq!(evaluate_formula("=RAND()", &mut g), None);
    }

    #[test]
    fn now_passes_midnight() {
        let before = evaluate_formula("=NOW()", &mut at((2026, 12, 31, 23, 59, 59), false));
        let after = evaluate_formula("=NOW()", &mut at((2027, 1, 1, 0, 0, 0), false));
        let (before, after) = (before.unwrap(), after.unwrap());
        assert_eq!(after, serial(2027, 1, 1) as f64);
        assert!((after - before - 1.0 / 86_400.0).abs() < 1e-9);
        let year = |c| evaluate_formula("=YEAR(NOW())", &mut at(c, false));
        assert_eq!(year((2026, 12, 31, 23, 59, 59)), Some(2026.0));
        assert_eq!(year((2027, 1, 1, 0, 0, 0)), Some(2027.0));
    }

    #[test]
    fn today_in_a_workbook_that_counts_from_1904() {
        let clock = (2026, 3, 15, 6, 0, 0);
        let mut g = at(clock, true);
        let today = (serial(2026, 3, 15) - 1462) as f64;
        assert_eq!(evaluate_formula("=TODAY()", &mut g), Some(today));
        assert_eq!(evaluate_formula("=NOW()", &mut g), Some(today + 0.25));
        assert_eq!(evaluate_formula("=YEAR(TODAY())", &mut g), Some(2026.0));
        assert_eq!(evaluate_formula("=DAY(TODAY())", &mut g), Some(15.0));
        let mut before = at((1903, 1, 1, 0, 0, 0), true);
        assert_eq!(evaluate_formula("=TODAY()", &mut before), None);
    }
}
