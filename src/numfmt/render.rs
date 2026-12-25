//! Rendering of number and text sections.

use super::decimal::{general, Dec};
use super::parse::{Ph, Section, Tok};
use super::NumberLocale;

/// Stands in for a blank `?` placeholder inside digit cells until [`Out::push_cell`] writes
/// it as a space and records a digit-wide pad. Digit cells never hold user text.
const Q_BLANK: char = '\u{F8FF}';

/// Output under construction: the text, where a `*x` fill goes and the pads (`_x` and blank
/// `?`: char index of their U+0020 placeholder in `s` and the character whose width it takes).
#[derive(Default)]
pub(crate) struct Out {
    pub s: String,
    pub fill: Option<(usize, char)>,
    pub pads: Vec<(usize, char)>,
}

impl Out {
    /// Literal-ish tokens shared by every section kind. Returns false for other tokens.
    pub fn common(&mut self, t: &Tok) -> bool {
        match t {
            Tok::Lit(l) => self.s.push_str(l),
            Tok::Skip(c) => self.pad(*c),
            Tok::Fill(c) => {
                if self.fill.is_none() {
                    self.fill = Some((self.s.len(), *c));
                }
            }
            _ => return false,
        }
        true
    }

    /// A blank as wide as `ch`: a U+0020 placeholder and its pad.
    fn pad(&mut self, ch: char) {
        self.pads.push((self.s.chars().count(), ch));
        self.s.push(' ');
    }

    /// Appends a digit cell; a blank `?` becomes a digit-wide pad.
    fn push_cell(&mut self, cell: &str) {
        for c in cell.chars() {
            if c == Q_BLANK {
                self.pad('0');
            } else {
                self.s.push(c);
            }
        }
    }
}

/// A text section (`@` replaced by the text).
pub(crate) fn render_text(sec: &Section, text: &str) -> Out {
    let mut o = Out::default();
    for t in &sec.toks {
        if !o.common(t) {
            match t {
                Tok::At => o.s.push_str(text),
                Tok::General => o.s.push_str(text),
                _ => {}
            }
        }
    }
    o
}

/// A number section. `v` is the value to show (already made positive for a negative
/// section); `signed` puts a `-` in front of negative values.
pub(crate) fn render_number(sec: &Section, v: f64, signed: bool, loc: NumberLocale) -> Out {
    let mut o = Out::default();
    if signed && v < 0.0 {
        o.s.push('-');
    }
    let x = v.abs();
    let toks = &sec.toks;
    if let Some(e) = toks.iter().position(|t| matches!(t, Tok::Exp { .. })) {
        scientific(toks, e, x, loc, &mut o);
    } else if let Some(f) = fraction_slash(toks) {
        fraction(toks, f, x, loc, &mut o);
    } else {
        plain(toks, x, loc, &mut o);
    }
    o
}

/// Contents of the integer placeholders `int_ph` (left to right) for the integer digits
/// `digits`; the leftmost placeholder takes every extra digit.
fn fill_int(int_ph: &[Ph], digits: &str, group: Option<char>) -> Vec<String> {
    let d: Vec<char> = digits.chars().collect();
    let n = int_ph.len();
    let mut out = vec![String::new(); n];
    for (j, ph) in int_ph.iter().rev().enumerate() {
        let k = n - 1 - j; // placeholder index from the left
        let mut cell = String::new();
        let take: Vec<(usize, char)> = if k == 0 {
            // Leftmost placeholder: every remaining digit, positions j.. from the right.
            (j..d.len())
                .rev()
                .map(|p| (p, d[d.len() - 1 - p]))
                .collect()
        } else if j < d.len() {
            vec![(j, d[d.len() - 1 - j])]
        } else {
            vec![]
        };
        if take.is_empty() {
            match ph {
                Ph::Zero => {
                    cell.push('0');
                    if let Some(g) = group {
                        if j > 0 && j % 3 == 0 {
                            cell.push(g);
                        }
                    }
                }
                Ph::Q => {
                    cell.push(Q_BLANK);
                    // The place of the separator is blank too.
                    if group.is_some() && j > 0 && j % 3 == 0 {
                        cell.push(Q_BLANK);
                    }
                }
                Ph::Hash => {}
            }
        } else {
            for (p, c) in take {
                cell.push(c);
                if let Some(g) = group {
                    if p > 0 && p % 3 == 0 {
                        cell.push(g);
                    }
                }
            }
        }
        out[k] = cell;
    }
    out
}

