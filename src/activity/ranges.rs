//! Normalised A1 rectangles for activity targets: parse, print, compress cell sets, bounding
//! boxes and row/column shifts. Everything is 1-based and inclusive.

use crate::a1::{col_idx_to_letters, col_letters_to_idx, EXCEL_MAX_COL, EXCEL_MAX_ROW};

pub(crate) const MAX_ROW: u32 = EXCEL_MAX_ROW as u32;
pub(crate) const MAX_COL: u32 = EXCEL_MAX_COL as u32;

/// A rectangle of cells, 1-based, inclusive. Whole columns span rows `1..=MAX_ROW`, whole
/// rows span columns `1..=MAX_COL`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Rect {
    pub r1: u32,
    pub c1: u32,
    pub r2: u32,
    pub c2: u32,
}

/// Which axis a shift moves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Axis {
    Row,
    Col,
}

impl Rect {
    pub fn new(r1: u32, c1: u32, r2: u32, c2: u32) -> Self {
        Rect {
            r1: r1.min(r2),
            c1: c1.min(c2),
            r2: r1.max(r2),
            c2: c1.max(c2),
        }
    }

    pub fn rows(r1: u32, r2: u32) -> Self {
        Rect::new(r1, 1, r2, MAX_COL)
    }

    pub fn cols(c1: u32, c2: u32) -> Self {
        Rect::new(1, c1, MAX_ROW, c2)
    }

    fn whole_cols(&self) -> bool {
        self.r1 == 1 && self.r2 == MAX_ROW
    }

    fn whole_rows(&self) -> bool {
        self.c1 == 1 && self.c2 == MAX_COL
    }

    /// Normalised A1: `B5`, `B5:D40`, `C:E`, `5:9`.
    pub fn a1(&self) -> String {
        let col = |c: u32| col_idx_to_letters(c as usize);
        if self.whole_cols() && !self.whole_rows() {
            return format!("{}:{}", col(self.c1), col(self.c2));
        }
        if self.whole_rows() {
            return format!("{}:{}", self.r1, self.r2);
        }
        let tl = format!("{}{}", col(self.c1), self.r1);
        if self.r1 == self.r2 && self.c1 == self.c2 {
            tl
        } else {
            format!("{tl}:{}{}", col(self.c2), self.r2)
        }
    }

    /// The rectangle after inserting (`insert`) or deleting `n` rows/columns at 1-based
    /// `at`; `None` when it is deleted entirely. Ranges spanning the insert point grow.
    pub fn shift(self, axis: Axis, at: u32, n: u32, insert: bool) -> Option<Rect> {
        let (lo, hi, full) = match axis {
            Axis::Row => (self.r1, self.r2, self.whole_cols()),
            Axis::Col => (self.c1, self.c2, self.whole_rows()),
        };
        if full || n == 0 {
            return Some(self);
        }
        let max = if axis == Axis::Row { MAX_ROW } else { MAX_COL };
        let (lo, hi) = if insert {
            let mv = |v: u32| if v >= at { (v + n).min(max) } else { v };
            (mv(lo), mv(hi))
        } else {
            let end = at.saturating_add(n); // first index after the deleted band
            let new_lo = if lo < at {
                lo
            } else if lo >= end {
                lo - n
            } else {
                at
            };
            let new_hi = if hi < at {
                hi
            } else if hi >= end {
                hi - n
            } else {
                at.saturating_sub(1)
            };
            if new_hi < new_lo || new_hi == 0 {
                return None;
            }
            (new_lo, new_hi)
        };
        Some(match axis {
            Axis::Row => Rect {
                r1: lo,
                r2: hi,
                ..self
            },
            Axis::Col => Rect {
                c1: lo,
                c2: hi,
                ..self
            },
        })
    }
}

fn col_part(s: &str) -> Option<u32> {
    let s = s.trim_start_matches('$');
    if s.is_empty() || s.len() > 3 || !s.bytes().all(|b| b.is_ascii_alphabetic()) {
        return None;
    }
    let c = col_letters_to_idx(s) as u32;
    (1..=MAX_COL).contains(&c).then_some(c)
}

fn row_part(s: &str) -> Option<u32> {
    let s = s.trim_start_matches('$');
    if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let r: u32 = s.parse().ok()?;
    (1..=MAX_ROW).contains(&r).then_some(r)
}

