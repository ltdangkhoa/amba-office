//! Statistics of a list (`GEOMEAN`, `HARMEAN`, `AVEDEV`, `DEVSQ`, `MODE`, `SKEW`, `KURT`, `AVERAGEA` and its like,
//! `STDEVP`, `VARP`), of two lists side by side (`CORREL`, `SLOPE`, `INTERCEPT`, `FORECAST`, `TREND` at one place, `RSQ`, `STEYX`,
//! the covariances, `SUMXMY2` and its like), and payments on their dates (`XNPV`, `XIRR`, `MIRR`).
//!
//! Without a value, as it is not certain what a spreadsheet answers: two lists of different shapes, a
//! payment or a date that is no number, and a rate of `XIRR` where there may be several.

use std::collections::HashMap;

use super::super::stats::squares;
use super::super::{numeric_text, Val};
use super::{Arg, Parser, Rect, MAX_RANGE_CELLS};

/// Of all the numbers of the arguments.
const OF_LISTS: &[&str] = &[
    "GEOMEAN",
    "HARMEAN",
    "AVEDEV",
    "DEVSQ",
    "MODE",
    "MODE.SNGL",
    "SKEW",
    "SKEW.P",
    "KURT",
    "STDEVP",
    "VARP",
    "AVERAGEA",
    "MINA",
    "MAXA",
    "STDEVA",
    "STDEVPA",
    "VARA",
    "VARPA",
];

/// Of two lists of the same shape.
const OF_PAIRS: &[&str] = &[
    "CORREL",
    "PEARSON",
    "RSQ",
    "SLOPE",
    "INTERCEPT",
    "STEYX",
    "COVAR",
    "COVARIANCE.P",
    "COVARIANCE.S",
    "SUMXMY2",
    "SUMX2MY2",
    "SUMX2PY2",
];

/// Whether each argument of a function of this file is a list.
pub(super) fn is_series(name: &str) -> bool {
    OF_LISTS.contains(&name) || OF_PAIRS.contains(&name)
}

/// The number that is there most often, the first of several; `None` when none is there twice.
pub(super) fn most_often(v: &[f64]) -> Option<f64> {
    let mut count: HashMap<u64, usize> = HashMap::new();
    for x in v {
        *count.entry((x + 0.0).to_bits()).or_default() += 1;
    }
    let most = count.values().copied().max().filter(|n| *n > 1)?;
    v.iter()
        .copied()
        .find(|x| count.get(&(x + 0.0).to_bits()) == Some(&most))
}

/// What two lists have in common: their means and the sums of squares and products around them.
struct Pairs {
    n: f64,
    mean: (f64, f64),
    squares: (f64, f64),
    products: f64,
}

impl Pairs {
    fn of(pairs: &[(f64, f64)]) -> Self {
        let n = pairs.len() as f64;
        let (a, b): (Vec<f64>, Vec<f64>) = pairs.iter().copied().unzip();
        let mean = |v: &[f64]| v.iter().sum::<f64>() / n;
        let (ma, mb) = (mean(&a), mean(&b));
        Self {
            n,
            mean: (ma, mb),
            squares: (squares(&a), squares(&b)),
            products: pairs.iter().map(|(x, y)| (x - ma) * (y - mb)).sum(),
        }
    }
}

