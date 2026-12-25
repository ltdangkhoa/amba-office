//! What the text lines of a page are made of. A layout notes only this; the lines with their caret
//! places are built when a page is asked for. After an edit most pages are made of the same
//! paragraphs as before, at the same places, and nothing is built for them.

use std::sync::{Arc, OnceLock, Weak};

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use super::super::floats::Beside;
use super::super::measure::{LineBox, MPara};
use super::{
    Capitals, LineBytes, LineEnding, LineStyle, PageLines, PieceLines, TextOffsets, TurnedText,
};
use crate::display::Rect;
use crate::text::LaidParagraph;

/// The text lines of one page, built and encoded when they are asked for.
///
/// Two are equal when their lines are.
#[derive(Clone, Debug)]
pub struct RecordedLines {
    /// What they are made of; `None` when they were read from bytes.
    pieces: Option<Vec<Piece>>,
    encoded: OnceLock<LineBytes>,
    /// Set together with `encoded`.
    turned: OnceLock<Vec<TurnedText>>,
}

impl Default for RecordedLines {
    /// Of a page without text.
    fn default() -> RecordedLines {
        RecordedLines {
            pieces: Some(Vec::new()),
            encoded: OnceLock::new(),
            turned: OnceLock::new(),
        }
    }
}

impl RecordedLines {
    /// Adds a piece of a paragraph, with the table cell and the text box it is in.
    pub(crate) fn push(
        &mut self,
        paragraph: u32,
        rect: Rect,
        (cell, clip): (Option<Rect>, Option<Rect>),
        source: PieceSource,
    ) {
        self.pieces.get_or_insert_default().push(Piece {
            paragraph,
            rect,
            cell,
            clip,
            source,
        });
    }

    /// The lines as bytes, built by the first call. `None` after [`release`](Self::release).
    pub fn encoded(&self) -> Option<&LineBytes> {
        if self.encoded.get().is_none() {
            let (lines, turned) = self.build()?;
            let _ = self.turned.set(turned);
            return Some(self.encoded.get_or_init(|| LineBytes::of(&lines)));
        }
        self.encoded.get()
    }

    /// The text of the lines that is drawn from right to left, letter by letter: what the lines
    /// leave out ([`TextLine::gaps`](super::TextLine::gaps)). Empty when they were read from bytes
    /// or [released](Self::release).
    pub fn turned(&self) -> &[TurnedText] {
        self.encoded();
        self.turned.get().map_or(&[], Vec::as_slice)
    }

    /// Where the pieces of `paragraph` stand on this page, also after
    /// [`release`](Self::release).
    pub(crate) fn stands(&self, paragraph: u32) -> impl Iterator<Item = Standing<'_>> {
        let pieces = self.pieces.iter().flatten();
        pieces
            .filter(move |p| p.paragraph == paragraph)
            .map(|p| Standing {
                rect: p.rect,
                segment: p.source.segment,
                line: p.source.line,
                end: p.source.lines.last().map_or(0, |l| l.chars.1),
                beside: p.source.beside.as_ref(),
            })
    }

    /// Whether the lines were built.
    pub fn is_encoded(&self) -> bool {
        self.encoded.get().is_some()
    }

    fn build(&self) -> Option<(PageLines, Vec<TurnedText>)> {
        let mut page = PageLines::default();
        let mut turned = Vec::new();
        for (piece, p) in self.pieces.as_ref()?.iter().enumerate() {
            let mut lines = PieceLines::of(&p.source)?;
            let piece = piece as u32;
            let own = std::mem::take(&mut lines.turned).into_iter();
            turned.extend(own.map(|t| TurnedText { piece, ..t }));
            page.push(p.paragraph, p.rect, (p.cell, p.clip), lines);
        }
        Some((page, turned))
    }

    /// Whether both are made of the same: the same lines then, known without building them. Two
    /// layouts have the same paragraphs in memory when they ran with one
    /// [`LayoutCache`](crate::docx_layout::LayoutCache). `false` says nothing.
    pub fn same_source(&self, other: &RecordedLines) -> bool {
        match (&self.pieces, &other.pieces) {
            (Some(a), Some(b)) => a.len() == b.len() && a.iter().zip(b).all(|(a, b)| a.same(b)),
            _ => false,
        }
    }

    /// Lets go of the text and of the lines built. What is left compares with a newer version and
    /// keeps no paragraph in memory.
    pub fn release(&mut self) {
        self.encoded = OnceLock::new();
        self.turned = OnceLock::new();
        for p in self.pieces.iter_mut().flatten() {
            for l in &mut p.source.laid {
                l.release();
            }
        }
    }
}

impl PartialEq for RecordedLines {
    fn eq(&self, other: &RecordedLines) -> bool {
        self.same_source(other)
            || matches!((self.encoded(), other.encoded()), (Some(a), Some(b)) if a == b)
    }
}

impl Serialize for RecordedLines {
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        let bytes = self.encoded();
        let bytes = bytes.ok_or_else(|| serde::ser::Error::custom("the lines were released"))?;
        bytes.serialize(to)
    }
}

impl<'de> Deserialize<'de> for RecordedLines {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<RecordedLines, D::Error> {
        Ok(RecordedLines {
            pieces: None,
            encoded: LineBytes::deserialize(from)?.into(),
            turned: OnceLock::new(),
        })
    }
}

/// Where a piece of a paragraph stands ([`RecordedLines::stands`]).
#[derive(Clone, Copy, Debug)]
pub(crate) struct Standing<'a> {
    pub rect: Rect,
    /// The part of the paragraph between two breaks.
    pub segment: u32,
    /// Its first line there.
    pub line: usize,
    /// The end of its characters as the page shows them.
    pub end: u32,
    /// What the lines of the segment keep clear of.
    pub beside: Option<&'a Arc<Beside>>,
}

