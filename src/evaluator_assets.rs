//! Assets that lose their value (`SYD`, `DB`, `DDB`), rates (`RATE`, `EFFECT`, `NOMINAL`, `RRI`,
//! `PDURATION`) and what is paid over several periods (`CUMIPMT`, `CUMPRINC`).
//!
//! `RATE` is searched for. It has a value only where no other rate can be one: the money changes its
//! direction once. Periods that are no whole number have no value.

use super::finance::Loan;
use super::math_fns::{is_noise, steps};
use super::{FnArg, Parser, Val};

/// Periods that are added up one by one.
const MAX_PERIODS: f64 = 100_000.0;

impl Parser<'_> {
    /// The value of one of the functions of this file, or `None` when `name` is not one.
    pub(super) fn asset_function(&mut self, name: &str, args: &[FnArg]) -> Option<Option<Val>> {
        let (least, most) = match name {
            "EFFECT" | "NOMINAL" => (2, 2),
            "RRI" | "PDURATION" => (3, 3),
            "SYD" => (4, 4),
            "DB" | "DDB" => (4, 5),
            "RATE" => (3, 6),
            "CUMIPMT" | "CUMPRINC" => (6, 6),
            _ => return None,
        };
        if !self.takes(name, args.len(), least, most) {
            return Some(None);
        }
        Some(self.asset_value(name, args))
    }

    fn asset_value(&mut self, name: &str, args: &[FnArg]) -> Option<Val> {
        let strict = matches!(name, "EFFECT" | "NOMINAL" | "CUMIPMT" | "CUMPRINC");
        let mut v = [0.0; 6];
        for (at, a) in args.iter().enumerate() {
            if strict && matches!(a, FnArg::Scalar(Val::Bool(_))) {
                return self.unknown(&format!("{name} of a logical"));
            }
            v[at] = self.one_num(Some(a))?;
            if is_noise(v[at]) {
                return self.unknown(&format!("{name}: a number that is almost 0"));
            }
        }
        let wrong =
            |p: &mut Self| p.excel_error_as("#NUM!", &format!("{name}: a number it does not take"));
        let out = match name {
            "EFFECT" | "NOMINAL" => {
                let Some(n) = steps(v[1], 1.0).map(f64::trunc) else {
                    return self.unknown(&format!("{name}: periods that are not certain"));
                };
                if v[0] <= 0.0 || n < 1.0 {
                    return wrong(self);
                }
                match name {
                    "EFFECT" => (n * (v[0] / n).ln_1p()).exp_m1(),
                    _ => n * (v[0].ln_1p() / n).exp_m1(),
                }
            }
            "RRI" => {
                let [n, now, then, ..] = v;
                if n <= 0.0 || now <= 0.0 || then < 0.0 {
                    return wrong(self);
                }
                (then / now).powf(1.0 / n) - 1.0
            }
            "PDURATION" => {
                let [rate, now, then, ..] = v;
                if rate <= 0.0 || now <= 0.0 || then <= 0.0 {
                    return wrong(self);
                }
                (then / now).ln() / rate.ln_1p()
            }
            "SYD" => {
                let [cost, salvage, life, period, ..] = v;
                if life <= 0.0 || period < 1.0 || period > life {
                    return wrong(self);
                }
                (cost - salvage) * (life - period + 1.0) * 2.0 / (life * (life + 1.0))
            }
            "DB" => return self.fixed_declining(&v, args.len()),
            "DDB" => {
                let [cost, salvage, life, period, factor, _] = v;
                let factor = if args.len() > 4 { factor } else { 2.0 };
                if cost < 0.0
                    || salvage < 0.0
                    || life <= 0.0
                    || period <= 0.0
                    || factor <= 0.0
                    || period > life
                {
                    return wrong(self);
                }
                if period.fract() != 0.0 {
                    return self.unknown("DDB: a period that is no whole number");
                }
                let left = (1.0 - factor / life).max(0.0);
                let before = cost * left.powf(period - 1.0);
                (before - (before * left).max(salvage)).max(0.0)
            }
            "RATE" => return self.rate(&v, args.len()),
            _ => {
                let [rate, n, now, first, last, kind] = v;
                if rate <= 0.0
                    || n <= 0.0
                    || now <= 0.0
                    || first < 1.0
                    || last < first
                    || last > n
                    || (kind != 0.0 && kind != 1.0)
                {
                    return wrong(self);
                }
                let broken = [n, first, last].iter().any(|x| x.fract() != 0.0);
                if broken || last - first > MAX_PERIODS {
                    return self.unknown(&format!("{name}: periods that are not certain"));
                }
                let loan = Loan { rate, kind };
                let all = (first as u64..=last as u64)
                    .map(|p| loan.interest(p as f64, n, now, 0.0))
                    .sum::<f64>();
                match name {
                    "CUMIPMT" => all,
                    _ => loan.payment(n, now, 0.0) * (last - first + 1.0) - all,
                }
            }
        };
        self.amount(name, out)
    }

    /// `DB(cost, salvage, life, period, [month])`: the rate has 3 digits.
    fn fixed_declining(&mut self, v: &[f64; 6], given: usize) -> Option<Val> {
        let [cost, salvage, life, period, month, _] = *v;
        let month = if given > 4 { month } else { 12.0 };
        let years = if month < 12.0 { life + 1.0 } else { life };
        if cost < 0.0
            || salvage < 0.0
            || life <= 0.0
            || period <= 0.0
            || !(1.0..=12.0).contains(&month)
            || period > years
        {
            return self.excel_error_as("#NUM!", "DB: a number it does not take");
        }
        let whole = [life, period, month].iter().all(|x| x.fract() == 0.0);
        if !whole || cost == 0.0 || salvage > cost || life > MAX_PERIODS {
            return self.unknown("DB: numbers that are not certain");
        }
        let rate = ((1.0 - (salvage / cost).powf(1.0 / life)) * 1000.0).round() / 1000.0;
        let first = cost * rate * month / 12.0;
        if period == 1.0 {
            return self.amount("DB", first);
        }
        // What is left before the period.
        let left = (cost - first) * (1.0 - rate).powf(period - 2.0);
        let part = match period > life {
            true => (12.0 - month) / 12.0,
            false => 1.0,
        };
        self.amount("DB", left * rate * part)
    }

    /// `RATE(nper, pmt, pv, [fv], [type], [guess])`.
    fn rate(&mut self, v: &[f64; 6], given: usize) -> Option<Val> {
        let [n, pay, now, then, kind, guess] = *v;
        if n <= 0.0 {
            return self.excel_error_as("#NUM!", "RATE: no periods");
        }
        if n.fract() != 0.0 || (kind != 0.0 && kind != 1.0) || (given > 5 && guess <= -1.0) {
            return self.unknown("RATE: numbers that are not certain");
        }
        // The money in the order of time.
        let flow = match kind == 1.0 {
            true => [now + pay, if n > 1.0 { pay } else { 0.0 }, then],
            false => [now, if n > 1.0 { pay } else { 0.0 }, pay + then],
        };
        let signs: Vec<bool> = flow
            .iter()
            .filter(|x| **x != 0.0)
            .map(|x| *x > 0.0)
            .collect();
        let changes = signs.windows(2).filter(|w| w[0] != w[1]).count();
        if changes == 0 {
            return self.excel_error_as("#NUM!", "RATE needs money that is paid and received");
        }
        if changes > 1 {
            return self.unknown("RATE: there may be several rates");
        }
        // What is left over, by the rate: at the beginning for a rate above 0, at the end for one below, so
        // that no part of it is too large. Only its sign counts.
        let over = |rate: f64| {
            let power = n * rate.ln_1p();
            let due = pay * (1.0 + rate * kind);
            match rate {
                0.0 => now + pay * n + then,
                r if r > 0.0 => now - due * (-power).exp_m1() / r + then * (-power).exp(),
                r => now * power.exp() + due * power.exp_m1() / r + then,
            }
        };
        let (mut low, mut high) = (-0.99, 10.0);
        let below = over(low) > 0.0;
        if below == (over(high) > 0.0) {
            return self.unknown("RATE: a rate that is not usual");
        }
        loop {
            let mid = low + (high - low) / 2.0;
            if mid <= low || mid >= high || high - low < 1e-16 {
                break;
            }
            match (over(mid) > 0.0) == below {
                true => low = mid,
                false => high = mid,
            }
        }
        Some(Val::Num(if high.abs() < 1e-14 { 0.0 } else { high }))
    }
}

#[cfg(test)]
#[path = "evaluator_assets_tests.rs"]
mod tests;
