//! Date and time sections. A value is a serial day number: the integer part counts days
//! from the workbook's epoch and the fraction is the time of day.

use chrono::{Datelike, Duration, NaiveDate};

use super::locale::LocaleData;
use super::parse::{DtPart, Section, Tok, Unit};
use super::render::Out;
use super::NumberLocale;

/// Largest serial Excel shows as a date (9999-12-31 in the 1900 system).
const MAX_SERIAL_1900: f64 = 2_958_466.0;
/// 9999-12-31 in the 1904 system.
const MAX_SERIAL_1904: f64 = 2_957_004.0;

/// Calendar date of a whole serial, plus the weekday (0 = Sunday).
///
/// The 1900 system keeps Excel's (Lotus-compatible) mistakes: serial 0 is "January 0, 1900"
/// and serial 60 is the non-existent February 29, 1900.
pub(crate) fn civil(days: i64, date1904: bool) -> (i32, u32, u32, usize) {
    if date1904 {
        let d = NaiveDate::from_ymd_opt(1904, 1, 1).expect("epoch") + Duration::days(days);
        return (
            d.year(),
            d.month(),
            d.day(),
            ((days + 5).rem_euclid(7)) as usize,
        );
    }
    let wd = ((days + 6).rem_euclid(7)) as usize;
    match days {
        0 => (1900, 1, 0, wd),
        60 => (1900, 2, 29, wd),
        1..=59 => {
            let d = NaiveDate::from_ymd_opt(1899, 12, 31).expect("epoch") + Duration::days(days);
            (d.year(), d.month(), d.day(), wd)
        }
        _ => {
            let d = NaiveDate::from_ymd_opt(1899, 12, 30).expect("epoch") + Duration::days(days);
            (d.year(), d.month(), d.day(), wd)
        }
    }
}

/// `None` when the value cannot be shown as a date (negative or past year 9999): Excel
/// fills the cell with `#`.
pub(crate) fn render_date(
    sec: &Section,
    v: f64,
    date1904: bool,
    loc: NumberLocale,
    names: &LocaleData,
) -> Option<Out> {
    let max = if date1904 {
        MAX_SERIAL_1904
    } else {
        MAX_SERIAL_1900
    };
    if !(0.0..max).contains(&v) {
        return None;
    }
    let toks = &sec.toks;
    let sub = toks
        .iter()
        .filter_map(|t| {
            if let Tok::SubSecond(n) = t {
                Some(*n)
            } else {
                None
            }
        })
        .max()
        .unwrap_or(0);
    let scale = 10i64.pow(sub as u32);
    let units = (v * 86_400.0 * scale as f64).round() as i64;
    let day_units = 86_400 * scale;
    let days = units / day_units;
    let rem = units % day_units;
    let secs = rem / scale;
    let frac = rem % scale;
    let (y, mo, d, wd) = civil(days, date1904);
    let (h, mi, s) = (secs / 3600, (secs / 60) % 60, secs % 60);
    let total_secs = days * 86_400 + secs;
    let twelve = toks.iter().any(|t| matches!(t, Tok::AmPm(_)));
    // Beside `[h]` a plain `h` has all hours as well, beside `[s]` a plain `s` all seconds.
    let whole = |unit: Unit| {
        toks.iter()
            .any(|t| matches!(t, Tok::Elapsed(u, _) if *u == unit))
    };
    let (all_hours, all_seconds) = (whole(Unit::H), whole(Unit::S));
    let mut o = Out::default();
    for t in toks {
        if o.common(t) {
            continue;
        }
        match t {
            Tok::Dt { part, len, .. } => {
                let len = *len;
                match part {
                    DtPart::Year => {
                        if len <= 2 {
                            o.s.push_str(&format!("{:02}", y.rem_euclid(100)));
                        } else {
                            o.s.push_str(&format!("{:04}", y));
                        }
                    }
                    DtPart::Month | DtPart::MonthOrMinute => {
                        let i = (mo - 1) as usize;
                        match len {
                            1 => o.s.push_str(&mo.to_string()),
                            2 => o.s.push_str(&format!("{:02}", mo)),
                            3 => o.s.push_str(names.months_short[i]),
                            5 => o.s.extend(names.months[i].chars().next()),
                            _ => o.s.push_str(names.months[i]),
                        }
                    }
                    DtPart::Day => match len {
                        1 => o.s.push_str(&d.to_string()),
                        2 => o.s.push_str(&format!("{:02}", d)),
                        3 => o.s.push_str(names.days_short[wd]),
                        _ => o.s.push_str(names.days[wd]),
                    },
                    DtPart::Hour => {
                        let hh = if all_hours {
                            total_secs / 3600
                        } else if twelve {
                            match h % 12 {
                                0 => 12,
                                x => x,
                            }
                        } else {
                            h
                        };
                        o.s.push_str(&pad(hh, len));
                    }
                    DtPart::Minute => o.s.push_str(&pad(mi, len)),
                    DtPart::Second if all_seconds => o.s.push_str(&pad(total_secs, len)),
                    DtPart::Second => o.s.push_str(&pad(s, len)),
                }
            }
            Tok::Elapsed(unit, len) => {
                let n = match unit {
                    Unit::H => total_secs / 3600,
                    Unit::M => total_secs / 60,
                    Unit::S => total_secs,
                };
                o.s.push_str(&pad(n, *len));
            }
            Tok::SubSecond(n) => {
                o.s.push(loc.decimal());
                let digits = format!("{:0width$}", frac, width = sub);
                o.s.push_str(&digits[..*n]);
            }
            Tok::AmPm(None) => o.s.push_str(if h < 12 { names.am } else { names.pm }),
            Tok::AmPm(Some((a, p))) => o.s.push(if h < 12 { *a } else { *p }),
            Tok::Slash => o.s.push('/'),
            Tok::Comma => o.s.push(','),
            Tok::Percent => o.s.push('%'),
            Tok::Point => o.s.push('.'),
            Tok::At | Tok::General | Tok::Digit(_) | Tok::Exp { .. } => {}
            Tok::Lit(_) | Tok::Skip(_) | Tok::Fill(_) => {}
        }
    }
    Some(o)
}

fn pad(n: i64, len: usize) -> String {
    if len >= 2 {
        format!("{:02}", n)
    } else {
        n.to_string()
    }
}
