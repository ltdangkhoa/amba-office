//! Payments that differ, one for each period: `NPV` and `IRR`.
//!
//! `IRR` is searched for, and a spreadsheet may find another rate, or none. There is a value only where
//! no other rate exists (the payments change their sign once), and where the usual search from the
//! guess comes to it within the documented 20 steps.

use super::super::Val;
use super::{Arg, Parser, Rect, MAX_RANGE_CELLS};

/// The value of payments at a rate, the first one period from now or at once, and its derivative.
fn value_at(v: &[f64], rate: f64) -> (f64, f64) {
    let by = 1.0 + rate;
    let (mut sum, mut slope, mut grown) = (0.0, 0.0, 1.0);
    for (i, x) in v.iter().enumerate() {
        sum += x / grown;
        slope -= i as f64 * x / (grown * by);
        grown *= by;
    }
    (sum, slope)
}

impl Parser<'_> {
    /// The numbers of a range of payments, row by row.
    fn payments(&mut self, rect: &Rect) -> Option<Vec<f64>> {
        if self.live_rows(rect).saturating_mul(rect.cols) > MAX_RANGE_CELLS {
            return self.unknown("range too large");
        }
        let v = self.block_numbers(rect);
        if v.is_none() && self.error_value {
            // The documentation says that an error among them is left out.
            self.gap = true;
            self.sure = false;
        }
        v
    }

    /// `NPV(rate, value1, …)`.
    pub(super) fn npv(&mut self, args: &[Arg]) -> Option<Val> {
        let [rate, values @ ..] = args else {
            return self.unknown("NPV: wrong number of arguments");
        };
        if values.is_empty() || matches!(rate, Arg::Omitted) {
            return self.unknown("NPV: an argument is missing");
        }
        let rate = self.arg_value(rate)?;
        let rate = self.num(rate)?;
        if rate <= -1.0 {
            return self.unknown("NPV: a rate that is not certain");
        }
        let mut all = Vec::new();
        for a in values {
            match a {
                Arg::Range(rect) => all.extend(self.payments(rect)?),
                Arg::Scalar(Val::Num(n)) => all.push(*n),
                _ => return self.unknown("NPV: a value that is no number"),
            }
        }
        if all.is_empty() {
            return self.unknown("NPV of no numbers");
        }
        let out = value_at(&all, rate).0 / (1.0 + rate);
        match out.is_finite() {
            true => Some(Val::Num(out)),
            false => self.unknown("NPV: a number too large"),
        }
    }

    /// `IRR(values, [guess])`.
    pub(super) fn irr(&mut self, args: &[Arg]) -> Option<Val> {
        let (values, guess) = match args {
            [Arg::Range(rect)] => (rect, 0.1),
            [Arg::Range(rect), Arg::Omitted] => (rect, 0.1),
            [Arg::Range(rect), guess] => {
                let v = self.arg_value(guess)?;
                (rect, self.num(v)?)
            }
            _ => return self.unknown("IRR: arguments not understood"),
        };
        let v = self.payments(values)?;
        let signs: Vec<bool> = v.iter().filter(|x| **x != 0.0).map(|x| *x > 0.0).collect();
        let changes = signs.windows(2).filter(|w| w[0] != w[1]).count();
        if changes == 0 {
            return self.excel_error_as("#NUM!", "IRR needs money that is paid and received");
        }
        if changes > 1 {
            return self.unknown("IRR: there may be several rates");
        }
        let mut rate = guess;
        let mut found = false;
        for _ in 0..20 {
            let (sum, slope) = value_at(&v, rate);
            let next = rate - sum / slope;
            if !next.is_finite() || next <= -1.0 {
                break;
            }
            found = (next - rate).abs() <= 1e-9;
            rate = next;
            if found {
                break;
            }
        }
        match found {
            true => Some(Val::Num(rate)),
            false => self.unknown("IRR: no rate is found from the guess"),
        }
    }
}

#[cfg(test)]
#[path = "evaluator_cash_tests.rs"]
mod tests;
