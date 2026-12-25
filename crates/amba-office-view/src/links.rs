//! The answers for a page, written down: where the arrow keys go from each of its lines.

use crate::answer::{Area, Dir, NoAnswer};
use crate::input::{Line, LineEnding, Story};
use crate::model::{At, TextModel};
use crate::turned::Turned;
use crate::ways::Ways;

/// What a page viewer follows on one page, from [`TextModel::links`]. Pieces and lines are those of
/// the [`Page`](crate::Page), in its order.
#[derive(Clone, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct PageLinks {
    /// The pieces of the page.
    pub pieces: Vec<PieceLinks>,
}

/// The links of the lines of a piece.
#[derive(Clone, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct PieceLinks {
    /// The text it belongs to.
    pub story: Story,
    /// See [`Piece::repeated`](crate::Piece::repeated).
    pub repeated: bool,
    /// The lines.
    pub lines: Vec<LineLinks>,
}

/// A line of any page.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct To {
    /// The page, counted from 0.
    pub page: u32,
    /// The piece on it.
    pub piece: u32,
    /// The line in it.
    pub line: u32,
}

/// The lines a step by line can take.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct Links {
    /// The one that is taken before the first limit.
    pub first: To,
    /// From which x on another one is taken: the last whose limit is not greater than the caret's x.
    pub more: Vec<(f32, To)>,
}

/// Where the keys go from a line. Up and down are those of a person who edits the text the line
/// belongs to: headers and footers for a line in one of them, else the document.
#[derive(Clone, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct LineLinks {
    /// Up; `None`: to the line's own start.
    pub up: Option<Links>,
    /// Down; `None`: to the line's own end.
    pub down: Option<Links>,
    /// The line before it in the text, and whether that one wraps to this one at one offset.
    pub previous: Option<(To, bool)>,
    /// The line after it in the text, and whether this one wraps to it at one offset.
    pub next: Option<(To, bool)>,
    /// Copied text has a line break after this line, when more follows.
    pub breaks: bool,
    /// The places at which words start or end, by index, with their bits: 1 a step by word forward
    /// stops there, 2 one back does, 4 a word, a run of spaces or a single sign starts or ends, 8 a
    /// double click on the word that ends there takes the space after it.
    pub marks: Vec<(u32, u8)>,
    /// Text drawn from right to left.
    pub turned: Vec<TurnedLinks>,
    /// The places after which text has no places of its own ([`NoAnswer::RightToLeft`]).
    pub unknown: Vec<u32>,
}

/// The places inside text drawn from right to left. Its x are estimates, its offsets are exact.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct TurnedLinks {
    /// The index of the place at its left end.
    pub first: u32,
    /// The offsets of its places from the second to the last but one, each as the step from the
    /// place before.
    pub steps: Vec<u32>,
    /// For each letter, left to right: its width in 128ths of a point, the place before it in the
    /// text, and the place at its right edge. Places are counted from `first`.
    pub letters: Vec<(u32, u32, u32)>,
}

impl TurnedLinks {
    fn of(t: &Turned, line: &Line) -> TurnedLinks {
        let places = &line.places[t.first as usize..t.last()];
        let left = places[0].x;
        let mut last = 0;
        let letters = t.letters.iter().map(|l| {
            let right = ((l.right - left) * 128.0).round().max(0.0) as u32;
            let width = right.saturating_sub(last);
            last = right;
            (width, l.letter, l.place)
        });
        let steps = places.windows(2).map(|w| w[1].offset - w[0].offset);
        TurnedLinks {
            first: t.first,
            steps: steps.collect(),
            letters: letters.collect(),
        }
    }
}

impl From<At> for To {
    fn from(a: At) -> To {
        To {
            page: a.page,
            piece: a.piece,
            line: a.line,
        }
    }
}

