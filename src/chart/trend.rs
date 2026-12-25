//! Trendlines and error bars of a series, for charts on category axes (x = 1, 2, 3… per
//! category) and scatter charts (x = the series' x values). The fits follow Excel's: least
//! squares on the values, on `ln y` (exponential), `ln x` (logarithmic) or both (power); R²
//! in the space the fit is made in.

use super::frame::stroke;
use super::model::*;
use super::plot::LabelJob;
use crate::display::{DisplayListBuilder, Path};

/// A fitted trendline: the curve, its R² and its equation.
#[derive(Clone, Debug, PartialEq)]
pub struct Fit {
    kind: TrendKind,
    /// Coefficients: polynomial ones lowest power first; `[a, b]` of `b·e^(a·x)`, `a·ln x + b`
    /// and `b·x^a`; the averages of a moving average (with `xs`).
    coef: Vec<f64>,
    /// x of each moving-average point.
    xs: Vec<f64>,
    /// Coefficient of determination; `None` for a moving average.
    pub r2: Option<f64>,
}

/// Solves `m · x = v` (Gaussian elimination with partial pivoting); `None` when singular.
fn solve(mut m: Vec<Vec<f64>>, mut v: Vec<f64>) -> Option<Vec<f64>> {
    let n = v.len();
    for c in 0..n {
        let p = (c..n).max_by(|a, b| m[*a][c].abs().total_cmp(&m[*b][c].abs()))?;
        if m[p][c].abs() < 1e-300 {
            return None;
        }
        m.swap(c, p);
        v.swap(c, p);
        for r in c + 1..n {
            let k = m[r][c] / m[c][c];
            for j in c..n {
                m[r][j] -= k * m[c][j];
            }
            v[r] -= k * v[c];
        }
    }
    let mut x = vec![0.0; n];
    for r in (0..n).rev() {
        let s: f64 = (r + 1..n).map(|j| m[r][j] * x[j]).sum();
        x[r] = (v[r] - s) / m[r][r];
    }
    x.iter().all(|c| c.is_finite()).then_some(x)
}

/// Least squares polynomial of `order` through `pts`, lowest power first; with `fixed`, the
/// constant term is that value.
fn poly(pts: &[(f64, f64)], order: usize, fixed: Option<f64>) -> Option<Vec<f64>> {
    let first = usize::from(fixed.is_some());
    let powers: Vec<usize> = (first..=order).collect();
    if pts.len() < powers.len() {
        return None;
    }
    let k = powers.len();
    let mut m = vec![vec![0.0; k]; k];
    let mut v = vec![0.0; k];
    for &(x, y) in pts {
        let y = y - fixed.unwrap_or(0.0);
        for (i, pi) in powers.iter().enumerate() {
            let xi = x.powi(*pi as i32);
            v[i] += xi * y;
            for (j, pj) in powers.iter().enumerate() {
                m[i][j] += xi * x.powi(*pj as i32);
            }
        }
    }
    let c = solve(m, v)?;
    Some(match fixed {
        Some(k) => std::iter::once(k).chain(c).collect(),
        None => c,
    })
}

fn r2(pts: &[(f64, f64)], f: impl Fn(f64) -> f64) -> Option<f64> {
    let n = pts.len() as f64;
    let mean = pts.iter().map(|p| p.1).sum::<f64>() / n;
    let tot: f64 = pts.iter().map(|p| (p.1 - mean).powi(2)).sum();
    let res: f64 = pts.iter().map(|p| (p.1 - f(p.0)).powi(2)).sum();
    (tot > 0.0).then_some(1.0 - res / tot)
}

fn eval_poly(c: &[f64], x: f64) -> f64 {
    c.iter().rev().fold(0.0, |acc, k| acc * x + k)
}

