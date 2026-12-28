//! Typed values of fields (opt-in): numbers, percentages, booleans and dates, read with the
//! separators and date order of a locale. Nothing is guessed: a field that the locale's
//! rules do not read exactly stays text.

use chrono::NaiveDate;

/// The order of day, month and year in a date written with `/`.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DateOrder {
    /// `dd/mm/yyyy` (Vietnamese and most of the world).
    Dmy,
    /// `mm/dd/yyyy` (United States).
    Mdy,
    /// Only ISO `yyyy-mm-dd` dates are read.
    IsoOnly,
}

/// The digits of a whole number that a workbook keeps.
const MAX_DIGITS: usize = 15;

/// How fields are typed ([`Typing::type_field`]). ISO `yyyy-mm-dd` dates are always read.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Typing {
    /// The decimal separator.
    pub decimal: char,
    /// The thousands separator, if numbers may group their digits.
    pub thousands: Option<char>,
    /// How dates written with `/` are read.
    pub dates: DateOrder,
}

impl Default for Typing {
    /// [`Typing::vi`].
    fn default() -> Typing {
        Typing::vi()
    }
}

impl Typing {
    /// Vietnamese: `1.234,5`, `dd/mm/yyyy`.
    pub fn vi() -> Typing {
        Typing {
            decimal: ',',
            thousands: Some('.'),
            dates: DateOrder::Dmy,
        }
    }

    /// English (United States): `1,234.5`, `mm/dd/yyyy`.
    pub fn en_us() -> Typing {
        Typing {
            decimal: '.',
            thousands: Some(','),
            dates: DateOrder::Mdy,
        }
    }

    /// Plain numbers only: `.` decimal, no grouping, ISO dates.
    pub fn plain() -> Typing {
        Typing {
            decimal: '.',
            thousands: None,
            dates: DateOrder::IsoOnly,
        }
    }

    /// Sets [`Typing::dates`].
    pub fn with_dates(mut self, dates: DateOrder) -> Typing {
        self.dates = dates;
        self
    }

    /// The typed value of a field (already trimmed). A number with more than 15 digits before the
    /// decimal sign is a card number or a code, and stays text: a workbook keeps 15 digits.
    ///
    /// ```
    /// use amba_office::delimited::{TypedValue, Typing};
    ///
    /// let vi = Typing::vi();
    /// assert_eq!(vi.type_field("1.234,5"), TypedValue::Number(1234.5));
    /// assert_eq!(vi.type_field("15%"), TypedValue::Percent(0.15));
    /// assert_eq!(vi.type_field("1.5"), TypedValue::Text, "a bad group stays text");
    /// assert_eq!(vi.type_field("007"), TypedValue::Text, "leading zeros stay text");
    /// assert!(matches!(vi.type_field("31/12/2026"), TypedValue::Date(_)));
    /// ```
    pub fn type_field(&self, s: &str) -> TypedValue {
        if s.is_empty() {
            return TypedValue::Text;
        }
        if s.eq_ignore_ascii_case("true") {
            return TypedValue::Bool(true);
        }
        if s.eq_ignore_ascii_case("false") {
            return TypedValue::Bool(false);
        }
        if let Some(d) = self.date(s) {
            return TypedValue::Date(d);
        }
        if let Some(p) = s.strip_suffix('%') {
            return match self.number(p.trim_end()) {
                Some(n) => TypedValue::Percent(n / 100.0),
                None => TypedValue::Text,
            };
        }
        match self.number(s) {
            Some(n) => TypedValue::Number(n),
            None => TypedValue::Text,
        }
    }

