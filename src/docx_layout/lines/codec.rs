//! Text lines as bytes, for a viewer in another language and to keep them small: about two bytes
//! for each character.
//!
//! # Format `AMBL`, version 1
//!
//! Little-endian, without padding. `var` is an unsigned LEB128 integer of at most 32 bits (seven
//! bits a byte, the lowest first, the high bit set on all but the last), `str` a `var` byte
//! length and that many UTF-8 bytes, `rect` four `f32`: x, y, width, height.
//!
//! | Part | Fields |
//! |---|---|
//! | header | `[u8; 4]` magic `AMBL`, `u16` version (`1`), `u16` flags (`0`) |
//! | styles | `var` count, then per style: `str` CSS font, `f32` size, `f32` shift, `u32` colour `0xRRGGBBAA`, `u8` flags (1 underline, 2 strike-through, 4 drawn in capitals, 8 in small capitals) |
//! | pieces | `var` count, then per piece: `var` paragraph, `u8` flags (1 in a cell, 2 in a text box), `rect` box, `rect` cell if flagged, `rect` text box if flagged, `var` line count, the lines |
//!
//! A line:
//!
//! | Type | Field |
//! |---|---|
//! | `u8` | bits 0 and 1 why it ends (0 wrap, 1 line break, 2 page or column break, 3 end of the paragraph), 4 has a label, 8 the offsets of the places go up by one, 16 places are missing (text drawn right to left) |
//! | `var`, `var` | first offset, number of characters |
//! | 5 × `f32` | top, bottom, baseline, ascent, descent |
//! | label | if flagged: `str` text, `f32` left edge, `f32` where the text starts, `var` style |
//! | places | `var` count (at least 1); the first: `var` offset from the line's first, `var` x as a zigzag number (`(n << 1) ^ (n >> 31)`); then per place `var` offset step (at least 1, absent when flagged) and `var` x step |
//! | style runs | `var` count, then per run `var` characters since the last run's end, `var` length, `var` style |
//!
//! The x of a place is a whole number of 1/128 pt; the steps are between these whole numbers, so
//! that rounding does not add up. The stream ends right after the last line.
//!
//! [`LineBytes::decode`] refuses another magic or version, cut data, bytes after the end, unknown
//! flags, numbers that are not finite, a style that is not there, offsets outside their line or
//! out of order, and a line without a place. A cut or damaged stream is an error, never a wrong
//! place.
//!
//! # A page with its lines
//!
//! [`join_page`] puts both into one answer: `[u8; 4]` magic `AMBP`, `u32` length of the lines,
//! `u32` length of the page, the `AMBL` bytes, the `AMBD` bytes ([`crate::display::codec`]).

use serde::{Deserialize, Serialize};

use super::{
    CaretPlace, LineEnding, LineLabel, LineStyle, PageLines, StyleRun, TextLine, TextPiece,
};
use crate::color::Rgba;
use crate::display::Rect;

const MAGIC: [u8; 4] = *b"AMBL";
const VERSION: u16 = 1;
const PAGE_MAGIC: [u8; 4] = *b"AMBP";

/// Steps of a caret place's x in a point.
const STEPS: f32 = 128.0;

const UNDERLINE: u8 = 1;
const STRIKE: u8 = 2;
const CAPS: u8 = 4;
const SMALL_CAPS: u8 = 8;
const CELL: u8 = 1;
const CLIP: u8 = 2;
const LABEL: u8 = 4;
const DENSE: u8 = 8;
const GAPS: u8 = 16;

/// The text lines of one page as `AMBL` bytes (the format is described in
/// `docx_layout/lines/codec.rs`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LineBytes(Box<[u8]>);

/// Bytes that are not text lines.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LineError {
    /// What is wrong.
    pub what: &'static str,
    /// Where, in bytes from the start.
    pub at: usize,
}

impl std::fmt::Display for LineError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "text lines: {} at byte {}", self.what, self.at)
    }
}

impl std::error::Error for LineError {}

