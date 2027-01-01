//! Excel number formats: turn a cell value and a format code into the text Excel shows.
//!
//! ```
//! use amba_office::numfmt::{format, FormatOptions, Locale, Value};
//!
//! let en = FormatOptions::default();
//! assert_eq!(format(Value::Number(1234.5), "#,##0.00", &en).text, "1,234.50");
//!
//! let vi = FormatOptions { locale: Locale::ViVn, ..Default::default() };
//! assert_eq!(format(Value::Number(1234.5), "#,##0.00", &vi).text, "1.234,50");
//! assert_eq!(format(Value::Number(46000.0), "dd/mm/yyyy", &vi).text, "09/12/2025");
//! ```
//!
//! # Supported
//!
//! - `General` (Excel's rules: at most 11 characters, scientific notation beyond that).
//! - Up to four sections (`positive;negative;zero;text`), conditions (`[>100]`, `[<=0]`, …),
//!   colours (`[Red]`, `[Color10]`), literals (`"text"`, `\x`, and unquoted punctuation),
//!   `_x` (a blank as wide as `x`: a space in the text, reported in [`Formatted::pads`]) and
//!   `*x` (fill; reported in [`Formatted::fill`], not repeated in the text), `@` (the text).
//! - Placeholders `0 # ?`, decimals, thousands separators, scaling commas (`#,##0,` and
//!   `0.0,,`), percent, scientific (`0.00E+00`, engineering `##0.0E+0`) and fractions
//!   (`# ?/?`, `# ??/16`).
//! - Dates and times: `d dd ddd dddd m mm mmm mmmm mmmmm yy yyyy h hh m mm s ss AM/PM A/P`,
//!   elapsed `[h] [mm] [ss]`, sub-seconds `.0`–`.000`, `m` as minutes next to `h` or `s`, the
//!   1900 (with its leap-year bug) and 1904 date systems. Negative or too-large dates give
//!   `########`.
//! - Locale tags `[$-42A]` (Vietnamese names), `[$-409]` (English names), currency tags
//!   `[$₫-42A]`, and the system long date / time `[$-F800]` / `[$-F400]`.
//!
//! Separators: `,` and `.` in a code mean "thousands" and "decimal"; they are rendered with
//! [`FormatOptions::locale`] (see [`Locale`]).
//!
//! Not supported: other calendars and numeral systems (`[DBNum1]`, `B2`), `e`/`g` era
//! years. They are ignored or shown as literal text.

mod currency;
mod date;
mod decimal;
mod formula;
mod input;
mod locale;
mod numbers;
mod parse;
mod read;
mod render;

use serde::{Deserialize, Serialize};

pub(crate) use formula::operation_formula;
pub use formula::stored_formula;
pub use input::{
    number_in_text, parse_grouped_number, parse_input, read_input, InputClass, TypedNumber,
    SHORT_DATE_CODE,
};
pub(crate) use input::{read_date_time, typed_number};
pub use locale::{Language, Locale};
pub(crate) use numbers::plain_sign;
pub use numbers::{DateOrder, NumberLocale};
pub use read::InputSource;

use crate::color::Rgba;
use parse::{Cmp, Kind, Section, System};

/// A cell value to format.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Value<'a> {
    /// A number, including date/time serials (days since the epoch of the date system).
    Number(f64),
    /// A string; rendered with the text section (the fourth, or the one containing `@`).
    Text(&'a str),
    /// A boolean, shown as `TRUE` / `FALSE` whatever the code.
    Bool(bool),
    /// An error value such as `#DIV/0!`, shown as is.
    Error(&'a str),
    /// No value; formats to an empty string.
    Empty,
}

/// Workbook and display settings that change how a code renders.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FormatOptions {
    /// The workbook uses the 1904 date system (`<workbookPr date1904="1"/>`).
    pub date1904: bool,
    /// Signs of numbers and dates and month/day names used for rendering; defaults to [`Locale::EnUs`].
    pub locale: Locale,
}

/// How a value aligns when the cell's horizontal alignment is `general`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AlignHint {
    /// Text.
    Left,
    /// Numbers and dates.
    Right,
    /// Booleans and errors.
    Center,
}

/// A `*x` fill: `ch` is repeated at byte offset `at` of the text until the value fills the
/// cell width (accounting formats use `* ` to push the currency sign to the left edge).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Fill {
    /// Byte offset into [`Formatted::text`] where the fill character is inserted.
    pub at: usize,
    /// The character to repeat.
    pub ch: char,
}

