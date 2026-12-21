//! Record boundaries without building fields: the same records as [`super::Records`], found
//! by one pass over the bytes, for the view's index and the editor's splices.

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

/// The records of `bytes` (ASCII-compatible: UTF-8 or a single-byte code page) from `pos` on.
pub(crate) struct Scan<'a> {
    b: &'a [u8],
    pos: usize,
    delim: u8,
    /// Work out [`Rec::has_value`] (UTF-8 text only).
    values: bool,
}

impl<'a> Scan<'a> {
    pub(crate) fn new(b: &'a [u8], pos: usize, delim: u8) -> Self {
        Scan {
            b,
            pos: pos.min(b.len()),
            delim,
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

/// `char::is_whitespace` of the UTF-8 character starting at `b[i]` (a non-ASCII lead byte),
/// and its length.
fn wide_space(b: &[u8], i: usize) -> (bool, usize) {
    let len = match b[i] {
        0xC0..=0xDF => 2,
        0xE0..=0xEF => 3,
        0xF0..=0xF7 => 4,
        _ => 1,
    };
    let end = (i + len).min(b.len());
    match std::str::from_utf8(&b[i..end])
        .ok()
        .and_then(|s| s.chars().next())
    {
        Some(c) => (c.is_whitespace(), end - i),
        None => (false, 1),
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
        let mut fields = 0u32;
        let mut has_value = false;
        // The current field has content (before trimming), and content that is not space.
        let (mut raw, mut solid) = (false, false);
        let mut in_quotes = false;
        let mut i = start;
        while i < b.len() {
            let c = b[i];
            if c == b'"' {
                if in_quotes && b.get(i + 1) == Some(&b'"') {
                    raw = true;
                    solid = true;
                    i += 2;
                } else {
                    in_quotes = !in_quotes;
                    i += 1;
                }
                continue;
            }
            if !in_quotes {
                if c == self.delim {
                    fields += 1;
                    has_value |= solid;
                    raw = false;
                    solid = false;
                    i += 1;
                    continue;
                }
                if c == b'\n' || c == b'\r' {
                    let next = i + if c == b'\r' && b.get(i + 1) == Some(&b'\n') {
                        2
                    } else {
                        1
                    };
                    self.pos = next;
                    return Some(Rec {
                        start,
                        end: i,
                        next,
                        fields: fields + 1,
                        has_value: has_value || solid,
                    });
                }
            }
            raw = true;
            if self.values && !solid {
                if c < 0x80 {
                    solid = !matches!(c, b' ' | b'\t' | b'\n' | 0x0B | 0x0C | b'\r');
                } else {
                    let (space, len) = wide_space(b, i);
                    solid = !space;
                    i += len;
                    continue;
                }
            }
            i += 1;
        }
        self.pos = b.len();
        if !raw && fields == 0 {
            return None;
        }
        Some(Rec {
            start,
            end: b.len(),
            next: b.len(),
            fields: fields + 1,
            has_value: has_value || solid,
        })
    }
}
