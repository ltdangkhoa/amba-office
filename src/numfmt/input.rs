//! Typed input of a cell editor, as Excel handles it.
//!
//! - [`NumFormat::edit_text`]: what the in-cell editor and the formula bar show for a number,
//!   instead of the raw serial: a date in the locale's short date, a date and time with the
//!   locale's long time, a time of day alone, a percentage as `12.5%`, a number with the decimal
//!   sign of the person.
//! - [`read_input`]: the reverse; a typed number, date, date and time, time or percentage becomes
//!   the number Excel stores, with the format a `General` cell that receives it takes. A
//!   date takes the locale's short date written out (`dd/mm/yyyy` in vi-VN, `m/d/yyyy` in
//!   en-US), not built-in id 14, so the file shows the date as typed in any Excel.
//!
//! Dates use the workbook's date system ([`FormatOptions::date1904`]); the 1900 system keeps
//! Excel's leap-year bug (serial 60 is 29/02/1900), so text and serial round-trip.

use chrono::{Datelike, NaiveDate};

use super::parse::{DtPart, Kind, System, Tok};
use super::read::{digits, guess_grouped, read_number, InputSource};
use super::{format, DateOrder, FormatOptions, NumFormat, Value, HASHES};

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
    /// number (`format!("{n}")`) is what the editor shows: a whole number, a plain number where the
    /// decimal sign is `.`, a number in a text cell.
    ///
    /// Typed back ([`read_input`] with the same signs), it is the same number: 12.345 is `12,345`
    /// in vi-VN.
    pub fn edit_text(&self, n: f64, opts: &FormatOptions) -> Option<String> {
        self.own_text(n, opts).or_else(|| {
            let signs = opts.locale.numbers();
            let plain = n.is_finite() && self.input_class() != InputClass::Text;
            (plain && signs.decimal() != '.' && n.fract() != 0.0).then(|| signs.plain(n))
        })
    }

    /// The text a search finds the number `n` by: that of the editor.
    pub fn find_text(&self, n: f64, opts: &FormatOptions) -> String {
        self.edit_text(n, opts).unwrap_or_else(|| format!("{n}"))
    }

    fn own_text(&self, n: f64, opts: &FormatOptions) -> Option<String> {
        if !n.is_finite() {
            return None;
        }
        match self.input_class() {
            InputClass::Percent => {
                let text = round15(n * 100.0);
                let decimal = opts.locale.decimal().to_string();
                Some(format!("{}%", text.replace('.', &decimal)))
            }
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

/// The number a cell gets when `text` is typed into it; `None` when it gets a text. A code with a
/// leading zero (`0123`) is none here.
pub(crate) fn typed_number(text: &str, opts: &FormatOptions) -> Option<f64> {
    let t = text.trim();
    if t.len() > 1 && t.starts_with('0') && digits(t) {
        return None;
    }
    read_input(t, InputSource::Typed, opts).map(|n| n.value)
}

/// The number that the text of a cell would be if it were typed (`12`, `1.234,5` in vi-VN, `007`, `15%`),
/// so that a grid can mark it: a formula leaves it out of a sum. `None` for any other text, for a date or
/// a time, for a text in parentheses (`(1)` numbers a line), and for more than 15 digits, of which a
/// number would lose some.
///
/// ```
/// use amba_office::numfmt::{number_in_text, FormatOptions};
///
/// let read = |t| number_in_text(t, &FormatOptions::default()).map(|n| n.value);
/// assert_eq!(read("0042"), Some(42.0));
/// assert_eq!(read("A42"), None);
/// assert_eq!(read("9704229200001234567"), None);
/// ```
pub fn number_in_text(text: &str, opts: &FormatOptions) -> Option<TypedNumber> {
    // Most texts are told by one look: no number is longer, and none has such a letter.
    if text.len() > 64 {
        return None;
    }
    let sign = |c: char| {
        c.is_whitespace()
            || matches!(
                c,
                '0'..='9' | '+' | '-' | '.' | ',' | '%' | 'e' | 'E' | '\'' | '’'
            )
            || matches!(
                c,
                '$' | '€' | '₫' | 'đ' | 'Đ' | 'v' | 'V' | 'n' | 'N' | 'd' | 'D'
            )
    };
    if !text.chars().all(sign) {
        return None;
    }
    let all = text.chars().filter(char::is_ascii_digit);
    let digits = all.skip_while(|c| *c == '0').count();
    if digits > 15 || !text.contains(|c: char| c.is_ascii_digit()) {
        return None;
    }
    read_number(text.trim(), InputSource::Typed, opts.locale.numbers())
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

/// The number a cell gets for `text`, and the format a `General` cell takes for it (`General` for a
/// plain number); `None` when it gets a text.
///
/// - A number with the signs of the person ([`Locale::numbers`](super::Locale::numbers)): `1.234,5`
///   in vi-VN, also in parentheses (`(1.234)` is negative), with a percent sign, or with a currency
///   mark (`₫`, `đ`, `VND`, `$`, `€`) before or after it. All spaces count as one sign, and so do
///   both apostrophes. Where these signs give none, a text that is a number in one single way still
///   is it (`12.5` and `1,234,567` in vi-VN); `1,234` is none where a comma is neither sign.
///   What is [`InputSource::Pasted`] can have a foreign group of three: `454,800`.
/// - A date in the person's order (with `/`, `-` or their own separator, one- or two-digit day and
///   month, two- or four-digit year) or ISO `yyyy-mm-dd`, with an optional time. It takes
///   [`NumberLocale::short_date`](super::NumberLocale::short_date) written out.
/// - A time of day: `14:30`, `2:30:15 PM`.
///
/// ```
/// use amba_office::numfmt::{read_input, FormatOptions, InputSource, Locale};
///
/// let vi = FormatOptions { locale: Locale::ViVn, ..Default::default() };
/// let read = |t, from| read_input(t, from, &vi).map(|n| n.value);
/// assert_eq!(read("12,345", InputSource::Typed), Some(12.345));
/// assert_eq!(read("1.234", InputSource::Typed), Some(1234.0));
/// assert_eq!(read("454,800", InputSource::Pasted), Some(454_800.0));
/// ```
pub fn read_input(text: &str, source: InputSource, opts: &FormatOptions) -> Option<TypedNumber> {
    let t = text.trim();
    read_number(t, source, opts.locale.numbers()).or_else(|| read_date_time(t, opts))
}

/// [`read_input`] of a typed text, without the plain numbers that `str::parse` reads alike (`12.5`):
/// `None` for them, as for a text.
pub fn parse_input(input: &str, opts: &FormatOptions) -> Option<TypedNumber> {
    let read = read_input(input, InputSource::Typed, opts)?;
    let plain = read.format == "General" && input.trim().parse() == Ok(read.value);
    (!plain).then_some(read)
}

/// A date, a date with a time, or a time of day.
pub(crate) fn read_date_time(t: &str, opts: &FormatOptions) -> Option<TypedNumber> {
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

/// A number with thousands grouping, a currency mark or a decimal comma, read by its own look as a
/// pasted one is ([`InputSource::Pasted`]); typing reads it more strictly, see [`read_input`].
/// `None` for anything else, also for plain numbers, which `str::parse` reads.
///
/// - Comma groups and two or more dot groups are thousands in every locale: `1,234,567.5`,
///   `1.234.567,5`, also `454,800` in vi-VN.
/// - `1.234` is thousands where a dot stands between them (vi-VN); `12,5` is a number where a comma
///   is the decimal sign. A first group that starts with `0` is never grouping (`012,345`).
/// - `(1,234)` is -1234; a trailing `%` and a currency mark are taken off first. With a mark a
///   plain amount (`$12.5`, `5đ`) is a number too, and `₫` and `€` write numbers the European way
///   (`.` groups, `,` decimal) in any locale. Text around the mark stays text (`5đ khác`).
///
/// The format is `#,##0` (with the decimals) for grouped numbers, `General` for a decimal comma, a
/// percentage format, or the currency's (`#,##0 ₫`, `$#,##0.00`, `#,##0.00 €`).
pub fn parse_grouped_number(input: &str, opts: &FormatOptions) -> Option<TypedNumber> {
    guess_grouped(input, opts.locale.numbers())
}

/// A typed year of four digits, or of one or two (`29` is 2029, `30` is 1930).
fn year(s: &str) -> Option<i32> {
    let y: i32 = s.parse().ok()?;
    match s.len() {
        4 => Some(y),
        1 | 2 => Some(if y < 30 { 2000 + y } else { 1900 + y }),
        _ => None,
    }
}

/// The serial day of a typed date, in the person's order or ISO.
fn parse_date(s: &str, opts: &FormatOptions) -> Option<f64> {
    let own = opts.locale.numbers();
    let sep = s
        .chars()
        .find(|c| matches!(c, '/' | '-') || *c == own.date_sep())?;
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
        let (a, b) = (num(0)?, num(1)?);
        let (m, d) = match own.date_order() {
            DateOrder::Dmy => (b, a),
            DateOrder::Mdy => (a, b),
            // `25-12-09`.
            DateOrder::Ymd if parts[2].len() < 3 => {
                return serial(year(parts[0])?, b, num(2)?, opts.date1904).map(|n| n as f64)
            }
            // The year last is not their way: only where one of the two can be no month.
            DateOrder::Ymd => match (a > 12, b > 12) {
                (true, false) => (b, a),
                (false, true) => (a, b),
                _ => return None,
            },
        };
        let y = year(parts[2])?;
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
        assert_eq!(edit("0.0%", 0.125, &VI).as_deref(), Some("12,5%"));
        assert_eq!(edit("0.0%", 0.125, &EN).as_deref(), Some("12.5%"));
        assert_eq!(edit("0%", 0.07, &EN).as_deref(), Some("7%"));
        // Whole numbers and text formats: the raw number.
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

    /// The signs of `tests/fixtures/typed_numbers.json`, by the name of their column.
    fn table() -> (serde_json::Value, Vec<(String, FormatOptions)>) {
        let text = include_str!("../../tests/fixtures/typed_numbers.json");
        let table: serde_json::Value = serde_json::from_str(text).unwrap();
        let places = table["columns"].as_array().unwrap()[1..]
            .iter()
            .map(|c| {
                let name = c.as_str().unwrap();
                let signs = serde_json::from_value(table["signs"][name].clone()).unwrap();
                let locale = Locale::EnUs.with_numbers(signs);
                let opts = FormatOptions {
                    locale,
                    ..FormatOptions::default()
                };
                (name.to_string(), opts)
            })
            .collect();
        (table, places)
    }

    fn read(text: &str, opts: &FormatOptions) -> Option<f64> {
        read_input(text, InputSource::Typed, opts).map(|n| n.value)
    }

    /// The table that the page's reader reads too.
    #[test]
    fn typed_numbers_are_read_by_the_signs_of_the_person() {
        let (table, places) = table();
        for case in table["cases"].as_array().unwrap() {
            let text = case[0].as_str().unwrap();
            for (i, (place, opts)) in places.iter().enumerate() {
                let number = case[i + 1].as_f64();
                // `1.2.3` is a date where a dot stands between its parts.
                if number.is_none() && read_date_time(text.trim(), opts).is_some() {
                    continue;
                }
                assert_eq!(read(text, opts), number, "{text:?} in {place}");
            }
        }
    }

    /// Typing the editor's text gives the number again, with the signs of every place: each number of
    /// one to three digits with three decimals, and percentages of them.
    #[test]
    fn what_an_editor_shows_is_read_back_as_the_same_number() {
        let general = NumFormat::parse("General");
        let percent = NumFormat::parse("0.000%");
        let grouped = NumFormat::parse("#,##0.000");
        let all = (1..=999_999i32).chain((-999_999..=0).step_by(7));
        for (place, opts) in table().1 {
            for thousandths in all.clone().chain((1_000_000..99_999_999).step_by(9_973)) {
                let n: f64 = format!("{thousandths}e-3").parse().unwrap();
                let text = general.edit_text(n, &opts).unwrap_or(format!("{n}"));
                assert_eq!(
                    read(&text, &opts),
                    Some(n),
                    "{n} is edited as {text} in {place}"
                );
                if thousandths % 13 == 0 {
                    let part: f64 = format!("{thousandths}e-5").parse().unwrap();
                    let text = percent.edit_text(part, &opts).unwrap();
                    assert_eq!(read(&text, &opts), Some(part), "{part}: {text} in {place}");
                    // So is what a cell shows.
                    let text = grouped.format(Value::Number(n), &opts).text;
                    assert_eq!(
                        read(&text, &opts),
                        Some(n),
                        "{n} is shown as {text} in {place}"
                    );
                }
            }
            for code in ["dd/mm/yyyy", "m/d/yyyy h:mm"] {
                for n in [1.0, 60.0, 61.0, 46000.0, 46022.25] {
                    let text = edit(code, n, &opts).unwrap();
                    assert_eq!(read(&text, &opts), Some(n), "{n}: {text} in {place}");
                }
            }
        }
        assert_eq!(edit("General", 12.345, &VI).as_deref(), Some("12,345"));
        assert_eq!(edit("0.00", -999.125, &VI).as_deref(), Some("-999,125"));
        assert_eq!(edit("0.0%", 0.12345, &VI).as_deref(), Some("12,345%"));
        assert_eq!(edit("dd/mm/yyyy", -1.234, &VI).as_deref(), Some("-1,234"));
        assert_eq!(edit("General", 1234.567, &VI).as_deref(), Some("1234,567"));
        // The raw number. Text stays what it is.
        assert_eq!(edit("General", 1234.0, &VI), None);
        assert_eq!(edit("@", 12.345, &VI), None);
        assert_eq!(edit("General", 12.345, &EN), None);
        assert_eq!(general.find_text(12.345, &VI), "12,345");
        assert_eq!(percent.find_text(0.12345, &VI), "12,345%");
    }

    #[test]
    fn typed_dates_have_the_order_and_the_separator_of_the_person() {
        let (_, places) = table();
        let of = |name: &str| places.iter().find(|p| p.0 == name).unwrap().1;
        let day = |s: &str, o: &FormatOptions| {
            read_input(s, InputSource::Typed, o).map(|t| (t.value, t.format))
        };
        let swiss = Some((46000.0, "dd.mm.yyyy".to_string()));
        for s in ["09.12.2025", "9.12.25", "9/12/2025", "2025-12-09"] {
            assert_eq!(day(s, &of("de-CH")), swiss, "{s}");
        }
        assert_eq!(day("9.12.2025", &VI), None);
        let swedish = Some((46000.0, "yyyy-mm-dd".to_string()));
        for s in ["2025-12-09", "25-12-09", "2025/12/9"] {
            assert_eq!(day(s, &of("sv")), swedish, "{s}");
        }
        // The year last: read where only one of the two can be the month.
        let new_year = Some((46022.0, "yyyy-mm-dd".to_string()));
        assert_eq!(day("31/12/2025", &of("sv")), new_year);
        assert_eq!(day("12/31/2025", &of("sv")), new_year);
        assert_eq!(day("9/12/2025", &of("sv")), None);
    }

    /// Text from the clipboard: a foreign group of three is one of thousands, as it always was.
    #[test]
    fn a_pasted_number_with_other_signs_is_read_by_its_look() {
        let (_, places) = table();
        let of = |name: &str| places.iter().find(|p| p.0 == name).unwrap().1;
        let pasted =
            |s: &str, o: &FormatOptions| read_input(s, InputSource::Pasted, o).map(|n| n.value);
        assert_eq!(pasted("454,800", &VI), Some(454_800.0));
        assert_eq!(read("454,800", &VI), Some(454.8));
        assert_eq!(pasted("1.234", &VI), Some(1234.0));
        assert_eq!(pasted("12,5", &VI), Some(12.5));
        assert_eq!(pasted("1.234", &EN), Some(1.234));
        assert_eq!(pasted("12,5", &EN), None);
        assert_eq!(pasted("1,234", &of("de-CH")), Some(1234.0));
        assert_eq!(pasted("1\u{2019}234.5", &of("de-CH")), Some(1234.5));
        assert_eq!(pasted("1\u{202f}234,5", &of("fr")), Some(1234.5));
        assert_eq!(pasted("1.234", &of("fr")), Some(1.234));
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
