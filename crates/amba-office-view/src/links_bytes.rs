//! The links of a page as bytes, for a page viewer: the format `AMBK`, version 1.
//!
//! Little-endian, no padding. `var` is an unsigned LEB128 number of up to 32 bits, `zigzag` a signed
//! one as such, `str` a `var` length and UTF-8.
//!
//! ```text
//! magic "AMBK", u16 version, u16 flags (0), u32 length of all of it,
//! u32 generation, u32 page, str file version, var pieces, each:
//!   u8 story: bits 0-2 body, header, footer, text box, footnote, endnote; bit 3 drawn again
//!   var number of the story, but for the body
//!   var lines, each:
//!     u16 bits 0-1 up, 2-3 down, 4-5 previous, 6-7 next: 0 none, 1 the line beside in the piece,
//!             2 written out; 8 previous is joined, 9 next is joined, 10 a line break when copied,
//!             11 text from right to left, 12 unknown places
//!     links up, links down, line previous, line next, those that are written out
//!     var marks, each var index step << 4 | bits
//!     bit 11: var parts, each var index step, var letters, var offset steps (one less),
//!             for each letter var width, var letter, var place
//!     bit 12: var places, each var index step
//! line:  zigzag page, from the own one; var piece; var line
//! links: var lines (>= 1), line, then for each more f32 limit, line
//! ```

use std::fmt;

use crate::input::Story;
use crate::links::{LineLinks, Links, PageLinks, PieceLinks, To, TurnedLinks};

const MAGIC: [u8; 4] = *b"AMBK";
const VERSION: u16 = 1;

const REPEATED: u8 = 8;
const PREVIOUS_JOINED: u16 = 1 << 8;
const NEXT_JOINED: u16 = 1 << 9;
const BREAKS: u16 = 1 << 10;
const TURNED: u16 = 1 << 11;
const UNKNOWN: u16 = 1 << 12;
const KNOWN_FLAGS: u16 = (1 << 13) - 1;

/// Bytes that are no links, or of another version.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LinksError;

impl fmt::Display for LinksError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("not the links of a page, or of another version")
    }
}

impl std::error::Error for LinksError {}

fn var(out: &mut Vec<u8>, mut n: u32) {
    while n > 0x7F {
        out.push(n as u8 | 0x80);
        n >>= 7;
    }
    out.push(n as u8);
}

/// The numbers of `list`, each as the step from the one before.
fn steps(list: impl Iterator<Item = u32>) -> impl Iterator<Item = u32> {
    let mut last = 0;
    list.map(move |i| {
        let step = i - last;
        last = i;
        step
    })
}

fn line_to(out: &mut Vec<u8>, page: u32, to: To) {
    let by = to.page as i32 - page as i32;
    var(out, ((by << 1) ^ (by >> 31)) as u32);
    var(out, to.piece);
    var(out, to.line);
}

fn links_to(out: &mut Vec<u8>, page: u32, links: &Links) {
    var(out, links.more.len() as u32 + 1);
    line_to(out, page, links.first);
    for (limit, to) in &links.more {
        out.extend(limit.to_le_bytes());
        line_to(out, page, *to);
    }
}

fn story_of(story: Story) -> (u8, Option<u32>) {
    match story {
        Story::Body => (0, None),
        Story::Header(n) => (1, Some(n)),
        Story::Footer(n) => (2, Some(n)),
        Story::TextBox(n) => (3, Some(n)),
        Story::Footnote(n) => (4, Some(n)),
        Story::Endnote(n) => (5, Some(n)),
    }
}

/// What the head of such bytes says.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct LinksHead {
    /// The page, counted from 0.
    pub page: u32,
    /// The number of the layout the links belong to.
    pub generation: u32,
    /// The version of its file.
    pub file_version: String,
    /// How many bytes the links are. Others may follow.
    pub len: usize,
}

