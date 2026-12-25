//! Typed input of a cell editor, as Excel handles it.
//!
//! - [`NumFormat::edit_text`]: what the in-cell editor and the formula bar show for a number,
//!   instead of the raw serial: a date in the locale's short date, a date and time with the
//!   locale's long time, a time of day alone, a percentage as `12.5%`.
//! - [`parse_input`]: the reverse; a typed date, date and time, time or percentage becomes
//!   the number Excel stores, with the format a `General` cell that receives it takes. A
//!   date takes the locale's short date written out (`dd/mm/yyyy` in vi-VN, `m/d/yyyy` in
//!   en-US), not built-in id 14, so the file shows the date as typed in any Excel.
//!
//! Dates use the workbook's date system ([`FormatOptions::date1904`]); the 1900 system keeps
//! Excel's leap-year bug (serial 60 is 29/02/1900), so text and serial round-trip.

use chrono::{Datelike, NaiveDate};

use super::currency::{split_mark, Currency};
use super::parse::{DtPart, Kind, System, Tok};
use super::{format, DateOrder, FormatOptions, Locale, NumFormat, Value, HASHES};

/// What a cell's number format does to typed input.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputClass {
    /// `General`: a typed date or percentage also sets the cell's format.
    General,
    /// `@`: everything typed stays text.
    Text,
    /// A date or time format.
    DateTime,
    /// A percentage format.
    Percent,
    /// Any other number format.
    Number,
}

/// A typed value that is not a plain number: its serial or fraction, and the number format
/// Excel applies when the cell's format is `General`.
#[derive(Clone, Debug, PartialEq)]
pub struct TypedNumber {
    /// The number stored: a date serial, a fraction of a day, or the percentage / 100.
    pub value: f64,
    /// The number format code a `General` cell takes for it.
    pub format: String,
}

/// The format code Excel stores for built-in id 14, the locale's short date.
pub const SHORT_DATE_CODE: &str = "mm-dd-yy";

impl NumFormat {
    /// How the format treats typed input.
    pub fn input_class(&self) -> InputClass {
        let Some(first) = self.sections.first() else {
            return InputClass::General;
        };
        match first.kind {
            Kind::Date => InputClass::DateTime,
            Kind::Text => InputClass::Text,
            _ if first.toks.iter().any(|t| matches!(t, Tok::General)) => InputClass::General,
            _ if first.toks.iter().any(|t| matches!(t, Tok::Percent)) => InputClass::Percent,
            _ => InputClass::Number,
        }
    }

    /// The editor text of the number `n` in a cell with this format, or `None` when the raw
    /// number is what the editor shows (plain number formats, values no date can show).
    ///
    /// Typed back, it is the same number: in vi-VN `12.345` is typed for 12345, so the editor
    /// shows 12.345 as `12.3450`.
    pub fn edit_text(&self, n: f64, opts: &FormatOptions) -> Option<String> {
        let own = self.own_text(n, opts);
        if !n.is_finite() || self.input_class() == InputClass::Text {
            return own;
        }
        match own {
            Some(t) => Some(decimal_point_kept(&t, opts).unwrap_or(t)),
            None => decimal_point_kept(&format!("{n}"), opts),
        }
    }

    /// The text a search finds the number `n` by: that of the editor without the zero that
    /// [`edit_text`](NumFormat::edit_text) can add.
    pub fn find_text(&self, n: f64, opts: &FormatOptions) -> String {
        self.own_text(n, opts).unwrap_or_else(|| format!("{n}"))
    }

    fn own_text(&self, n: f64, opts: &FormatOptions) -> Option<String> {
        if !n.is_finite() {
            return None;
        }
        match self.input_class() {
            InputClass::Percent => Some(format!("{}%", round15(n * 100.0))),
            InputClass::DateTime => self.date_edit_text(n, opts),
            _ => None,
        }
    }

