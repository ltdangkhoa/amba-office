//! What the model answers.

use std::fmt;

/// Which way a step goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Dir {
    /// To the start of the text: left, up.
    Back,
    /// To its end: right, down.
    Forward,
}

/// The first or the last of something.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Edge {
    /// The first.
    First,
    /// The last.
    Last,
}

/// Which of its two lines a place belongs to.
///
/// Where a line wraps, one offset is two places: after the last character of the upper line and
/// before the first one of the lower line. The same goes for a page or column break, which is no
/// character. Every other place is [`After`](Side::After).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Side {
    /// With the character before it: the end of the upper line.
    Before,
    /// With the character after it: the start of the lower line.
    #[default]
    After,
}

/// A place of the caret.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct Place {
    /// The page, counted from 0.
    pub page: u32,
    /// The piece: an index of [`Page::pieces`](crate::Page::pieces).
    pub piece: u32,
    /// The line: an index of [`Piece::lines`](crate::Piece::lines).
    pub line: u32,
    /// The paragraph, as an edit names it.
    pub paragraph: u32,
    /// The offset in its text, as an edit names it.
    pub offset: u32,
    /// Which line, where the offset has two.
    pub side: Side,
}

/// The caret's bar on its page.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct CaretBox {
    /// The page, counted from 0.
    pub page: u32,
    /// The x of the bar.
    pub x: f32,
    /// Its top.
    pub y: f32,
    /// Its height: as far as the line's text reaches.
    pub h: f32,
}

/// Where a place stands on its line.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct Spot {
    /// Its index in [`Line::places`](crate::Line::places).
    pub index: u32,
    /// Its x on the page.
    pub x: f32,
    /// The x is an estimate: the place is inside text drawn from right to left
    /// ([`Line::turned`](crate::Line::turned)). The offset is exact.
    pub estimated: bool,
}

/// The text between two places of one story.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Range {
    /// One end.
    pub from: Place,
    /// The other one; it may stand before `from`.
    pub to: Place,
}

impl Range {
    /// The text between two places, in either order.
    pub fn new(from: Place, to: Place) -> Range {
        Range { from, to }
    }
}

/// Which text a person edits: what takes the pointer, and where a step by line can end.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Area {
    /// Everything but headers and footers.
    #[default]
    Text,
    /// Headers and footers alone, while a person edits them.
    HeadersAndFooters,
}

/// Why there is no answer. The model never guesses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum NoAnswer {
    /// The answer needs a page that is not loaded, from its first or last line of this text on.
    /// Load the page and ask the same again.
    Page {
        /// The page to load.
        page: u32,
        /// Where on it the text goes on.
        line: Edge,
    },
    /// It is inside text drawn from right to left, whose letters have no places. The two ends of
    /// that text are known.
    RightToLeft {
        /// The end with the smaller offset.
        before: Place,
        /// The end with the larger offset.
        after: Place,
    },
    /// There is no such text on the loaded pages: a page without lines, a paragraph that has
    /// none, or a range from one story into another.
    Nowhere,
}

impl fmt::Display for NoAnswer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            NoAnswer::Page { page, line } => {
                let line = match line {
                    Edge::First => "first",
                    Edge::Last => "last",
                };
                write!(
                    f,
                    "page {page} is not loaded, the text goes on at its {line} line"
                )
            }
            NoAnswer::RightToLeft { .. } => f.write_str("inside text drawn from right to left"),
            NoAnswer::Nowhere => f.write_str("no text there"),
        }
    }
}

impl std::error::Error for NoAnswer {}