impl Fit {
    /// Fits `kind` to the points (x, y); `None` when the data cannot carry it (too few
    /// points, or values the fit needs positive that are not).
    pub fn new(kind: TrendKind, pts: &[(f64, f64)], intercept: Option<f64>) -> Option<Fit> {
        let pts: Vec<(f64, f64)> = pts
            .iter()
            .copied()
            .filter(|(x, y)| x.is_finite() && y.is_finite())
            .collect();
        if pts.len() < 2 {
            return None;
        }
        let fit = |coef: Vec<f64>, r2: Option<f64>| Fit {
            kind,
            coef,
            xs: Vec::new(),
            r2,
        };
        match kind {
            TrendKind::Linear | TrendKind::Polynomial(_) => {
                let order = match kind {
                    TrendKind::Polynomial(o) => o.clamp(2, 6) as usize,
                    _ => 1,
                };
                let c = poly(&pts, order, intercept)?;
                let r = r2(&pts, |x| eval_poly(&c, x));
                Some(fit(c, r))
            }
            TrendKind::Exponential => {
                if pts.iter().any(|p| p.1 <= 0.0) {
                    return None;
                }
                let t: Vec<(f64, f64)> = pts.iter().map(|&(x, y)| (x, y.ln())).collect();
                let fixed = intercept.filter(|c| *c > 0.0).map(f64::ln);
                let c = poly(&t, 1, fixed)?;
                let r = r2(&t, |x| eval_poly(&c, x));
                Some(fit(vec![c[1], c[0].exp()], r))
            }
            TrendKind::Logarithmic => {
                if pts.iter().any(|p| p.0 <= 0.0) {
                    return None;
                }
                let t: Vec<(f64, f64)> = pts.iter().map(|&(x, y)| (x.ln(), y)).collect();
                let c = poly(&t, 1, None)?;
                let r = r2(&t, |x| eval_poly(&c, x));
                Some(fit(vec![c[1], c[0]], r))
            }
            TrendKind::Power => {
                if pts.iter().any(|p| p.0 <= 0.0 || p.1 <= 0.0) {
                    return None;
                }
                let t: Vec<(f64, f64)> = pts.iter().map(|&(x, y)| (x.ln(), y.ln())).collect();
                let c = poly(&t, 1, None)?;
                let r = r2(&t, |x| eval_poly(&c, x));
                Some(fit(vec![c[1], c[0].exp()], r))
            }
            TrendKind::MovingAverage(period) => {
                let n = (period as usize).max(2);
                if pts.len() < n {
                    return None;
                }
                let mut xs = Vec::new();
                let mut coef = Vec::new();
                for w in pts.windows(n) {
                    xs.push(w[n - 1].0);
                    coef.push(w.iter().map(|p| p.1).sum::<f64>() / n as f64);
                }
                Some(Fit {
                    kind,
                    coef,
                    xs,
                    r2: None,
                })
            }
        }
    }

    /// The fit's y at `x` (not for a moving average).
    pub fn at(&self, x: f64) -> f64 {
        match self.kind {
            TrendKind::Exponential => self.coef[1] * (self.coef[0] * x).exp(),
            TrendKind::Logarithmic => self.coef[0] * x.ln() + self.coef[1],
            TrendKind::Power => self.coef[1] * x.powf(self.coef[0]),
            TrendKind::MovingAverage(_) => f64::NAN,
            _ => eval_poly(&self.coef, x),
        }
    }

    /// The points of the curve from `x0` to `x1` (the averages of a moving average).
    pub fn curve(&self, x0: f64, x1: f64) -> Vec<(f64, f64)> {
        match self.kind {
            TrendKind::MovingAverage(_) => self
                .xs
                .iter()
                .copied()
                .zip(self.coef.iter().copied())
                .collect(),
            TrendKind::Linear => vec![(x0, self.at(x0)), (x1, self.at(x1))],
            _ => {
                const STEPS: usize = 64;
                (0..=STEPS)
                    .map(|i| x0 + (x1 - x0) * i as f64 / STEPS as f64)
                    .map(|x| (x, self.at(x)))
                    .filter(|p| p.1.is_finite())
                    .collect()
            }
        }
    }