/// A piece of a paragraph where it stands on the page.
#[derive(Clone, Debug)]
struct Piece {
    paragraph: u32,
    rect: Rect,
    cell: Option<Rect>,
    clip: Option<Rect>,
    source: PieceSource,
}

impl Piece {
    /// Everything a piece's lines are made from is compared, by name: a new field does not compile
    /// until it is here. The numbers of the looks on the page come from the pieces in their order,
    /// so they are the same when all pieces are.
    fn same(&self, other: &Piece) -> bool {
        let Piece {
            // Its number, moved by paragraphs added before it. It says the story too: a header's,
            // note's or text box's paragraphs count from `STORY_BASE`.
            paragraph,
            // The box, the cell and the text box, moved by anything that grew above.
            rect,
            cell,
            clip,
            source,
        } = self;
        *paragraph == other.paragraph
            && *rect == other.rect
            && *cell == other.cell
            && *clip == other.clip
            && source.same(&other.source)
    }
}

/// What the lines of a piece are made from: some lines of a measured paragraph ([`MPara`]).
#[derive(Clone, Debug)]
pub(crate) struct PieceSource {
    pub(super) laid: Vec<Shaped>,
    pub(super) hidden: Vec<Vec<usize>>,
    pub(super) lines: Vec<LineBox>,
    pub(super) offsets: TextOffsets,
    pub(super) typed: Option<LineStyle>,
    pub(super) capitals: Arc<[Capitals]>,
    pub(super) closing: Option<LineEnding>,
    pub(super) x: f32,
    pub(super) top: f32,
    pub(super) segment: u32,
    pub(super) line: usize,
    pub(super) beside: Option<Arc<Beside>>,
}

impl PieceSource {
    /// Lines `k..j` of `m`, drawn with the box at `x` and line `k`'s top at `top`.
    pub(crate) fn of(m: &MPara, k: usize, j: usize, x: f32, top: f32) -> PieceSource {
        let closing = match m.last {
            true => LineEnding::End,
            false => LineEnding::PageBreak,
        };
        PieceSource {
            laid: m.laid.iter().cloned().map(Shaped::Kept).collect(),
            hidden: m.hidden.clone(),
            lines: m.lines.get(k..j).unwrap_or_default().to_vec(),
            offsets: m.offsets.clone(),
            typed: m.typed.clone(),
            capitals: m.capitals.clone(),
            closing: (j == m.lines.len()).then_some(closing),
            x,
            top,
            segment: m.segment,
            line: k,
            beside: m.beside.clone(),
        }
    }

    /// The offsets of the first character and after the last one.
    pub(crate) fn range(&self) -> Option<(u32, u32)> {
        let (first, last) = (self.lines.first()?, self.lines.last()?);
        let at = |shown| self.offsets.floor(shown);
        Some((at(first.chars.0), at(last.chars.1)))
    }

    /// The offsets of the pictures on the lines, in order.
    pub(crate) fn objects(&self) -> impl Iterator<Item = u32> + '_ {
        let all = self.lines.iter().flat_map(|l| &l.objects);
        all.map(|o| self.offsets.floor(o.4))
    }

    /// See [`Piece::same`].
    fn same(&self, other: &PieceSource) -> bool {
        let PieceSource {
            // The text as shown, its looks and its breaks into lines: the paragraph kept since the
            // older layout. Its key holds the numbers of notes and of list items, what the fields
            // on this page show, and the width.
            laid,
            // The runs that are pictures.
            hidden,
            // Which lines stand here, with their characters and pictures.
            lines,
            // From what is shown to the characters of the file: a field's text in the file can
            // change while it shows the same number, and a run or a break can start inside a
            // letter.
            offsets,
            // The look of text typed into an empty paragraph: that of its mark, which draws
            // nothing.
            typed,
            // Which runs are in capitals: a text can be typed in the letters it shows.
            capitals,
            // Whether the paragraph goes on after a page or column break.
            closing,
            // Where it is drawn.
            x,
            top,
            // Which lines of the paragraph they are.
            segment,
            line,
            // What they keep clear of. It is not compared: the lines show it.
            beside: _,
        } = self;
        *x == other.x
            && *top == other.top
            && laid.len() == other.laid.len()
            && laid.iter().zip(&other.laid).all(|(a, b)| a.is(b))
            && *lines == other.lines
            && *offsets == other.offsets
            && *hidden == other.hidden
            && *typed == other.typed
            && *capitals == other.capitals
            && *closing == other.closing
            && *segment == other.segment
            && *line == other.line
    }
}

/// A paragraph the text engine laid out.
#[derive(Clone, Debug)]
pub(super) enum Shaped {
    Kept(Arc<LaidParagraph>),
    /// Of an older version: its text is free to go, and no other paragraph takes its address.
    Released(Weak<LaidParagraph>),
}

impl Shaped {
    pub(super) fn get(&self) -> Option<&LaidParagraph> {
        match self {
            Shaped::Kept(laid) => Some(laid),
            Shaped::Released(_) => None,
        }
    }

    fn release(&mut self) {
        if let Shaped::Kept(laid) = self {
            *self = Shaped::Released(Arc::downgrade(laid));
        }
    }

    /// Whether both are one paragraph in memory, which never changes.
    fn is(&self, other: &Shaped) -> bool {
        let at = |s: &Shaped| match s {
            Shaped::Kept(laid) => Arc::as_ptr(laid),
            Shaped::Released(laid) => laid.as_ptr(),
        };
        std::ptr::eq(at(self), at(other))
    }
}

#[cfg(test)]
#[path = "recorded_tests.rs"]
mod tests;
