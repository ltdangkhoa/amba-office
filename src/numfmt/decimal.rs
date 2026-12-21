//! Decimal digits of a number as Excel sees them (15 significant digits, rounded half away
//! from zero on that decimal value), and Excel's `General` format.

/// A non-negative decimal: `0.d1 d2 d3 … × 10^point`, i.e. `point` digits sit before the
/// decimal point. `digits` is empty for zero.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Dec {
    pub digits: Vec<u8>,
    pub point: i32,
}

impl Dec {
    /// `|x|` at 15 significant digits (Excel never shows more), trailing zeros removed.
    pub fn new(x: f64) -> Dec {
        let x = x.abs();
        if x == 0.0 || !x.is_finite() {
            return Dec {
                digits: vec![],
                point: 0,
            };
        }
        let s = format!("{:.14e}", x);
        let (m, e) = s.split_once('e').unwrap_or((&s, "0"));
        let exp: i32 = e.parse().unwrap_or(0);
        let mut digits: Vec<u8> = m
            .bytes()
            .filter(u8::is_ascii_digit)
            .map(|b| b - b'0')
            .collect();
        while digits.last() == Some(&0) {
            digits.pop();
        }
        Dec {
            digits,
            point: exp + 1,
        }
    }

    pub fn is_zero(&self) -> bool {
        self.digits.is_empty()
    }

    /// Keeps the first `keep` digits, rounding half up.
    fn round_at(mut self, keep: i32) -> Dec {
        if keep >= self.digits.len() as i32 {
            return self;
        }
        if keep < 0 {
            return Dec {
                digits: vec![],
                point: 0,
            };
        }
        let up = self.digits[keep as usize] >= 5;
        self.digits.truncate(keep as usize);
        if up {
            let mut i = self.digits.len();
            loop {
                if i == 0 {
                    self.digits.insert(0, 1);
                    self.point += 1;
                    break;
                }
                i -= 1;
                if self.digits[i] == 9 {
                    self.digits[i] = 0;
                } else {
                    self.digits[i] += 1;
                    break;
                }
            }
        }
        while self.digits.last() == Some(&0) {
            self.digits.pop();
        }
        if self.digits.is_empty() {
            self.point = 0;
        }
        self
    }

    /// Rounded to `n` decimals.
    pub fn round_frac(self, n: usize) -> Dec {
        let keep = self.point + n as i32;
        self.round_at(keep)
    }

    /// Rounded to `n` significant digits.
    pub fn round_sig(self, n: usize) -> Dec {
        self.round_at(n as i32)
    }

    /// Digit at decimal position `i` (0 = first digit left of the point counts as `point-1`).
    fn at(&self, idx: i32) -> u8 {
        if idx < 0 || idx >= self.digits.len() as i32 {
            0
        } else {
            self.digits[idx as usize]
        }
    }

    /// Integer digits without leading zeros (`""` when the integer part is 0).
    pub fn int_str(&self) -> String {
        (0..self.point.max(0))
            .map(|i| (b'0' + self.at(i)) as char)
            .collect()
    }

    /// The first `n` decimals.
    pub fn frac_str(&self, n: usize) -> String {
        (0..n as i32)
            .map(|i| (b'0' + self.at(self.point + i)) as char)
            .collect()
    }

    /// All decimals (no trailing zeros).
    pub fn frac_all(&self) -> String {
        let n = (self.digits.len() as i32 - self.point).max(0) as usize;
        self.frac_str(n)
    }

    /// Power of ten of the first digit (`1234 → 3`, `0.05 → -2`).
    pub fn exponent(&self) -> i32 {
        self.point - 1
    }
}

/// `x` in Excel's `General` format: at most 11 characters (not counting the sign), switching
/// to scientific notation (`1.23457E+11`, `1E-10`) when the plain form does not fit.
pub(crate) fn general(x: f64, decimal: char) -> String {
    let mut out = String::new();
    general_into(x, decimal, &mut out);
    out
}

