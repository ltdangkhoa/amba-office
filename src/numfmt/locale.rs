//! Locale data for number formats: separators, month and day names, AM/PM markers and the
//! system date/time formats behind `[$-F800]` / `[$-F400]` and the locale-dependent
//! built-in format ids.

use serde::{Deserialize, Serialize};

/// The "system locale" a workbook is rendered with.
///
/// Excel stores `,` and `.` in format codes as placeholders for the thousands and decimal
/// separators and renders them with the system locale, so `#,##0.00` shows `1,234.50` in
/// `en-US` and `1.234,50` in `vi-VN`. The locale also picks the built-in short date (format
/// id 14) and the names used by `mmm`, `dddd` and `AM/PM` unless the code carries its own
/// locale tag (`[$-42A]` Vietnamese, `[$-409]` English).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Locale {
    /// English (United States): `,` thousands, `.` decimal, `m/d/yyyy` short date. JSON `"en-US"`; the default.
    #[default]
    #[serde(rename = "en-US")]
    EnUs,
    /// Vietnamese (Viet Nam): `.` thousands, `,` decimal, `dd/mm/yyyy` short date. JSON `"vi-VN"`.
    #[serde(rename = "vi-VN")]
    ViVn,
}

impl Locale {
    /// From a BCP 47 tag such as `vi`, `vi-VN` or `en-US`. Unknown tags give `en-US`.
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

    /// The BCP 47 tag.
    pub fn tag(self) -> &'static str {
        match self {
            Locale::EnUs => "en-US",
            Locale::ViVn => "vi-VN",
        }
    }

    pub(crate) fn data(self) -> &'static LocaleData {
        match self {
            Locale::EnUs => &EN_US,
            Locale::ViVn => &VI_VN,
        }
    }

    /// Decimal separator.
    pub fn decimal(self) -> char {
        self.data().decimal
    }

    /// Thousands separator.
    pub fn group(self) -> char {
        self.data().group
    }
}

pub(crate) struct LocaleData {
    pub decimal: char,
    pub group: char,
    pub months: [&'static str; 12],
    pub months_short: [&'static str; 12],
    /// Sunday first.
    pub days: [&'static str; 7],
    pub days_short: [&'static str; 7],
    pub am: &'static str,
    pub pm: &'static str,
    /// Built-in id 14.
    pub short_date: &'static str,
    /// `[$-F800]`.
    pub long_date: &'static str,
    /// `[$-F400]`.
    pub long_time: &'static str,
}

static EN_US: LocaleData = LocaleData {
    decimal: '.',
    group: ',',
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
    short_date: "m/d/yyyy",
    long_date: "dddd, mmmm d, yyyy",
    long_time: "h:mm:ss AM/PM",
};

// Names as Excel for Windows shows them with the vi-VN system locale (Windows NLS data:
// `LOCALE_SMONTHNAME*`, `LOCALE_SABBREVMONTHNAME*`, `LOCALE_SDAYNAME*`,
// `LOCALE_SABBREVDAYNAME*`). January is the traditional "Tháng Giêng", not "Tháng Một"; the
// other long months count ("Tháng Hai" … "Tháng Mười Hai"). Checked against ONLYOFFICE 10
// `x2t` at LCID 1066 (TASK-766: all 12 long and short months, the 7 long and short days,
// SA/CH), whose vi-VN table follows Windows. The short day names (`CN`, `T2` … `T7`) match
// ONLYOFFICE but are not confirmed against Excel itself.
static VI_VN: LocaleData = LocaleData {
    decimal: ',',
    group: '.',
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
    short_date: "dd/mm/yyyy",
    long_date: "dddd, dd mmmm yyyy",
    long_time: "hh:mm:ss",
};