/// Contents of the decimal placeholders: trailing zeros are dropped for `#` and shown as
/// spaces for `?`.
fn fill_frac(frac_ph: &[Ph], digits: &str) -> Vec<String> {
    let d: Vec<char> = digits.chars().collect();
    let mut out: Vec<String> = d.iter().map(|c| c.to_string()).collect();
    for (i, ph) in frac_ph.iter().enumerate().rev() {
        if d[i] != '0' || *ph == Ph::Zero {
            break;
        }
        out[i] = if *ph == Ph::Q {
            Q_BLANK.into()
        } else {
            String::new()
        };
    }
    out
}

/// Comma roles: a thousands separator, scaling (`#,##0,` = thousands), or literal text.
struct Commas {
    thousands: bool,
    scale: i32,
    /// Indices of commas that are neither (rendered as literal `,`).
    literal: Vec<usize>,
}

fn commas(toks: &[Tok], int_end: usize) -> Commas {
    let digit_at: Vec<usize> = toks
        .iter()
        .enumerate()
        .filter(|(_, t)| matches!(t, Tok::Digit(_)))
        .map(|(i, _)| i)
        .collect();
    let first = digit_at.first().copied();
    let last = digit_at.last().copied();
    let mut c = Commas {
        thousands: false,
        scale: 0,
        literal: vec![],
    };
    for (i, t) in toks.iter().enumerate() {
        if *t != Tok::Comma {
            continue;
        }
        match (first, last) {
            (Some(_), Some(l)) if i > l => {
                // After the last placeholder: scaling if only commas sit in between.
                if toks[l + 1..i].iter().all(|t| *t == Tok::Comma) {
                    c.scale += 1;
                } else {
                    c.literal.push(i);
                }
            }
            // Right before the decimal point they scale as well: `#,.#`.
            (Some(f), _)
                if i > f
                    && i < int_end
                    && toks.get(int_end) == Some(&Tok::Point)
                    && toks[i..int_end].iter().all(|t| *t == Tok::Comma) =>
            {
                c.scale += 1
            }
            (Some(f), Some(_)) if i > f && i < int_end => c.thousands = true,
            _ => c.literal.push(i),
        }
    }
    c
}

fn plain(toks: &[Tok], x: f64, loc: NumberLocale, o: &mut Out) {
    let point = toks.iter().position(|t| *t == Tok::Point);
    let int_end = point.unwrap_or(toks.len());
    let cm = commas(toks, int_end);
    let pct = toks.iter().filter(|t| **t == Tok::Percent).count() as i32;
    let int_ph: Vec<Ph> = toks[..int_end]
        .iter()
        .filter_map(|t| {
            if let Tok::Digit(p) = t {
                Some(*p)
            } else {
                None
            }
        })
        .collect();
    let frac_ph: Vec<Ph> = toks[int_end..]
        .iter()
        .filter_map(|t| {
            if let Tok::Digit(p) = t {
                Some(*p)
            } else {
                None
            }
        })
        .collect();
    let scaled = x * 100f64.powi(pct) / 1000f64.powi(cm.scale);
    let d = Dec::new(scaled).round_frac(frac_ph.len());
    let int_digits = d.int_str();
    let int_cells = fill_int(&int_ph, &int_digits, loc.group().filter(|_| cm.thousands));
    let frac_cells = fill_frac(&frac_ph, &d.frac_str(frac_ph.len()));
    let (mut ii, mut fi) = (0, 0);
    for (i, t) in toks.iter().enumerate() {
        if o.common(t) {
            continue;
        }
        match t {
            Tok::Digit(_) if i < int_end => {
                o.push_cell(&int_cells[ii]);
                ii += 1;
            }
            Tok::Digit(_) => {
                o.push_cell(&frac_cells[fi]);
                fi += 1;
            }
            Tok::Point if Some(i) == point => {
                if int_ph.is_empty() {
                    o.s.push_str(&int_digits);
                }
                o.s.push(loc.decimal());
            }
            Tok::Point => o.s.push('.'),
            Tok::Comma if cm.literal.contains(&i) => o.s.push(','),
            Tok::Percent => o.s.push('%'),
            Tok::Slash => o.s.push('/'),
            Tok::General => o.s.push_str(&general(scaled, loc.decimal())),
            _ => {}
        }
    }
}