    fn date_edit_text(&self, n: f64, opts: &FormatOptions) -> Option<String> {
        if n < 0.0 {
            return None;
        }
        let sec = self.sections.first()?;
        let has_date = sec.system == Some(System::LongDate)
            || sec.toks.iter().any(|t| {
                matches!(
                    t,
                    Tok::Dt {
                        part: DtPart::Year | DtPart::Month | DtPart::Day,
                        ..
                    }
                )
            });
        let mut day = n.floor();
        let mut secs = ((n - day) * 86_400.0).round();
        if secs >= 86_400.0 {
            day += 1.0;
            secs = 0.0;
        }
        let loc = opts.locale.data();
        let short_date = opts.locale.numbers().short_date();
        // The 1900 system has no day 0, which no date typed is read as: its time stands alone.
        let time_only = day == 0.0 && (!has_date || (!opts.date1904 && secs > 0.0));
        let code = match (time_only, secs == 0.0) {
            // A time of day.
            (true, _) => loc.long_time.to_string(),
            // Serial 0 in a date format is "January 0, 1900": show the number.
            (false, true) if day == 0.0 => return None,
            (false, true) => short_date.to_string(),
            (false, false) => format!("{short_date} {}", loc.long_time),
        };
        let text = format(Value::Number(day + secs / 86_400.0), &code, opts).text;
        (text != HASHES).then_some(text)
    }
}

/// `text`, a number with a decimal point (`12.345`, `-1.234%`), with a zero more where typing it
/// would read the point as one between thousands. `None` where it is read as it stands. In vi-VN
/// the decimal sign can be a comma too (`12,345` is typed for 12345 as well).
pub(crate) fn decimal_point_kept(text: &str, opts: &FormatOptions) -> Option<String> {
    let (n, percent) = match text.strip_suffix('%') {
        Some(n) => (n, "%"),
        None => (text, ""),
    };
    let comma = opts.locale == Locale::ViVn && !n.contains('.');
    let (int, decimals) = n.split_once(if comma { ',' } else { '.' })?;
    let plain = digits(int.strip_prefix('-').unwrap_or(int)) && digits(decimals);
    (plain && parse_grouped_number(text, opts).is_some()).then(|| format!("{n}0{percent}"))
}

/// The number a cell gets when `text` is typed into it; `None` when it gets a text. A code with a
/// leading zero (`0123`) is none here.
pub(crate) fn typed_number(text: &str, opts: &FormatOptions) -> Option<f64> {
    let t = text.trim();
    if t.len() > 1 && t.starts_with('0') && digits(t) {
        return None;
    }
    let numeric = t
        .chars()
        .all(|c| c.is_ascii_digit() || matches!(c, '-' | '+' | '.' | 'e' | 'E'));
    if parse_grouped_number(t, opts).is_none() && numeric {
        if let Some(n) = t.parse().ok().filter(|n: &f64| n.is_finite()) {
            return Some(n);
        }
    }
    parse_input(t, opts).map(|n| n.value)
}

/// `x` with at most 15 significant digits (Excel's precision), shortest form.
fn round15(x: f64) -> String {
    let r: f64 = format!("{x:.14e}").parse().unwrap_or(x);
    let s = format!("{r}");
    if s == "-0" {
        "0".into()
    } else {
        s
    }
}