    /// The equation as Excel shows it (`y = 2x + 1`, `y = 3e^0.5x`, `y = 2ln(x) - 1`,
    /// `y = 4x^1.5`, `y = 0.5x² - 2x + 1`); `None` for a moving average.
    pub fn equation(&self) -> Option<String> {
        let n = |v: f64| num(v);
        Some(match self.kind {
            TrendKind::MovingAverage(_) => return None,
            TrendKind::Exponential => format!("y = {}e^{}x", n(self.coef[1]), n(self.coef[0])),
            TrendKind::Power => format!("y = {}x^{}", n(self.coef[1]), n(self.coef[0])),
            TrendKind::Logarithmic => {
                let b = self.coef[1];
                let tail = if num(b) == "0" {
                    String::new()
                } else {
                    signed(b)
                };
                format!("y = {}ln(x){tail}", n(self.coef[0]))
            }
            _ => {
                let mut s = String::from("y = ");
                let mut first = true;
                for (p, c) in self.coef.iter().enumerate().rev() {
                    // A term that rounds to nothing is left out (`y = 2x`, not `y = 2x + 0`).
                    if num(*c) == "0" && !(first && p == 0) {
                        continue;
                    }
                    let term = match p {
                        0 => String::new(),
                        1 => "x".into(),
                        2 => "x²".into(),
                        3 => "x³".into(),
                        _ => format!("x^{p}"),
                    };
                    if first {
                        s += &format!("{}{term}", n(*c));
                        first = false;
                    } else {
                        s += &format!("{}{term}", signed(*c));
                    }
                }
                s
            }
        })
    }
}