/// A blank as wide as a character: `_x` (as wide as `x`) or a `?` placeholder without a digit
/// (as wide as `0`). The text holds a U+0020 at `at`; a viewer that lays text out as Excel
/// does gives that space the width of `ch` and draws nothing there.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pad {
    /// Char index (Unicode scalar values, not bytes) of the placeholder space in
    /// [`Formatted::text`].
    pub at: usize,
    /// The character whose width the blank takes.
    pub ch: char,
}

/// A formatted value.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct Formatted {
    /// The rendered text, without fill repetition.
    pub text: String,
    /// Colour from the section (`[Red]`), overriding the font colour.
    pub color: Option<Rgba>,
    /// Alignment to use when the cell's horizontal alignment is `general`.
    pub align: AlignHint,
    /// The section's `*x` fill, if any; `None` means no fill.
    pub fill: Option<Fill>,
    /// Blanks of `_x` and `?` in text order; empty when the text has none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pads: Vec<Pad>,
}

impl Formatted {
    fn plain(text: impl Into<String>, align: AlignHint) -> Formatted {
        Formatted {
            text: text.into(),
            color: None,
            align,
            fill: None,
            pads: Vec::new(),
        }
    }

    fn from_out(o: render::Out, color: Option<Rgba>, align: AlignHint) -> Formatted {
        Formatted {
            text: o.s,
            color,
            align,
            fill: o.fill.map(|(at, ch)| Fill { at, ch }),
            pads: o.pads.into_iter().map(|(at, ch)| Pad { at, ch }).collect(),
        }
    }
}

/// Text shown for a date or time that cannot be displayed (Excel fills the cell with `#`).
pub const HASHES: &str = "########";

/// As many `#` as `fits` accepts (at least one).
fn hashes_fitting(fits: &dyn Fn(&str) -> bool) -> String {
    let mut s = String::from("#");
    while s.len() < 255 && fits(&format!("{s}#")) {
        s.push('#');
    }
    s
}

/// A parsed format code, reusable for many values.
#[derive(Clone, Debug, PartialEq)]
pub struct NumFormat {
    code: String,
    sections: Vec<Section>,
}

impl NumFormat {
    /// Parses a code. Never fails: anything not understood renders as literal text.
    pub fn parse(code: &str) -> NumFormat {
        let sections = if code.trim().is_empty() {
            parse::parse_code("General")
        } else {
            parse::parse_code(code)
        };
        NumFormat {
            code: code.to_string(),
            sections,
        }
    }

    /// The original format code, as passed to [`NumFormat::parse`].
    pub fn code(&self) -> &str {
        &self.code
    }

    /// True when numbers render as dates or times (the first section is a date section).
    pub fn is_date_time(&self) -> bool {
        self.sections.first().is_some_and(|s| s.kind == Kind::Date)
    }

    /// Formats `value` with this code.
    pub fn format(&self, value: Value<'_>, opts: &FormatOptions) -> Formatted {
        match value {
            Value::Empty => Formatted::plain("", AlignHint::Left),
            Value::Bool(b) => Formatted::plain(if b { "TRUE" } else { "FALSE" }, AlignHint::Center),
            Value::Error(e) => Formatted::plain(e, AlignHint::Center),
            Value::Text(t) => self.format_text(t),
            Value::Number(n) if !n.is_finite() => Formatted::plain("#NUM!", AlignHint::Center),
            Value::Number(n) => self.format_number(n, opts),
        }
    }

    /// Formats `value` for a cell that holds the texts `fits` accepts. A number shown in
    /// `General` that does not fit is shortened as Excel does (fewer decimals, then scientific
    /// notation) and becomes `#`s when nothing fits; everything else is [`NumFormat::format`]
    /// unchanged.
    pub fn format_fit(
        &self,
        value: Value<'_>,
        opts: &FormatOptions,
        fits: &dyn Fn(&str) -> bool,
    ) -> Formatted {
        let mut f = self.format(value, opts);
        let Value::Number(n) = value else {
            return f;
        };
        if !n.is_finite() || fits(&f.text) {
            return f;
        }
        if let Some(shown) = self.general_value(n) {
            f.text = decimal::general_fit(shown, opts.locale.decimal(), fits)
                .unwrap_or_else(|| hashes_fitting(fits));
            f.pads.clear();
        }
        f
    }