/// A typed date (`dd/mm/yyyy` in vi-VN, `m/d/yyyy` in en-US, either with `/` or `-`, one- or
/// two-digit day and month, two- or four-digit year, or ISO `yyyy-mm-dd`, each with an
/// optional time), time of day (`14:30`, `2:30:15 PM`) or percentage (`12.5%`), as the
/// number Excel stores; `None` for anything else, including impossible dates (31/02/2026).
pub fn parse_input(input: &str, opts: &FormatOptions) -> Option<TypedNumber> {
    let t = input.trim();
    if let Some(n) = parse_grouped_number(t, opts) {
        return Some(n);
    }
    if let Some(p) = t.strip_suffix('%') {
        let p = p.trim_end();
        let numeric = !p.is_empty()
            && p.chars()
                .all(|c| c.is_ascii_digit() || matches!(c, '-' | '+' | '.'));
        // Not `/ 100.0`, which can miss the nearest number by one bit.
        let n = format!("{p}e-2").parse().ok();
        let n: f64 = n.filter(|n: &f64| numeric && n.is_finite())?;
        let format = if p.contains('.') { "0.00%" } else { "0%" };
        return Some(TypedNumber {
            value: n,
            format: format.into(),
        });
    }
    let short_date = opts.locale.numbers().short_date();
    if let Some((frac, fmt)) = parse_time(t, opts) {
        return Some(TypedNumber {
            value: frac,
            format: fmt,
        });
    }
    let (date, time) = match t.split_once([' ', 'T']) {
        Some((d, rest)) => (d, Some(rest.trim())),
        None => (t, None),
    };
    let day = parse_date(date, opts)?;
    match time {
        None => Some(TypedNumber {
            value: day,
            format: short_date.into(),
        }),
        Some(rest) => {
            let (frac, _) = parse_time(rest, opts)?;
            Some(TypedNumber {
                value: day + frac,
                format: format!("{short_date} h:mm"),
            })
        }
    }
}

/// Whether `s` is one to three digits (not starting with `0`: `0,500` is a fraction and
/// `012,345` a code) followed by at least `min_groups` groups of `sep` and three digits.
fn grouped(s: &str, sep: char, min_groups: usize) -> bool {
    let mut parts = s.split(sep);
    let first = parts.next().unwrap_or("");
    if !(1..=3).contains(&first.len()) || first.starts_with('0') || !digits(first) {
        return false;
    }
    let mut groups = 0;
    for p in parts {
        if p.len() != 3 || !digits(p) {
            return false;
        }
        groups += 1;
    }
    groups >= min_groups
}

fn digits(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}