/// [`general`] appended to `out`, with the digits on the stack (find formats millions).
pub(crate) fn general_into(x: f64, decimal: char, out: &mut String) {
    if !x.is_finite() {
        out.push_str("#NUM!");
        return;
    }
    let d = Small::new(x);
    if d.n == 0 {
        out.push('0');
        return;
    }
    if x < 0.0 {
        out.push('-');
    }
    let mut r = d;
    let plain = match d.point - 1 {
        -4..=-1 => {
            r.round_frac(9);
            true
        }
        0..=9 => {
            r.round_at(10);
            true
        }
        10 => {
            r.round_frac(0);
            r.point <= 11
        }
        -9..=-5 => {
            r.round_frac(12);
            r.plain_chars() <= 11
        }
        _ => false,
    };
    if plain {
        r.push_plain(decimal, out);
    } else {
        let mut r = d;
        r.round_at(6);
        r.push_scientific(decimal, out);
    }
}

/// [`Dec`] on the stack (15 significant digits, one more for a carry), for [`general_into`].
#[derive(Clone, Copy)]
struct Small {
    d: [u8; 16],
    n: usize,
    point: i32,
}

impl Small {
    /// As [`Dec::new`].
    fn new(x: f64) -> Small {
        use std::fmt::Write as _;
        let mut z = Small {
            d: [0; 16],
            n: 0,
            point: 0,
        };
        let x = x.abs();
        if x == 0.0 || !x.is_finite() {
            return z;
        }
        let mut buf = StackText::default();
        let _ = write!(buf, "{x:.14e}");
        let text = buf.as_bytes();
        let e_at = text.iter().position(|&b| b == b'e').unwrap_or(text.len());
        for &b in &text[..e_at] {
            if b.is_ascii_digit() && z.n < 15 {
                z.d[z.n] = b - b'0';
                z.n += 1;
            }
        }
        let exp: i32 = std::str::from_utf8(text.get(e_at + 1..).unwrap_or_default())
            .ok()
            .and_then(|e| e.parse().ok())
            .unwrap_or(0);
        while z.n > 0 && z.d[z.n - 1] == 0 {
            z.n -= 1;
        }
        z.point = exp + 1;
        z
    }

    /// As [`Dec::round_at`].
    fn round_at(&mut self, keep: i32) {
        if keep >= self.n as i32 {
            return;
        }
        if keep < 0 {
            self.n = 0;
            self.point = 0;
            return;
        }
        let keep = keep as usize;
        let up = self.d[keep] >= 5;
        self.n = keep;
        if up {
            let mut i = self.n;
            loop {
                if i == 0 {
                    self.d.copy_within(0..self.n, 1);
                    self.d[0] = 1;
                    self.n += 1;
                    self.point += 1;
                    break;
                }
                i -= 1;
                if self.d[i] == 9 {
                    self.d[i] = 0;
                } else {
                    self.d[i] += 1;
                    break;
                }
            }
        }
        while self.n > 0 && self.d[self.n - 1] == 0 {
            self.n -= 1;
        }
        if self.n == 0 {
            self.point = 0;
        }
    }

    fn round_frac(&mut self, n: i32) {
        self.round_at(self.point + n);
    }

    fn at(&self, i: i32) -> u8 {
        if i < 0 || i >= self.n as i32 {
            0
        } else {
            self.d[i as usize]
        }
    }

    /// Characters of [`Small::push_plain`].
    fn plain_chars(&self) -> usize {
        let int = self.point.max(1) as usize;
        let frac = (self.n as i32 - self.point).max(0) as usize;
        int + if frac > 0 { 1 + frac } else { 0 }
    }

    /// As `plain`.
    fn push_plain(&self, decimal: char, out: &mut String) {
        if self.point <= 0 {
            out.push('0');
        }
        for i in 0..self.point.max(0) {
            out.push(char::from(b'0' + self.at(i)));
        }
        let frac = (self.n as i32 - self.point).max(0);
        if frac > 0 {
            out.push(decimal);
            for i in 0..frac {
                out.push(char::from(b'0' + self.at(self.point + i)));
            }
        }
    }

    /// As `scientific` after the rounding.
    fn push_scientific(&self, decimal: char, out: &mut String) {
        let e = self.point - 1;
        out.push(char::from(b'0' + if self.n > 0 { self.d[0] } else { 0 }));
        if self.n > 1 {
            out.push(decimal);
            for &x in &self.d[1..self.n] {
                out.push(char::from(b'0' + x));
            }
        }
        out.push('E');
        out.push(if e < 0 { '-' } else { '+' });
        let a = e.unsigned_abs();
        if a < 10 {
            out.push('0');
        }
        let mut digits = [0u8; 10];
        let mut k = 0;
        let mut v = a;
        loop {
            digits[k] = (v % 10) as u8;
            k += 1;
            v /= 10;
            if v == 0 {
                break;
            }
        }
        for &x in digits[..k].iter().rev() {
            out.push(char::from(b'0' + x));
        }
    }
}

