//! Functions of one number: rounding to steps (`CEILING`, `FLOOR`, `MROUND`, `TRUNC`, `EVEN`, `ODD`),
//! logarithms and signs.
//!
//! A decimal fraction is not exact in a computer: `0.3/0.1` is a little less than 3. Numbers as they
//! are typed, of at most 15 digits, are taken for what they say. A number that a calculation left
//! beside a step (`0.1+0.2` for steps of 0.1) may go either way, and has no value here.

use super::decimal::digits15;
use super::{FnArg, Parser, Val};

/// Whether a number is one of at most 15 digits, as it can be typed, or a whole one.
pub(super) fn is_clean(x: f64) -> bool {
    x.fract() == 0.0 || digits15(x) == x
}

/// What a calculation leaves of 0: `0.1+0.2-0.3`. For a spreadsheet it may be 0.
pub(super) fn is_noise(x: f64) -> bool {
    x != 0.0 && x.abs() < 1e-9 && !is_clean(x)
}

/// How many steps `x` is, a whole number where it is one. `None` when that is not certain.
pub(super) fn steps(x: f64, step: f64) -> Option<f64> {
    let q = x / step;
    let n = q.round();
    if q.abs() >= 1e13 {
        return (x % step == 0.0).then_some(n);
    }
    let off = (q - n).abs();
    if is_clean(x) && is_clean(step) {
        let same = off <= 2.0 * f64::EPSILON * n.abs();
        return Some(if same { n } else { q });
    }
    (off > 1e-12 * n.abs().max(1.0)).then_some(q)
}

/// `n` steps, without the noise of a decimal step.
fn at_step(n: f64, step: f64) -> f64 {
    match is_clean(step) {
        true => digits15(n * step),
        false => n * step,
    }
}

