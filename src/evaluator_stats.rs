//! Statistics of a list of numbers: `MEDIAN`, the standard deviations and variances, `SUMSQ`. They take
//! the numbers of a range, and count a logical or a number in a text only where it is typed.

use super::{numeric_text, FnArg, Parser, Val};

/// Whether `name` is one of the functions of this file.
pub(super) fn is_statistic(name: &str) -> bool {
    matches!(
        name,
        "MEDIAN" | "STDEV" | "STDEV.S" | "STDEV.P" | "VAR" | "VAR.S" | "VAR.P" | "SUMSQ"
    )
}

/// The sum of the squares of the differences to the mean.
pub(super) fn squares(v: &[f64]) -> f64 {
    // The mean of equal numbers may differ from them in the last digit.
    if v.iter().all(|x| *x == v[0]) {
        return 0.0;
    }
    let n = v.len() as f64;
    let mean = v.iter().sum::<f64>() / n;
    let (sum, rest) = v.iter().fold((0.0, 0.0), |(s, r), x| {
        let d = x - mean;
        (s + d * d, r + d)
    });
    // `rest` would be 0 with an exact mean.
    sum - rest * rest / n
}

pub(super) fn by_size(a: &f64, b: &f64) -> std::cmp::Ordering {
    a.total_cmp(b)
}

impl Parser<'_> {
    /// The value of a statistic, or `None` when `name` is not one.
    pub(super) fn statistic(&mut self, name: &str, args: &[FnArg]) -> Option<Option<Val>> {
        if !is_statistic(name) {
            return None;
        }
        if !self.takes(name, args.len(), 1, 255) {
            return Some(None);
        }
        Some((|| {
            let v = self.typed_numbers(name, args)?;
            let n = v.len();
            let out = match name {
                "SUMSQ" => v.iter().map(|x| x * x).sum::<f64>() + 0.0,
                "MEDIAN" => {
                    let mut v = v;
                    if n == 0 {
                        return self.sure_error("#NUM!", "MEDIAN of no numbers");
                    }
                    let (low, mid, _) = v.select_nth_unstable_by(n / 2, by_size);
                    let mid = *mid;
                    match n % 2 {
                        1 => mid,
                        _ => {
                            let below = low.iter().copied().max_by(by_size).unwrap_or(mid);
                            below + (mid - below) / 2.0
                        }
                    }
                }
                "STDEV" | "STDEV.S" | "STDEV.P" | "VAR" | "VAR.S" | "VAR.P" => {
                    // Of all there are, or of a sample of them.
                    let by = if name.ends_with(".P") {
                        n
                    } else {
                        n.max(1) - 1
                    };
                    if by == 0 {
                        return self.sure_error("#DIV/0!", &format!("{name} of too few numbers"));
                    }
                    let var = squares(&v) / by as f64;
                    match name.starts_with("STDEV") {
                        true => var.sqrt(),
                        false => var,
                    }
                }
                _ => return None,
            };
            match out.is_finite() {
                true => Some(Val::Num(out)),
                false => self.unknown(&format!("{name}: a number too large")),
            }
        })())
    }

    fn typed_numbers(&mut self, name: &str, args: &[FnArg]) -> Option<Vec<f64>> {
        let mut out = Vec::new();
        for a in args {
            match a {
                FnArg::Range(v) => out.extend(v),
                FnArg::Scalar(Val::Num(n)) => out.push(*n),
                FnArg::Scalar(Val::Bool(b)) => out.push(f64::from(u8::from(*b))),
                FnArg::Scalar(Val::Text(t)) => match numeric_text(t) {
                    Some(n) => out.push(n),
                    None => return self.text_error(t, "a text where a number is needed"),
                },
                FnArg::Scalar(Val::Empty) => {
                    return self.unknown(&format!("{name} of an empty value"))
                }
            }
        }
        Some(out)
    }
}

#[cfg(test)]
#[path = "evaluator_stats_tests.rs"]
mod tests;