    /// True when the format is a single `General` section, so a cell may shorten its numbers.
    pub fn is_general(&self) -> bool {
        matches!(self.sections.as_slice(), [s] if s.kind == Kind::Number && s.toks == [parse::Tok::General])
    }

    /// The number `General` renders for `v` (sign applied), or `None` when another section does.
    fn general_value(&self, v: f64) -> Option<f64> {
        let Some((sec, signed)) = self.pick(v) else {
            return Some(v);
        };
        let general = sec.kind == Kind::Text
            || (sec.kind == Kind::Number && sec.toks == [parse::Tok::General]);
        general.then_some(if signed { v } else { v.abs() })
    }

    /// Appends the text [`NumFormat::format`] gives a finite number when
    /// [`NumFormat::is_general`] (`General` with the locale's decimal separator) to `out`.
    pub(crate) fn general_text_into(n: f64, opts: &FormatOptions, out: &mut String) {
        decimal::general_into(n, opts.locale.decimal(), out);
    }

    /// The section that renders text, if any (else text shows as it is).
    fn text_section(&self) -> Option<&Section> {
        let s = &self.sections;
        if s.len() >= 4 {
            Some(&s[3])
        } else {
            s.last().filter(|x| x.kind == Kind::Text)
        }
    }

    /// True when [`NumFormat::format`] shows a text value unchanged, with no colour, fill or
    /// pads: no section renders text.
    pub(crate) fn shows_text_as_is(&self) -> bool {
        self.text_section().is_none()
    }

    fn format_text(&self, t: &str) -> Formatted {
        match self.text_section() {
            Some(sec) => {
                Formatted::from_out(render::render_text(sec, t), sec.color, AlignHint::Left)
            }
            None => Formatted::plain(t, AlignHint::Left),
        }
    }

    /// The section for a number and whether a `-` is shown for negatives.
    fn pick(&self, v: f64) -> Option<(&Section, bool)> {
        let s = &self.sections;
        let numeric: Vec<&Section> =
            if s.len() < 4 && s.len() > 1 && s.last().is_some_and(|x| x.kind == Kind::Text) {
                s[..s.len() - 1].iter().collect()
            } else {
                s.iter().take(3).collect()
            };
        if numeric.iter().any(|x| x.cond.is_some()) {
            let hit = |x: &Section| x.cond.is_some_and(|(op, b)| op.test(v, b));
            let signed = |x: &Section| !matches!(x.cond, Some((Cmp::Lt | Cmp::Le, b)) if b <= 0.0);
            if hit(numeric[0]) {
                return Some((numeric[0], signed(numeric[0])));
            }
            if let Some(&s1) = numeric.get(1) {
                if hit(s1) {
                    return Some((s1, signed(s1)));
                }
                let other = if numeric[0].cond.is_some() && s1.cond.is_some() {
                    numeric.get(2).copied()
                } else {
                    Some(s1)
                };
                return other.map(|x| (x, true));
            }
            return None;
        }
        Some(match numeric.len() {
            0 => return None,
            1 => (numeric[0], true),
            2 => {
                if v >= 0.0 {
                    (numeric[0], true)
                } else {
                    (numeric[1], false)
                }
            }
            _ => {
                if v > 0.0 {
                    (numeric[0], true)
                } else if v < 0.0 {
                    (numeric[1], false)
                } else {
                    (numeric[2], true)
                }
            }
        })
    }

    fn format_number(&self, v: f64, opts: &FormatOptions) -> Formatted {
        let loc = opts.locale.numbers();
        let Some((sec, signed)) = self.pick(v) else {
            return Formatted::plain(decimal::general(v, loc.decimal()), AlignHint::Right);
        };
        let names_locale = sec.lcid.and_then(Locale::from_lcid).unwrap_or(opts.locale);
        let names = names_locale.data();
        let shown = if signed { v } else { v.abs() };
        let out = match sec.kind {
            Kind::Empty => render::Out::default(),
            Kind::Text => render::Out {
                s: decimal::general(shown, loc.decimal()),
                ..Default::default()
            },
            Kind::Date => {
                let sys;
                let sec = match sec.system {
                    Some(System::LongDate) => {
                        sys = parse::parse_section(names.long_date);
                        &sys
                    }
                    Some(System::LongTime) => {
                        sys = parse::parse_section(names.long_time);
                        &sys
                    }
                    None => sec,
                };
                match date::render_date(sec, v, opts.date1904, loc, names) {
                    Some(o) => o,
                    None => return Formatted::plain(HASHES, AlignHint::Right),
                }
            }
            Kind::Number => {
                if sec.toks.len() == 1 && sec.toks[0] == parse::Tok::General {
                    render::Out {
                        s: decimal::general(shown, loc.decimal()),
                        ..Default::default()
                    }
                } else {
                    render::render_number(sec, shown, signed, loc)
                }
            }
        };
        Formatted::from_out(out, sec.color, AlignHint::Right)
    }
}

