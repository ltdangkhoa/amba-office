//! Numbers as the 15 digits a spreadsheet keeps of them.
//!
//! Binary arithmetic leaves a last digit that nobody typed: `1.1*1.1` is `1.2100000000000002`. It is
//! undone here, and nothing else is: any number that differs in one of its 15 digits is another number,
//! however small the difference.

/// Which way a number is rounded.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Toward {
    /// The nearest; a half goes away from zero.
    Nearest,
    /// Away from zero.
    Away,
    /// Toward zero.
    Zero,
}

/// `x` with 15 digits.
pub(crate) fn digits15(x: f64) -> f64 {
    format!("{x:.14e}").parse().unwrap_or(x)
}

/// Whether two numbers differ only by what binary arithmetic leaves behind their digits. Whole numbers
/// are exact.
pub(crate) fn same_number(a: f64, b: f64) -> bool {
    if a == b {
        return true;
    }
    let (off, size) = ((a - b).abs(), a.abs().max(b.abs()));
    // Two numbers of 15 digits are at least 1e-15 of their size apart, and those with the same 15 digits
    // at most 1e-14.
    let near = off <= 1.1e-14 * size && size.is_finite();
    near && !(a.fract() == 0.0 && b.fract() == 0.0)
        && (off <= 5e-16 * size || digits15(a) == digits15(b))
}

/// `a + b`; 0 where the two cancel but for the error of binary fractions (`0.3-0.1-0.2`), as
/// spreadsheets document it for `+` and `-`.
pub(crate) fn add(a: f64, b: f64) -> f64 {
    if a != 0.0 && same_number(a, -b) {
        0.0
    } else {
        a + b
    }
}

/// `x` rounded to `places` decimals (below 0: tens, hundreds…) by its digits.
pub(crate) fn round_to(x: f64, places: f64, toward: Toward) -> f64 {
    let places = places.trunc().clamp(-400.0, 400.0) as i32;
    if x == 0.0 || !x.is_finite() || (places >= 0 && x.fract() == 0.0) {
        // No `-0`.
        return x + 0.0;
    }
    // From 1E+15 on, a whole number may have more digits than 15.
    let text = if x.abs() < 1e15 {
        format!("{:.14e}", x.abs())
    } else {
        format!("{:e}", x.abs())
    };
    let Some((number, exponent)) = text.split_once('e') else {
        return x;
    };
    let digits: Vec<u8> = number.bytes().filter(u8::is_ascii_digit).collect();
    let keep = exponent.parse::<i32>().unwrap_or(0) + 1 + places;
    if keep > digits.len() as i32 {
        return x;
    }
    let (kept, rest) = digits.split_at(keep.max(0) as usize);
    let up = match toward {
        // The first digit cut off is the first of the number, or there is a 0 before it.
        Toward::Nearest => keep >= 0 && rest.first().is_some_and(|d| *d >= b'5'),
        Toward::Away => rest.iter().any(|d| *d != b'0'),
        Toward::Zero => false,
    };
    let whole = kept.iter().fold(0u64, |n, d| n * 10 + u64::from(d - b'0')) + u64::from(up);
    let out: f64 = format!("{whole}e{}", -places).parse().unwrap_or(x);
    if whole == 0 {
        0.0
    } else {
        out.copysign(x)
    }
}

#[cfg(test)]
#[path = "evaluator_decimal_tests.rs"]
mod tests;
