//! When a lookup with an exact match that finds nothing surely finds nothing in a spreadsheet, too.
//!
//! Its `#N/A` is written into the file and conditional sums go past it, so it is sure only where every
//! way to read the cells comes to it:
//!
//! - Every cell searched has a value or an error that is sure. Another error may be the value looked for
//!   in truth. (While a cell waits for a value, the lookup has no result at all.)
//! - The cells are those of a sheet without a circular reference, and not the elements of an array.
//! - No cell is *near* the value looked for ([`Sought::is_near`]): one that is not equal here, but may be
//!   for a spreadsheet.
//! - The value looked for has no wildcards and is not longer than a lookup takes; the numbers that say
//!   what kind of lookup it is are whole numbers or logicals.
//!
//! A number never equals a text in a lookup, and a logical equals neither. An empty value looked for
//! counts as 0, but it is sure only where the cells have no 0, no empty text and no `FALSE`.

use unicode_normalization::char::is_combining_mark;
use unicode_normalization::UnicodeNormalization;

use super::decimal::may_be_same_number;
use super::{Parser, Val};

/// Characters of a text that a lookup takes; a longer one is an error of another kind.
const MAX_SOUGHT: usize = 255;

/// Whether the characters of a text are the same for every spreadsheet, but for the case of letters.
pub(super) fn is_plain(text: &str) -> bool {
    text.bytes()
        .all(|b| matches!(b, b' '..=b'~' | b'\t' | b'\n'))
}

/// A text without all that a spreadsheet may pass over when it compares two of them: case, accents,
/// how a letter is composed, its width, ligatures, characters that are not seen, signs it may not know.
/// Of a plain text ([`is_plain`]) it is the text in lower case.
pub(super) fn bare(text: &str) -> impl Iterator<Item = char> + '_ {
    text.nfkd().flat_map(char::to_lowercase).flat_map(|c| {
        let (one, two) = match c {
            'ß' => ('s', Some('s')),
            'æ' => ('a', Some('e')),
            'œ' => ('o', Some('e')),
            'þ' => ('t', Some('h')),
            'ς' => ('σ', None),
            'ı' => ('i', None),
            'đ' | 'ð' => ('d', None),
            'ø' => ('o', None),
            'ł' => ('l', None),
            '\u{2010}' => ('-', None),
            // Katakana as hiragana.
            'ァ'..='ヶ' => (char::from_u32(c as u32 - 0x60).unwrap_or(c), None),
            c => (c, None),
        };
        let seen = match one {
            c if c.is_ascii() => matches!(c, ' '..='~' | '\t' | '\n'),
            c => c.is_alphanumeric() && !is_combining_mark(c) && c.len_utf16() == 1,
        };
        [seen.then_some(one), two].into_iter().flatten()
    })
}

/// The value an exact lookup looks for, where finding nothing can be sure. Every lookup makes one, also
/// those that find their value: what takes time is done where it is asked.
pub(super) enum Sought<'a> {
    Number(f64),
    Text(&'a str),
    /// A logical, which nothing else is like.
    Bool,
    /// 0, an empty text or `FALSE`.
    Empty,
}

impl<'a> Sought<'a> {
    /// `None` where finding nothing is never sure. `signs`: the function reads `*`, `?` and `~` in a text
    /// as wildcards.
    pub(super) fn of(want: &'a Val, signs: bool) -> Option<Self> {
        Some(match want {
            Val::Num(n) if n.is_finite() => Self::Number(*n),
            Val::Num(_) => return None,
            Val::Text(t) if signs && t.contains(['*', '?', '~']) => return None,
            // No text has more of them than bytes.
            Val::Text(t) if t.len() > MAX_SOUGHT && t.encode_utf16().count() > MAX_SOUGHT => {
                return None
            }
            Val::Text(t) => Self::Text(t),
            Val::Bool(_) => Self::Bool,
            Val::Empty => Self::Empty,
        })
    }

    /// Whether a cell that is not equal here may be for a spreadsheet: a number that differs by what
    /// calculating leaves, a text that differs by what [`bare`] takes away.
    pub(super) fn is_near(&self, cell: &Val) -> bool {
        match (self, cell) {
            (Self::Number(n), Val::Num(c)) => may_be_same_number(*c, *n),
            (Self::Text(t), Val::Text(c)) if is_plain(c) && is_plain(t) => false,
            (Self::Text(t), Val::Text(c)) => bare(c).eq(bare(t)),
            (Self::Empty, Val::Num(c)) => may_be_same_number(*c, 0.0),
            (Self::Empty, Val::Text(c)) => bare(c).next().is_none(),
            (Self::Empty, Val::Bool(c)) => !c,
            _ => false,
        }
    }
}

/// What a lookup goes past without finding its value: whether each cell surely is another one.
pub(super) struct Passed<'a> {
    sought: Option<Sought<'a>>,
    sure: bool,
}

impl<'a> Passed<'a> {
    /// `sought`: `None` when finding nothing is not sure whatever the cells are.
    pub(super) fn new(sought: Option<Sought<'a>>) -> Self {
        let sure = sought.is_some();
        Self { sought, sure }
    }

    pub(super) fn sought(&self) -> Option<&Sought<'a>> {
        self.sought.as_ref()
    }

    /// A cell with a value that is not equal, or with an error that is sure or not.
    pub(super) fn cell(&mut self, cell: &Result<Val, bool>) {
        self.sure = self.sure
            && match cell {
                Ok(v) => !self.sought.as_ref().is_some_and(|s| s.is_near(v)),
                Err(sure) => *sure,
            };
    }

    /// Several cells of which that is known already.
    pub(super) fn cells(&mut self, sure: bool) {
        self.sure &= sure;
    }

    pub(super) fn is_sure(&self) -> bool {
        self.sure
    }
}

/// Whether a value that says how to look up is read the same everywhere: no text, no fraction.
pub(super) fn is_whole(v: &Val) -> bool {
    match v {
        Val::Num(n) => n.fract() == 0.0,
        Val::Bool(_) | Val::Empty => true,
        Val::Text(_) => false,
    }
}

impl Parser<'_> {
    /// The `#N/A` of a lookup that found nothing; `sure`: a spreadsheet surely finds nothing either.
    pub(super) fn no_match<T>(&mut self, name: &str, sure: bool) -> Option<T> {
        let why = format!("{name}: no match");
        if !sure {
            return self.excel_error_as("#N/A", &why);
        }
        self.missed = true;
        self.sure_error("#N/A", &why)
    }

    /// The value an `HLOOKUP`, `MATCH` or `VLOOKUP` looks for. A sure error of it is surely the error of
    /// the lookup, whatever the cells are.
    pub(super) fn looked_for(&mut self, v: Option<Val>) -> Option<Val> {
        self.missed = v.is_none() && self.error_value && self.sure;
        v
    }

    /// Whether a sheet that is read (`None`: this one) has a circular reference, as far as is known: its
    /// values may be others in a spreadsheet.
    pub(super) fn in_circle(&self, target: &Option<String>) -> bool {
        self.grid.circular
            || target
                .as_ref()
                .is_some_and(|key| self.grid.circles_outside.contains(key))
    }
}

#[cfg(test)]
#[path = "evaluator_miss_tests.rs"]
mod tests;