/// Formats `value` with `code` (parses the code each time; keep a [`NumFormat`] to reuse).
pub fn format(value: Value<'_>, code: &str, opts: &FormatOptions) -> Formatted {
    NumFormat::parse(code).format(value, opts)
}

/// The code of a built-in format id (ids with no `<numFmt>` entry in `styles.xml`).
///
/// Ids 5–8, 14, 22, 27–36, 42, 44 and 50–58 depend on the system locale. For `vi-VN`, 14 is
/// `dd/mm/yyyy` and the currency formats use `₫`: the dates follow the signs of the locale
/// ([`NumberLocale::short_date`]), the currency its language. The East Asian ids 27–36 and 50–58 map
/// to the locale's short date (32/33 and 55/56 to times), as Excel does outside those
/// locales. Returns `None` for ids that are not built in.
pub fn builtin_code(id: u32, locale: Locale) -> Option<&'static str> {
    let vi = locale.language() == Language::ViVn;
    Some(match id {
        0 => "General",
        1 => "0",
        2 => "0.00",
        3 => "#,##0",
        4 => "#,##0.00",
        5 if vi => "#,##0\\ \"₫\";\\-#,##0\\ \"₫\"",
        6 if vi => "#,##0\\ \"₫\";[Red]\\-#,##0\\ \"₫\"",
        7 if vi => "#,##0.00\\ \"₫\";\\-#,##0.00\\ \"₫\"",
        8 if vi => "#,##0.00\\ \"₫\";[Red]\\-#,##0.00\\ \"₫\"",
        5 => "\"$\"#,##0_);\\(\"$\"#,##0\\)",
        6 => "\"$\"#,##0_);[Red]\\(\"$\"#,##0\\)",
        7 => "\"$\"#,##0.00_);\\(\"$\"#,##0.00\\)",
        8 => "\"$\"#,##0.00_);[Red]\\(\"$\"#,##0.00\\)",
        9 => "0%",
        10 => "0.00%",
        11 => "0.00E+00",
        12 => "# ?/?",
        13 => "# ??/??",
        14 | 27..=31 | 34..=36 | 50..=54 | 57 | 58 => locale.numbers().short_date(),
        15 => "d-mmm-yy",
        16 => "d-mmm",
        17 => "mmm-yy",
        18 => "h:mm AM/PM",
        19 => "h:mm:ss AM/PM",
        20 | 32 | 55 => "h:mm",
        21 | 33 | 56 => "h:mm:ss",
        22 => locale.numbers().short_date_time(),
        37 => "#,##0_);(#,##0)",
        38 => "#,##0_);[Red](#,##0)",
        39 => "#,##0.00_);(#,##0.00)",
        40 => "#,##0.00_);[Red](#,##0.00)",
        41 => "_(* #,##0_);_(* \\(#,##0\\);_(* \"-\"_);_(@_)",
        42 if vi => "_-* #,##0\\ \"₫\"_-;\\-* #,##0\\ \"₫\"_-;_-* \"-\"\\ \"₫\"_-;_-@_-",
        42 => "_(\"$\"* #,##0_);_(\"$\"* \\(#,##0\\);_(\"$\"* \"-\"_);_(@_)",
        43 => "_(* #,##0.00_);_(* \\(#,##0.00\\);_(* \"-\"??_);_(@_)",
        44 if vi => "_-* #,##0.00\\ \"₫\"_-;\\-* #,##0.00\\ \"₫\"_-;_-* \"-\"??\\ \"₫\"_-;_-@_-",
        44 => "_(\"$\"* #,##0.00_);_(\"$\"* \\(#,##0.00\\);_(\"$\"* \"-\"??_);_(@_)",
        45 => "mm:ss",
        46 => "[h]:mm:ss",
        47 => "mmss.0",
        48 => "##0.0E+0",
        49 => "@",
        _ => return None,
    })
}

#[cfg(test)]
mod tests;
