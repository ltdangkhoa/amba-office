//! Numbers in text, read with the signs of a person ([`NumberLocale`]).
//!
//! A typed text is read strictly: the decimal sign is always the decimal sign. Only where the two
//! signs give no number at all, a text that can be read in one single way with other signs (`12.5`
//! and `1,234,567` in vi-VN) is a number still, so that it does not drop out of a sum unseen.
//! `1,234` with neither sign a comma can be two numbers a factor of 1000 apart: that stays a text.
//!
//! A pasted text comes from somewhere else, so a foreign group of three (`454,800` in vi-VN) is
//! taken for thousands.
//!
//! `render-ts/src/edit/numberLocale.ts` reads typed numbers by the same rules, and both read the
//! cases of `tests/fixtures/typed_numbers.json`.

use super::currency::{split_mark, Currency};
use super::numbers::plain_sign;
use super::{NumberLocale, TypedNumber};

/// Where a text that becomes a cell's content comes from ([`super::read_input`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum InputSource {
    /// A person typed it: the signs are theirs.
    Typed,
    /// Plain text from the clipboard: the signs are theirs where that is clear, and a foreign group
    /// of three digits stands between thousands.
    Pasted,
}

/// The number `text` is, or `None`; dates and times are not looked at.
pub(super) fn read_number(text: &str, source: InputSource, n: NumberLocale) -> Option<TypedNumber> {
    let text: String = text.trim().chars().map(plain_sign).collect();
    let t = text.as_str();
    let own = || plain(t, n.decimal()).or_else(|| marked(t, |b| own_body(b, n)));
    match source {
        InputSource::Typed => own().or_else(|| {
            if one_foreign_group(t) {
                return None;
            }
            plain(t, '.').or_else(|| marked(t, |b| guessed_body(b, n)))
        }),
        InputSource::Pasted => marked(t, |b| guessed_body(b, n))
            .or_else(|| plain(t, '.'))
            .or_else(own),
    }
}

/// [`super::parse_grouped_number`].
pub(super) fn guess_grouped(text: &str, n: NumberLocale) -> Option<TypedNumber> {
    marked(text.trim(), |b| guessed_body(b, n))
}

/// Digits without groups: `12`, `-12,5`, `,5`, `1,5e3`, `12,5%`.
fn plain(t: &str, decimal: char) -> Option<TypedNumber> {
    let (body, percent) = match t.strip_suffix('%') {
        Some(b) => (b.trim_end(), true),
        None => (t, false),
    };
    let allowed = |c: char| {
        c.is_ascii_digit()
            || matches!(c, '-' | '+')
            || c == decimal
            || (!percent && matches!(c, 'e' | 'E'))
    };
    if body.is_empty() || !body.chars().all(allowed) {
        return None;
    }
    let body = body.replace(decimal, ".");
    // Not `/ 100.0`, which can miss the nearest number by one bit.
    let digits = if percent { format!("{body}e-2") } else { body };
    let value = digits.parse().ok().filter(|v: &f64| v.is_finite())?;
    let format = match (percent, digits.contains('.')) {
        (false, _) => "General",
        (true, true) => "0.00%",
        (true, false) => "0%",
    };
    Some(TypedNumber {
        value,
        format: format.into(),
    })
}

/// Whether `t` has one single sign and exactly three digits behind it, as `1,234`: it is one of two
/// numbers, and only the signs of a person say which.
fn one_foreign_group(t: &str) -> bool {
    let body = t.trim_matches(|c: char| !c.is_ascii_digit());
    ['.', ',']
        .iter()
        .any(|&c| grouped(body, c, 1) && !grouped(body, c, 2))
}

/// The digits of a number and whether they were grouped.
struct Body {
    int: String,
    frac: Option<String>,
    thousands: bool,
}

/// What stands between the marks of a number: a currency is given to a guess, which goes by it.
struct Inner<'a> {
    body: &'a str,
    paren: bool,
    currency: Option<Currency>,
}

/// A number with marks around it: parentheses or a minus for a negative one, a percent sign, a
/// currency. `read` reads what is left.
fn marked(input: &str, read: impl Fn(&Inner<'_>) -> Option<Body>) -> Option<TypedNumber> {
    let mut body = input;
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
    let Body {
        int,
        frac,
        thousands,
    } = read(&Inner {
        body,
        paren: paren.is_some(),
        currency,
    })?;
    if !digits(&int) || frac.as_deref().is_some_and(|f| !digits(f)) {
        return None;
    }
    let hundredths = if percent { "e-2" } else { "" };
    let mut value: f64 = format!("{int}.{}{hundredths}", frac.as_deref().unwrap_or("0"))
        .parse()
        .ok()
        .filter(|n: &f64| n.is_finite())?;
    if neg {
        value = -value;
    }
    let decimals = frac.map_or(0, |f| f.len()).min(15);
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

/// The body as the signs `n` read it.
fn own_body(b: &Inner<'_>, n: NumberLocale) -> Option<Body> {
    let (int, frac) = match b.body.split_once(n.decimal()) {
        Some((i, f)) => (i, Some(f.to_string())),
        None => (b.body, None),
    };
    if let Some(g) = n.group().map(plain_sign).filter(|&g| grouped(int, g, 1)) {
        return Some(Body {
            int: int.replace(g, ""),
            frac,
            thousands: true,
        });
    }
    // `(12.5)` was always a text.
    let text = b.currency.is_none() && frac.is_some() && n.decimal() == '.';
    let alone = b.paren || b.currency.is_some() || frac.is_some();
    (alone && !text && digits(int)).then(|| Body {
        int: int.to_string(),
        frac,
        thousands: false,
    })
}

/// The body by its own look, whatever the signs of the person: comma groups and two or more dot
/// groups are thousands. `n` decides one dot group and a decimal comma, as do `₫` and `€`, which
/// write numbers the European way (`.` groups, `,` decimal).
fn guessed_body(b: &Inner<'_>, n: NumberLocale) -> Option<Body> {
    let body = b.body;
    let european = b.currency.is_some_and(Currency::european);
    let dot_group = european || n.group() == Some('.');
    let comma = european || n.decimal() == ',';
    let head = |sep: char| body.split(sep).next().unwrap_or("");
    let found = |int: String, frac: Option<&str>, thousands: bool| {
        Some(Body {
            int,
            frac: frac.map(str::to_string),
            thousands,
        })
    };
    if body.contains(',') && body.contains('.') && grouped(head('.'), ',', 1) {
        // `1,234.5`
        let (i, f) = body.split_once('.')?;
        found(i.replace(',', ""), Some(f), true)
    } else if grouped(body, ',', 1) {
        found(body.replace(',', ""), None, true)
    } else if body.contains(',')
        && (grouped(head(','), '.', 2) || (comma && grouped(head(','), '.', 1)))
    {
        // `1.234.567,5`, and `1.234,5` where a comma is the decimal sign
        let (i, f) = body.split_once(',')?;
        found(i.replace('.', ""), Some(f), true)
    } else if grouped(body, '.', 2) || (dot_group && grouped(body, '.', 1)) {
        found(body.replace('.', ""), None, true)
    } else if let Some((i, f)) = body
        .split_once(',')
        .filter(|(i, f)| comma && digits(i) && digits(f) && (i == &"0" || !i.starts_with('0')))
    {
        found(i.to_string(), Some(f), false)
    } else if b.paren && digits(body) {
        found(body.to_string(), None, false)
    } else {
        let (i, f) = b.currency.and(plain_amount(body, comma))?;
        found(i.to_string(), f, false)
    }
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

pub(super) fn digits(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}