/// A coefficient as the label shows it: at most four decimals, no trailing zeros.
fn num(v: f64) -> String {
    let s = format!("{v:.4}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" {
        "0".into()
    } else {
        s.to_string()
    }
}

fn signed(v: f64) -> String {
    if v < 0.0 {
        format!(" - {}", num(-v))
    } else {
        format!(" + {}", num(v))
    }
}

/// The equation and the R² line of `t` over `fit`, each when shown.
pub(crate) fn label_lines(t: &Trendline, fit: &Fit) -> (Option<String>, Option<String>) {
    let eq = t.show_equation.then(|| fit.equation()).flatten();
    let r2 = t
        .show_r2
        .then_some(fit.r2)
        .flatten()
        .map(|r| format!("R² = {}", num(r)));
    (eq, r2)
}

/// Draws the trendlines of `s` over its points `pts` (x, y); `map` turns an (x, y) into page
/// coordinates. Labels go into `jobs`, at the end of the line.
pub(crate) fn trendlines(
    b: &mut DisplayListBuilder,
    s: &Series,
    pts: &[(f64, f64)],
    map: &dyn Fn(f64, f64) -> (f32, f32),
    jobs: &mut Vec<LabelJob>,
) {
    if s.trendlines.is_empty() || pts.len() < 2 {
        return;
    }
    let lo = pts.iter().map(|p| p.0).fold(f64::INFINITY, f64::min);
    let hi = pts.iter().map(|p| p.0).fold(f64::NEG_INFINITY, f64::max);
    for t in &s.trendlines {
        let Some(fit) = Fit::new(t.kind, pts, t.intercept) else {
            continue;
        };
        let mut x0 = lo - t.backward;
        // A logarithmic or power fit is not defined at or below zero.
        if matches!(t.kind, TrendKind::Logarithmic | TrendKind::Power) && x0 <= 0.0 {
            x0 = lo.min(1e-9_f64.max(lo / 100.0));
        }
        let curve = fit.curve(x0, hi + t.forward);
        let page: Vec<(f32, f32)> = curve
            .iter()
            .map(|&(x, y)| map(x, y))
            .filter(|p| p.0.is_finite() && p.1.is_finite())
            .collect();
        if let (Some(l), true) = (&t.line, page.len() > 1) {
            let mut p = Path::new().move_to(page[0].0, page[0].1);
            for q in &page[1..] {
                p = p.line_to(q.0, q.1);
            }
            b.stroke_path(p, stroke(l), l.color);
        }
        if let Some(end) = page.last() {
            // The equation above the line's end, R² below it.
            let (eq, r2) = label_lines(t, &fit);
            if let Some(text) = eq {
                jobs.push(LabelJob::at(text, t.label_style.clone(), *end, true));
            }
            if let Some(text) = r2 {
                jobs.push(LabelJob::at(text, t.label_style.clone(), *end, false));
            }
        }
    }
}

/// The (low, high) ends of the error bars of point `i` of value `v`, where `all` are the
/// series' values along the bars' direction.
pub(crate) fn error_span(e: &ErrorBars, i: usize, v: f64, all: &[f64]) -> Option<(f64, f64)> {
    let n = all.len() as f64;
    let mean = all.iter().sum::<f64>() / n.max(1.0);
    let sd = || {
        if all.len() < 2 {
            0.0
        } else {
            (all.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / (n - 1.0)).sqrt()
        }
    };
    let (centre, minus, plus) = match &e.amount {
        ErrorAmount::Fixed(d) => (v, *d, *d),
        ErrorAmount::Percent(p) => (v, (v * p / 100.0).abs(), (v * p / 100.0).abs()),
        ErrorAmount::StdDev(k) => (mean, k * sd(), k * sd()),
        ErrorAmount::StdErr => {
            let se = if all.is_empty() {
                0.0
            } else {
                (all.iter().map(|x| x * x).sum::<f64>() - n * mean * mean)
                    .max(0.0)
                    .sqrt()
                    / (n * (n - 1.0)).max(1.0).sqrt()
            };
            (v, se, se)
        }
        ErrorAmount::Custom { plus, minus } => {
            let m = minus.get(i).copied().flatten();
            let p = plus.get(i).copied().flatten();
            if m.is_none() && p.is_none() {
                return None;
            }
            (v, m.unwrap_or(0.0), p.unwrap_or(0.0))
        }
    };
    let lo = if e.ends == ErrorEnds::Plus {
        centre
    } else {
        centre - minus
    };
    let hi = if e.ends == ErrorEnds::Minus {
        centre
    } else {
        centre + plus
    };
    (lo.is_finite() && hi.is_finite()).then_some((lo, hi))
}

/// Draws the error bars of `s` over its points `pts` (point index, x, y); `map` turns (x, y)
/// into page coordinates.
pub(crate) fn error_bars(
    b: &mut DisplayListBuilder,
    s: &Series,
    pts: &[(usize, f64, f64)],
    map: &dyn Fn(f64, f64) -> (f32, f32),
) {
    const CAP: f32 = 3.0;
    for e in &s.error_bars {
        let along: Vec<f64> = pts
            .iter()
            .map(|p| if e.dir == ErrorDir::X { p.1 } else { p.2 })
            .collect();
        let mut path = Path::new();
        let mut any = false;
        for (k, &(i, x, y)) in pts.iter().enumerate() {
            let Some((lo, hi)) = error_span(e, i, along[k], &along) else {
                continue;
            };
            let (a, z) = match e.dir {
                ErrorDir::Y => (map(x, lo), map(x, hi)),
                ErrorDir::X => (map(lo, y), map(hi, y)),
            };
            if ![a.0, a.1, z.0, z.1].iter().all(|v| v.is_finite()) {
                continue;
            }
            any = true;
            path = path.move_to(a.0, a.1).line_to(z.0, z.1);
            if !e.no_end_cap {
                // Caps across the bar, at the ends it shows.
                let (dx, dy) = if (z.0 - a.0).abs() > (z.1 - a.1).abs() {
                    (0.0, CAP)
                } else {
                    (CAP, 0.0)
                };
                let centre = map(x, y);
                let ends: &[(f32, f32)] = match e.ends {
                    ErrorEnds::Both => &[a, z],
                    ErrorEnds::Plus => &[z],
                    ErrorEnds::Minus => &[a],
                };
                for &(px, py) in ends {
                    // Skip a cap that would sit on the point itself (a zero-length side).
                    if (px - centre.0).abs() < 0.01
                        && (py - centre.1).abs() < 0.01
                        && e.ends == ErrorEnds::Both
                    {
                        continue;
                    }
                    path = path.move_to(px - dx, py - dy).line_to(px + dx, py + dy);
                }
            }
        }
        if any {
            b.stroke_path(path, stroke(&e.line), e.line.color);
        }
    }
}
