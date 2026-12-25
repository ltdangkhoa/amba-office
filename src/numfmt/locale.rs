//! Locale data for number formats: month and day names, AM/PM markers and the
//! system date/time formats behind `[$-F800]` / `[$-F400]` and the locale-dependent
//! built-in format ids.

use serde::{Deserialize, Serialize};

use super::NumberLocale;

/// The languages this crate has month and day names for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Language {
    /// English (United States).
    #[default]
    EnUs,
    /// Vietnamese (Viet Nam).
    ViVn,
}

/// The "system locale" a workbook is rendered with: a language, and the signs a person writes
/// numbers and dates with ([`NumberLocale`]).
///
/// Excel stores `,` and `.` in format codes as placeholders for the thousands and decimal
/// separators and renders them with the system locale, so `#,##0.00` shows `1,234.50` in
/// `en-US` and `1.234,50` in `vi-VN`. The signs also pick the built-in short date (format
/// id 14); the language has the names used by `mmm`, `dddd` and `AM/PM` unless the code carries
/// its own locale tag (`[$-42A]` Vietnamese, `[$-409]` English).
///
/// A locale made of a language alone has the signs of that language. Two locales are equal when
/// both language and signs are; ask [`Locale::language`] for the language alone.
///
/// JSON: `"en-US"`, `"vi-VN"` (any tag is read as [`Locale::from_tag`] does), or with signs that
/// are not the language's `{"language": "en-US", "numbers": {…}}` ([`NumberLocale`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(from = "Wire", into = "Wire")]
pub struct Locale {
    language: Language,
    numbers: NumberLocale,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(untagged)]
enum Wire {
    Tag(String),
    Full {
        language: String,
        #[serde(default)]
        numbers: Option<NumberLocale>,
    },
}

impl From<Wire> for Locale {
    fn from(w: Wire) -> Locale {
        match w {
            Wire::Tag(t) => Locale::from_tag(&t),
            Wire::Full { language, numbers } => {
                let l = Locale::from_tag(&language);
                numbers.map_or(l, |n| l.with_numbers(n))
            }
        }
    }
}

impl From<Locale> for Wire {
    fn from(l: Locale) -> Wire {
        if l == Locale::of(l.language) {
            return Wire::Tag(l.tag().into());
        }
        Wire::Full {
            language: l.tag().into(),
            numbers: Some(l.numbers),
        }
    }
}

impl Default for Locale {
    /// [`Locale::EnUs`].
    fn default() -> Locale {
        Locale::EnUs
    }
}

#[allow(non_upper_case_globals)]
impl Locale {
    /// English (United States): `,` thousands, `.` decimal, `m/d/yyyy` short date; the default.
    pub const EnUs: Locale = Locale {
        language: Language::EnUs,
        numbers: NumberLocale::EN_US,
    };
    /// Vietnamese (Viet Nam): `.` thousands, `,` decimal, `dd/mm/yyyy` short date.
    pub const ViVn: Locale = Locale {
        language: Language::ViVn,
        numbers: NumberLocale::VI_VN,
    };
}

impl Locale {
    /// `language` with its own signs.
    pub fn of(language: Language) -> Locale {
        match language {
            Language::EnUs => Locale::EnUs,
            Language::ViVn => Locale::ViVn,
        }
    }

    /// From a BCP 47 tag such as `vi`, `vi-VN` or `en-US`, with the signs of that language.
    /// Unknown tags give `en-US`.
    pub fn from_tag(tag: &str) -> Locale {
        let t = tag.trim().to_ascii_lowercase();
        if t == "vi" || t.starts_with("vi-") || t.starts_with("vi_") {
            Locale::ViVn
        } else {
            Locale::EnUs
        }
    }

