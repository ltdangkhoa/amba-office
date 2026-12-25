//! The signs a person writes numbers and dates with, as data of their own beside the language.

use serde::{Deserialize, Serialize};

/// The order of day, month and year in a short date.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DateOrder {
    /// Day, month, year: `dd/mm/yyyy`. JSON `"dmy"`.
    Dmy,
    /// Month, day, year: `m/d/yyyy`. JSON `"mdy"`.
    Mdy,
    /// Year, month, day: `yyyy-mm-dd`. JSON `"ymd"`.
    Ymd,
}

/// How a person writes numbers and dates: the decimal sign, the sign between thousands, and the
/// order and separator of a short date. The host decides them (a setting, the machine's region);
/// [`super::Locale`] carries them beside the language, which knows only names and labels.
///
/// ```
/// use amba_office::numfmt::{format, DateOrder, FormatOptions, Locale, NumberLocale, Value};
///
/// // An English page on a Swiss machine.
/// let swiss = NumberLocale::new('.', Some('’'), DateOrder::Dmy, '.');
/// let opts = FormatOptions {
///     locale: Locale::from_tag("en").with_numbers(swiss),
///     ..Default::default()
/// };
/// assert_eq!(format(Value::Number(1234.5), "#,##0.00", &opts).text, "1’234.50");
/// ```
///
/// JSON: `{"decimal": ",", "group": ".", "dateOrder": "dmy", "dateSep": "/"}`; an empty or null
/// `group` is none.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(from = "Wire", into = "Wire")]
pub struct NumberLocale {
    decimal: char,
    group: Option<char>,
    date_order: DateOrder,
    date_sep: char,
}

/// The signs as a host sends them: texts, since an operating system gives texts.
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Wire {
    decimal: String,
    #[serde(default)]
    group: Option<String>,
    date_order: DateOrder,
    date_sep: String,
}

impl From<Wire> for NumberLocale {
    fn from(w: Wire) -> Self {
        let group = w.group.unwrap_or_default();
        NumberLocale::from_signs(&w.decimal, &group, w.date_order, &w.date_sep)
    }
}

impl From<NumberLocale> for Wire {
    fn from(n: NumberLocale) -> Self {
        Wire {
            decimal: n.decimal.into(),
            group: n.group.map(String::from),
            date_order: n.date_order,
            date_sep: n.date_sep.into(),
        }
    }
}

/// `c` with all spaces between digits as one sign, and both apostrophes as one.
pub(super) fn plain_sign(c: char) -> char {
    match c {
        '\u{a0}' | '\u{202f}' | '\u{2009}' => ' ',
        '’' => '\'',
        '\u{2212}' => '-',
        c => c,
    }
}

impl NumberLocale {
    /// `1,234.5` and `m/d/yyyy`.
    pub const EN_US: NumberLocale = NumberLocale {
        decimal: '.',
        group: Some(','),
        date_order: DateOrder::Mdy,
        date_sep: '/',
    };

    /// `1.234,5` and `dd/mm/yyyy`.
    pub const VI_VN: NumberLocale = NumberLocale {
        decimal: ',',
        group: Some('.'),
        date_order: DateOrder::Dmy,
        date_sep: '/',
    };

    /// The signs of a person. What cannot be told apart is not taken over: a `decimal` other than
    /// `.` and `,` is `.`; a `group` that is the decimal sign, or none of `.`, `,`, an apostrophe
    /// or a space (also a no-break or a narrow one), is no grouping; a `date_sep` other than `/`, `-`
    /// and `.` is `/`.
    pub fn new(
        decimal: char,
        group: Option<char>,
        date_order: DateOrder,
        date_sep: char,
    ) -> NumberLocale {
        let decimal = if decimal == ',' { ',' } else { '.' };
        let group =
            group.filter(|g| *g != decimal && matches!(plain_sign(*g), '.' | ',' | '\'' | ' '));
        let date_sep = match date_sep {
            '-' | '.' => date_sep,
            _ => '/',
        };
        NumberLocale {
            decimal,
            group,
            date_order,
            date_sep,
        }
    }

    /// [`NumberLocale::new`] from the texts an operating system answers with. Of a date separator
    /// with a space (`. ` in Czech) the sign counts; an empty `group` is none.
    pub fn from_signs(
        decimal: &str,
        group: &str,
        date_order: DateOrder,
        date_sep: &str,
    ) -> NumberLocale {
        let first = |s: &str| s.chars().next();
        NumberLocale::new(
            first(decimal).unwrap_or('.'),
            first(group),
            date_order,
            first(date_sep.trim()).unwrap_or('/'),
        )
    }