impl PageLinks {
    /// The links of page `page` as bytes, without what says which layout they belong to: they are
    /// the same for two layouts in which the links are. [`with_head`](Self::with_head) puts it in
    /// front.
    pub fn body(&self, page: u32) -> Vec<u8> {
        let mut out = Vec::new();
        var(&mut out, self.pieces.len() as u32);
        for (n, p) in self.pieces.iter().enumerate() {
            let (kind, number) = story_of(p.story);
            out.push(kind | if p.repeated { REPEATED } else { 0 });
            if let Some(number) = number {
                var(&mut out, number);
            }
            var(&mut out, p.lines.len() as u32);
            for (line, l) in p.lines.iter().enumerate() {
                let at = To {
                    page,
                    piece: n as u32,
                    line: line as u32,
                };
                l.write(&mut out, at);
            }
        }
        out
    }

    /// The bytes of a page, from its [`body`](Self::body).
    pub fn with_head(body: &[u8], page: u32, generation: u32, file_version: &str) -> Vec<u8> {
        let mut out = Vec::with_capacity(body.len() + file_version.len() + 32);
        out.extend(MAGIC);
        out.extend(VERSION.to_le_bytes());
        out.extend([0; 6]);
        out.extend(generation.to_le_bytes());
        out.extend(page.to_le_bytes());
        var(&mut out, file_version.len() as u32);
        out.extend(file_version.as_bytes());
        out.extend(body);
        let len = out.len() as u32;
        out[8..12].copy_from_slice(&len.to_le_bytes());
        out
    }

    /// Reads such bytes.
    pub fn from_bytes(bytes: &[u8]) -> Result<(PageLinks, LinksHead), LinksError> {
        Reader(bytes).page().ok_or(LinksError)
    }
}

impl LineLinks {
    fn write(&self, out: &mut Vec<u8>, at: To) {
        let above = at.line.checked_sub(1).map(|line| To { line, ..at });
        let below = Some(To {
            line: at.line + 1,
            ..at
        });
        // A line beside this one in the piece needs no more than that.
        let kind = |to: Option<To>, beside: Option<To>| match to {
            None => 0,
            to if to == beside => 1,
            _ => 2,
        };
        let ways = |l: &Option<Links>, beside| match l {
            Some(l) if !l.more.is_empty() => 2,
            l => kind(l.as_ref().map(|l| l.first), beside),
        };
        let (up, down) = (ways(&self.up, above), ways(&self.down, below));
        let previous = kind(self.previous.map(|p| p.0), above);
        let next = kind(self.next.map(|n| n.0), below);
        let mut flags: u16 = up | down << 2 | previous << 4 | next << 6;
        for (set, flag) in [
            (self.previous.is_some_and(|p| p.1), PREVIOUS_JOINED),
            (self.next.is_some_and(|n| n.1), NEXT_JOINED),
            (self.breaks, BREAKS),
            (!self.turned.is_empty(), TURNED),
            (!self.unknown.is_empty(), UNKNOWN),
        ] {
            flags |= if set { flag } else { 0 };
        }
        out.extend(flags.to_le_bytes());
        for (kind, links) in [(up, &self.up), (down, &self.down)] {
            if let Some(links) = links.as_ref().filter(|_| kind == 2) {
                links_to(out, at.page, links);
            }
        }
        for (kind, line) in [(previous, self.previous), (next, self.next)] {
            if let Some((to, _)) = line.filter(|_| kind == 2) {
                line_to(out, at.page, to);
            }
        }
        var(out, self.marks.len() as u32);
        for (step, m) in steps(self.marks.iter().map(|m| m.0)).zip(&self.marks) {
            var(out, (step << 4) | u32::from(m.1));
        }
        if !self.turned.is_empty() {
            var(out, self.turned.len() as u32);
            for (step, t) in steps(self.turned.iter().map(|t| t.first)).zip(&self.turned) {
                var(out, step);
                var(out, t.letters.len() as u32);
                t.steps.iter().for_each(|s| var(out, *s));
                for (width, letter, place) in &t.letters {
                    var(out, *width);
                    var(out, *letter);
                    var(out, *place);
                }
            }
        }
        if !self.unknown.is_empty() {
            var(out, self.unknown.len() as u32);
            steps(self.unknown.iter().copied()).for_each(|s| var(out, s));
        }
    }
}

