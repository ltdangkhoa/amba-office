//! The moment `TODAY()` and `NOW()` stand for. The crate reads neither the clock nor the time zone
//! of the machine for a formula: who opens or edits a workbook says what time it is, and where
//! nobody does, formulas with these functions keep the value the file has.
//!
//! One moment goes into one view or one edit, so that all cells of it agree.

use chrono::{Datelike, NaiveDate, NaiveDateTime, Timelike};

use crate::evaluator::DAYS_TO_1904;

/// A date and time of day as the clock on the wall shows them, without a time zone.
///
/// ```
/// use amba_office::clock::LocalTime;
///
/// let noon = LocalTime::new(2026, 3, 15, 12, 0, 0).unwrap();
/// assert_eq!(noon.today(false), Some(46_096.0));
/// assert_eq!(noon.now(false), Some(46_096.5));
/// assert!(LocalTime::new(2026, 2, 30, 0, 0, 0).is_none());
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LocalTime(NaiveDateTime);

impl LocalTime {
    /// `None` when there is no such date or time, and for years a workbook has no numbers for:
    /// before 1900 and after 9999.
    pub fn new(
        year: i32,
        month: u32,
        day: u32,
        hour: u32,
        minute: u32,
        second: u32,
    ) -> Option<Self> {
        let date = NaiveDate::from_ymd_opt(year, month, day)?;
        let time = date.and_hms_opt(hour, minute, second)?;
        (1900..10_000).contains(&year).then_some(Self(time))
    }

    /// The number of the day, as `TODAY()` gives it; `date1904`: the workbook counts its days from
    /// 1904. `None` for a day before that.
    pub fn today(self, date1904: bool) -> Option<f64> {
        let d = self.date();
        let serial =
            crate::evaluator::date_serial(d.year().into(), d.month().into(), d.day().into());
        let serial = serial - if date1904 { DAYS_TO_1904 } else { 0 };
        (serial >= 0).then_some(serial as f64)
    }

    /// The day and the time as a part of it, as `NOW()` gives them.
    pub fn now(self, date1904: bool) -> Option<f64> {
        let seconds = f64::from(self.0.num_seconds_from_midnight());
        Some(self.today(date1904)? + seconds / 86_400.0)
    }

    /// The day.
    pub(crate) fn date(self) -> NaiveDate {
        self.0.date()
    }

    /// The day and the time.
    pub(crate) fn date_time(self) -> NaiveDateTime {
        self.0
    }
}

/// Whether `formula` calls `TODAY` or `NOW`.
pub(crate) fn is_asked(formula: &str) -> bool {
    may_be_asked(formula.as_bytes())
        && crate::xlsx::deps::calls(formula, |name| {
            name.eq_ignore_ascii_case("TODAY") || name.eq_ignore_ascii_case("NOW")
        })
}

/// Whether `text`, a formula or a whole part of a package, has `TODAY(` or `NOW(` anywhere. Fast,
/// and never `false` where a formula calls one of them; a text in quotes counts too.
pub(crate) fn may_be_asked(text: &[u8]) -> bool {
    may_call(text, &["NOW", "TODAY"])
}

/// Whether `text` has the name of one of `functions` with a bracket after it anywhere.
pub(crate) fn may_call(text: &[u8], functions: &[&str]) -> bool {
    let ends = |at: usize, word: &str| {
        at >= word.len() && text[at - word.len()..at].eq_ignore_ascii_case(word.as_bytes())
    };
    let mut from = 0;
    while let Some(next) = text[from..].iter().position(|b| *b == b'(') {
        let at = from + next;
        if functions.iter().any(|f| ends(at, f)) {
            return true;
        }
        from = at + 1;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(y: i32, m: u32, d: u32, h: u32, min: u32, s: u32) -> LocalTime {
        LocalTime::new(y, m, d, h, min, s).unwrap()
    }

    #[test]
    fn days_are_numbered_as_a_spreadsheet_does() {
        assert_eq!(at(1900, 1, 1, 0, 0, 0).today(false), Some(1.0));
        assert_eq!(at(1900, 2, 28, 0, 0, 0).today(false), Some(59.0));
        assert_eq!(at(1900, 3, 1, 0, 0, 0).today(false), Some(61.0));
        assert_eq!(at(1904, 1, 1, 23, 0, 0).today(true), Some(0.0));
        assert_eq!(at(1903, 12, 31, 0, 0, 0).today(true), None);
        assert_eq!(at(1903, 12, 31, 0, 0, 0).now(true), None);
        assert_eq!(at(2026, 3, 15, 0, 0, 0).today(true), Some(44_634.0));
        for (y, m, d, h) in [(1899, 1, 1, 0), (10_000, 1, 1, 0), (2026, 1, 1, 24)] {
            assert_eq!(LocalTime::new(y, m, d, h, 0, 0), None);
        }
    }

    #[test]
    fn formulas_that_ask_for_the_time_are_found() {
        for f in ["TODAY()", "A1-today()", "IF(NOW()>A1,1,2)", "_xlfn.NOW()"] {
            assert!(is_asked(f), "{f}");
        }
        for f in [
            "",
            "SUM(A1)",
            "\"TODAY()\"",
            "'NOW('!A1",
            "KNOWNOW()",
            "TODAY",
        ] {
            assert!(!is_asked(f), "{f}");
        }
        assert!(may_be_asked(b"<f>a1-Today()</f>"));
        assert!(!may_be_asked(b"<f>SUM(A1)</f><v>TODAY</v>("));
    }
}