/// A small text buffer on the stack for `{:.14e}` (at most 22 bytes for an `f64`).
#[derive(Default)]
struct StackText {
    b: [u8; 32],
    n: usize,
}

impl StackText {
    fn as_bytes(&self) -> &[u8] {
        &self.b[..self.n]
    }
}

impl std::fmt::Write for StackText {
    fn write_str(&mut self, s: &str) -> std::fmt::Result {
        let end = self.n + s.len();
        if end > self.b.len() {
            return Err(std::fmt::Error);
        }
        self.b[self.n..end].copy_from_slice(s.as_bytes());
        self.n = end;
        Ok(())
    }
}

/// `x` in `General` as Excel shows it in a cell that holds the texts `fits` accepts: the
/// 11-character form when it fits, else fewer decimals (never rounded to zero), else
/// scientific notation with fewer digits. `None` when nothing fits (the cell shows `#`s), so
/// an integer never loses digits silently.
pub(crate) fn general_fit(x: f64, decimal: char, fits: &dyn Fn(&str) -> bool) -> Option<String> {
    let full = general(x, decimal);
    if fits(&full) || !x.is_finite() {
        return Some(full);
    }
    let sign = if x < 0.0 { "-" } else { "" };
    let d = Dec::new(x);
    if !full.contains('E') {
        let shown = full.split_once(decimal).map_or(0, |(_, f)| f.len());
        for n in (0..shown).rev() {
            let r = d.clone().round_frac(n);
            if r.is_zero() {
                break;
            }
            let s = format!("{sign}{}", plain(&r, decimal));
            if fits(&s) {
                return Some(s);
            }
        }
    }
    (1..=5)
        .rev()
        .map(|sig| format!("{sign}{}", scientific(&d, sig, decimal)))
        .find(|s| fits(s))
}

fn plain(d: &Dec, decimal: char) -> String {
    let int = d.int_str();
    let int = if int.is_empty() { "0".to_string() } else { int };
    let frac = d.frac_all();
    if frac.is_empty() {
        int
    } else {
        format!("{int}{decimal}{frac}")
    }
}