/// A typed or pasted number with thousands grouping, as LibreOffice reads it; the one place
/// the cell editor and paste both use. `1,234,567.5` (comma groups, `.` decimal),
/// `1.234.567,5` (dot groups, `,` decimal), `(1,234)` as -1234, a trailing `%`, and in vi-VN
/// a decimal comma (`12,5`). `None` for anything else (plain numbers, codes such as `0123`,
/// dates), which the caller reads as before.
///
/// - Comma groups and two or more dot groups are thousands in every locale.
/// - A single group of three digits is ambiguous: `1.234` is thousands in vi-VN and a decimal
///   in en-US; `1,234` is thousands in both (a 3-digit decimal comma is rare, and `454,800`
///   pasted from the web or a PDF must stay 454800 in the Vietnamese UI).
/// - `1.234,5` (dot groups with a decimal comma) is read in vi-VN, or with two or more groups.
/// - A first group that starts with `0` is never grouping (`0,500`, `012,345`).
///
/// - A currency mark (`₫`, `đ`, `VND`, `vnđ` in any case; `$`; `€`), before or after the number
///   with or without a space, is taken off first (`1.000.000 ₫`, `₫1,000`, `$1,234.50`,
///   `1.234,50 €`, `-$5`, `($5)`). With a mark a plain amount (`$12.5`, `5đ`) is a number too,
///   and `₫` and `€` write numbers the European way (`.` groups, `,` decimal) in any locale.
///   Text around the mark stays text (`5đ khác`).
///
/// The format is `#,##0` (with the decimals) for grouped numbers, `General` for a vi-VN
/// decimal comma, a percentage format, or the currency's format (`#,##0 ₫`, `$#,##0.00`,
/// `#,##0.00 €`) for an amount with a mark.
pub fn parse_grouped_number(input: &str, opts: &FormatOptions) -> Option<TypedNumber> {
    let mut body = input.trim();
    let paren = body.strip_prefix('(').and_then(|b| b.strip_suffix(')'));
    if let Some(b) = paren {
        body = b.trim();
    }
    let percent = body.ends_with('%');
    if percent {
        body = body.trim_end_matches('%').trim_end();
    }
    let mut neg = paren.is_some();
    if let Some(b) = body.strip_prefix('-') {
        neg = !neg;
        body = b;
    }
    let mut currency: Option<Currency> = None;
    let unmarked: String;
    if !percent {
        if let Some((c, rest)) = split_mark(body) {
            currency = Some(c);
            unmarked = rest;
            body = unmarked.trim();
            if let Some(b) = body.strip_prefix('-') {
                neg = !neg;
                body = b;
            }
        }
    }
    // Dot groups with a decimal comma: the Vietnamese way, and the mark's of `₫` and `€`.
    let vi = opts.locale == Locale::ViVn || currency.is_some_and(Currency::european);
    let head = |sep: char| body.split(sep).next().unwrap_or("");
    let (int, frac, thousands): (String, Option<&str>, bool) =
        if body.contains(',') && body.contains('.') && grouped(head('.'), ',', 1) {
            // `1,234.5`
            let (i, f) = body.split_once('.')?;
            (i.replace(',', ""), Some(f), true)
        } else if grouped(body, ',', 1) {
            (body.replace(',', ""), None, true)
        } else if body.contains(',')
            && (grouped(head(','), '.', 2) || (vi && grouped(head(','), '.', 1)))
        {
            // `1.234.567,5`, and `1.234,5` in vi-VN
            let (i, f) = body.split_once(',')?;
            (i.replace('.', ""), Some(f), true)
        } else if grouped(body, '.', 2) || (vi && grouped(body, '.', 1)) {
            (body.replace('.', ""), None, true)
        } else if let Some((i, f)) = body
            .split_once(',')
            .filter(|(i, f)| vi && digits(i) && digits(f) && (i == &"0" || !i.starts_with('0')))
        {
            (i.to_string(), Some(f), false)
        } else if paren.is_some() && digits(body) {
            (body.to_string(), None, false)
        } else if let Some((i, f)) = currency.and(plain_amount(body, vi)) {
            (i.to_string(), f, false)
        } else {
            return None;
        };
    if !digits(&int) || frac.is_some_and(|f| !digits(f)) {
        return None;
    }
    let hundredths = if percent { "e-2" } else { "" };
    let mut value: f64 = format!("{int}.{}{hundredths}", frac.unwrap_or("0"))
        .parse()
        .ok()
        .filter(|n: &f64| n.is_finite())?;
    if neg {
        value = -value;
    }
    let decimals = frac.map_or(0, str::len).min(15);
    let format = if percent {
        if decimals > 0 { "0.00%" } else { "0%" }.to_string()
    } else if let Some(c) = currency {
        c.format().to_string()
    } else if thousands {
        match decimals {
            0 => "#,##0".to_string(),
            d => format!("#,##0.{}", "0".repeat(d)),
        }
    } else {
        "General".to_string()
    };
    Some(TypedNumber { value, format })
}

/// A plain amount next to a currency mark: digits with an optional `.` decimal (or `,` when
/// `comma` is set), as `12.5` or `5`; the integer part and the fraction.
fn plain_amount(body: &str, comma: bool) -> Option<(&str, Option<&str>)> {
    let (i, f) = match body.split_once(['.', ',']) {
        Some((i, f)) if body.contains('.') || comma => (i, Some(f)),
        Some(_) => return None,
        None => (body, None),
    };
    (digits(i) && f.is_none_or(digits)).then_some((i, f))
}