impl PageLinks {
    /// Whether every line that the links name on their own page is there. Those of other pages are
    /// known to a viewer that has them.
    fn leads_to_lines(&self, page: u32) -> bool {
        let lines_of = |to: &To| {
            self.pieces
                .get(to.piece as usize)
                .map_or(0, |p| p.lines.len())
        };
        let lines = self.pieces.iter().flat_map(|p| &p.lines);
        let mut own = lines.flat_map(LineLinks::all).filter(|to| to.page == page);
        own.all(|to| (to.line as usize) < lines_of(&to))
    }
}

struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let (head, rest) = self.0.split_at_checked(n)?;
        self.0 = rest;
        Some(head)
    }

    fn u16(&mut self) -> Option<u16> {
        Some(u16::from_le_bytes(self.take(2)?.try_into().ok()?))
    }

    fn u32(&mut self) -> Option<u32> {
        Some(u32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }

    fn var(&mut self) -> Option<u32> {
        let mut out = 0u64;
        for shift in [0, 7, 14, 21, 28] {
            let byte = self.take(1)?[0];
            out |= u64::from(byte & 0x7F) << shift;
            if byte < 0x80 {
                return u32::try_from(out).ok();
            }
        }
        None
    }

    /// How many things follow. Each takes a byte at least.
    fn count(&mut self) -> Option<usize> {
        let n = self.var()? as usize;
        (n <= self.0.len()).then_some(n)
    }

    /// An index written as the step from the one before.
    fn step(&mut self, last: &mut u32) -> Option<u32> {
        *last = last.checked_add(self.var()?)?;
        Some(*last)
    }

    fn page(mut self) -> Option<(PageLinks, LinksHead)> {
        let all = self.0;
        if self.take(4)? != MAGIC || self.u16()? != VERSION || self.u16()? != 0 {
            return None;
        }
        let len = self.u32()? as usize;
        self.0 = all.get(12..len)?;
        let (generation, page) = (self.u32()?, self.u32()?);
        let n = self.count()?;
        let file_version = String::from_utf8(self.take(n)?.to_vec()).ok()?;
        let mut out = PageLinks::default();
        for piece in 0..self.count()? as u32 {
            let head = self.take(1)?[0];
            let story = match head & !REPEATED {
                0 => Story::Body,
                1 => Story::Header(self.var()?),
                2 => Story::Footer(self.var()?),
                3 => Story::TextBox(self.var()?),
                4 => Story::Footnote(self.var()?),
                5 => Story::Endnote(self.var()?),
                _ => return None,
            };
            let mut lines = Vec::new();
            for line in 0..self.count()? as u32 {
                lines.push(self.line(To { page, piece, line })?);
            }
            out.pieces.push(PieceLinks {
                story,
                repeated: head & REPEATED != 0,
                lines,
            });
        }
        if !out.leads_to_lines(page) {
            return None;
        }
        let head = LinksHead {
            page,
            generation,
            file_version,
            len,
        };
        self.0.is_empty().then_some((out, head))
    }

    fn to(&mut self, page: u32) -> Option<To> {
        let by = self.var()?;
        let by = (by >> 1) as i32 ^ -((by & 1) as i32);
        Some(To {
            page: page.checked_add_signed(by)?,
            piece: self.var()?,
            line: self.var()?,
        })
    }

    fn links(&mut self, page: u32) -> Option<Links> {
        let n = self.count()?.checked_sub(1)?;
        let first = self.to(page)?;
        let mut more = Vec::new();
        for _ in 0..n {
            let limit = f32::from_bits(self.u32()?);
            // Limits ascend. No number is in no order.
            let before = more.last().map_or(f32::NEG_INFINITY, |m: &(f32, To)| m.0);
            if limit.is_nan() || limit <= before {
                return None;
            }
            more.push((limit, self.to(page)?));
        }
        Some(Links { first, more })
    }

    /// A line written out, or the one beside in the piece; `Some(None)` when there is none.
    fn way<T>(
        &mut self,
        kind: u16,
        beside: Option<T>,
        read: impl Fn(&mut Self) -> Option<T>,
    ) -> Option<Option<T>> {
        match kind & 3 {
            0 => Some(None),
            1 => beside.map(Some),
            2 => read(self).map(Some),
            _ => None,
        }
    }

    fn line(&mut self, at: To) -> Option<LineLinks> {
        let flags = self.u16()?;
        if flags & !KNOWN_FLAGS != 0 {
            return None;
        }
        let above = at.line.checked_sub(1).map(|line| To { line, ..at });
        let below = at.line.checked_add(1).map(|line| To { line, ..at });
        let only = |to: To| Links {
            first: to,
            more: Vec::new(),
        };
        let mut out = LineLinks {
            breaks: flags & BREAKS != 0,
            up: self.way(flags, above.map(only), |r| r.links(at.page))?,
            down: self.way(flags >> 2, below.map(only), |r| r.links(at.page))?,
            ..LineLinks::default()
        };
        let previous = self.way(flags >> 4, above, |r| r.to(at.page))?;
        let next = self.way(flags >> 6, below, |r| r.to(at.page))?;
        let joined = |flag| flags & flag != 0;
        if (previous.is_none() && joined(PREVIOUS_JOINED))
            || (next.is_none() && joined(NEXT_JOINED))
        {
            return None;
        }
        out.previous = previous.map(|to| (to, joined(PREVIOUS_JOINED)));
        out.next = next.map(|to| (to, joined(NEXT_JOINED)));
        let mut last = 0u32;
        for n in 0..self.count()? {
            let mark = self.var()?;
            if n > 0 && mark >> 4 == 0 {
                return None;
            }
            last = last.checked_add(mark >> 4)?;
            out.marks.push((last, (mark & 15) as u8));
        }
        if flags & TURNED != 0 {
            let (mut last, mut right_end) = (0, 0);
            for _ in 0..self.count()? {
                let first = self.step(&mut last)?;
                let n = self.count().filter(|n| *n > 1)?;
                // Such texts can meet at a place. None starts inside the one before.
                if first < right_end {
                    return None;
                }
                right_end = first.checked_add(n as u32)?;
                let steps: Option<Vec<u32>> = (1..n).map(|_| self.var()).collect();
                let steps = steps.filter(|s| !s.contains(&0))?;
                let mut letters = Vec::new();
                // Each letter stands once, and each place but the left end is the edge of one.
                let mut seen = vec![(false, false); n];
                for _ in 0..n {
                    let (width, letter, place) = (self.var()?, self.var()?, self.var()?);
                    let edge = place.checked_sub(1)? as usize;
                    let twice = std::mem::replace(&mut seen.get_mut(letter as usize)?.0, true)
                        || std::mem::replace(&mut seen.get_mut(edge)?.1, true);
                    if twice {
                        return None;
                    }
                    letters.push((width, letter, place));
                }
                out.turned.push(TurnedLinks {
                    first,
                    steps,
                    letters,
                });
            }
        }
        if flags & UNKNOWN != 0 {
            let mut last = 0;
            for n in 0..self.count()? {
                let before = last;
                let place = self.step(&mut last)?;
                if n > 0 && place == before {
                    return None;
                }
                out.unknown.push(place);
            }
        }
        Some(out)
    }
}

#[cfg(test)]
#[path = "links_bytes_tests.rs"]
mod tests;