fn scientific(toks: &[Tok], e_at: usize, x: f64, loc: NumberLocale, o: &mut Out) {
    let point = toks[..e_at].iter().position(|t| *t == Tok::Point);
    let int_end = point.unwrap_or(e_at);
    let int_ph: Vec<Ph> = toks[..int_end]
        .iter()
        .filter_map(|t| {
            if let Tok::Digit(p) = t {
                Some(*p)
            } else {
                None
            }
        })
        .collect();
    let frac_ph: Vec<Ph> = toks[int_end..e_at]
        .iter()
        .filter_map(|t| {
            if let Tok::Digit(p) = t {
                Some(*p)
            } else {
                None
            }
        })
        .collect();
    let exp_ph: Vec<Ph> = toks[e_at..]
        .iter()
        .filter_map(|t| {
            if let Tok::Digit(p) = t {
                Some(*p)
            } else {
                None
            }
        })
        .collect();
    let n_int = int_ph.len().max(1) as i32;
    let engineering = n_int > 1 && int_ph.first() == Some(&Ph::Hash);
    let step = if engineering { n_int } else { 1 };
    let dx = Dec::new(x);
    let (mant, exp) = if dx.is_zero() {
        (Dec::new(0.0), 0)
    } else {
        let e10 = dx.exponent();
        let mut exp = if engineering {
            e10.div_euclid(step) * step
        } else {
            e10 - (n_int - 1)
        };
        let mut m = Dec {
            digits: dx.digits.clone(),
            point: dx.point - exp,
        }
        .round_frac(frac_ph.len());
        let limit = if engineering { step } else { n_int };
        if m.point > limit {
            exp += step;
            m = Dec {
                digits: dx.digits.clone(),
                point: dx.point - exp,
            }
            .round_frac(frac_ph.len());
        }
        (m, exp)
    };
    let int_cells = fill_int(&int_ph, &mant.int_str(), None);
    let frac_cells = fill_frac(&frac_ph, &mant.frac_str(frac_ph.len()));
    let exp_digits = exp.unsigned_abs().to_string();
    let exp_cells = fill_int(&exp_ph, &exp_digits, None);
    let (mut ii, mut fi, mut ei) = (0, 0, 0);
    for (i, t) in toks.iter().enumerate() {
        if o.common(t) {
            continue;
        }
        match t {
            Tok::Digit(_) if i < int_end => {
                o.push_cell(&int_cells[ii]);
                ii += 1;
            }
            Tok::Digit(_) if i < e_at => {
                o.push_cell(&frac_cells[fi]);
                fi += 1;
            }
            Tok::Digit(_) => {
                o.push_cell(&exp_cells[ei]);
                ei += 1;
            }
            Tok::Point if Some(i) == point => o.s.push(loc.decimal()),
            Tok::Point => o.s.push('.'),
            Tok::Exp { plus, upper } => {
                o.s.push(if *upper { 'E' } else { 'e' });
                if exp < 0 {
                    o.s.push('-');
                } else if *plus {
                    o.s.push('+');
                }
            }
            Tok::Percent => o.s.push('%'),
            Tok::Comma => {}
            Tok::Slash => o.s.push('/'),
            _ => {}
        }
    }
}

/// Index of the fraction slash: a `/` right after a digit placeholder.
fn fraction_slash(toks: &[Tok]) -> Option<usize> {
    toks.iter()
        .enumerate()
        .position(|(i, t)| *t == Tok::Slash && i > 0 && matches!(toks[i - 1], Tok::Digit(_)))
}

/// Closest `n/d` to `f` with `d <= max_d` (smallest `d` on ties).
fn approximate(f: f64, max_d: u64) -> (u64, u64) {
    let mut best = (f.round() as u64, 1u64);
    let mut err = (f - best.0 as f64).abs();
    for d in 2..=max_d.max(1) {
        let n = (f * d as f64).round();
        let e = (f - n / d as f64).abs();
        if e < err - 1e-12 {
            best = (n as u64, d);
            err = e;
            if e < 1e-12 {
                break;
            }
        }
    }
    best
}