/// A page and its lines in one answer (see `docx_layout/lines/codec.rs`): `page` are the bytes of
/// its display list.
pub fn join_page(lines: &LineBytes, page: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(12 + lines.0.len() + page.len());
    out.extend_from_slice(&PAGE_MAGIC);
    out.extend_from_slice(&(lines.0.len() as u32).to_le_bytes());
    out.extend_from_slice(&(page.len() as u32).to_le_bytes());
    out.extend_from_slice(&lines.0);
    out.extend_from_slice(page);
    out
}

impl LineBytes {
    /// Encodes `lines`.
    pub fn of(lines: &PageLines) -> LineBytes {
        let mut out = Out(Vec::new());
        out.0.extend_from_slice(&MAGIC);
        out.0.extend_from_slice(&VERSION.to_le_bytes());
        out.0.extend_from_slice(&[0, 0]);
        out.len(lines.styles.len());
        for s in &lines.styles {
            out.str(&s.font);
            out.f32(s.size);
            out.f32(s.shift);
            out.0.extend_from_slice(&s.color.0.to_le_bytes());
            let flags = [
                (s.underline, UNDERLINE),
                (s.strike, STRIKE),
                (s.caps, CAPS),
                (s.small_caps, SMALL_CAPS),
            ];
            out.0.push(flags_of(&flags));
        }
        out.len(lines.pieces.len());
        for p in &lines.pieces {
            out.var(p.paragraph);
            let flags = [(p.cell.is_some(), CELL), (p.clip.is_some(), CLIP)];
            out.0.push(flags_of(&flags));
            out.rect(&p.rect);
            for r in p.cell.iter().chain(&p.clip) {
                out.rect(r);
            }
            out.len(p.lines.len());
            for l in &p.lines {
                out.line(l);
            }
        }
        LineBytes(out.0.into_boxed_slice())
    }

    /// Takes `bytes` as they are; [`decode`](LineBytes::decode) checks them.
    pub fn from_bytes(bytes: Vec<u8>) -> LineBytes {
        LineBytes(bytes.into_boxed_slice())
    }

    /// The bytes.
    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }

    /// The lines. The x of a caret place is exact to 1/256 pt.
    pub fn decode(&self) -> Result<PageLines, LineError> {
        let mut r = Reader { b: &self.0, at: 0 };
        let lines = r.page()?;
        match r.at == r.b.len() {
            true => Ok(lines),
            false => Err(r.error("bytes after the end")),
        }
    }
}

fn flags_of(flags: &[(bool, u8)]) -> u8 {
    let on = flags.iter().filter(|(on, _)| *on);
    on.fold(0, |all, (_, bit)| all | bit)
}

struct Out(Vec<u8>);

impl Out {
    fn var(&mut self, mut v: u32) {
        while v >= 0x80 {
            self.0.push(v as u8 | 0x80);
            v >>= 7;
        }
        self.0.push(v as u8);
    }

    fn len(&mut self, n: usize) {
        self.var(n as u32);
    }

    fn f32(&mut self, v: f32) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }

    fn rect(&mut self, r: &Rect) {
        for v in [r.x, r.y, r.w, r.h] {
            self.f32(v);
        }
    }

    fn str(&mut self, s: &str) {
        self.len(s.len());
        self.0.extend_from_slice(s.as_bytes());
    }

    fn line(&mut self, l: &TextLine) {
        let mut steps = l.places.windows(2).map(|w| w[1].offset - w[0].offset);
        let dense = steps.all(|s| s == 1);
        let ending = match l.ending {
            LineEnding::Wrap => 0,
            LineEnding::Break => 1,
            LineEnding::PageBreak => 2,
            LineEnding::End => 3,
        };
        let label = l.label.is_some();
        let flags = flags_of(&[(label, LABEL), (dense, DENSE), (l.gaps, GAPS)]);
        self.0.push(ending | flags);
        self.var(l.start);
        self.var(l.end - l.start);
        for v in [l.top, l.bottom, l.baseline, l.ascent, l.descent] {
            self.f32(v);
        }
        if let Some(label) = &l.label {
            self.str(&label.text);
            self.f32(label.x0);
            self.f32(label.x1);
            self.var(label.style);
        }
        self.len(l.places.len());
        let mut last: Option<(u32, i32)> = None;
        for p in &l.places {
            let x = (p.x * STEPS).round() as i32;
            match last {
                None => {
                    self.var(p.offset - l.start);
                    self.var(((x << 1) ^ (x >> 31)) as u32);
                }
                Some((offset, before)) => {
                    if !dense {
                        self.var(p.offset - offset);
                    }
                    self.var(x.wrapping_sub(before) as u32);
                }
            }
            last = Some((p.offset, x));
        }
        self.len(l.styles.len());
        let mut end = l.start;
        for r in &l.styles {
            self.var(r.start - end);
            self.var(r.end - r.start);
            self.var(r.style);
            end = r.end;
        }
    }
}