impl Parser<'_> {
    /// One of the functions of this file, with its arguments already read.
    pub(super) fn series(&mut self, name: &str, args: &[Arg]) -> Option<Val> {
        let out = match name {
            "XNPV" | "XIRR" | "MIRR" => return self.dated(name, args),
            "FORECAST" | "FORECAST.LINEAR" => {
                let [x, ys, xs] = args else {
                    return self.unknown("FORECAST: wrong number of arguments");
                };
                if matches!(x, Arg::Omitted) {
                    return self.unknown("FORECAST: an argument is empty");
                }
                let x = self.arg_value(x).and_then(|v| self.num(v))?;
                let p = self.pairs(name, ys, xs)?;
                if p.squares.1 == 0.0 {
                    return self.excel_error_as("#DIV/0!", "FORECAST from one place");
                }
                p.mean.0 + p.products / p.squares.1 * (x - p.mean.1)
            }
            "TREND" => self.trend(args)?,
            n if OF_PAIRS.contains(&n) => {
                let [a, b] = args else {
                    return self.unknown(&format!("{name}: wrong number of arguments"));
                };
                self.of_pairs(name, a, b)?
            }
            _ => self.of_list(name, args)?,
        };
        match out.is_finite() {
            true => Some(Val::Num(out + 0.0)),
            false => self.unknown(&format!("{name}: a number too large")),
        }
    }

    /// `TREND(known_y's, known_x's, new_x)` at one place, on a line through one list of places.
    fn trend(&mut self, args: &[Arg]) -> Option<f64> {
        let [Arg::Range(ys), Arg::Range(xs), x] = args else {
            return self.unknown("TREND: arguments not understood");
        };
        if matches!(x, Arg::Omitted) || (ys.rows, ys.cols) != (xs.rows, xs.cols) {
            return self.unknown("TREND: several lists, or no new place");
        }
        let x = self.arg_value(x).and_then(|v| self.num(v))?;
        let pairs = self.number_pairs("TREND", &args[0], &args[1])?;
        if pairs.len() != ys.rows * ys.cols {
            return self.excel_error_as("#VALUE!", "TREND of a cell that is no number");
        }
        let p = Pairs::of(&pairs);
        if p.squares.1 == 0.0 {
            return self.unknown("TREND from one place");
        }
        Some(p.mean.0 + p.products / p.squares.1 * (x - p.mean.1))
    }

    /// The numbers of the arguments. With `all`, a text of a range is 0 and a logical 1 or 0.
    fn list_of(&mut self, name: &str, args: &[Arg], all: bool) -> Option<Vec<f64>> {
        let mut out = Vec::new();
        for a in args {
            match a {
                Arg::Range(rect) if !all => out.extend(self.block_numbers(rect)?),
                Arg::Range(rect) => {
                    for v in self.block_values(rect)? {
                        match v {
                            Val::Num(n) => out.push(n),
                            Val::Bool(b) => out.push(f64::from(u8::from(b))),
                            Val::Text(_) => out.push(0.0),
                            Val::Empty => {}
                        }
                    }
                }
                Arg::Scalar(Val::Num(n)) => out.push(*n),
                Arg::Scalar(Val::Bool(b)) => out.push(f64::from(u8::from(*b))),
                Arg::Scalar(Val::Text(t)) => match numeric_text(t) {
                    Some(n) => out.push(n),
                    None => return self.text_error(t, "a text where a number is needed"),
                },
                Arg::Scalar(Val::Empty) | Arg::Omitted => {
                    return self.unknown(&format!("{name} of an empty value"))
                }
            }
        }
        Some(out)
    }

    /// The values of a block, row by row.
    fn block_values(&mut self, rect: &Rect) -> Option<Vec<Val>> {
        let rows = self.live_rows(rect);
        if rows.saturating_mul(rect.cols) > MAX_RANGE_CELLS {
            return self.unknown("range too large");
        }
        let mut out = Vec::new();
        for (r, c) in (0..rows).flat_map(|r| (0..rect.cols).map(move |c| (r, c))) {
            let Some(v) = self.cell_in(rect, r, c) else {
                // Which of several errors comes first is not certain.
                self.sure = false;
                return None;
            };
            out.push(v);
        }
        Some(out)
    }

    fn of_list(&mut self, name: &str, args: &[Arg]) -> Option<f64> {
        if args.is_empty() {
            return self.unknown(&format!("{name}: wrong number of arguments"));
        }
        let all = name.ends_with('A');
        let v = self.list_of(name, args, all)?;
        let n = v.len() as f64;
        let few =
            |p: &mut Self, kind| p.excel_error_as(kind, &format!("{name} of too few numbers"));
        Some(match name {
            "MINA" => v.iter().copied().reduce(f64::min).unwrap_or(0.0),
            "MAXA" => v.iter().copied().reduce(f64::max).unwrap_or(0.0),
            "AVERAGEA" if v.is_empty() => return few(self, "#DIV/0!"),
            "AVERAGEA" => v.iter().sum::<f64>() / n,
            "STDEVP" | "VARP" | "STDEVPA" | "VARPA" | "STDEVA" | "VARA" => {
                let by = if name.contains("RP") || name.contains("VP") {
                    n
                } else {
                    n - 1.0
                };
                if by < 1.0 {
                    return few(self, "#DIV/0!");
                }
                let var = squares(&v) / by;
                match name.starts_with("STDEV") {
                    true => var.sqrt(),
                    false => var,
                }
            }
            "GEOMEAN" | "HARMEAN" => {
                if v.is_empty() || v.iter().any(|x| *x <= 0.0) {
                    return self.excel_error_as(
                        "#NUM!",
                        &format!("{name} of a number that is not above 0"),
                    );
                }
                match name {
                    "GEOMEAN" => (v.iter().map(|x| x.ln()).sum::<f64>() / n).exp(),
                    _ => n / v.iter().map(|x| x.recip()).sum::<f64>(),
                }
            }
            "AVEDEV" | "DEVSQ" => {
                if v.is_empty() {
                    return few(self, "#NUM!");
                }
                let mean = v.iter().sum::<f64>() / n;
                match name {
                    "DEVSQ" => squares(&v),
                    _ => v.iter().map(|x| (x - mean).abs()).sum::<f64>() / n,
                }
            }
            "MODE" | "MODE.SNGL" => {
                let Some(x) = most_often(&v) else {
                    return few(self, "#N/A");
                };
                x
            }
            "KURT" => {
                let sum = squares(&v);
                if v.len() < 4 || sum == 0.0 {
                    return few(self, "#DIV/0!");
                }
                let mean = v.iter().sum::<f64>() / n;
                let var = sum / (n - 1.0);
                let fourth = v.iter().map(|x| (x - mean).powi(4)).sum::<f64>() / (var * var);
                let few = (n - 2.0) * (n - 3.0);
                n * (n + 1.0) / ((n - 1.0) * few) * fourth - 3.0 * (n - 1.0).powi(2) / few
            }
            _ => {
                let sum = squares(&v);
                if v.len() < 3 || sum == 0.0 {
                    return few(self, "#DIV/0!");
                }
                let mean = v.iter().sum::<f64>() / n;
                let cubes = |s: f64| v.iter().map(|x| ((x - mean) / s).powi(3)).sum::<f64>();
                match name {
                    "SKEW" => n / ((n - 1.0) * (n - 2.0)) * cubes((sum / (n - 1.0)).sqrt()),
                    _ => cubes((sum / n).sqrt()) / n,
                }
            }
        })
    }

    /// The pairs of two lists in which both are numbers.
    fn number_pairs(&mut self, name: &str, a: &Arg, b: &Arg) -> Option<Vec<(f64, f64)>> {
        let (Arg::Range(a), Arg::Range(b)) = (a, b) else {
            return self.unknown(&format!("{name} of a value that is no range"));
        };
        if (a.rows, a.cols) != (b.rows, b.cols) {
            return match a.rows * a.cols == b.rows * b.cols {
                true => self.unknown(&format!("{name}: lists of different shapes")),
                false => {
                    self.excel_error_as("#N/A", &format!("{name}: lists of different lengths"))
                }
            };
        }
        let (x, y) = (self.block_values(a)?, self.block_values(b)?);
        let both = x.into_iter().zip(y).filter_map(|p| match p {
            (Val::Num(x), Val::Num(y)) => Some((x, y)),
            _ => None,
        });
        Some(both.collect())
    }

    fn pairs(&mut self, name: &str, a: &Arg, b: &Arg) -> Option<Pairs> {
        let pairs = self.number_pairs(name, a, b)?;
        match pairs.is_empty() {
            true => self.excel_error_as("#DIV/0!", &format!("{name} of no numbers")),
            false => Some(Pairs::of(&pairs)),
        }
    }

    fn of_pairs(&mut self, name: &str, a: &Arg, b: &Arg) -> Option<f64> {
        if name.starts_with("SUMX") {
            let pairs = self.number_pairs(name, a, b)?;
            if pairs.is_empty() {
                return self.unknown(&format!("{name} of no numbers"));
            }
            let each = |(x, y): &(f64, f64)| match name {
                "SUMXMY2" => (x - y) * (x - y),
                "SUMX2MY2" => x * x - y * y,
                _ => x * x + y * y,
            };
            return Some(pairs.iter().map(each).sum());
        }
        let p = self.pairs(name, a, b)?;
        let (ya, xb) = p.squares;
        let flat = match name {
            "CORREL" | "PEARSON" | "RSQ" => ya == 0.0 || xb == 0.0,
            // The ys come first.
            "SLOPE" | "INTERCEPT" => xb == 0.0,
            "STEYX" => xb == 0.0 || p.n < 3.0,
            "COVARIANCE.S" => p.n < 2.0,
            _ => false,
        };
        if flat {
            return self.excel_error_as("#DIV/0!", &format!("{name} of numbers that are the same"));
        }
        let r = || p.products / (ya.sqrt() * xb.sqrt());
        Some(match name {
            "CORREL" | "PEARSON" => r().clamp(-1.0, 1.0),
            "RSQ" => r().powi(2).min(1.0),
            "SLOPE" => p.products / xb,
            "INTERCEPT" => p.mean.0 - p.products / xb * p.mean.1,
            "STEYX" => ((ya - p.products * p.products / xb).max(0.0) / (p.n - 2.0)).sqrt(),
            "COVARIANCE.S" => p.products / (p.n - 1.0),
            _ => p.products / p.n,
        })
    }

    /// `XNPV(rate, values, dates)`, `XIRR(values, dates, [guess])` and
    /// `MIRR(values, finance_rate, reinvest_rate)`.
    fn dated(&mut self, name: &str, args: &[Arg]) -> Option<Val> {
        match (name, args) {
            ("MIRR", [Arg::Range(values), paid, got]) => {
                let (paid, got) = (self.rate_of(name, paid)?, self.rate_of(name, got)?);
                let v = self.block_numbers(values)?;
                let last = v.len().saturating_sub(1) as f64;
                let (mut out, mut back) = (0.0, 0.0);
                for (i, x) in v.iter().enumerate() {
                    match *x < 0.0 {
                        true => out -= x / (1.0 + paid).powf(i as f64),
                        false => back += x * (1.0 + got).powf(last - i as f64),
                    }
                }
                if out == 0.0 || back == 0.0 {
                    return self
                        .excel_error_as("#DIV/0!", "MIRR needs money that is paid and received");
                }
                Some(Val::Num((back / out).powf(1.0 / last) - 1.0))
            }
            ("XNPV", [rate, values, dates]) => {
                let rate = self.rate_of(name, rate)?;
                if rate <= 0.0 {
                    return self.unknown("XNPV at a rate that is not above 0");
                }
                let flow = self.flow(name, values, dates)?;
                let worth = flow.iter().map(|(t, v)| v / (1.0 + rate).powf(*t)).sum();
                Some(Val::Num(worth))
            }
            ("XIRR", [values, dates]) => self.xirr(values, dates),
            ("XIRR", [values, dates, guess]) => {
                if !matches!(guess, Arg::Omitted) {
                    self.rate_of(name, guess)?;
                }
                self.xirr(values, dates)
            }
            _ => self.unknown(&format!("{name}: arguments not understood")),
        }
    }

    /// A rate above -100 %.
    fn rate_of(&mut self, name: &str, a: &Arg) -> Option<f64> {
        if matches!(a, Arg::Omitted) {
            return self.unknown(&format!("{name}: an argument is empty"));
        }
        let rate = self.arg_value(a).and_then(|v| self.num(v))?;
        match rate > -1.0 {
            true => Some(rate),
            false => self.unknown(&format!("{name}: a rate that is not usual")),
        }
    }

    /// Payments with the years from the first of them.
    fn flow(&mut self, name: &str, values: &Arg, dates: &Arg) -> Option<Vec<(f64, f64)>> {
        let (Arg::Range(values), Arg::Range(dates)) = (values, dates) else {
            return self.unknown(&format!("{name} of a value that is no range"));
        };
        let (v, d) = (self.block_values(values)?, self.block_values(dates)?);
        let all: Option<Vec<(f64, f64)>> = v
            .iter()
            .zip(&d)
            .map(|p| match p {
                (Val::Num(v), Val::Num(d)) => Some((d.trunc(), *v)),
                _ => None,
            })
            .collect();
        let Some(mut all) = all.filter(|a| v.len() == d.len() && !a.is_empty()) else {
            return self.unknown(&format!("{name}: a payment or a date that is no number"));
        };
        let first = all[0].0;
        if all.iter().any(|(d, _)| *d < first) {
            return self.excel_error_as("#NUM!", &format!("{name}: a date before the first"));
        }
        for p in &mut all {
            p.0 = (p.0 - first) / 365.0;
        }
        Some(all)
    }

    fn xirr(&mut self, values: &Arg, dates: &Arg) -> Option<Val> {
        let mut flow = self.flow("XIRR", values, dates)?;
        flow.sort_by(|a, b| a.0.total_cmp(&b.0));
        // What is paid on one day counts together.
        let mut days: Vec<(f64, f64)> = Vec::new();
        for (t, v) in flow {
            match days.last_mut() {
                Some(d) if d.0 == t => d.1 += v,
                _ => days.push((t, v)),
            }
        }
        let signs: Vec<bool> = days
            .iter()
            .filter(|d| d.1 != 0.0)
            .map(|d| d.1 > 0.0)
            .collect();
        match signs.windows(2).filter(|w| w[0] != w[1]).count() {
            0 => return self.excel_error_as("#NUM!", "XIRR needs money that is paid and received"),
            1 => {}
            _ => return self.unknown("XIRR: there may be several rates"),
        }
        let worth = |rate: f64| {
            days.iter()
                .map(|(t, v)| v / (1.0 + rate).powf(*t))
                .sum::<f64>()
        };
        let (mut low, mut high) = (-0.5, 10.0);
        let below = worth(low) > 0.0;
        if below == (worth(high) > 0.0) {
            return self.unknown("XIRR: a rate that is not usual");
        }
        loop {
            let mid = low + (high - low) / 2.0;
            if mid <= low || mid >= high || high - low < 1e-16 {
                break;
            }
            match (worth(mid) > 0.0) == below {
                true => low = mid,
                false => high = mid,
            }
        }
        Some(Val::Num(if high.abs() < 1e-14 { 0.0 } else { high }))
    }
}

#[cfg(test)]
#[path = "evaluator_series_tests.rs"]
mod tests;