fn fraction(toks: &[Tok], slash: usize, x: f64, loc: NumberLocale, o: &mut Out) {
    // Numerator: the run of placeholders right before the slash.
    let mut num_start = slash;
    while num_start > 0 && matches!(toks[num_start - 1], Tok::Digit(_)) {
        num_start -= 1;
    }
    let num_ph: Vec<Ph> = toks[num_start..slash]
        .iter()
        .filter_map(|t| {
            if let Tok::Digit(p) = t {
                Some(*p)
            } else {
                None
            }
        })
        .collect();
    // Denominator: placeholders, or literal digits (a fixed denominator).
    let mut den_end = slash + 1;
    while den_end < toks.len() && matches!(toks[den_end], Tok::Digit(_)) {
        den_end += 1;
    }
    let den_ph: Vec<Ph> = toks[slash + 1..den_end]
        .iter()
        .filter_map(|t| {
            if let Tok::Digit(p) = t {
                Some(*p)
            } else {
                None
            }
        })
        .collect();
    // A fixed denominator is written as digits (`/16`, `/100`; its zeros parse as `0`).
    let mut fixed: Option<(u64, String)> = None;
    let mut fixed_end = slash + 1;
    if den_ph.is_empty() {
        let mut digits = String::new();
        let mut rest = String::new();
        let mut j = slash + 1;
        while j < toks.len() {
            match &toks[j] {
                Tok::Lit(l) => {
                    let d: String = l.chars().take_while(|c| c.is_ascii_digit()).collect();
                    if d.is_empty() {
                        break;
                    }
                    digits.push_str(&d);
                    if d.len() < l.len() {
                        rest = l[d.len()..].to_string();
                        j += 1;
                        break;
                    }
                }
                Tok::Digit(Ph::Zero) if !digits.is_empty() => digits.push('0'),
                _ => break,
            }
            j += 1;
        }
        if let Ok(d) = digits.parse::<u64>() {
            if d > 0 {
                fixed = Some((d, rest));
                fixed_end = j;
            }
        }
    }
    let int_ph: Vec<Ph> = toks[..num_start]
        .iter()
        .filter_map(|t| {
            if let Tok::Digit(p) = t {
                Some(*p)
            } else {
                None
            }
        })
        .collect();
    let has_int = !int_ph.is_empty();
    let (mut ip, f) = if has_int {
        (x.floor(), x - x.floor())
    } else {
        (0.0, x)
    };
    let (mut n, d) = match &fixed {
        Some((d, _)) => ((f * *d as f64).round() as u64, *d),
        None => approximate(f, 10u64.pow(den_ph.len().min(5) as u32) - 1),
    };
    if has_int && n == d {
        ip += 1.0;
        n = 0;
    }
    let int_str = if ip == 0.0 && (n == 0 || !has_int) {
        if n == 0 {
            "0".to_string()
        } else {
            String::new()
        }
    } else {
        Dec::new(ip).int_str()
    };
    let blank = has_int && n == 0;
    let int_cells = fill_int(&int_ph, &int_str, None);
    let num_cells = fill_int(&num_ph, &n.to_string(), None);
    // The denominator is left-aligned: padding goes to the right.
    let den_str = d.to_string();
    let den_text = {
        let mut s = den_str.clone();
        let pad = den_ph.len().saturating_sub(den_str.len());
        for p in &den_ph[den_ph.len() - pad..] {
            match p {
                Ph::Q => s.push(Q_BLANK),
                Ph::Zero => s.insert(0, '0'),
                Ph::Hash => {}
            }
        }
        s
    };
    let (mut ii, mut ni) = (0, 0);
    let mut i = 0;
    while i < toks.len() {
        let t = &toks[i];
        if let (true, Some((_, rest))) = (i == slash + 1, &fixed) {
            if blank {
                o.s.push_str(&" ".repeat(den_str.len()));
            } else {
                o.s.push_str(&den_str);
            }
            o.s.push_str(rest);
            i = fixed_end;
            continue;
        }
        if i > slash && i < den_end {
            if i == slash + 1 {
                if blank {
                    o.s.push_str(&" ".repeat(den_text.chars().count()));
                } else {
                    o.push_cell(&den_text);
                }
            }
            i += 1;
            continue;
        }
        if o.common(t) {
            i += 1;
            continue;
        }
        match t {
            Tok::Digit(_) if i < num_start => {
                o.push_cell(&int_cells[ii]);
                ii += 1;
            }
            Tok::Digit(_) if i < slash => {
                let c = &num_cells[ni];
                if blank {
                    o.s.push_str(&" ".repeat(c.chars().count().max(1)));
                } else {
                    o.push_cell(c);
                }
                ni += 1;
            }
            Tok::Slash if i == slash => o.s.push(if blank { ' ' } else { '/' }),
            Tok::Slash => o.s.push('/'),
            Tok::Point => o.s.push(loc.decimal()),
            Tok::Percent => o.s.push('%'),
            Tok::Comma => o.s.push(','),
            _ => {}
        }
        i += 1;
    }
}
