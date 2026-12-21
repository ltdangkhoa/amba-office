//! Automatic value axis scales, after Excel's rules.

use serde::Serialize;

/// A value axis scale: its ends and the step between major ticks.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Scale {
    /// Lowest value shown.
    pub min: f64,
    /// Highest value shown.
    pub max: f64,
    /// Step between major ticks (and gridlines).
    pub major: f64,
}

impl Scale {
    /// The tick values from `min` to `max`, rounded so they print cleanly.
    pub fn ticks(&self) -> Vec<f64> {
        let n = ((self.max - self.min) / self.major + 1e-9).floor() as usize;
        (0..=n.min(1000))
            .map(|i| clean(self.min + i as f64 * self.major))
            .collect()
    }

    /// Where `v` falls between `min` (0) and `max` (1).
    pub fn frac(&self, v: f64) -> f64 {
        if self.max > self.min {
            (v - self.min) / (self.max - self.min)
        } else {
            0.0
        }
    }

    /// `v` clamped into the scale.
    pub fn clamp(&self, v: f64) -> f64 {
        v.clamp(self.min.min(self.max), self.max.max(self.min))
    }
}

/// The scale of a logarithmic axis, in exponents of `base`: from the power at or below the
/// smallest positive value `lo` to the power at or above `hi`, one major step per power, as
/// Excel draws it. Fixed ends are values (taken to their exponents); a fixed major unit is a
/// factor (`100` on a base-10 axis steps two powers).
pub(crate) fn log_scale(
    lo: f64,
    hi: f64,
    base: f64,
    fixed_min: Option<f64>,
    fixed_max: Option<f64>,
    fixed_major: Option<f64>,
) -> Scale {
    let e = |v: f64| v.ln() / base.ln();
    let (lo, hi) = if lo.is_finite() && hi.is_finite() && lo > 0.0 && hi >= lo {
        (lo, hi)
    } else {
        (1.0, base)
    };
    let mut min = fixed_min
        .filter(|m| *m > 0.0)
        .map(e)
        .unwrap_or_else(|| (e(lo) + 1e-9).floor());
    let mut max = fixed_max
        .filter(|m| *m > 0.0)
        .map(e)
        .unwrap_or_else(|| (e(hi) - 1e-9).ceil());
    min = clean(min);
    max = clean(max);
    if max <= min {
        max = min + 1.0;
    }
    let major = fixed_major
        .filter(|u| *u > 1.0 && u.is_finite())
        .map(|u| e(u).round().max(1.0))
        .unwrap_or(1.0);
    Scale { min, max, major }
}

/// Rounds away binary noise (`0.30000000000000004` → `0.3`).
pub(crate) fn clean(v: f64) -> f64 {
    if v == 0.0 || !v.is_finite() {
        return 0.0;
    }
    format!("{v:.12e}").parse().unwrap_or(v)
}

/// A "nice" major unit for a span: 1, 2 or 5 times a power of ten, giving about 5 to 10
/// intervals.
pub fn nice_unit(span: f64) -> f64 {
    if !(span.is_finite() && span > 0.0) {
        return 1.0;
    }
    let p = 10f64.powf(span.log10().floor());
    let s = span / p;
    // A span of exactly a power of ten (a 100 % axis) takes ten steps, as in Excel.
    clean(if s <= 1.0 + 1e-9 {
        0.1 * p
    } else if s <= 2.0 {
        0.2 * p
    } else if s <= 5.0 {
        0.5 * p
    } else {
        p
    })
}

/// The automatic scale of data from `lo` to `hi`, with the axis' fixed minimum, maximum and
/// major unit where the file sets them.
///
/// As in Excel: an axis over positive data starts at zero unless the data spread is less than
/// a sixth of the maximum (mirrored for negative data); otherwise the ends extend by 5 % of
/// the span and round out to the major unit; the unit is 1, 2 or 5 times a power of ten.
pub fn nice_scale(
    lo: f64,
    hi: f64,
    fixed_min: Option<f64>,
    fixed_max: Option<f64>,
    fixed_major: Option<f64>,
) -> Scale {
    let (mut lo, mut hi) = if lo.is_finite() && hi.is_finite() && lo <= hi {
        (lo, hi)
    } else {
        (0.0, 1.0)
    };
    if let Some(m) = fixed_min {
        lo = lo.max(m);
        hi = hi.max(m);
    }
    if let Some(m) = fixed_max {
        hi = hi.min(m);
        lo = lo.min(m);
    }
    if lo == hi {
        if lo > 0.0 {
            lo = 0.0;
        } else if lo < 0.0 {
            hi = 0.0;
        } else {
            hi = 1.0;
        }
    }
    let span = hi - lo;
    let zero_low = lo >= 0.0 && (hi <= 0.0 || span / hi >= 1.0 / 6.0);
    let zero_high = hi <= 0.0 && (lo >= 0.0 || span / -lo >= 1.0 / 6.0);
    let ext_lo = match fixed_min {
        Some(m) => m,
        None if zero_low => 0.0,
        None => lo - 0.05 * span,
    };
    let ext_hi = match fixed_max {
        Some(m) => m,
        None if zero_high => 0.0,
        None => hi + 0.05 * (hi - ext_lo.min(lo)),
    };
    let mut major = fixed_major
        .filter(|u| u.is_finite() && *u > 0.0)
        .unwrap_or_else(|| nice_unit(ext_hi - ext_lo));
    let min = fixed_min.unwrap_or_else(|| {
        if zero_low {
            0.0
        } else {
            clean((ext_lo / major).floor() * major)
        }
    });
    let mut max = fixed_max.unwrap_or_else(|| {
        if zero_high {
            0.0
        } else {
            clean((ext_hi / major).ceil() * major)
        }
    });
    if max <= min {
        max = min + major;
    }
    if (max - min) / major > 1000.0 {
        major = nice_unit((max - min) / 10.0);
    }
    Scale { min, max, major }
}
