//! Words, paragraphs, and what is between two places.

use std::cmp::Ordering;

use crate::answer::{Dir, Edge, NoAnswer, Place, Range};
use crate::chars::{self, Class};
use crate::input::{LineEnding, Rect};
use crate::model::{text_band, At, Pos, TextModel};

impl TextModel {
    /// The word at `place`: of the character after it, at the end of a line of the one before it.
    /// Beside a word it is the run of spaces or the one sign there; on an empty line it is empty.
    ///
    /// Where letters from right to left have no places it is known only when they are one word.
    pub fn word(&self, place: Place) -> Result<Range, NoAnswer> {
        let (from, to, _) = self.word_around(place)?;
        Ok(Range::new(self.place_at(from), self.place_at(to)))
    }

    /// The word at `place` with the space after it, as a double click takes it: text typed over
    /// it then leaves no double space. The space stays when it ends the paragraph or a sign of
    /// punctuation follows it. A tab is no such space.
    pub fn word_and_space(&self, place: Place) -> Result<Range, NoAnswer> {
        let (from, (at, i), class) = self.word_around(place)?;
        let word = Range::new(self.place_at(from), self.place_at((at, i)));
        Ok(match class == Class::Word && self.takes_space((at, i))? {
            true => Range {
                to: self.place_at((at, i + 1)),
                ..word
            },
            false => word,
        })
    }

    /// Whether a double click on the word that ends at a place takes the space after it.
    pub(crate) fn takes_space(&self, (at, i): Pos) -> Result<bool, NoAnswer> {
        let is_space = i < self.last(at) && self.class(at, i) == Class::Space;
        if !is_space || self.step_chars(at, i).contains(&'\t') {
            return Ok(false);
        }
        let end = self.line(at).places[i + 1].offset;
        let after = match self.between(at, end, end + 1).first() {
            Some(c) => Some(*c),
            None => self.next_letter(at)?,
        };
        Ok(after.is_some_and(|c| !chars::punctuation(c)))
    }

    /// The whole paragraph of `place`, over all pages it is on.
    pub fn paragraph(&self, place: Place) -> Result<Range, NoAnswer> {
        let (at, _) = self.find(place)?;
        let own = |a: &At| self.piece(*a).paragraph == self.piece(at).paragraph;
        let (mut first, mut last) = (at, at);
        while let Some(up) = self.line_above(first)?.filter(own) {
            first = up;
        }
        while self.line(last).ending != LineEnding::End {
            match self.line_beside(last, Dir::Forward)?.filter(own) {
                Some(down) => last = down,
                None => break,
            }
        }
        let end = (last, self.last(last));
        Ok(Range::new(self.place_at((first, 0)), self.place_at(end)))
    }

    /// The boxes that cover a range on page `page`, one for each line with characters of it, as
    /// high as the line's text. In a text box only what the box shows. Text drawn from right to left
    /// can need several boxes on a line.
    pub fn rects(&self, range: Range, page: u32) -> Result<Vec<Rect>, NoAnswer> {
        let (from, to) = self.ends(range)?;
        if let Some(e) = self.missing(Some(page), Edge::First) {
            return Err(e);
        }
        let lines = self.lines_between(from, to);
        let lines = lines.into_iter().filter(|a| a.page == page);
        let rects = lines.flat_map(|at| {
            let (a, b) = self.part(at, from, to);
            let line = self.line(at);
            let (y, h) = text_band(line);
            let clip = self.piece(at).clip;
            let parts = line.parts(a, b).into_iter();
            parts.filter_map(move |(x, right)| {
                let rect = Rect::new(x, y, right - x, h);
                match clip {
                    Some(clip) => clip.common(&rect),
                    None => Some(rect),
                }
            })
        });
        Ok(rects.collect())
    }

    /// The characters of a range, as the paragraphs have them: tabs and line breaks too, but no
    /// pictures. A line break stands between two paragraphs and at a page break in one.
    ///
    /// Text shown in capitals, or a field that shows another number than the file has, is here as
    /// the file has it.
    pub fn text_of(&self, range: Range) -> Result<String, NoAnswer> {
        let (from, to) = self.ends(range)?;
        let (a, b) = (from.0.page, to.0.page);
        for page in a.min(b)..=a.max(b) {
            if let Some(e) = self.missing(Some(page), Edge::First) {
                return Err(e);
            }
        }
        let mut out = String::new();
        let mut above: Option<At> = None;
        for at in self.lines_between(from, to) {
            let line = self.line(at);
            if let Some(up) = above {
                let same = self.piece(up).paragraph == self.piece(at).paragraph;
                if !same || self.line(up).ending == LineEnding::PageBreak {
                    out.push('\n');
                }
            }
            above = Some(at);
            let start = match at == from.0 {
                true => line.places[from.1].offset,
                false => line.start,
            };
            let end = match at == to.0 {
                true => line.places[to.1].offset,
                false => line.end,
            };
            let text = self.between(at, start, end).iter();
            out.extend(text.filter(|c| **c != chars::PICTURE));
        }
        Ok(out)
    }