/// `d` as `1.2345E+06` with at most `sig` significant digits, trailing zeros dropped.
fn scientific(d: &Dec, sig: usize, decimal: char) -> String {
    let r = d.clone().round_sig(sig);
    let e = r.exponent();
    let mut s = String::new();
    s.push((b'0' + r.digits.first().copied().unwrap_or(0)) as char);
    if r.digits.len() > 1 {
        s.push(decimal);
        for &x in &r.digits[1..] {
            s.push((b'0' + x) as char);
        }
    }
    s.push('E');
    s.push(if e < 0 { '-' } else { '+' });
    s.push_str(&format!("{:02}", e.abs()));
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `general` as it was before the stack digits (X5 P3): the reference.
    fn general_reference(x: f64, decimal: char) -> String {
        if !x.is_finite() {
            return "#NUM!".into();
        }
        let sign = if x < 0.0 { "-" } else { "" };
        let d = Dec::new(x);
        if d.is_zero() {
            return "0".into();
        }
        let body = match d.exponent() {
            -4..=-1 => Some(plain(&d.clone().round_frac(9), decimal)),
            0..=9 => Some(plain(&d.clone().round_sig(10), decimal)),
            10 => {
                let r = d.clone().round_frac(0);
                (r.point <= 11).then(|| plain(&r, decimal))
            }
            -9..=-5 => {
                let s = plain(&d.clone().round_frac(12), decimal);
                (s.chars().count() <= 11).then_some(s)
            }
            _ => None,
        };
        let body = body.unwrap_or_else(|| scientific(&d, 6, decimal));
        format!("{sign}{body}")
    }

    #[test]
    fn general_matches_the_dec_reference() {
        let mut x: u64 = 0x2545_F491_4F6C_DD1D;
        let mut next = move || {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            x
        };
        let mut values = vec![
            0.0,
            -0.0,
            1.0,
            -1.0,
            9.9999999995,
            99999.999995,
            9_999_999_999.5,
            99_999_999_999.5,
            0.00099999999995,
            0.0001,
            0.00009999999995,
            1e-9,
            9.9999999995e-10,
            1e10,
            1e11,
            12345678901.0,
            123456789012.0,
            5e-324,
            f64::MAX,
            f64::MIN_POSITIVE,
            2.675,
            0.1 + 0.2,
        ];
        for _ in 0..400_000 {
            let r = next();
            values.push(match r % 6 {
                0 => f64::from_bits(next()),
                1 => (next() % 10_000_000_000) as f64 / 10f64.powi((r % 16) as i32),
                2 => (next() % 1000) as f64 * 10f64.powi((r % 40) as i32 - 20),
                3 => -((next() % 100_000) as f64) / 7.0,
                4 => 10f64.powi((r % 30) as i32 - 15) * (1.0 - 1e-11),
                _ => (next() % 1_000_000) as f64 / 100.0,
            });
        }
        for v in values {
            if !v.is_finite() {
                continue;
            }
            for dec in ['.', ','] {
                assert_eq!(general(v, dec), general_reference(v, dec), "{v:e}");
            }
        }
    }

    #[test]
    fn dec_rounds_on_15_digits() {
        // 2.675 is 2.67499999… in binary; Excel shows 2.68.
        let d = Dec::new(2.675).round_frac(2);
        assert_eq!((d.int_str(), d.frac_str(2)), ("2".into(), "68".into()));
        let d = Dec::new(0.1 + 0.2).round_frac(20);
        assert_eq!(d.frac_all(), "3");
        let d = Dec::new(9.995).round_frac(2);
        assert_eq!((d.int_str(), d.frac_str(2)), ("10".into(), "00".into()));
        let d = Dec::new(0.004).round_frac(2);
        assert!(d.is_zero());
        let d = Dec::new(0.005).round_frac(2);
        assert_eq!(d.frac_str(2), "01");
        assert_eq!(
            Dec::new(1234567890123456789.0).int_str(),
            "1234567890123460000"
        );
    }

    #[test]
    fn general_rules() {
        let g = |x| general(x, '.');
        assert_eq!(g(0.0), "0");
        assert_eq!(g(1234.5), "1234.5");
        assert_eq!(g(-1234.5), "-1234.5");
        assert_eq!(g(123456789012.0), "1.23457E+11");
        assert_eq!(g(12345678901.0), "12345678901");
        assert_eq!(g(1.0 / 3.0), "0.333333333");
        assert_eq!(g(2.0 / 3.0), "0.666666667");
        assert_eq!(g(123.456789012345), "123.456789");
        assert_eq!(g(0.00001), "0.00001");
        assert_eq!(g(0.0000123456789), "1.23457E-05");
        assert_eq!(g(1e-10), "1E-10");
        assert_eq!(g(1e15), "1E+15");
        assert_eq!(g(0.1 + 0.2), "0.3");
        assert_eq!(general(1234.5, ','), "1234,5");
    }

    #[test]
    fn general_fits_the_width() {
        let fit = |x, n: usize| general_fit(x, '.', &|s: &str| s.chars().count() <= n);
        assert_eq!(fit(28.2119213, 8).as_deref(), Some("28.21192"));
        assert_eq!(fit(156646.7277, 6).as_deref(), Some("156647"));
        assert_eq!(fit(0.000123456789, 8).as_deref(), Some("0.000123"));
        assert_eq!(fit(123456789012.0, 8).as_deref(), Some("1.23E+11"));
        assert_eq!(fit(-28.2119213, 6).as_deref(), Some("-28.21"));
        assert_eq!(fit(9.996, 3).as_deref(), Some("10"));
        assert_eq!(fit(28.2119213, 20).as_deref(), Some("28.2119213"));
        // Integers never lose digits: scientific notation, then `#`s.
        assert_eq!(fit(1234567.0, 6).as_deref(), Some("1E+06"));
        assert_eq!(fit(1234567.0, 4), None);
        // A decimal is never rounded to zero.
        assert_eq!(fit(0.000123456789, 5).as_deref(), Some("1E-04"));
        assert_eq!(fit(0.000123456789, 4), None);
        let comma = general_fit(28.2119213, ',', &|s: &str| s.len() <= 5);
        assert_eq!(comma.as_deref(), Some("28,21"));
    }
}
