//! Fields and records of a delimited text, found over its bytes. [`super::Records`], the view's
//! index and the editor's splices all read through [`field`], so they agree on every byte.
//!
//! A quote opens a quoted field only where the field starts (after spaces at most); anywhere else
//! it is a character like others, as in `5" pipe`.

/// Where a field lies.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Span {
    pub start: usize,
    /// Just past the field: at its delimiter, at the line end, or the end of the text.
    pub end: usize,
    /// Of a quoted field, what is between its quotes (up to the end where none closes it).
    pub inner: Option<(usize, usize)>,
}

/// What ends a field.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum After {
    Delim,
    /// A line end; the next record starts here.
    Line(usize),
    Text,
}

/// How to split the bytes of a text.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Split {
    pub delim: u8,
    /// Tells the first byte of a two-byte character, whose second byte may look like `delim`.
    pub lead: fn(u8) -> bool,
}

impl Split {
    /// Of UTF-8 text, or of a code page with one byte for a character.
    pub(crate) fn at(delim: u8) -> Split {
        Split {
            delim,
            lead: |_| false,
        }
    }
}

/// The field that starts at `pos` and what comes after it.
pub(crate) fn field(b: &[u8], pos: usize, by: Split) -> (Span, After) {
    let mut i = pos;
    while i < b.len() && matches!(b[i], b' ' | b'\t') && b[i] != by.delim {
        i += 1;
    }
    let mut inner = None;
    if b.get(i) == Some(&b'"') && by.delim != b'"' {
        let from = i + 1;
        i = from;
        // No second byte of a character is a quote.
        loop {
            match b.get(i) {
                Some(b'"') if b.get(i + 1) == Some(&b'"') => i += 2,
                Some(b'"') => {
                    inner = Some((from, i));
                    i += 1;
                    break;
                }
                Some(_) => i += 1,
                None => {
                    inner = Some((from, b.len()));
                    break;
                }
            }
        }
    }
    let span = |end| Span {
        start: pos,
        end,
        inner,
    };
    while i < b.len() {
        let c = b[i];
        if c == by.delim {
            return (span(i), After::Delim);
        }
        if c == b'\n' || c == b'\r' {
            let two = c == b'\r' && b.get(i + 1) == Some(&b'\n');
            return (span(i), After::Line(i + 1 + usize::from(two)));
        }
        // Second bytes start at 0x30; one that is missing is no reason to miss a line end.
        let two = (by.lead)(c) && b.get(i + 1).is_some_and(|&n| n >= 0x30);
        i += 1 + usize::from(two);
    }
    (span(b.len()), After::Text)
}

/// The value of the field `s` of `text`: without its quotes, and trimmed unless `keep_spaces`.
/// Of a field longer than `cap` bytes only its start.
pub(crate) fn value(text: &str, s: &Span, keep_spaces: bool, cap: usize) -> String {
    let cut = |t: &'_ str| -> usize {
        if t.len() <= cap {
            return t.len();
        }
        (0..=cap)
            .rev()
            .find(|&i| t.is_char_boundary(i))
            .unwrap_or(0)
    };
    let out = match s.inner {
        None => {
            let t = &text[s.start..s.end];
            t[..cut(t)].to_string()
        }
        Some((from, to)) => {
            let t = &text[from..to];
            let mut out = t[..cut(t)].replace("\"\"", "\"");
            // Behind the closing quote: nothing, spaces, or a text that belongs to the field.
            let rest = &text[(to + 1).min(s.end)..s.end];
            if out.len() < cap && !rest.trim().is_empty() {
                out.push_str(&rest[..cut(rest)]);
            }
            out
        }
    };
    if keep_spaces {
        out
    } else {
        let t = out.trim();
        if t.len() == out.len() {
            out
        } else {
            t.to_string()
        }
    }
}

/// One record found by [`Scan`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Rec {
    /// Byte offset of the record's first byte.
    pub start: usize,
    /// Byte offset just past its last field (before the line end).
    pub end: usize,
    /// Byte offset of the next record (past the line end; `end` when the text ends there).
    pub next: usize,
    /// Fields (delimiters + 1).
    pub fields: u32,
    /// A field holds something other than white space ([`Scan::values`] only).
    pub has_value: bool,
}

/// The records of `bytes` (ASCII-compatible: UTF-8 or a code page) from `pos` on.
pub(crate) struct Scan<'a> {
    b: &'a [u8],
    pos: usize,
    by: Split,
    /// Work out [`Rec::has_value`] (UTF-8 text only).
    values: bool,
}

impl<'a> Scan<'a> {
    pub(crate) fn new(b: &'a [u8], pos: usize, by: Split) -> Self {
        Scan {
            b,
            pos: pos.min(b.len()),
            by,
            values: false,
        }
    }

    /// Also tells whether each record has a value (`b` must be UTF-8).
    pub(crate) fn values(mut self) -> Self {
        self.values = true;
        self
    }

    pub(crate) fn position(&self) -> usize {
        self.pos
    }
}

/// Something other than white space is in `b` (UTF-8).
fn solid(b: &[u8]) -> bool {
    match b
        .iter()
        .position(|c| !matches!(c, b' ' | b'\t' | b'\n' | 0x0B | 0x0C | b'\r'))
    {
        None => false,
        Some(i) if b[i] < 0x80 => true,
        Some(i) => std::str::from_utf8(&b[i..]).map_or(true, |s| !s.trim().is_empty()),
    }
}

impl Iterator for Scan<'_> {
    type Item = Rec;

    fn next(&mut self) -> Option<Rec> {
        let b = self.b;
        if self.pos >= b.len() {
            return None;
        }
        let start = self.pos;
        let (mut at, mut fields, mut has_value) = (start, 0u32, false);
        loop {
            let (s, after) = field(b, at, self.by);
            fields = fields.saturating_add(1);
            if self.values && !has_value {
                has_value = match s.inner {
                    None => solid(&b[s.start..s.end]),
                    Some((from, to)) => {
                        solid(&b[from..to]) || solid(&b[(to + 1).min(s.end)..s.end])
                    }
                };
            }
            let next = match after {
                After::Delim => {
                    at = s.end + 1;
                    continue;
                }
                After::Line(next) => next,
                After::Text => b.len(),
            };
            self.pos = next;
            return Some(Rec {
                start,
                end: s.end,
                next,
                fields,
                has_value,
            });
        }
    }
}