/// The serial day of a typed date, in the locale's order or ISO.
fn parse_date(s: &str, opts: &FormatOptions) -> Option<f64> {
    let sep = s.chars().find(|c| matches!(c, '/' | '-'))?;
    let parts: Vec<&str> = s.split(sep).collect();
    if parts.len() != 3
        || parts
            .iter()
            .any(|p| p.is_empty() || p.len() > 4 || !p.bytes().all(|b| b.is_ascii_digit()))
    {
        return None;
    }
    let num = |i: usize| parts[i].parse::<u32>().ok();
    let (y, m, d) = if parts[0].len() == 4 {
        (num(0)? as i32, num(1)?, num(2)?)
    } else {
        let (m, d) = if opts.locale.numbers().date_order() == DateOrder::Dmy {
            (num(1)?, num(0)?)
        } else {
            (num(0)?, num(1)?)
        };
        let y = match parts[2].len() {
            4 => num(2)? as i32,
            1 | 2 => {
                let y = num(2)? as i32;
                if y < 30 {
                    2000 + y
                } else {
                    1900 + y
                }
            }
            _ => return None,
        };
        (y, m, d)
    };
    serial(y, m, d, opts.date1904).map(|n| n as f64)
}

/// A typed time of day (`H:mm`, `H:mm:ss`, an optional AM/PM marker) as a fraction of a day,
/// with the format Excel gives it.
fn parse_time(s: &str, opts: &FormatOptions) -> Option<(f64, String)> {
    let loc = opts.locale.data();
    let lower = s.to_lowercase();
    let mut pm = None;
    let mut clock = lower.as_str();
    for (marker, is_pm) in [(loc.am, false), (loc.pm, true), ("am", false), ("pm", true)] {
        if let Some(rest) = lower.strip_suffix(&marker.to_lowercase()) {
            pm = Some(is_pm);
            clock = rest.trim_end();
            break;
        }
    }
    let parts: Vec<&str> = clock.split(':').collect();
    if !(2..=3).contains(&parts.len())
        || parts
            .iter()
            .any(|p| p.is_empty() || p.len() > 2 || !p.bytes().all(|b| b.is_ascii_digit()))
    {
        return None;
    }
    let n: Vec<u32> = parts
        .iter()
        .map(|p| p.parse().ok())
        .collect::<Option<_>>()?;
    let (mut h, m, sec) = (n[0], n[1], n.get(2).copied().unwrap_or(0));
    if m > 59 || sec > 59 {
        return None;
    }
    match pm {
        Some(is_pm) => {
            if !(1..=12).contains(&h) {
                return None;
            }
            h = h % 12 + if is_pm { 12 } else { 0 };
        }
        None if h > 23 => return None,
        None => {}
    }
    let secs = h * 3600 + m * 60 + sec;
    let base = if parts.len() == 3 { "h:mm:ss" } else { "h:mm" };
    let fmt = if pm.is_some() {
        format!("{base} AM/PM")
    } else {
        base.to_string()
    };
    Some((secs as f64 / 86_400.0, fmt))
}

