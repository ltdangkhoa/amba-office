//! Currency marks in typed numbers: `1.000.000 ₫`, `1,000,000đ`, `₫1,000`,
//! `$1,234.50`, `1.234,50 €`, `-$5`, `($5)`. [`split_mark`] takes the mark off the text;
//! [`super::parse_grouped_number`] reads what is left as it reads any grouped number and gives
//! the cell the number with the currency's format (when the cell has none).

/// A currency mark a typed number can carry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Currency {
    /// `₫`, `đ`, `VND`, `vnđ` (any case).
    Vnd,
    /// `$`.
    Usd,
    /// `€`.
    Eur,
}

/// The marks, longest first so `vnđ` is not read as `vn` + `đ`. All lower case.
const MARKS: [(&str, Currency); 6] = [
    ("vnđ", Currency::Vnd),
    ("vnd", Currency::Vnd),
    ("₫", Currency::Vnd),
    ("đ", Currency::Vnd),
    ("$", Currency::Usd),
    ("€", Currency::Eur),
];

impl Currency {
    /// The number format a `General` cell takes for a typed amount in this currency.
    pub(super) fn format(self) -> &'static str {
        match self {
            Currency::Vnd => "#,##0\\ \"₫\"",
            Currency::Usd => "$#,##0.00",
            Currency::Eur => "#,##0.00\\ \"€\"",
        }
    }

    /// Whether the mark implies the European way of writing numbers (`.` groups, `,` decimal).
    pub(super) fn european(self) -> bool {
        self != Currency::Usd
    }
}