impl Parser<'_> {
    /// The value of one of the functions of this file, or `None` when `name` is not one.
    pub(super) fn math_function(&mut self, name: &str, args: &[FnArg]) -> Option<Option<Val>> {
        let (least, most) = match name {
            "PI" => (0, 0),
            "SIGN" | "EXP" | "LN" | "LOG10" | "EVEN" | "ODD" | "ISEVEN" | "ISODD" => (1, 1),
            "TRUNC" | "LOG" => (1, 2),
            "CEILING" | "FLOOR" | "MROUND" | "QUOTIENT" => (2, 2),
            "CEILING.MATH" | "FLOOR.MATH" => (1, 3),
            _ => return None,
        };
        if !self.takes(name, args.len(), least, most) {
            return Some(None);
        }
        // What these make of a logical is not the same for a cell and a typed one.
        let strict = matches!(name, "MROUND" | "QUOTIENT" | "ISEVEN" | "ISODD");
        if strict
            && args
                .iter()
                .any(|a| matches!(a, FnArg::Scalar(Val::Bool(_))))
        {
            return Some(self.unknown(&format!("{name} of a logical")));
        }
        Some(self.math_value(name, args))
    }

    fn math_value(&mut self, name: &str, args: &[FnArg]) -> Option<Val> {
        if name == "PI" {
            return Some(Val::Num(std::f64::consts::PI));
        }
        let x = self.one_num(args.first())?;
        let second = match args.get(1) {
            None => None,
            some => Some(self.one_num(some)?),
        };
        let unsure = |p: &mut Self| p.unknown(&format!("{name}: a number between two steps"));
        if is_noise(x) || second.is_some_and(is_noise) {
            return unsure(self);
        }
        let out = match name {
            "SIGN" if x == 0.0 => 0.0,
            "SIGN" => x.signum(),
            "EXP" => {
                let e = x.exp();
                if e.is_infinite() {
                    return self.sure_error("#NUM!", "EXP: a number too large");
                }
                e
            }
            "LN" | "LOG10" | "LOG" => {
                let base = match name {
                    "LN" => None,
                    _ => Some(second.unwrap_or(10.0)),
                };
                if x <= 0.0 || base.is_some_and(|b| b <= 0.0) {
                    return self
                        .sure_error("#NUM!", &format!("{name} of a number that is not above 0"));
                }
                match base {
                    None => x.ln(),
                    Some(1.0) => return self.excel_error("division by zero"),
                    Some(10.0) => x.log10(),
                    Some(2.0) => x.log2(),
                    Some(b) => {
                        let l = x.ln() / b.ln();
                        let n = l.round();
                        let whole = (l - n).abs() < 1e-12 && b.powf(n) == x;
                        if whole {
                            n
                        } else {
                            l
                        }
                    }
                }
            }
            "EVEN" | "ODD" => {
                let Some(n) = steps(x.abs(), 1.0).filter(|n| *n < 1e15) else {
                    return unsure(self);
                };
                let up = n.ceil();
                let even = up % 2.0 == 0.0;
                let up = if even == (name == "EVEN") {
                    up
                } else {
                    up + 1.0
                };
                match x < 0.0 {
                    true => -up,
                    false => up,
                }
            }
            "ISEVEN" | "ISODD" => {
                let Some(n) = steps(x, 1.0).filter(|n| n.abs() < 1e15) else {
                    return unsure(self);
                };
                let even = n.trunc() % 2.0 == 0.0;
                return Some(Val::Bool(even == (name == "ISEVEN")));
            }
            "TRUNC" => return self.trunc(x, second.unwrap_or(0.0).trunc()),
            "QUOTIENT" => {
                let by = second.unwrap_or(0.0);
                if by == 0.0 {
                    return self.sure_error("#DIV/0!", "division by zero");
                }
                let Some(n) = steps(x, by) else {
                    return unsure(self);
                };
                n.trunc() + 0.0
            }
            "MROUND" => return self.mround(x, second.unwrap_or(0.0)),
            _ => {
                let up = name.starts_with("CEILING");
                return match name.ends_with(".MATH") {
                    true => {
                        let step = second.unwrap_or(1.0).abs();
                        let mode = match args.get(2) {
                            None => 0.0,
                            some => self.one_num(some)?,
                        };
                        // Away from 0, for a negative number and a mode.
                        let turned = x < 0.0 && mode != 0.0;
                        self.at_step(name, x, step, up != turned)
                    }
                    false => {
                        let step = second.unwrap_or(0.0);
                        if x > 0.0 && step < 0.0 {
                            return self.sure_error("#NUM!", &format!("{name}: a step below 0"));
                        }
                        // Of two negative numbers, up is away from 0.
                        self.at_step(name, x, step.abs(), up != (x < 0.0 && step < 0.0))
                    }
                };
            }
        };
        match out.is_finite() {
            true => Some(Val::Num(out)),
            false => self.unknown(&format!("{name}: a number too large")),
        }
    }

    /// `x` at the step above it, or below.
    fn at_step(&mut self, name: &str, x: f64, step: f64, up: bool) -> Option<Val> {
        if step == 0.0 {
            return self.unknown(&format!("{name}: a step of 0"));
        }
        if x == 0.0 {
            return Some(Val::Num(0.0));
        }
        let Some(n) = steps(x, step) else {
            return self.unknown(&format!("{name}: a number between two steps"));
        };
        let n = if up { n.ceil() } else { n.floor() };
        Some(Val::Num(at_step(n, step) + 0.0))
    }

    fn trunc(&mut self, x: f64, digits: f64) -> Option<Val> {
        if digits == 0.0 {
            // What a calculation left just below a whole number may be that number.
            return match steps(x, 1.0) {
                Some(n) => Some(Val::Num(n.trunc() + 0.0)),
                None if x.abs() >= 1e13 => Some(Val::Num(x.trunc())),
                None => self.unknown("TRUNC: a number between two steps"),
            };
        }
        // Digits behind the last one a number has, and before its first.
        if x == 0.0 || digits > 15.0 - x.abs().log10().floor() {
            return Some(Val::Num(x));
        }
        if -digits > x.abs().log10().floor() + 1.0 {
            return Some(Val::Num(0.0));
        }
        let ten = 10f64.powi(digits.abs() as i32);
        let step = if digits > 0.0 {
            digits15(1.0 / ten)
        } else {
            ten
        };
        match steps(x, step) {
            Some(n) if digits > 0.0 => Some(Val::Num(n.trunc() / ten + 0.0)),
            Some(n) => Some(Val::Num(n.trunc() * ten + 0.0)),
            None => self.unknown("TRUNC: a number between two steps"),
        }
    }

    fn mround(&mut self, x: f64, step: f64) -> Option<Val> {
        if step == 0.0 {
            return self.unknown("MROUND: a step of 0");
        }
        if x == 0.0 {
            return Some(Val::Num(0.0));
        }
        if (x < 0.0) != (step < 0.0) {
            return self.sure_error("#NUM!", "MROUND: numbers of different signs");
        }
        let Some(n) = steps(x, step) else {
            return self.unknown("MROUND: a number between two steps");
        };
        let half = (n.fract().abs() - 0.5).abs();
        // Which way half a step of a decimal goes is not defined; one of whole numbers and of halves,
        // quarters and so on is exact.
        let exact = |v: f64| (v * 1024.0).fract() == 0.0 && v.abs() < 1e12;
        if half < 1e-9 && !(half == 0.0 && exact(x) && exact(step)) {
            return self.unknown("MROUND: half a step of a decimal fraction");
        }
        Some(Val::Num(at_step(n.round(), step)))
    }
}

#[cfg(test)]
#[path = "evaluator_math_fns_tests.rs"]
mod tests;