impl TextModel {
    /// The links of page `page`. It needs the pages around as well: [`NoAnswer::Page`] says which
    /// one is not loaded.
    pub fn links(&self, page: u32) -> Result<PageLinks, NoAnswer> {
        if let Some(e) = self.missing(Some(page), crate::Edge::First) {
            return Err(e);
        }
        let pieces = self.loaded(page).map_or(&[][..], |l| &l.page.pieces);
        let mut known = Known::default();
        let mut out = PageLinks::default();
        for (n, piece) in pieces.iter().enumerate() {
            let lines = 0..piece.lines.len() as u32;
            let lines = lines.map(|line| {
                let at = At {
                    page,
                    piece: n as u32,
                    line,
                };
                self.line_links(at, &mut known)
            });
            out.pieces.push(PieceLinks {
                story: piece.story,
                repeated: piece.repeated,
                lines: lines.collect::<Result<_, _>>()?,
            });
        }
        Ok(out)
    }

    fn line_links(&self, at: At, known: &mut Known) -> Result<LineLinks, NoAnswer> {
        let line = self.line(at);
        let mut out = LineLinks::default();
        if line.places.is_empty() {
            return Ok(out);
        }
        let area = match self.piece(at).story.is_header_or_footer() {
            true => Area::HeadersAndFooters,
            false => Area::Text,
        };
        let mut links = |dir| -> Result<Option<Links>, NoAnswer> {
            Ok(self.ways(at, dir, area)?.map(|w| known.links(w)))
        };
        (out.up, out.down) = (links(Dir::Back)?, links(Dir::Forward)?);
        let previous = self.line_beside(at, Dir::Back)?;
        out.previous = previous.map(|p| (p.into(), self.wraps_to(p, at)));
        let next = self.line_beside(at, Dir::Forward)?;
        out.next = next.map(|n| (n.into(), self.wraps_to(at, n)));
        out.breaks = matches!(line.ending, LineEnding::End | LineEnding::PageBreak);
        out.marks = self.marks(at)?;
        let turned = line.turned.iter();
        out.turned = turned.map(|t| TurnedLinks::of(t, line)).collect();
        let unknown = (0..self.last(at)).filter(|i| self.is_turned(at, *i));
        out.unknown = unknown.map(|i| i as u32).collect();
        Ok(out)
    }
}

/// The lines of a row all have the same choice below them, so the last one is kept.
#[derive(Default)]
struct Known(Option<(Ways, Links)>);

impl Known {
    fn links(&mut self, ways: Ways) -> Links {
        if let Some((_, links)) = self.0.as_ref().filter(|k| k.0 == ways) {
            return links.clone();
        }
        let (first, more) = ways.limits();
        let more = more.into_iter().map(|(x, to)| (x, to.into()));
        let links = Links {
            first: first.into(),
            more: more.collect(),
        };
        self.0 = Some((ways, links.clone()));
        links
    }
}

impl LineLinks {
    /// All lines of other places this one leads to.
    pub(crate) fn all(&self) -> impl Iterator<Item = To> + '_ {
        let ways = [&self.up, &self.down].into_iter().flatten();
        let ways = ways.flat_map(|l| std::iter::once(l.first).chain(l.more.iter().map(|m| m.1)));
        let beside = [self.previous, self.next].into_iter().flatten();
        ways.chain(beside.map(|b| b.0))
    }
}

impl PageLinks {
    /// The pages the links of page `page` depend on: a change on no other page changes them.
    ///
    /// They lead to the nearest text, over pages without any. Where they lead nowhere, text on any
    /// page that way would change that; the range then goes on to the largest number there is. One
    /// page more at each end counts, on which the row of a table can come to go on.
    pub fn depends_on(&self, page: u32) -> std::ops::RangeInclusive<u32> {
        let lines = self.pieces.iter().flat_map(|p| &p.lines);
        let pages: Vec<u32> = lines.flat_map(LineLinks::all).map(|to| to.page).collect();
        let first = pages.iter().filter(|p| **p < page).min();
        let last = pages.iter().filter(|p| **p > page).max();
        // One line that leads nowhere is enough: the header here can be the first one of all.
        let lines = || self.pieces.iter().flat_map(|p| &p.lines);
        let first = first.filter(|_| lines().all(|l| l.up.is_some()));
        let last = last.filter(|_| lines().all(|l| l.down.is_some()));
        let first = first.map_or(0, |p| p.saturating_sub(1));
        first..=last.map_or(u32::MAX, |p| p.saturating_add(1))
    }
}