/// `body` without its currency mark, before or after the number (a space between is fine), and
/// which currency it was; `None` when there is no mark. Only one mark is taken: `$5 €` is none.
pub(super) fn split_mark(body: &str) -> Option<(Currency, String)> {
    let chars: Vec<char> = body.chars().collect();
    for (mark, currency) in MARKS {
        let n = mark.chars().count();
        if chars.len() <= n {
            continue;
        }
        let lower = |part: &[char]| part.iter().collect::<String>().to_lowercase();
        if lower(&chars[..n]) == mark {
            return Some((currency, chars[n..].iter().collect()));
        }
        if lower(&chars[chars.len() - n..]) == mark {
            return Some((currency, chars[..chars.len() - n].iter().collect()));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::numfmt::{parse_grouped_number, parse_input, FormatOptions, Locale};

    fn opts(locale: Locale) -> FormatOptions {
        FormatOptions {
            locale,
            ..FormatOptions::default()
        }
    }

    fn typed(s: &str, locale: Locale) -> Option<(f64, String)> {
        parse_grouped_number(s, &opts(locale)).map(|t| (t.value, t.format))
    }

    const VND: &str = "#,##0\\ \"₫\"";
    const EUR: &str = "#,##0.00\\ \"€\"";
    const USD: &str = "$#,##0.00";

    #[test]
    fn marks_are_taken_before_or_after_with_or_without_a_space() {
        assert_eq!(split_mark("5đ"), Some((Currency::Vnd, "5".into())));
        assert_eq!(split_mark("₫1,000"), Some((Currency::Vnd, "1,000".into())));
        assert_eq!(split_mark("5 VND"), Some((Currency::Vnd, "5 ".into())));
        assert_eq!(split_mark("vnđ 5"), Some((Currency::Vnd, " 5".into())));
        assert_eq!(split_mark("5 VNĐ"), Some((Currency::Vnd, "5 ".into())));
        assert_eq!(split_mark("Đ5"), Some((Currency::Vnd, "5".into())));
        assert_eq!(split_mark("$5"), Some((Currency::Usd, "5".into())));
        assert_eq!(split_mark("5€"), Some((Currency::Eur, "5".into())));
        assert_eq!(split_mark("5"), None);
        assert_eq!(split_mark("đ"), None);
    }

    #[test]
    fn the_cases_of_the_task_in_both_locales() {
        for l in [Locale::ViVn, Locale::EnUs] {
            assert_eq!(
                typed("1.000.000 ₫", l),
                Some((1_000_000.0, VND.into())),
                "{l:?}"
            );
            assert_eq!(
                typed("1,000,000đ", l),
                Some((1_000_000.0, VND.into())),
                "{l:?}"
            );
            assert_eq!(typed("₫1,000", l), Some((1000.0, VND.into())), "{l:?}");
            assert_eq!(typed("$1,234.50", l), Some((1234.5, USD.into())), "{l:?}");
            assert_eq!(typed("1.234,50 €", l), Some((1234.5, EUR.into())), "{l:?}");
            assert_eq!(typed("-$5", l), Some((-5.0, USD.into())), "{l:?}");
            assert_eq!(typed("($5)", l), Some((-5.0, USD.into())), "{l:?}");
        }
    }

    #[test]
    fn vnd_in_every_spelling() {
        for s in [
            "1.500.000 ₫",
            "1.500.000₫",
            "₫1.500.000",
            "1.500.000đ",
            "1.500.000 VND",
            "1.500.000vnd",
            "1.500.000 vnđ",
            "VND 1.500.000",
            "1.500.000 VNĐ",
            "1500000 đ",
        ] {
            assert_eq!(
                typed(s, Locale::ViVn),
                Some((1_500_000.0, VND.into())),
                "{s}"
            );
        }
        assert_eq!(typed("5đ", Locale::ViVn), Some((5.0, VND.into())));
        assert_eq!(typed("-5.000 ₫", Locale::ViVn), Some((-5000.0, VND.into())));
        assert_eq!(typed("-₫5", Locale::ViVn), Some((-5.0, VND.into())));
        assert_eq!(typed("₫-5", Locale::ViVn), Some((-5.0, VND.into())));
    }

    #[test]
    fn dollars_and_euros_with_plain_and_decimal_amounts() {
        assert_eq!(typed("$12.5", Locale::EnUs), Some((12.5, USD.into())));
        assert_eq!(typed("$12.5", Locale::ViVn), Some((12.5, USD.into())));
        assert_eq!(typed("$5", Locale::EnUs), Some((5.0, USD.into())));
        assert_eq!(typed("$ 1,000", Locale::EnUs), Some((1000.0, USD.into())));
        assert_eq!(typed("$1.234", Locale::EnUs), Some((1.234, USD.into())));
        assert_eq!(typed("12,5 €", Locale::EnUs), Some((12.5, EUR.into())));
        assert_eq!(typed("€1.234", Locale::EnUs), Some((1234.0, EUR.into())));
        assert_eq!(
            typed("€ 1,234.50", Locale::EnUs),
            Some((1234.5, EUR.into()))
        );
        assert_eq!(
            typed("-12.345.678,9 €", Locale::EnUs),
            Some((-12_345_678.9, EUR.into()))
        );
    }

    #[test]
    fn text_that_only_looks_like_money_stays_text() {
        for s in [
            "5đ khác",
            "đ",
            "₫",
            "$",
            "vnd",
            "5 đồng",
            "đá 5",
            "$5 €",
            "5đ5",
            "5$5",
            "$-",
            "$1,2,3",
            "$abc",
            "1.000.000 ₫₫",
            "12% đ",
            "$5%",
            "5đ%",
            "VND VND",
            "1 234 ₫",
        ] {
            for l in [Locale::ViVn, Locale::EnUs] {
                assert_eq!(typed(s, l), None, "{s} ({l:?})");
                assert_eq!(parse_input(s, &opts(l)), None, "{s} ({l:?})");
            }
        }
    }

    /// A typed amount is read by the signs of the person, whatever mark it has.
    #[test]
    fn a_mark_does_not_change_the_signs_of_a_typed_amount() {
        let read = |s: &str, l| parse_input(s, &opts(l)).map(|t| (t.value, t.format));
        let is = |n: f64, f: &str| Some((n, f.to_string()));
        assert_eq!(read("1.000.000 ₫", Locale::ViVn), is(1_000_000.0, VND));
        assert_eq!(read("5.000 ₫", Locale::ViVn), is(5000.0, VND));
        assert_eq!(read("5.000 ₫", Locale::EnUs), is(5.0, VND));
        assert_eq!(read("€1.234", Locale::EnUs), is(1.234, EUR));
        assert_eq!(read("€1.234", Locale::ViVn), is(1234.0, EUR));
        assert_eq!(read("$1,234", Locale::EnUs), is(1234.0, USD));
        assert_eq!(read("$1,234", Locale::ViVn), is(1.234, USD));
        // One clear reading only.
        assert_eq!(read("$1,234.50", Locale::ViVn), is(1234.5, USD));
        assert_eq!(read("1.234,50 €", Locale::EnUs), is(1234.5, EUR));
        assert_eq!(read("$12.5", Locale::ViVn), is(12.5, USD));
    }
}
