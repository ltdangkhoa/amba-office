//! Functions of angles (`SIN`, `COS`, `TAN`, `ASIN`, `ACOS`, `ATAN`, `ATAN2`, `SINH`, `COSH`, `TANH`,
//! `DEGREES`, `RADIANS`), of whole numbers (`FACT`, `COMBIN`, `PERMUT`, `GCD`, `LCM`), and numbers written
//! in another way (`BASE`, `DECIMAL`, `DEC2BIN` and its like, `ROMAN`, `ARABIC`).
//!
//! Without a value, as it is not certain what a spreadsheet answers:
//!
//! - `GCD` and `LCM` of a range, and a logical in them and in `DEC2BIN` and its like;
//! - `ROMAN` in one of the shortened forms, and `ARABIC` of a text that `ROMAN` does not write;
//! - a number that a calculation left beside a whole one.

use super::math_fns::{is_noise, steps};
use super::{FnArg, Parser, Val};

/// Above this no whole number is exact.
const MAX_WHOLE: f64 = 9_007_199_254_740_992.0;

/// From here on the functions of an angle have an error.
const MAX_ANGLE: f64 = 134_217_728.0;

const ROMANS: [(u32, &str); 13] = [
    (1000, "M"),
    (900, "CM"),
    (500, "D"),
    (400, "CD"),
    (100, "C"),
    (90, "XC"),
    (50, "L"),
    (40, "XL"),
    (10, "X"),
    (9, "IX"),
    (5, "V"),
    (4, "IV"),
    (1, "I"),
];

fn roman(mut n: u32) -> String {
    let mut out = String::new();
    for (value, sign) in ROMANS {
        while n >= value {
            out.push_str(sign);
            n -= value;
        }
    }
    out
}

/// The number of a text in Roman numerals as [`roman`] writes it.
fn from_roman(text: &str) -> Option<u32> {
    let (mut rest, mut n) = (text, 0);
    for (value, sign) in ROMANS {
        while let Some(r) = rest.strip_prefix(sign) {
            n += value;
            rest = r;
        }
    }
    (rest.is_empty() && roman(n) == text).then_some(n)
}

/// A whole number in the digits of a base from 2 to 36.
fn in_base(mut n: u64, base: u32) -> String {
    let mut out = Vec::new();
    loop {
        let digit = (n % u64::from(base)) as u32;
        out.push(char::from_digit(digit, base).unwrap_or('0'));
        n /= u64::from(base);
        if n == 0 {
            break;
        }
    }
    out.iter().rev().collect::<String>().to_uppercase()
}

fn gcd(a: u64, b: u64) -> u64 {
    match b {
        0 => a,
        _ => gcd(b, a % b),
    }
}

/// `n` over `k`: in how many ways `k` of `n` can be chosen. Infinite when it is too large.
fn choose(n: f64, k: f64) -> f64 {
    let k = k.min(n - k);
    let (mut out, mut i) = (1.0, 1.0);
    while i <= k && f64::is_finite(out) {
        out = out * (n - k + i) / i;
        i += 1.0;
    }
    // Every step is a whole number, as long as it is exact.
    match out < MAX_WHOLE {
        true => out.round(),
        false => out,
    }
}

