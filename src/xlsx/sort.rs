//! Sorting rows of a range (stage A): the order, the Vietnamese collation,
//! the "my data has headers" guess and the current region around a cell. Pure functions; the
//! write itself is [`super::sort_apply`].
//!
//! Order, as in Excel: numbers, then text, then booleans, then errors; blanks always last, in
//! both directions. Descending reverses every category except the blanks. The sort is stable.
//!
//! Text is compared case-insensitively with a light Vietnamese collation (no ICU): the
//! letters with a vowel mark are letters of their own after their base (`a < ă < â`,
//! `d < đ`, `e < ê`, `o < ô < ơ`, `u < ư`), and the tone marks are secondary (a word
//! without a tone first, then huyền, hỏi, ngã, sắc, nặng), so `ca < cà < cả < cã < cá < cạ
//! < cb`. Other combining marks are secondary too.

use std::cmp::Ordering;

use serde::{Deserialize, Serialize};
use unicode_normalization::UnicodeNormalization;

/// A cell value as the sort compares it.
#[derive(Clone, Debug, PartialEq)]
pub enum SortValue {
    /// A number (dates are serial numbers).
    Number(f64),
    /// A non-empty text.
    Text(String),
    /// A boolean.
    Bool(bool),
    /// An error literal such as `#N/A`.
    Error(String),
    /// No cell, no value, or empty text.
    Blank,
}

impl SortValue {
    /// Text, or [`SortValue::Blank`] when it is empty.
    pub fn text(s: impl Into<String>) -> Self {
        let s = s.into();
        if s.is_empty() {
            Self::Blank
        } else {
            Self::Text(s)
        }
    }

    /// The value of a cell of the xlsx view.
    pub fn from_view(v: &super::view::CellValue<'_>) -> Self {
        use super::view::CellValue as V;
        match v {
            V::Empty => Self::Blank,
            V::Number(n) => Self::Number(*n),
            V::Text(t) => Self::text(*t),
            V::Bool(b) => Self::Bool(*b),
            V::Error(e) => Self::Error(e.to_string()),
        }
    }
}

/// The collation key of a text: compare `primary` first, then `secondary`.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct CollationKey {
    primary: Vec<u32>,
    secondary: Vec<u8>,
}

/// The rank of a vowel mark after its base letter (`ă` 1, `â`/`ê`/`ô` 2, `ơ`/`ư` 3).
fn letter_mark(c: char) -> Option<u32> {
    match c {
        '\u{0306}' => Some(1), // breve: ă
        '\u{0302}' => Some(2), // circumflex: â ê ô
        '\u{031B}' => Some(3), // horn: ơ ư
        _ => None,
    }
}

/// The secondary weight of a tone mark (Vietnamese dictionary order), else of another mark.
fn tone_mark(c: char) -> Option<u8> {
    match c {
        '\u{0300}' => Some(1), // huyền
        '\u{0309}' => Some(2), // hỏi
        '\u{0303}' => Some(3), // ngã
        '\u{0301}' => Some(4), // sắc
        '\u{0323}' => Some(5), // nặng
        c if ('\u{0300}'..='\u{036F}').contains(&c) => Some(6 + (c as u32 - 0x300).min(200) as u8),
        _ => None,
    }
}

/// The collation key of `s` (see the module docs).
pub fn collation_key(s: &str) -> CollationKey {
    let mut primary: Vec<u32> = Vec::with_capacity(s.len());
    let mut secondary: Vec<u8> = Vec::with_capacity(s.len());
    for ch in s.nfd() {
        if let Some(m) = letter_mark(ch) {
            if let Some(p) = primary.last_mut() {
                *p = (*p & !7) | m;
                continue;
            }
        }
        if let Some(t) = tone_mark(ch) {
            if let Some(w) = secondary.last_mut() {
                *w = (*w).max(t);
                continue;
            }
        }
        let (base, mark) = match ch {
            'đ' | 'Đ' => ('d', 1),
            c => (c, 0),
        };
        for low in base.to_lowercase() {
            primary.push(((low as u32) << 3) | mark);
            secondary.push(0);
        }
    }
    CollationKey { primary, secondary }
}