    /// The decimal sign, `.` or `,`.
    pub fn decimal(self) -> char {
        self.decimal
    }

    /// The sign between thousands as it is shown; `None` when numbers are not grouped.
    pub fn group(self) -> Option<char> {
        self.group
    }

    /// The order of a short date.
    pub fn date_order(self) -> DateOrder {
        self.date_order
    }

    /// The sign between the parts of a short date: `/`, `-` or `.`.
    pub fn date_sep(self) -> char {
        self.date_sep
    }

    /// The number format code of the short date: `dd/mm/yyyy`, `m/d/yyyy`, `yyyy-mm-dd` and so on.
    pub fn short_date(self) -> &'static str {
        match (self.date_order, self.date_sep) {
            (DateOrder::Dmy, '-') => "dd-mm-yyyy",
            (DateOrder::Dmy, '.') => "dd.mm.yyyy",
            (DateOrder::Dmy, _) => "dd/mm/yyyy",
            (DateOrder::Mdy, '-') => "m-d-yyyy",
            (DateOrder::Mdy, '.') => "m.d.yyyy",
            (DateOrder::Mdy, _) => "m/d/yyyy",
            (DateOrder::Ymd, '-') => "yyyy-mm-dd",
            (DateOrder::Ymd, '.') => "yyyy.mm.dd",
            (DateOrder::Ymd, _) => "yyyy/mm/dd",
        }
    }

    /// The short date with the time of built-in format 22.
    pub(super) fn short_date_time(self) -> &'static str {
        match (self.date_order, self.date_sep) {
            (DateOrder::Dmy, '-') => "dd-mm-yyyy h:mm",
            (DateOrder::Dmy, '.') => "dd.mm.yyyy h:mm",
            (DateOrder::Dmy, _) => "dd/mm/yyyy h:mm",
            (DateOrder::Mdy, '-') => "m-d-yyyy h:mm",
            (DateOrder::Mdy, '.') => "m.d.yyyy h:mm",
            (DateOrder::Mdy, _) => "m/d/yyyy h:mm",
            (DateOrder::Ymd, '-') => "yyyy-mm-dd h:mm",
            (DateOrder::Ymd, '.') => "yyyy.mm.dd h:mm",
            (DateOrder::Ymd, _) => "yyyy/mm/dd h:mm",
        }
    }

    /// `n` in all its digits, not grouped, with this decimal sign: `12,345`.
    pub fn plain(self, n: f64) -> String {
        let text = format!("{n}");
        match self.decimal {
            '.' => text,
            d => text.replace('.', &d.to_string()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signs_that_cannot_be_told_apart_are_not_taken_over() {
        let n = NumberLocale::from_signs(",", ",", DateOrder::Dmy, ". ");
        assert_eq!((n.decimal(), n.group(), n.date_sep()), (',', None, '.'));
        let n = NumberLocale::from_signs("", "", DateOrder::Ymd, "");
        assert_eq!((n.decimal(), n.group(), n.date_sep()), ('.', None, '/'));
        let n = NumberLocale::from_signs("٫", "٬", DateOrder::Ymd, "年");
        assert_eq!((n.decimal(), n.group(), n.date_sep()), ('.', None, '/'));
        for g in ['\u{a0}', '\u{202f}', ' ', '’', '\''] {
            let n = NumberLocale::new(',', Some(g), DateOrder::Dmy, '.');
            assert_eq!(n.group(), Some(g));
        }
    }

    #[test]
    fn the_wire_form_is_an_object_of_texts() {
        let json = r#"{"decimal":",","group":".","dateOrder":"dmy","dateSep":"/"}"#;
        assert_eq!(serde_json::to_string(&NumberLocale::VI_VN).unwrap(), json);
        assert_eq!(
            serde_json::from_str::<NumberLocale>(json).unwrap(),
            NumberLocale::VI_VN
        );
        for none in [r#""group":"","#, r#""group":null,"#, ""] {
            let json = format!(r#"{{"decimal":",",{none}"dateOrder":"ymd","dateSep":"-"}}"#);
            let n: NumberLocale = serde_json::from_str(&json).unwrap();
            assert_eq!((n.group(), n.short_date()), (None, "yyyy-mm-dd"));
        }
    }
}