    /// A number in this locale's notation, or `None`.
    fn number(&self, s: &str) -> Option<f64> {
        let (neg, body) = match s.as_bytes().first()? {
            b'-' => (true, &s[1..]),
            b'+' => (false, &s[1..]),
            _ => (false, s),
        };
        let (mantissa, exp) = match body.find(['e', 'E']) {
            Some(i) => (&body[..i], Some(&body[i + 1..])),
            None => (body, None),
        };
        let (int, frac) = match mantissa.split_once(self.decimal) {
            Some((i, f)) => (i, Some(f)),
            None => (mantissa, None),
        };
        if frac.is_some_and(|f| f.is_empty() || !f.bytes().all(|b| b.is_ascii_digit())) {
            return None;
        }
        let digits: String = match self.thousands {
            Some(t) if int.contains(t) => {
                if exp.is_some() {
                    return None;
                }
                let groups: Vec<&str> = int.split(t).collect();
                let first_ok = (1..=3).contains(&groups[0].len()) && !groups[0].starts_with('0');
                if !first_ok
                    || groups[1..].iter().any(|g| g.len() != 3)
                    || !groups.iter().all(|g| g.bytes().all(|b| b.is_ascii_digit()))
                {
                    return None;
                }
                groups.concat()
            }
            _ => {
                if int.is_empty() || !int.bytes().all(|b| b.is_ascii_digit()) {
                    return None;
                }
                int.to_string()
            }
        };
        // Leading zeros carry meaning (codes, phone numbers): such a field stays text.
        if digits.len() > 1 && digits.starts_with('0') {
            return None;
        }
        // So do the digits a workbook would round: card numbers, long order codes.
        if digits.len() > MAX_DIGITS {
            return None;
        }
        let mut lit = digits;
        if let Some(f) = frac {
            lit.push('.');
            lit.push_str(f);
        }
        if let Some(e) = exp {
            let d = e.strip_prefix(['+', '-']).unwrap_or(e);
            if d.is_empty() || !d.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            lit.push('e');
            lit.push_str(e);
        }
        let n: f64 = lit.parse().ok()?;
        if !n.is_finite() {
            return None;
        }
        Some(if neg { -n } else { n })
    }

    /// A date as an Excel serial (1900 system), or `None`.
    fn date(&self, s: &str) -> Option<f64> {
        let b = s.as_bytes();
        let date = if b.len() == 10 && b[4] == b'-' && b[7] == b'-' {
            ymd(&s[..4], &s[5..7], &s[8..])?
        } else {
            let parts: Vec<&str> = s.split('/').collect();
            if parts.len() != 3 || parts[2].len() != 4 {
                return None;
            }
            let short = |p: &str| (1..=2).contains(&p.len());
            if !short(parts[0]) || !short(parts[1]) {
                return None;
            }
            match self.dates {
                DateOrder::Dmy => ymd(parts[2], parts[1], parts[0])?,
                DateOrder::Mdy => ymd(parts[2], parts[0], parts[1])?,
                DateOrder::IsoOnly => return None,
            }
        };
        let base = NaiveDate::from_ymd_opt(1899, 12, 30)?;
        let days = (date - base).num_days();
        // Excel's 1900 system starts at 1900-01-01 (serial 1); earlier dates are text.
        (days >= 61).then_some(days as f64)
    }
}

fn ymd(y: &str, m: &str, d: &str) -> Option<NaiveDate> {
    let all = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    if !all(y) || !all(m) || !all(d) {
        return None;
    }
    NaiveDate::from_ymd_opt(y.parse().ok()?, m.parse().ok()?, d.parse().ok()?)
}

/// The typed value of a field ([`Typing::type_field`]).
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TypedValue {
    /// Not read as a value: the field stays text.
    Text,
    /// A number.
    Number(f64),
    /// A percentage, as its fraction (`15%` is 0.15).
    Percent(f64),
    /// `TRUE` or `FALSE` (any case).
    Bool(bool),
    /// A date, as an Excel serial day (1900 system).
    Date(f64),
}

impl TypedValue {
    /// The number of a number, percentage or date.
    pub fn number(self) -> Option<f64> {
        match self {
            TypedValue::Number(n) | TypedValue::Percent(n) | TypedValue::Date(n) => Some(n),
            _ => None,
        }
    }
}