/// Compares two texts with [`collation_key`].
pub fn compare_text(a: &str, b: &str) -> Ordering {
    collation_key(a).cmp(&collation_key(b))
}

/// A precomputed sort key.
enum Key {
    Number(f64),
    Text(CollationKey),
    Bool(bool),
    Error,
    Blank,
}

impl Key {
    fn of(v: &SortValue) -> Self {
        match v {
            SortValue::Number(n) => Self::Number(*n),
            SortValue::Text(t) => Self::Text(collation_key(t)),
            SortValue::Bool(b) => Self::Bool(*b),
            SortValue::Error(_) => Self::Error,
            SortValue::Blank => Self::Blank,
        }
    }

    fn rank(&self) -> u8 {
        match self {
            Self::Number(_) => 0,
            Self::Text(_) => 1,
            Self::Bool(_) => 2,
            Self::Error => 3,
            Self::Blank => 4,
        }
    }

    /// Ascending order, blanks last.
    fn cmp_asc(&self, o: &Self) -> Ordering {
        match (self, o) {
            (Self::Number(a), Self::Number(b)) => a.partial_cmp(b).unwrap_or(Ordering::Equal),
            (Self::Text(a), Self::Text(b)) => a.cmp(b),
            (Self::Bool(a), Self::Bool(b)) => a.cmp(b),
            _ => self.rank().cmp(&o.rank()),
        }
    }
}

/// Compares two values for a sort in the given direction (blanks last either way).
pub fn compare_values(a: &SortValue, b: &SortValue, descending: bool) -> Ordering {
    compare_keys(&Key::of(a), &Key::of(b), descending)
}

fn compare_keys(a: &Key, b: &Key, descending: bool) -> Ordering {
    match (matches!(a, Key::Blank), matches!(b, Key::Blank)) {
        (true, true) => Ordering::Equal,
        (true, false) => Ordering::Greater,
        (false, true) => Ordering::Less,
        _ if descending => b.cmp_asc(a),
        _ => a.cmp_asc(b),
    }
}

/// The stable order of `values`: `order[i]` is the index of the value that goes to place `i`.
pub fn sort_order(values: &[SortValue], descending: bool) -> Vec<usize> {
    sort_order_by(&[(values, descending)])
}

/// [`sort_order`] by several levels, each with one value for every row and whether it goes largest
/// first: rows that are equal in one level are ordered by the next. A row past the end of a level is
/// blank there; the first level says how many rows there are.
pub fn sort_order_by(levels: &[(&[SortValue], bool)]) -> Vec<usize> {
    let keys: Vec<(Vec<Key>, bool)> = levels
        .iter()
        .map(|(values, descending)| (values.iter().map(Key::of).collect(), *descending))
        .collect();
    let mut order: Vec<usize> = (0..levels.first().map_or(0, |(v, _)| v.len())).collect();
    order.sort_by(|&a, &b| {
        keys.iter()
            .map(|(k, descending)| {
                let of = |i: usize| k.get(i).unwrap_or(&Key::Blank);
                compare_keys(of(a), of(b), *descending)
            })
            .find(|o| o.is_ne())
            .unwrap_or(Ordering::Equal)
    });
    order
}

/// Whether the first row of a block looks like headers: it holds text and no number, and in
/// some column a text in the first row stands above a number in the second.
pub fn looks_like_header(first: &[SortValue], second: &[SortValue]) -> bool {
    if first.iter().any(|v| matches!(v, SortValue::Number(_))) {
        return false;
    }
    if !first.iter().any(|v| matches!(v, SortValue::Text(_))) {
        return false;
    }
    first
        .iter()
        .zip(second)
        .any(|(a, b)| matches!(a, SortValue::Text(_)) && matches!(b, SortValue::Number(_)))
}

