//! Functions of the order of numbers in a range: `LARGE`, `SMALL`, `PERCENTILE`, `QUARTILE`, `RANK`,
//! `PERCENTRANK`, `TRIMMEAN` and their newer names.

use super::super::math_fns::is_clean;
use super::super::stats::by_size;
use super::super::Val;
use super::{Arg, Parser, Rect, MAX_RANGE_CELLS};
use crate::evaluator::decimal::same_number;

impl Parser<'_> {
    /// The numbers of a block; texts, logicals and empty cells are left out.
    pub(super) fn block_numbers(&mut self, rect: &Rect) -> Option<Vec<f64>> {
        let rows = self.live_rows(rect);
        if rows.saturating_mul(rect.cols) > MAX_RANGE_CELLS {
            return self.unknown("range too large");
        }
        let mut out = Vec::new();
        for r in 0..rows {
            for c in 0..rect.cols {
                match self.cell_in(rect, r, c) {
                    Some(Val::Num(n)) => out.push(n),
                    Some(_) => {}
                    None => {
                        // Which of several errors in a block comes first is not certain.
                        self.sure &= rect.rows == 1 || rect.cols == 1;
                        return None;
                    }
                }
            }
        }
        Some(out)
    }

    /// One of the functions of this file, with its arguments already read.
    pub(super) fn order(&mut self, name: &str, args: &[Arg]) -> Option<Val> {
        if name.starts_with("RANK") {
            return self.rank(name, args);
        }
        if name.starts_with("PERCENTRANK") {
            return self.percent_rank(name, args);
        }
        let [list, k] = args else {
            return self.unknown(&format!("{name}: wrong number of arguments"));
        };
        if matches!(list, Arg::Omitted) || matches!(k, Arg::Omitted) {
            return self.unknown(&format!("{name}: an argument is empty"));
        }
        let k = self.arg_value(k).and_then(|v| self.num(v));
        let Some(k) = k else {
            // The numbers may have an error too, that comes first.
            self.sure = false;
            return None;
        };
        let v = match list {
            Arg::Range(rect) => self.block_numbers(rect)?,
            Arg::Scalar(Val::Num(n)) => vec![*n],
            _ => return self.unknown(&format!("{name}: no range of numbers")),
        };
        match name {
            "TRIMMEAN" => self.trimmed(v, k),
            _ => self.placed(name, v, k),
        }
    }

    /// The mean of `v` without the share `part` of its numbers, half of them from each end.
    fn trimmed(&mut self, mut v: Vec<f64>, part: f64) -> Option<Val> {
        if v.is_empty() || !(0.0..=1.0).contains(&part) {
            return self.excel_error_as("#NUM!", "TRIMMEAN: no numbers, or no share of them");
        }
        if part == 1.0 {
            return self.unknown("TRIMMEAN without all the numbers");
        }
        let off = v.len() as f64 * part / 2.0;
        if off.fract() != 0.0 && (off - off.round()).abs() < 1e-9 {
            return self.unknown("TRIMMEAN: how many numbers are left out is not certain");
        }
        let off = off as usize;
        v.sort_by(by_size);
        let kept = &v[off..v.len() - off];
        Some(Val::Num(kept.iter().sum::<f64>() / kept.len() as f64))
    }

    /// `PERCENTRANK(array, x, [significance])`: the share of the numbers below `x`, cut after
    /// `significance` digits.
    fn percent_rank(&mut self, name: &str, args: &[Arg]) -> Option<Val> {
        let (Arg::Range(rect), x, digits) = (match args {
            [list, x] => (list, x, None),
            [list, x, digits] => (list, x, Some(digits)),
            _ => return self.unknown(&format!("{name}: wrong number of arguments")),
        }) else {
            return self.unknown(&format!("{name}: no range of numbers"));
        };
        if matches!(x, Arg::Omitted) {
            return self.unknown(&format!("{name}: an argument is empty"));
        }
        let x = self.arg_value(x).and_then(|v| self.num(v))?;
        let digits = match digits {
            None | Some(Arg::Omitted) => 3.0,
            Some(d) => self.arg_value(d).and_then(|v| self.num(v))?.trunc(),
        };
        if digits < 1.0 {
            return self.excel_error_as("#NUM!", &format!("{name}: no digits"));
        }
        if digits > 9.0 {
            return self.unknown(&format!("{name}: more digits than are certain"));
        }
        let mut v = self.block_numbers(rect)?;
        v.sort_by(by_size);
        let (Some(first), Some(last)) = (v.first(), v.last()) else {
            return self.excel_error_as("#NUM!", &format!("{name} of no numbers"));
        };
        if v.iter().any(|n| *n != x && same_number(*n, x)) {
            return self.unknown(&format!("{name}: a number that is nearly there"));
        }
        if x < *first || x > *last {
            return self.excel_error_as("#N/A", &format!("{name}: outside the numbers"));
        }
        if v.len() < 2 {
            return self.unknown(&format!("{name} of one number"));
        }
        let (more, of) = match name.ends_with(".EXC") {
            true => (1, v.len() + 1),
            false => (0, v.len() - 1),
        };
        let scale = 10u64.pow(digits as u32);
        let below = v.partition_point(|n| *n < x);
        let cut = if v[below] == x {
            (below + more) as u64 * scale / of as u64
        } else {
            let (a, b) = (v[below - 1], v[below]);
            if below > 1 && v[below - 2] == a {
                return self.unknown(&format!("{name}: beside a number that is there twice"));
            }
            let at = (below - 1 + more) as f64 + (x - a) / (b - a);
            let share = at * scale as f64 / of as f64;
            if share.fract() != 0.0 && (share - share.round()).abs() < 1e-6 {
                return self.unknown(&format!("{name}: the last digit is not certain"));
            }
            share as u64
        };
        Some(Val::Num(cut as f64 / scale as f64))
    }

    /// The number at a place of the order of `v`, as `name` counts places.
    pub(super) fn placed(&mut self, name: &str, mut v: Vec<f64>, k: f64) -> Option<Val> {
        let n = v.len();
        if n == 0 {
            return self.sure_error("#NUM!", &format!("{name} of no numbers"));
        }
        let none = |p: &mut Self| p.sure_error("#NUM!", &format!("{name}: no such place"));
        let at = match name {
            "LARGE" | "SMALL" => {
                if k.fract() != 0.0 {
                    return self.unknown(&format!("{name}: a place that is no whole number"));
                }
                if k < 1.0 || k > n as f64 {
                    return none(self);
                }
                match name {
                    "SMALL" => k - 1.0,
                    _ => n as f64 - k,
                }
            }
            _ => {
                let part = if name.starts_with("QUARTILE") {
                    if !is_clean(k) {
                        return self.unknown(&format!("{name}: a quarter that is not certain"));
                    }
                    k.trunc() / 4.0
                } else {
                    let near = |b: f64| k != b && same_number(k, b);
                    if near(0.0) || near(1.0) {
                        return self.unknown(&format!("{name}: a part that is not certain"));
                    }
                    k
                };
                if !(0.0..=1.0).contains(&part) {
                    return none(self);
                }
                if name.ends_with(".EXC") {
                    let at = part * (n + 1) as f64;
                    let near = |b: f64| at != b && same_number(at, b);
                    if near(1.0) || near(n as f64) {
                        return self.unknown(&format!("{name}: a part that is not certain"));
                    }
                    if at < 1.0 || at > n as f64 {
                        return none(self);
                    }
                    at - 1.0
                } else {
                    part * (n - 1) as f64
                }
            }
        };
        // Beside a place by the noise of a decimal fraction.
        let at = if same_number(at, at.round()) {
            at.round()
        } else {
            at
        };
        let low = at.floor() as usize;
        let (_, a, above) = v.select_nth_unstable_by(low, by_size);
        let a = *a;
        let part = at - at.floor();
        let out = match above.iter().copied().min_by(by_size) {
            Some(b) if part > 0.0 => a + part * (b - a),
            _ => a,
        };
        Some(Val::Num(out))
    }

    /// `RANK(number, ref, [order])`.
    fn rank(&mut self, name: &str, args: &[Arg]) -> Option<Val> {
        let (number, list, order) = match args {
            [number, list] => (number, list, None),
            [number, list, order] => (number, list, Some(order)),
            _ => return self.unknown(&format!("{name}: wrong number of arguments")),
        };
        let x = match self.arg_value(number)? {
            v @ (Val::Num(_) | Val::Text(_)) => self.num(v)?,
            _ => return self.unknown(&format!("{name}: no number")),
        };
        let up = match order {
            None | Some(Arg::Omitted) => false,
            Some(a) => {
                let v = self.arg_value(a)?;
                self.num(v)? != 0.0
            }
        };
        let rect = match list {
            // It takes cells, no array.
            Arg::Range(r) if !Self::is_scratch(r) => r,
            _ => return self.unknown(&format!("{name}: no range")),
        };
        let Some(v) = self.block_numbers(rect) else {
            // Whether an error in the list matters is not known.
            self.gap |= self.error_value;
            self.sure = false;
            return None;
        };
        let near = |y: f64| y != x && same_number(x, y);
        if v.iter().any(|y| near(*y)) {
            return self.unknown(&format!("{name}: two numbers that may be the same"));
        }
        let same = v.iter().filter(|y| **y == x).count();
        if same == 0 {
            return self.sure_error("#N/A", &format!("{name}: the number is not in the list"));
        }
        let before = v.iter().filter(|y| if up { **y < x } else { **y > x });
        let rank = (before.count() + 1) as f64;
        Some(Val::Num(match name {
            "RANK.AVG" => rank + (same - 1) as f64 / 2.0,
            _ => rank,
        }))
    }
}

#[cfg(test)]
#[path = "evaluator_order_tests.rs"]
mod tests;