    /// The two ends in reading order.
    fn ends(&self, range: Range) -> Result<(Pos, Pos), NoAnswer> {
        let (a, b) = (self.find(range.from)?, self.find(range.to)?);
        let (p, q) = (self.piece(a.0), self.piece(b.0));
        let other_page = p.story.on_one_page() && a.0.page != b.0.page;
        if !p.story.goes_on_in(q.story) || other_page {
            return Err(NoAnswer::Nowhere);
        }
        Ok(match self.compare(a.0, b.0).then(a.1.cmp(&b.1)) {
            Ordering::Greater => (b, a),
            _ => (a, b),
        })
    }

    /// The loaded lines from one place to another, in reading order. A header row that is drawn
    /// again is no part of the text.
    fn lines_between(&self, from: Pos, to: Pos) -> Vec<At> {
        let (a, b) = (from.0, to.0);
        let mut lines: Vec<At> = match self.piece(a).story.on_one_page() {
            true => self.lines_of(a.page).collect(),
            false => self.all_lines().collect(),
        };
        lines.retain(|l| {
            let p = self.piece(*l);
            let known =
                *l == a || *l == b || (p.story.goes_on_in(self.piece(a).story) && !p.repeated);
            known
                && self.compare(*l, a) != Ordering::Less
                && self.compare(*l, b) != Ordering::Greater
        });
        lines.sort_by(|x, y| self.compare(*x, *y));
        lines
    }

    /// The first and the last place of a line that are in the range.
    fn part(&self, at: At, from: Pos, to: Pos) -> (usize, usize) {
        let a = if at == from.0 { from.1 } else { 0 };
        let b = if at == to.0 { to.1 } else { self.last(at) };
        (a, b)
    }

    /// The first character of the line after `at` when the paragraph goes on there.
    fn next_letter(&self, at: At) -> Result<Option<char>, NoAnswer> {
        if self.line(at).ending == LineEnding::End {
            return Ok(None);
        }
        let next = self.line_beside(at, Dir::Forward)?;
        let next = next.filter(|n| self.piece(*n).paragraph == self.piece(at).paragraph);
        Ok(next.and_then(|n| {
            let l = self.line(n);
            self.between(n, l.start, l.end).first().copied()
        }))
    }

    fn word_around(&self, place: Place) -> Result<(Pos, Pos, Class), NoAnswer> {
        let (at, i) = self.find(place)?;
        if self.last(at) == 0 {
            return Ok(((at, 0), (at, 0), Class::Other));
        }
        let i = i.min(self.last(at) - 1);
        let class = self.class(at, i);
        self.one_word(at, i)?;
        let (mut from, mut to) = ((at, i), (at, i + 1));
        if class == Class::Other {
            return Ok((from, to, class));
        }
        while let Some(back) = self.step_in_text(from, Dir::Back)? {
            if self.class(back.0, back.1) != class {
                break;
            }
            self.one_word(back.0, back.1)?;
            from = back;
        }
        while let Some(on) = self.step_in_text(to, Dir::Forward)? {
            if self.class(on.0, on.1) != class {
                break;
            }
            self.one_word(on.0, on.1)?;
            to = (on.0, on.1 + 1);
        }
        Ok((from, to, class))
    }

    /// Refuses letters without places that hold the border of a word.
    fn one_word(&self, at: At, i: usize) -> Result<(), NoAnswer> {
        let words = self.step_chars(at, i).iter().all(|c| chars::in_word(*c));
        match self.is_turned(at, i) && !words {
            true => Err(self.turned(at, i)),
            false => Ok(()),
        }
    }

    /// The place before the character that stands before (or after) a place, over the end of a
    /// line that wraps. `None` at the other ends of a line.
    pub(crate) fn step_in_text(&self, (at, i): Pos, dir: Dir) -> Result<Option<Pos>, NoAnswer> {
        match dir {
            Dir::Back if i > 0 => return Ok(Some((at, i - 1))),
            Dir::Forward if i < self.last(at) => return Ok(Some((at, i))),
            Dir::Back if self.line(at).start == 0 => return Ok(None),
            Dir::Forward if self.line(at).ending != LineEnding::Wrap => return Ok(None),
            _ => {}
        }
        let Some(to) = self.line_beside(at, dir)? else {
            return Ok(None);
        };
        Ok(match dir {
            Dir::Back if self.wraps_to(to, at) => {
                self.last(to).checked_sub(1).map(|last| (to, last))
            }
            Dir::Forward if self.wraps_to(at, to) && self.last(to) > 0 => Some((to, 0)),
            _ => None,
        })
    }
}