impl Parser<'_> {
    /// The value of one of the functions of this file, or `None` when `name` is not one.
    pub(super) fn number_function(&mut self, name: &str, args: &[FnArg]) -> Option<Option<Val>> {
        let (least, most) = match name {
            "SIN" | "COS" | "TAN" | "ASIN" | "ACOS" | "ATAN" | "SINH" | "COSH" | "TANH"
            | "DEGREES" | "RADIANS" | "FACT" | "ARABIC" | "BIN2DEC" | "OCT2DEC" | "HEX2DEC" => {
                (1, 1)
            }
            "ATAN2" | "COMBIN" | "PERMUT" | "DECIMAL" => (2, 2),
            "ROMAN" | "DEC2BIN" | "DEC2OCT" | "DEC2HEX" => (1, 2),
            "BASE" => (2, 3),
            "GCD" | "LCM" => (1, 255),
            _ => return None,
        };
        if !self.takes(name, args.len(), least, most) {
            return Some(None);
        }
        let strict = matches!(name, "GCD" | "LCM") || name.contains('2') && name != "ATAN2";
        let odd = |a: &FnArg| matches!(a, FnArg::Scalar(Val::Bool(_)) | FnArg::Range(_));
        if strict && args.iter().any(odd) {
            return Some(self.unknown(&format!("{name} of a logical or a range")));
        }
        Some(match name {
            "FACT" | "COMBIN" | "PERMUT" => self.count_of(name, args),
            "GCD" | "LCM" => self.divisor(name, args),
            "BASE" | "DEC2BIN" | "DEC2OCT" | "DEC2HEX" => self.written(name, args),
            "DECIMAL" | "BIN2DEC" | "OCT2DEC" | "HEX2DEC" => self.read_digits(name, args),
            "ROMAN" | "ARABIC" => self.roman_numeral(name, args),
            _ => self.angle(name, args),
        })
    }

    /// An argument without what is behind its decimal sign.
    fn whole(&mut self, name: &str, a: Option<&FnArg>) -> Option<f64> {
        let x = self.one_num(a)?;
        match steps(x, 1.0) {
            Some(n) => Some(n.trunc() + 0.0),
            None => self.unknown(&format!("{name}: a number that is almost a whole one")),
        }
    }

    fn angle(&mut self, name: &str, args: &[FnArg]) -> Option<Val> {
        let x = self.one_num(args.first())?;
        let out = match name {
            "SIN" | "COS" | "TAN" if x.abs() >= MAX_ANGLE => {
                return self.excel_error_as("#NUM!", &format!("{name}: an angle too large"));
            }
            "SIN" => x.sin(),
            "COS" => x.cos(),
            "TAN" => x.tan(),
            "ASIN" | "ACOS" if x.abs() > 1.0 => {
                if x.abs() - 1.0 < 1e-9 {
                    return self.unknown(&format!("{name}: a number that is almost 1"));
                }
                return self.sure_error("#NUM!", &format!("{name} of a number beyond 1"));
            }
            "ASIN" => x.asin(),
            "ACOS" => x.acos(),
            "ATAN" => x.atan(),
            "SINH" => x.sinh(),
            "COSH" => x.cosh(),
            "TANH" => x.tanh(),
            "DEGREES" => x.to_degrees(),
            "RADIANS" => x.to_radians(),
            _ => {
                // The x comes first.
                let y = self.one_num(args.get(1))?;
                if is_noise(x) || is_noise(y) {
                    return self.unknown("ATAN2: a number that is almost 0");
                }
                if x == 0.0 && y == 0.0 {
                    return self.sure_error("#DIV/0!", "ATAN2 of 0 and 0");
                }
                y.atan2(x)
            }
        };
        match out.is_finite() {
            true => Some(Val::Num(out + 0.0)),
            false => self.excel_error_as("#NUM!", &format!("{name}: a number too large")),
        }
    }

    fn count_of(&mut self, name: &str, args: &[FnArg]) -> Option<Val> {
        let n = self.whole(name, args.first())?;
        let out = if name == "FACT" {
            if n < 0.0 {
                return self.sure_error("#NUM!", "FACT of a number below 0");
            }
            (1..=n.min(171.0) as u32).fold(1.0, |f, i| f * f64::from(i))
        } else {
            let k = self.whole(name, args.get(1))?;
            if name == "PERMUT" && n == 0.0 {
                return self.unknown("PERMUT of 0");
            }
            if n < 0.0 || k < 0.0 || n < k {
                return self.sure_error("#NUM!", &format!("{name}: more than there are"));
            }
            if n >= MAX_WHOLE {
                return self.unknown(&format!("{name}: a number too large"));
            }
            if name == "COMBIN" {
                choose(n, k)
            } else {
                let (mut out, mut i) = (1.0, 0.0);
                while i < k && f64::is_finite(out) {
                    out *= n - i;
                    i += 1.0;
                }
                out
            }
        };
        match out.is_finite() {
            true => Some(Val::Num(out)),
            false => self.excel_error_as("#NUM!", &format!("{name}: a number too large")),
        }
    }

    fn divisor(&mut self, name: &str, args: &[FnArg]) -> Option<Val> {
        let mut out: Option<u64> = None;
        for a in args {
            let n = self.whole(name, Some(a))?;
            if n < 0.0 {
                return self.sure_error("#NUM!", &format!("{name} of a number below 0"));
            }
            if n >= MAX_WHOLE {
                return self.excel_error_as("#NUM!", &format!("{name}: a number too large"));
            }
            let n = n as u64;
            let next = match (out, name) {
                (None, _) => Some(n),
                (Some(a), "GCD") => Some(gcd(a, n)),
                (Some(a), _) if a == 0 || n == 0 => Some(0),
                (Some(a), _) => (a / gcd(a, n)).checked_mul(n),
            };
            match next.filter(|n| (*n as f64) < MAX_WHOLE) {
                Some(n) => out = Some(n),
                None => return self.unknown("LCM: a number too large"),
            }
        }
        Some(Val::Num(out.unwrap_or(0) as f64))
    }

    fn written(&mut self, name: &str, args: &[FnArg]) -> Option<Val> {
        let n = self.whole(name, args.first())?;
        if name == "BASE" {
            let base = self.whole(name, args.get(1))?;
            let least = match args.get(2) {
                None => 0.0,
                some => self.whole(name, some)?,
            };
            let fits = (0.0..MAX_WHOLE).contains(&n)
                && (2.0..=36.0).contains(&base)
                && (0.0..=255.0).contains(&least);
            if !fits {
                return self.excel_error_as("#NUM!", "BASE: a number it does not take");
            }
            let out = in_base(n as u64, base as u32);
            return Some(Val::Text(format!("{out:0>width$}", width = least as usize)));
        }
        // Ten digits, of which the first tells a number below 0.
        let (base, bits) = match name {
            "DEC2BIN" => (2, 10),
            "DEC2OCT" => (8, 30),
            _ => (16, 40),
        };
        let half = (1_u64 << (bits - 1)) as f64;
        if n < -half || n >= half {
            return self.sure_error("#NUM!", &format!("{name}: a number too large"));
        }
        let places = match args.get(1) {
            None => None,
            some => Some(self.whole(name, some)?),
        };
        if n < 0.0 {
            return Some(Val::Text(in_base((n + 2.0 * half) as u64, base)));
        }
        let out = in_base(n as u64, base);
        match places {
            None => Some(Val::Text(out)),
            Some(0.0) => self.unknown(&format!("{name}: no places")),
            Some(p) if p < out.len() as f64 || p > 10.0 => {
                self.sure_error("#NUM!", &format!("{name}: too few places, or too many"))
            }
            Some(p) => Some(Val::Text(format!("{out:0>width$}", width = p as usize))),
        }
    }

    fn read_digits(&mut self, name: &str, args: &[FnArg]) -> Option<Val> {
        let text = self.scalar_text(args.first())?;
        let base = match name {
            "BIN2DEC" => 2.0,
            "OCT2DEC" => 8.0,
            "HEX2DEC" => 16.0,
            _ => self.whole(name, args.get(1))?,
        };
        if !(2.0..=36.0).contains(&base) {
            return self.excel_error_as("#NUM!", "DECIMAL: a base it does not take");
        }
        if text.is_empty() || text.trim() != text {
            return self.unknown(&format!("{name} of an empty text or one with spaces"));
        }
        let mut n = 0.0;
        for c in text.chars() {
            let Some(d) = c.to_digit(base as u32) else {
                let why = format!("{name}: no digit of the base");
                // `0x1F` and `1Fh` are read by some.
                return match name {
                    "DECIMAL" => self.gap_error("#NUM!", &why),
                    _ => self.excel_error_as("#NUM!", &why),
                };
            };
            n = n * base + f64::from(d);
            if n >= MAX_WHOLE {
                return self.unknown(&format!("{name}: a number too large"));
            }
        }
        if name != "DECIMAL" {
            if text.len() > 10 {
                return self.excel_error_as("#NUM!", &format!("{name}: more than 10 digits"));
            }
            let all = match name {
                "BIN2DEC" => 1_u64 << 10,
                "OCT2DEC" => 1 << 30,
                _ => 1 << 40,
            } as f64;
            if n >= all / 2.0 {
                n -= all;
            }
        }
        Some(Val::Num(n))
    }

    fn roman_numeral(&mut self, name: &str, args: &[FnArg]) -> Option<Val> {
        if name == "ROMAN" {
            let classic = match args.get(1) {
                None | Some(FnArg::Scalar(Val::Bool(true))) => true,
                Some(FnArg::Scalar(Val::Num(form))) => *form == 0.0,
                _ => false,
            };
            if !classic {
                return self.unknown("ROMAN in a shortened form");
            }
            let n = self.whole(name, args.first())?;
            if !(0.0..4000.0).contains(&n) {
                return self.excel_error("ROMAN of a number that is not from 0 to 3999");
            }
            return Some(Val::Text(roman(n as u32)));
        }
        let text = self.scalar_text(args.first())?.trim().to_ascii_uppercase();
        let (sign, digits) = match text.strip_prefix('-') {
            Some(rest) => (-1.0, rest),
            None => (1.0, text.as_str()),
        };
        if digits.chars().any(|c| !"IVXLCDM".contains(c)) {
            return self.excel_error("ARABIC of a text that is no Roman number");
        }
        match from_roman(digits) {
            Some(n) => Some(Val::Num(sign * f64::from(n) + 0.0)),
            None => self.unknown("ARABIC of an unusual Roman number"),
        }
    }
}

#[cfg(test)]
#[path = "evaluator_numbers_tests.rs"]
mod tests;
