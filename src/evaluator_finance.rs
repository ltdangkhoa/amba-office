//! Loans and savings with equal payments: `PMT`, `PV`, `FV`, `NPER`, `IPMT`, `PPMT`; and `SLN`.
//!
//! Money that is received is above 0, money that is paid below. Without a value: a type that is
//! neither 0 nor 1, a rate of -100 % or less, and periods that are no whole number where one of them
//! is asked for (`IPMT`, `PPMT`).

use super::math_fns::is_noise;
use super::{FnArg, Parser, Val};

/// What does not change over the periods.
#[derive(Clone, Copy)]
pub(super) struct Loan {
    pub(super) rate: f64,
    /// 1 when a payment is made at the beginning of a period, 0 at the end.
    pub(super) kind: f64,
}

impl Loan {
    /// What 1 grows to in `n` periods, less 1.
    fn growth(self, n: f64) -> f64 {
        (n * self.rate.ln_1p()).exp_m1()
    }

    /// What a payment of 1 in each of `n` periods adds up to at the end.
    fn sum(self, n: f64) -> f64 {
        if self.rate == 0.0 {
            return n;
        }
        (1.0 + self.rate * self.kind) * self.growth(n) / self.rate
    }

    fn future(self, n: f64, pay: f64, now: f64) -> f64 {
        -(now * (1.0 + self.growth(n)) + pay * self.sum(n))
    }

    fn present(self, n: f64, pay: f64, then: f64) -> f64 {
        -(then + pay * self.sum(n)) / (1.0 + self.growth(n))
    }

    pub(super) fn payment(self, n: f64, now: f64, then: f64) -> f64 {
        -(now * (1.0 + self.growth(n)) + then) / self.sum(n)
    }

    /// The interest in the payment of a period, from 1.
    pub(super) fn interest(self, period: f64, n: f64, now: f64, then: f64) -> f64 {
        let pay = self.payment(n, now, then);
        if self.kind == 1.0 && period == 1.0 {
            return 0.0;
        }
        // Of what is owed before the payment.
        self.future(period - 1.0, pay, now) * self.rate / (1.0 + self.rate * self.kind)
    }
}

impl Parser<'_> {
    /// The value of one of the functions of this file, or `None` when `name` is not one.
    pub(super) fn finance_function(&mut self, name: &str, args: &[FnArg]) -> Option<Option<Val>> {
        let (least, most) = match name {
            "PMT" | "PV" | "FV" | "NPER" => (3, 5),
            "IPMT" | "PPMT" => (4, 6),
            "SLN" => (3, 3),
            _ => return None,
        };
        if !self.takes(name, args.len(), least, most) {
            return Some(None);
        }
        Some(self.finance_value(name, args))
    }

    fn finance_value(&mut self, name: &str, args: &[FnArg]) -> Option<Val> {
        let mut v = [0.0; 6];
        for (at, a) in args.iter().enumerate() {
            v[at] = self.one_num(Some(a))?;
        }
        if name == "SLN" {
            let [cost, salvage, life, ..] = v;
            if life == 0.0 {
                return self.excel_error("division by zero");
            }
            return self.amount(name, (cost - salvage) / life);
        }
        // The period of `IPMT` stands between the rate and the number of periods.
        let period = match name {
            "IPMT" | "PPMT" => {
                let p = v[1];
                v.copy_within(2.., 1);
                Some(p)
            }
            _ => None,
        };
        let [rate, a, b, c, kind, _] = v;
        if kind != 0.0 && kind != 1.0 {
            return self.unknown(&format!("{name}: a type that is neither 0 nor 1"));
        }
        if rate <= -1.0 || is_noise(rate) {
            return self.unknown(&format!("{name}: a rate that is not certain"));
        }
        let loan = Loan { rate, kind };
        let out = match name {
            "FV" => loan.future(a, b, c),
            "PV" => loan.present(a, b, c),
            "NPER" => {
                // a: the payment, b: now, c: then.
                if rate == 0.0 {
                    if a == 0.0 {
                        return self.unknown("NPER without a rate and a payment");
                    }
                    -(b + c) / a
                } else {
                    let each = a * (1.0 + rate * kind);
                    let grown = (each - c * rate) / (each + b * rate);
                    if grown.is_nan() || grown.is_infinite() {
                        return self.unknown("NPER: nothing to pay off");
                    }
                    if grown <= 0.0 {
                        return self.excel_error_as("#NUM!", "NPER: it is never paid off");
                    }
                    grown.ln() / rate.ln_1p()
                }
            }
            _ => {
                if a == 0.0 {
                    return self.excel_error_as("#NUM!", &format!("{name}: no periods"));
                }
                match period {
                    None => loan.payment(a, b, c),
                    Some(p) => {
                        if p < 1.0 || p > a {
                            return self
                                .excel_error_as("#NUM!", &format!("{name}: no such period"));
                        }
                        if p.fract() != 0.0 || a.fract() != 0.0 {
                            return self
                                .unknown(&format!("{name}: a period that is no whole number"));
                        }
                        let interest = loan.interest(p, a, b, c);
                        match name {
                            "IPMT" => interest,
                            _ => loan.payment(a, b, c) - interest,
                        }
                    }
                }
            }
        };
        self.amount(name, out)
    }

    pub(super) fn amount(&mut self, name: &str, out: f64) -> Option<Val> {
        match out.is_finite() {
            true => Some(Val::Num(out + 0.0)),
            false => self.unknown(&format!("{name}: a number too large")),
        }
    }
}

#[cfg(test)]
#[path = "evaluator_finance_tests.rs"]
mod tests;