/// The colour a level of a sort goes by: the rows whose cell shows it come first, the others after
/// them as they were.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SortColor {
    /// The colour of the fill; otherwise that of the text.
    pub cell: bool,
    /// The colour as `FFEB9C`, or [`NO_COLOR`](super::filter_criteria::NO_COLOR).
    pub color: String,
    /// The rows, from 1, whose cell in the column shows the colour. The edit does not know what a
    /// conditional format paints, so whoever plans the sort lists them.
    #[serde(default)]
    pub rows: Vec<u32>,
}

/// One level of a sort: a column and its direction.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SortKey {
    /// The column, 0-based on the sheet.
    pub col: u32,
    /// Largest first; with a `color`, its rows last.
    #[serde(default)]
    pub descending: bool,
    /// Goes by a colour instead of the values.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<SortColor>,
}

/// The most levels a sort has, as in Excel.
pub const MAX_SORT_KEYS: usize = 64;

/// A block of cells, 0-based, bounds included.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Rect {
    /// First row.
    pub first_row: u32,
    /// Last row.
    pub last_row: u32,
    /// First column.
    pub first_col: u32,
    /// Last column.
    pub last_col: u32,
}

impl Rect {
    /// The block of one cell.
    pub fn cell(row: u32, col: u32) -> Self {
        Self {
            first_row: row,
            last_row: row,
            first_col: col,
            last_col: col,
        }
    }

    /// Whether the cell is inside.
    pub fn contains(&self, row: u32, col: u32) -> bool {
        (self.first_row..=self.last_row).contains(&row)
            && (self.first_col..=self.last_col).contains(&col)
    }

    /// Whether the two blocks share a cell.
    pub fn intersects(&self, o: &Rect) -> bool {
        self.first_row <= o.last_row
            && o.first_row <= self.last_row
            && self.first_col <= o.last_col
            && o.first_col <= self.last_col
    }

    /// Whether `o` lies wholly inside this block.
    pub fn covers(&self, o: &Rect) -> bool {
        self.contains(o.first_row, o.first_col) && self.contains(o.last_row, o.last_col)
    }

    /// `A1:D9` (or `A1` for one cell).
    pub fn to_a1(&self) -> String {
        let a = super::cell_name(self.first_row, self.first_col);
        if self.first_row == self.last_row && self.first_col == self.last_col {
            a
        } else {
            format!("{a}:{}", super::cell_name(self.last_row, self.last_col))
        }
    }

    /// Parses `A1:D9` or `A1` (`$` ignored).
    pub fn parse(a1: &str) -> Option<Self> {
        let (a, b) = super::parse_range(&a1.trim().replace('$', "").to_ascii_uppercase()).ok()?;
        Some(Self {
            first_row: a.row.min(b.row),
            last_row: a.row.max(b.row),
            first_col: a.col.min(b.col),
            last_col: a.col.max(b.col),
        })
    }
}

/// Excel's current region around (`row`, `col`): the block grown while a cell next to its
/// edge (diagonals included) is filled. A lone empty cell is its own region. `max_row` and
/// `max_col` bound the search (the sheet's used range).
pub fn current_region(
    filled: impl Fn(u32, u32) -> bool,
    row: u32,
    col: u32,
    max_row: u32,
    max_col: u32,
) -> Rect {
    let mut r = Rect::cell(row, col);
    loop {
        let mut grown = false;
        let (c0, c1) = (r.first_col.saturating_sub(1), (r.last_col + 1).min(max_col));
        if r.first_row > 0 && (c0..=c1).any(|c| filled(r.first_row - 1, c)) {
            r.first_row -= 1;
            grown = true;
        }
        if r.last_row < max_row && (c0..=c1).any(|c| filled(r.last_row + 1, c)) {
            r.last_row += 1;
            grown = true;
        }
        let (r0, r1) = (r.first_row.saturating_sub(1), (r.last_row + 1).min(max_row));
        if r.first_col > 0 && (r0..=r1).any(|x| filled(x, r.first_col - 1)) {
            r.first_col -= 1;
            grown = true;
        }
        if r.last_col < max_col && (r0..=r1).any(|x| filled(x, r.last_col + 1)) {
            r.last_col += 1;
            grown = true;
        }
        if !grown {
            return r;
        }
    }
}

#[cfg(test)]
#[path = "sort_tests.rs"]
mod tests;