/// Serial day of a calendar date in the workbook's date system; `None` before its epoch or
/// for impossible dates. 29/02/1900 exists in the 1900 system (serial 60), as in Excel.
pub fn serial(y: i32, m: u32, d: u32, date1904: bool) -> Option<i64> {
    if date1904 {
        let date = NaiveDate::from_ymd_opt(y, m, d)?;
        let epoch = NaiveDate::from_ymd_opt(1904, 1, 1).expect("epoch");
        return (date >= epoch).then(|| (date - epoch).num_days());
    }
    if (y, m, d) == (1900, 2, 29) {
        return Some(60);
    }
    let date = NaiveDate::from_ymd_opt(y, m, d)?;
    if date.year() < 1900 || date.year() > 9999 {
        return None;
    }
    let march = NaiveDate::from_ymd_opt(1900, 3, 1).expect("date");
    let epoch = if date < march {
        NaiveDate::from_ymd_opt(1899, 12, 31)
    } else {
        NaiveDate::from_ymd_opt(1899, 12, 30)
    }
    .expect("epoch");
    Some((date - epoch).num_days())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::numfmt::Locale;

    const VI: FormatOptions = FormatOptions {
        date1904: false,
        locale: Locale::ViVn,
    };
    const EN: FormatOptions = FormatOptions {
        date1904: false,
        locale: Locale::EnUs,
    };

    fn edit(code: &str, n: f64, opts: &FormatOptions) -> Option<String> {
        NumFormat::parse(code).edit_text(n, opts)
    }

    /// Half a day in a date format is day 0 of January 1900, which no typed date is.
    #[test]
    fn a_time_without_a_day_is_edited_as_a_time() {
        let code = "dd/mm/yyyy hh:mm";
        assert_eq!(edit(code, 0.5, &VI).as_deref(), Some("12:00:00"));
        assert_eq!(edit(code, 0.5, &EN).as_deref(), Some("12:00:00 PM"));
        for opts in [&VI, &EN] {
            for n in [0.5, 1.0 / 86_400.0, 86_399.0 / 86_400.0] {
                let text = edit(code, n, opts).unwrap();
                assert_eq!(parse_input(&text, opts).map(|t| t.value), Some(n), "{text}");
            }
            // Nothing at all is the number.
            assert_eq!(edit(code, 0.0, opts), None);
            assert_eq!(edit("hh:mm", 0.0, opts).map(|t| t.is_empty()), Some(false));
        }
        // The first day of the 1904 system is a date.
        let mac = FormatOptions {
            date1904: true,
            ..VI
        };
        let first = edit(code, 0.5, &mac);
        assert_eq!(first.as_deref(), Some("01/01/1904 12:00:00"));
    }

    #[test]
    fn the_editor_shows_dates_times_and_percentages_like_excel() {
        let at = 46000.0 + 52_200.0 / 86_400.0; // 9 December 2025 14:30
        assert_eq!(
            edit("dd/mm/yyyy", 46000.0, &VI).as_deref(),
            Some("09/12/2025")
        );
        assert_eq!(
            edit("dd/mm/yyyy", 46000.0, &EN).as_deref(),
            Some("12/9/2025")
        );
        assert_eq!(
            edit("d-mmm-yy", 46000.0, &VI).as_deref(),
            Some("09/12/2025")
        );
        assert_eq!(
            edit("dd/mm/yyyy", at, &VI).as_deref(),
            Some("09/12/2025 14:30:00")
        );
        assert_eq!(
            edit("m/d/yyyy h:mm", at, &EN).as_deref(),
            Some("12/9/2025 2:30:00 PM")
        );
        assert_eq!(
            edit("h:mm", 52_200.0 / 86_400.0, &VI).as_deref(),
            Some("14:30:00")
        );
        assert_eq!(
            edit("h:mm AM/PM", 52_200.0 / 86_400.0, &EN).as_deref(),
            Some("2:30:00 PM")
        );
        assert_eq!(edit("0.0%", 0.125, &VI).as_deref(), Some("12.5%"));
        assert_eq!(edit("0%", 0.07, &EN).as_deref(), Some("7%"));
        // Plain numbers, General and text formats: the raw number.
        for code in ["General", "#,##0.00", "@", "0.00E+00"] {
            assert_eq!(edit(code, 46000.0, &VI), None, "{code}");
        }
        assert_eq!(edit("dd/mm/yyyy", -1.0, &VI), None);
        assert_eq!(edit("dd/mm/yyyy", 0.0, &VI), None);
    }

    #[test]
    fn editor_text_types_back_to_the_same_number() {
        let cases = [
            ("dd/mm/yyyy", 46000.0),
            ("dd/mm/yyyy", 60.0),
            ("dd/mm/yyyy", 61.0),
            ("dd/mm/yyyy", 1.0),
            ("m/d/yyyy h:mm", 46000.0 + 52_200.0 / 86_400.0),
            ("h:mm:ss", 0.75),
            ("0.00%", 0.125),
        ];
        for opts in [
            VI,
            EN,
            FormatOptions {
                date1904: true,
                ..VI
            },
        ] {
            for (code, n) in cases {
                let text = edit(code, n, &opts).unwrap();
                let back =
                    parse_input(&text, &opts).unwrap_or_else(|| panic!("{text} does not parse"));
                assert!(
                    (back.value - n).abs() < 1e-9,
                    "{code} {n} → {text} → {}",
                    back.value
                );
            }
        }
    }

    /// The ways a date is typed in vi-VN and en-US, and the format it brings.
    #[test]
    fn typed_dates_in_every_usual_spelling() {
        let day = |s: &str, o: &FormatOptions| parse_input(s, o).map(|t| (t.value, t.format));
        let vi = Some((46000.0, "dd/mm/yyyy".to_string()));
        for s in [
            "09/12/2025",
            "9/12/2025",
            "09-12-2025",
            "9-12-25",
            "09/12/25",
            " 9/12/2025 ",
        ] {
            assert_eq!(day(s, &VI), vi, "{s}");
        }
        let en = Some((46000.0, "m/d/yyyy".to_string()));
        for s in ["12/9/2025", "12/09/2025", "12-9-2025", "12/9/25"] {
            assert_eq!(day(s, &EN), en, "{s}");
        }
        assert_eq!(day("2025-12-09", &VI), vi);
        // Impossible or malformed dates are no number: the cell keeps the text.
        for s in [
            "32/13/2025",
            "31/02/2026",
            "0/1/2025",
            "1/0/2025",
            "9/12",
            "9/12/2025/1",
            "9/12/20255",
            "9/12-2025",
        ] {
            assert_eq!(day(s, &VI), None, "{s}");
        }
        assert_eq!(day("13/31/2025", &EN), None);
    }

    /// Typing the editor's text gives the number again, in every language of the grid: each number of
    /// one to three digits with three decimals, and percentages of them.
    #[test]
    fn a_decimal_point_is_never_read_as_one_between_thousands() {
        let general = NumFormat::parse("General");
        let percent = NumFormat::parse("0.000%");
        let read = |t: &str, o: &FormatOptions| {
            parse_input(t, o).map_or_else(|| t.parse::<f64>().unwrap(), |n| n.value)
        };
        let all = (1..=999_999i32).chain((-999_999..=0).step_by(7));
        for (opts, step) in [(VI, 1), (EN, 97)] {
            for thousandths in all.clone().step_by(step) {
                let n: f64 = format!("{thousandths}e-3").parse().unwrap();
                let text = general.edit_text(n, &opts).unwrap_or(format!("{n}"));
                assert_eq!(read(&text, &opts), n, "{thousandths} is edited as {text}");
                let part: f64 = format!("{thousandths}e-5").parse().unwrap();
                let text = percent.edit_text(part, &opts).unwrap();
                assert_eq!(
                    read(&text, &opts),
                    part,
                    "{thousandths} is edited as {text}"
                );
            }
        }
        assert_eq!(edit("General", 12.345, &VI).as_deref(), Some("12.3450"));
        assert_eq!(edit("0.00", -999.125, &VI).as_deref(), Some("-999.1250"));
        assert_eq!(edit("0.0%", 0.12345, &VI).as_deref(), Some("12.3450%"));
        assert_eq!(edit("dd/mm/yyyy", -1.234, &VI).as_deref(), Some("-1.2340"));
        // Read as they stand: nothing is added. Text stays what it is.
        for (code, n) in [
            ("General", 0.125),
            ("General", 1234.567),
            ("General", 12.34),
            ("@", 12.345),
        ] {
            assert_eq!(edit(code, n, &VI), None, "{code} {n}");
        }
        assert_eq!(edit("General", 12.345, &EN), None);
        assert_eq!(general.find_text(12.345, &VI), "12.345");
        assert_eq!(percent.find_text(0.12345, &VI), "12.345%");
    }

    fn grouped_num(s: &str, o: &FormatOptions) -> Option<(f64, String)> {
        parse_grouped_number(s, o).map(|t| (t.value, t.format))
    }

    #[test]
    fn grouped_numbers_read_like_libreoffice() {
        let g = |v: f64, f: &str| Some((v, f.to_string()));
        for o in [&VI, &EN] {
            // Comma groups, `.` decimal: thousands in both locales.
            assert_eq!(grouped_num("454,800", o), g(454_800.0, "#,##0"));
            assert_eq!(grouped_num("1,029,600", o), g(1_029_600.0, "#,##0"));
            assert_eq!(
                grouped_num(" -1,234,567.25 ", o),
                g(-1_234_567.25, "#,##0.00")
            );
            assert_eq!(grouped_num("(1,234)", o), g(-1234.0, "#,##0"));
            assert_eq!(grouped_num("12,500%", o), g(125.0, "0%"));
            // Two or more dot groups are always thousands.
            assert_eq!(grouped_num("1.000.000", o), g(1_000_000.0, "#,##0"));
            assert_eq!(grouped_num("-12.345.678", o), g(-12_345_678.0, "#,##0"));
            assert_eq!(grouped_num("1.234.567,5", o), g(1_234_567.5, "#,##0.0"));
            assert_eq!(grouped_num("(1.234.567)", o), g(-1_234_567.0, "#,##0"));
            // Plain numbers, codes, phones and dates are not grouping.
            for s in [
                "0123",
                "1234",
                "12",
                "012,345",
                "091.234.567",
                "090.123.4567",
                "12,34,567",
                "1.2.3",
                "1.000.00",
                "1,234,56",
                "09/12/2025",
                "(123) 456",
                "(5",
                "1,234a",
                "",
                "-",
                ",",
                "1,,234",
                "1 234",
            ] {
                assert_eq!(parse_grouped_number(s, o), None, "{s}");
            }
            assert_eq!(grouped_num("(5)", o), g(-5.0, "General"));
        }
        // A single dot group of three digits follows the locale.
        assert_eq!(grouped_num("1.234", &VI), g(1234.0, "#,##0"));
        assert_eq!(grouped_num("1.234", &EN), None);
        assert_eq!(grouped_num("1.234,5", &VI), g(1234.5, "#,##0.0"));
        assert_eq!(grouped_num("1.234,5", &EN), None);
        assert_eq!(grouped_num("1,234", &EN), g(1234.0, "#,##0"));
        assert_eq!(grouped_num("1,234", &VI), g(1234.0, "#,##0"));
        // vi-VN decimal comma, with percentages.
        assert_eq!(grouped_num("12,5", &VI), g(12.5, "General"));
        assert_eq!(grouped_num("0,5", &VI), g(0.5, "General"));
        assert_eq!(grouped_num("12,5", &EN), None);
        assert_eq!(grouped_num("0,500", &VI), g(0.5, "General"));
        for s in ["0,500", "1,23", "1,2345"] {
            assert_eq!(parse_grouped_number(s, &EN), None, "{s}");
        }
        assert_eq!(grouped_num("12,5%", &VI), g(0.125, "0.00%"));
        // `parse_input` takes it too.
        assert_eq!(
            parse_input("1.000.000", &VI).map(|t| t.value),
            Some(1_000_000.0)
        );
        assert_eq!(parse_input("0123", &VI), None);
    }

    #[test]
    fn input_classes() {
        let class = |c: &str| NumFormat::parse(c).input_class();
        assert_eq!(class("General"), InputClass::General);
        assert_eq!(class(""), InputClass::General);
        assert_eq!(class("@"), InputClass::Text);
        assert_eq!(class("dd/mm/yyyy"), InputClass::DateTime);
        assert_eq!(class("[h]:mm:ss"), InputClass::DateTime);
        assert_eq!(class("0.0%"), InputClass::Percent);
        assert_eq!(class("#,##0"), InputClass::Number);
    }
}