/// A cell `B5` / `$b$5` as (row, col).
pub(crate) fn cell(s: &str) -> Option<(u32, u32)> {
    let t = s.trim().replace('$', "");
    let split = t.find(|c: char| c.is_ascii_digit())?;
    Some((row_part(&t[split..])?, col_part(&t[..split])?))
}

/// One A1 range without a sheet prefix: `B5`, `B5:D40`, `C:C`, `C:E`, `5:5`; corners in
/// any order, `$` and case ignored.
pub(crate) fn parse(s: &str) -> Option<Rect> {
    let s = s.trim();
    let (a, b) = s.split_once(':').unwrap_or((s, s));
    if let (Some(a), Some(b)) = (cell(a), cell(b)) {
        return Some(Rect::new(a.0, a.1, b.0, b.1));
    }
    if let (Some(a), Some(b)) = (col_part(a.trim()), col_part(b.trim())) {
        if s.contains(':') {
            return Some(Rect::cols(a, b));
        }
    }
    if let (Some(a), Some(b)) = (row_part(a.trim()), row_part(b.trim())) {
        if s.contains(':') {
            return Some(Rect::rows(a, b));
        }
    }
    None
}

/// Space- or comma-separated ranges (conditional formats, validations); unreadable parts
/// are skipped.
pub(crate) fn parse_list(s: &str) -> Vec<Rect> {
    s.split([' ', ',', ';'])
        .filter(|p| !p.is_empty())
        .filter_map(parse)
        .collect()
}

/// Normalised A1 of every readable range in `s`.
pub(crate) fn normalize_list(s: &str) -> Vec<String> {
    parse_list(s).iter().map(Rect::a1).collect()
}

/// The bounding box of rectangles.
pub(crate) fn bbox(rs: &[Rect]) -> Option<Rect> {
    rs.iter().copied().reduce(|a, b| Rect {
        r1: a.r1.min(b.r1),
        c1: a.c1.min(b.c1),
        r2: a.r2.max(b.r2),
        c2: a.c2.max(b.c2),
    })
}

/// The bounding box of A1 strings, as a one-item list (empty when none is readable).
pub(crate) fn bbox_strings(rs: &[String]) -> Vec<String> {
    let parsed: Vec<Rect> = rs.iter().filter_map(|r| parse(r)).collect();
    bbox(&parsed).map(|r| vec![r.a1()]).unwrap_or_default()
}

/// Rectangles covering a set of cells exactly: runs of adjacent columns per row, then runs
/// of rows with the same columns. `cells` are (row, col), sorted by row then column.
pub(crate) fn compress(cells: impl IntoIterator<Item = (u32, u32)>) -> Vec<Rect> {
    let mut runs: Vec<Rect> = vec![];
    for (r, c) in cells {
        match runs.last_mut() {
            Some(x) if x.r1 == r && x.c2 + 1 == c => x.c2 = c,
            Some(x) if x.r1 == r && x.c2 >= c => {}
            _ => runs.push(Rect::new(r, c, r, c)),
        }
    }
    // Join a run onto the open rectangle with the same columns that ends on the row above.
    let mut out: Vec<Rect> = vec![];
    let mut open: std::collections::HashMap<(u32, u32), usize> = Default::default();
    for x in runs {
        match open.get(&(x.c1, x.c2)) {
            Some(&i) if out[i].r2 + 1 == x.r1 => out[i].r2 = x.r1,
            _ => {
                open.insert((x.c1, x.c2), out.len());
                out.push(x);
            }
        }
    }
    out.sort();
    out
}

/// Whole-column (`Axis::Col`) or whole-row ranges for a set of 1-based indexes, with
/// adjacent indexes joined.
pub(crate) fn lines(axis: Axis, mut idx: Vec<u32>) -> Vec<Rect> {
    idx.sort_unstable();
    idx.dedup();
    let mut out: Vec<(u32, u32)> = vec![];
    for i in idx {
        match out.last_mut() {
            Some((_, b)) if *b + 1 == i => *b = i,
            _ => out.push((i, i)),
        }
    }
    out.into_iter()
        .map(|(a, b)| match axis {
            Axis::Row => Rect::rows(a, b),
            Axis::Col => Rect::cols(a, b),
        })
        .collect()
}