struct Reader<'a> {
    b: &'a [u8],
    at: usize,
}

impl Reader<'_> {
    fn error(&self, what: &'static str) -> LineError {
        LineError { what, at: self.at }
    }

    fn take(&mut self, n: usize) -> Result<&[u8], LineError> {
        let end = self.at.checked_add(n).filter(|&e| e <= self.b.len());
        let end = end.ok_or_else(|| self.error("cut"))?;
        let from = std::mem::replace(&mut self.at, end);
        Ok(&self.b[from..end])
    }

    fn array<const N: usize>(&mut self) -> Result<[u8; N], LineError> {
        let mut out = [0; N];
        out.copy_from_slice(self.take(N)?);
        Ok(out)
    }

    fn u8(&mut self) -> Result<u8, LineError> {
        Ok(self.array::<1>()?[0])
    }

    fn flags(&mut self, known: u8) -> Result<u8, LineError> {
        let v = self.u8()?;
        match v & !known {
            0 => Ok(v),
            _ => Err(self.error("unknown flags")),
        }
    }

    fn f32(&mut self) -> Result<f32, LineError> {
        let v = f32::from_le_bytes(self.array()?);
        match v.is_finite() {
            true => Ok(v),
            false => Err(self.error("not a finite number")),
        }
    }

    fn rect(&mut self) -> Result<Rect, LineError> {
        Ok(Rect::new(
            self.f32()?,
            self.f32()?,
            self.f32()?,
            self.f32()?,
        ))
    }

    fn var(&mut self) -> Result<u32, LineError> {
        let mut v = 0u32;
        for shift in [0, 7, 14, 21, 28] {
            let b = self.u8()?;
            let bits = u32::from(b & 0x7F);
            if shift == 28 && bits > 0x0F {
                break;
            }
            v |= bits << shift;
            if b < 0x80 {
                return Ok(v);
            }
        }
        Err(self.error("number too large"))
    }

    /// A count of things that take at least `size` bytes each.
    fn count(&mut self, size: usize) -> Result<usize, LineError> {
        let n = self.var()? as usize;
        match n <= (self.b.len() - self.at) / size {
            true => Ok(n),
            false => Err(self.error("cut")),
        }
    }

    fn str(&mut self) -> Result<String, LineError> {
        let n = self.var()? as usize;
        let text = std::str::from_utf8(self.take(n)?).map(str::to_string);
        text.map_err(|_| self.error("not UTF-8"))
    }

    /// `from` and a step of at least `least`, at most `end`.
    fn step(&mut self, from: u32, least: u32, end: u32) -> Result<u32, LineError> {
        let step = self.var()?;
        let to = from.checked_add(step).filter(|&t| t <= end);
        to.filter(|_| step >= least)
            .ok_or_else(|| self.error("offset out of place"))
    }

    fn style(&mut self, styles: usize) -> Result<u32, LineError> {
        let i = self.var()?;
        match (i as usize) < styles {
            true => Ok(i),
            false => Err(self.error("no such style")),
        }
    }

    fn page(&mut self) -> Result<PageLines, LineError> {
        if self.array()? != MAGIC {
            return Err(self.error("another format"));
        }
        if u16::from_le_bytes(self.array()?) != VERSION || self.array()? != [0u8, 0] {
            return Err(self.error("another version"));
        }
        let n = self.count(14)?;
        let mut styles = Vec::with_capacity(n);
        for _ in 0..n {
            let (font, size, shift) = (self.str()?, self.f32()?, self.f32()?);
            let color = Rgba(u32::from_le_bytes(self.array()?));
            let flags = self.flags(UNDERLINE | STRIKE | CAPS | SMALL_CAPS)?;
            styles.push(LineStyle {
                font,
                size,
                shift,
                color,
                underline: flags & UNDERLINE != 0,
                strike: flags & STRIKE != 0,
                caps: flags & CAPS != 0,
                small_caps: flags & SMALL_CAPS != 0,
            });
        }
        let n = self.count(19)?;
        let mut pieces = Vec::with_capacity(n);
        for _ in 0..n {
            let paragraph = self.var()?;
            let flags = self.flags(CELL | CLIP)?;
            let rect = self.rect()?;
            let cell = (flags & CELL != 0).then(|| self.rect()).transpose()?;
            let clip = (flags & CLIP != 0).then(|| self.rect()).transpose()?;
            let n = self.count(27)?;
            let mut lines = Vec::with_capacity(n);
            for _ in 0..n {
                lines.push(self.line(styles.len())?);
            }
            pieces.push(TextPiece {
                paragraph,
                rect,
                cell,
                clip,
                lines,
            });
        }
        Ok(PageLines { styles, pieces })
    }

    fn line(&mut self, styles: usize) -> Result<TextLine, LineError> {
        let flags = self.flags(3 | LABEL | DENSE | GAPS)?;
        let ending = match flags & 3 {
            0 => LineEnding::Wrap,
            1 => LineEnding::Break,
            2 => LineEnding::PageBreak,
            _ => LineEnding::End,
        };
        let start = self.var()?;
        let end = self.step(start, 0, u32::MAX)?;
        let (top, bottom, baseline) = (self.f32()?, self.f32()?, self.f32()?);
        let (ascent, descent) = (self.f32()?, self.f32()?);
        let label = (flags & LABEL != 0)
            .then(|| {
                Ok(LineLabel {
                    text: self.str()?,
                    x0: self.f32()?,
                    x1: self.f32()?,
                    style: self.style(styles)?,
                })
            })
            .transpose()?;

        let dense = flags & DENSE != 0;
        let n = self.count(1)?;
        let mut places = Vec::with_capacity(n);
        if n == 0 {
            return Err(self.error("a line without a place"));
        }
        let mut offset = self.step(start, 0, end)?;
        let x = self.var()?;
        let mut x = (x >> 1) as i32 ^ -((x & 1) as i32);
        for i in 0..n {
            if i > 0 {
                offset = match dense {
                    true => Some(offset).filter(|&o| o < end).map(|o| o + 1),
                    false => Some(self.step(offset, 1, end)?),
                }
                .ok_or_else(|| self.error("offset out of place"))?;
                let to = x.checked_add_unsigned(self.var()?);
                x = to.ok_or_else(|| self.error("number too large"))?;
            }
            places.push(CaretPlace {
                offset,
                x: x as f32 / STEPS,
            });
        }

        let n = self.count(3)?;
        let mut runs = Vec::with_capacity(n);
        let mut at = start;
        for _ in 0..n {
            let from = self.step(at, 0, end)?;
            at = self.step(from, 0, end)?;
            let style = self.style(styles)?;
            runs.push(StyleRun {
                start: from,
                end: at,
                style,
            });
        }
        Ok(TextLine {
            start,
            end,
            ending,
            top,
            bottom,
            baseline,
            ascent,
            descent,
            label,
            places,
            gaps: flags & GAPS != 0,
            styles: runs,
        })
    }
}