    /// From a Windows LCID as found in `[$-42A]` (only the low 16 bits are meaningful).
    /// Returns `None` for languages this crate has no names for.
    pub fn from_lcid(lcid: u32) -> Option<Locale> {
        match lcid & 0xFFFF {
            0x042A => Some(Locale::ViVn),
            // Primary language 0x09 = English (en-US, en-GB, en-AU, …).
            l if l & 0x3FF == 0x09 => Some(Locale::EnUs),
            _ => None,
        }
    }

    /// The same language with the signs of a person.
    pub fn with_numbers(mut self, numbers: NumberLocale) -> Locale {
        self.numbers = numbers;
        self
    }

    /// The language.
    pub fn language(self) -> Language {
        self.language
    }

    /// The signs of numbers and dates.
    pub fn numbers(self) -> NumberLocale {
        self.numbers
    }

    /// The BCP 47 tag of the language.
    pub fn tag(self) -> &'static str {
        match self.language {
            Language::EnUs => "en-US",
            Language::ViVn => "vi-VN",
        }
    }

    pub(crate) fn data(self) -> &'static LocaleData {
        match self.language {
            Language::EnUs => &EN_US,
            Language::ViVn => &VI_VN,
        }
    }

    /// Decimal separator.
    pub fn decimal(self) -> char {
        self.numbers.decimal()
    }

    /// Thousands separator; `None` when numbers are not grouped.
    pub fn group(self) -> Option<char> {
        self.numbers.group()
    }
}

pub(crate) struct LocaleData {
    pub months: [&'static str; 12],
    pub months_short: [&'static str; 12],
    /// Sunday first.
    pub days: [&'static str; 7],
    pub days_short: [&'static str; 7],
    pub am: &'static str,
    pub pm: &'static str,
    /// `[$-F800]`.
    pub long_date: &'static str,
    /// `[$-F400]`.
    pub long_time: &'static str,
}

static EN_US: LocaleData = LocaleData {
    months: [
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
    ],
    months_short: [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ],
    days: [
        "Sunday",
        "Monday",
        "Tuesday",
        "Wednesday",
        "Thursday",
        "Friday",
        "Saturday",
    ],
    days_short: ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"],
    am: "AM",
    pm: "PM",
    long_date: "dddd, mmmm d, yyyy",
    long_time: "h:mm:ss AM/PM",
};

// Names as Excel for Windows shows them with the vi-VN system locale (Windows NLS data:
// `LOCALE_SMONTHNAME*`, `LOCALE_SABBREVMONTHNAME*`, `LOCALE_SDAYNAME*`,
// `LOCALE_SABBREVDAYNAME*`). January is the traditional "Tháng Giêng", not "Tháng Một"; the
// other long months count ("Tháng Hai" … "Tháng Mười Hai"). Checked against
// `x2t` 10 at LCID 1066 (all 12 long and short months, the 7 long and short days,
// SA/CH), whose vi-VN table follows Windows. The short day names (`CN`, `T2` … `T7`) match
// `x2t` but are not confirmed against Excel itself.
static VI_VN: LocaleData = LocaleData {
    months: [
        "Tháng Giêng",
        "Tháng Hai",
        "Tháng Ba",
        "Tháng Tư",
        "Tháng Năm",
        "Tháng Sáu",
        "Tháng Bảy",
        "Tháng Tám",
        "Tháng Chín",
        "Tháng Mười",
        "Tháng Mười Một",
        "Tháng Mười Hai",
    ],
    months_short: [
        "Thg1", "Thg2", "Thg3", "Thg4", "Thg5", "Thg6", "Thg7", "Thg8", "Thg9", "Thg10", "Thg11",
        "Thg12",
    ],
    days: [
        "Chủ Nhật",
        "Thứ Hai",
        "Thứ Ba",
        "Thứ Tư",
        "Thứ Năm",
        "Thứ Sáu",
        "Thứ Bảy",
    ],
    days_short: ["CN", "T2", "T3", "T4", "T5", "T6", "T7"],
    am: "SA",
    pm: "CH",
    long_date: "dddd, dd mmmm yyyy",
    long_time: "hh:mm:ss",
};
