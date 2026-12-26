//! The loaded pages, the order of their lines and the place of an offset.

use std::cmp::Ordering;
use std::collections::{BTreeSet, HashMap};
use std::sync::{Arc, OnceLock};

use crate::answer::{CaretBox, Dir, Edge, NoAnswer, Place, Side, Spot};
use crate::chars::{self, Class};
use crate::input::{Line, LineEnding, Page, Piece, Story};

/// Lengths closer than this are the same, points.
pub(crate) const NEAR: f32 = 0.5;

/// The text of a document, as far as its pages are loaded.
///
/// It keeps no caret and changes nothing: every call takes the place to start from and answers
/// with another one. After an edit, give it the pages that changed; a [`Place`] of before is then
/// found again by its paragraph and offset.
#[derive(Clone, Debug, Default)]
pub struct TextModel {
    pages: Vec<Option<Loaded>>,
    /// The pages that have notes, when the caller said it.
    with_notes: Option<BTreeSet<u32>>,
}

#[derive(Clone, Debug)]
pub(crate) struct Loaded {
    pub page: Arc<Page>,
    /// The characters of each piece.
    chars: Vec<Vec<char>>,
    /// For each text on the page, by [`Story::steps_as`], piece and line of the lines that have a
    /// place, in reading order. A slide can have thousands of texts, and no step looks at more
    /// than one of them.
    order: OnceLock<HashMap<Story, Vec<(u32, u32)>>>,
    /// For each piece in a cell the top of its row.
    row_tops: OnceLock<Vec<Option<f32>>>,
}

/// A line that is loaded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct At {
    pub page: u32,
    pub piece: u32,
    pub line: u32,
}

/// An index of the places of a line.
pub(crate) type Pos = (At, usize);

impl TextModel {
    /// A document of `page_count` pages, none of them loaded.
    pub fn new(page_count: u32) -> TextModel {
        let mut model = TextModel::default();
        model.set_page_count(page_count);
        model
    }

    /// The document has this many pages now. The ones past the end are let go.
    pub fn set_page_count(&mut self, page_count: u32) {
        self.pages.resize_with(page_count as usize, || None);
    }

    /// How many pages the document has.
    pub fn page_count(&self) -> u32 {
        self.pages.len() as u32
    }

    /// Loads page `index`, in place of what was known of it. A page past the end is not kept. An
    /// `Arc` of a page is shared, not copied, by the models that have it.
    pub fn set_page(&mut self, index: u32, page: impl Into<Arc<Page>>) {
        let page = page.into();
        if let Some(slot) = self.pages.get_mut(index as usize) {
            let chars = page.pieces.iter().map(|p| p.text.chars().collect());
            let chars = chars.collect();
            *slot = Some(Loaded {
                page,
                chars,
                order: OnceLock::new(),
                row_tops: OnceLock::new(),
            });
        }
    }

    /// The pages that have footnotes or endnotes. A step out of a note then asks for no other one;
    /// without this it asks for every page up to the next note.
    pub fn set_pages_with_notes(&mut self, pages: impl IntoIterator<Item = u32>) {
        self.with_notes = Some(pages.into_iter().collect());
    }

    /// Lets page `index` go.
    pub fn drop_page(&mut self, index: u32) {
        if let Some(slot) = self.pages.get_mut(index as usize) {
            *slot = None;
        }
    }

    /// Whether page `index` is loaded.
    pub fn has_page(&self, index: u32) -> bool {
        self.loaded(index).is_some()
    }

    /// The caret's bar at `place`.
    pub fn caret(&self, place: Place) -> Result<CaretBox, NoAnswer> {
        let (at, i) = self.find(place)?;
        let l = self.line(at);
        let (y, h) = text_band(l);
        Ok(CaretBox {
            page: at.page,
            x: l.places[i].x,
            y,
            h,
        })
    }

    /// Where `place` stands on its line.
    pub fn spot(&self, place: Place) -> Result<Spot, NoAnswer> {
        let (at, i) = self.find(place)?;
        let line = self.line(at);
        let inside = |t: &crate::Turned| i > t.first as usize && t.has_letter(i);
        Ok(Spot {
            index: i as u32,
            x: line.places[i].x,
            estimated: line.turned.iter().any(inside),
        })
    }

    /// The place before the character at `offset` of `paragraph`; of its end when the text is
    /// shorter. `side` says which one where the offset has two. A header is on many pages: the one
    /// nearest to page `near` is taken, which has to be loaded for that.
    ///
    /// Between two page breaks the offset has a third place, on an empty line. It is not found by
    /// its offset; the answer is the one above.
    ///
    /// Inside a character of several parts, or a number a field shows, it is the place before
    /// that. Inside text drawn from right to left it is [`NoAnswer::RightToLeft`].
    pub fn place(
        &self,
        paragraph: u32,
        offset: u32,
        side: Side,
        near: u32,
    ) -> Result<Place, NoAnswer> {
        let mut lines: Vec<At> = self.all_lines().collect();
        lines.retain(|a| self.piece(*a).paragraph == paragraph);
        if lines.iter().any(|a| !self.piece(*a).repeated) {
            lines.retain(|a| !self.piece(*a).repeated);
        }
        let own_page = lines.iter().any(|a| {
            let p = self.piece(*a);
            p.repeated || p.story.on_one_page()
        });
        if own_page {
            if let Some(e) = self.missing(Some(near), Edge::First) {
                return Err(e);
            }
            let page = lines.iter().map(|a| a.page);
            let page = page.min_by_key(|p| p.abs_diff(near));
            lines.retain(|a| Some(a.page) == page);
        }
        lines.sort_by(|a, b| self.compare(*a, *b));
        let first = *lines.first().ok_or(NoAnswer::Nowhere)?;
        let on = lines.iter().rev();
        let on = on
            .copied()
            .find(|a| self.line(*a).places[0].offset <= offset);
        let Some(mut at) = on else {
            // The paragraph starts above the pages that are loaded.
            self.line_beside(first, Dir::Back)?;
            return Ok(self.place_at((first, 0)));
        };
        let l = self.line(at);
        if offset >= l.end && l.ending != LineEnding::End {
            // It goes on somewhere: on a page that is loaded, or this is not the answer.
            self.line_beside(at, Dir::Forward)?;
        }
        let mut i = l.places.partition_point(|p| p.offset <= offset) - 1;
        if l.places[i].offset < offset && self.is_turned(at, i) {
            return Err(self.turned(at, i));
        }
        while side == Side::Before && i == 0 {
            match self.line_above(at)? {
                Some(up) if self.is_one_offset(up, at) => {
                    at = up;
                    i = self.last(up);
                }
                _ => break,
            }
        }
        Ok(self.place_at((at, i)))
    }

    /// The place `place` stands for on the pages as they are now.
    pub(crate) fn find(&self, place: Place) -> Result<Pos, NoAnswer> {
        let at = At {
            page: place.page,
            piece: place.piece,
            line: place.line,
        };
        if let Some(i) = self.known(at, place) {
            return Ok((at, i));
        }
        let now = self.place(place.paragraph, place.offset, place.side, place.page);
        let now = now.map_err(|e| match e {
            // Nothing of the paragraph is loaded, but its page is known.
            NoAnswer::Nowhere if !self.has_page(place.page) && place.page < self.page_count() => {
                NoAnswer::Page {
                    page: place.page,
                    line: Edge::First,
                }
            }
            e => e,
        })?;
        let at = At {
            page: now.page,
            piece: now.piece,
            line: now.line,
        };
        let i = self.known(at, now).ok_or(NoAnswer::Nowhere)?;
        Ok((at, i))
    }

    /// The index of `place` on line `at`, when it is there as it says.
    fn known(&self, at: At, place: Place) -> Option<usize> {
        let piece = self.loaded(at.page)?.page.pieces.get(at.piece as usize)?;
        let line = piece.lines.get(at.line as usize)?;
        let i = line
            .places
            .binary_search_by_key(&place.offset, |p| p.offset);
        let i = i.ok().filter(|_| piece.paragraph == place.paragraph)?;
        (self.place_at((at, i)).side == place.side).then_some(i)
    }

    pub(crate) fn place_at(&self, (at, i): Pos) -> Place {
        let (piece, line) = (self.piece(at), self.line(at));
        let goes_on = matches!(line.ending, LineEnding::Wrap | LineEnding::PageBreak);
        Place {
            page: at.page,
            piece: at.piece,
            line: at.line,
            paragraph: piece.paragraph,
            offset: line.places[i].offset,
            side: match goes_on && i == self.last(at) {
                true => Side::Before,
                false => Side::After,
            },
        }
    }

    pub(crate) fn loaded(&self, page: u32) -> Option<&Loaded> {
        self.pages.get(page as usize)?.as_ref()
    }

    /// The error that asks for page `page`; `None` when it is loaded or does not exist.
    pub(crate) fn missing(&self, page: Option<u32>, line: Edge) -> Option<NoAnswer> {
        let page = page.filter(|p| *p < self.page_count() && !self.has_page(*p))?;
        Some(NoAnswer::Page { page, line })
    }

    /// The same for the text `story`: `None` too for a page without notes when that is one.
    pub(crate) fn missing_of(
        &self,
        story: Story,
        page: Option<u32>,
        line: Edge,
    ) -> Option<NoAnswer> {
        let notes = self.with_notes.as_ref().filter(|_| story.is_note());
        let page = page.filter(|p| notes.is_none_or(|n| n.contains(p)));
        self.missing(page, line)
    }

    /// The piece of a line that is loaded.
    pub(crate) fn piece(&self, at: At) -> &Piece {
        let page = self.pages[at.page as usize].as_ref();
        &page.expect("a loaded page").page.pieces[at.piece as usize]
    }

    /// A line that is loaded. It has a place.
    pub(crate) fn line(&self, at: At) -> &Line {
        &self.piece(at).lines[at.line as usize]
    }

    /// The index of a line's last place.
    pub(crate) fn last(&self, at: At) -> usize {
        self.line(at).places.len() - 1
    }

    /// The characters of a piece, and the offset of the first.
    pub(crate) fn text(&self, at: At) -> (&[char], u32) {
        let page = self.pages[at.page as usize].as_ref();
        let chars = &page.expect("a loaded page").chars[at.piece as usize];
        (chars, self.piece(at).lines[0].start)
    }

    /// The characters of a piece between two offsets.
    pub(crate) fn between(&self, at: At, from: u32, to: u32) -> &[char] {
        let (chars, start) = self.text(at);
        let end = (to.saturating_sub(start) as usize).min(chars.len());
        let from = (from.saturating_sub(start) as usize).min(end);
        &chars[from..end]
    }

    /// The lines of a page that have a place.
    pub(crate) fn lines_of(&self, page: u32) -> impl Iterator<Item = At> + '_ {
        let pieces = self.loaded(page).map_or(&[][..], |l| &l.page.pieces);
        let at = move |piece: usize, line: usize| At {
            page,
            piece: piece as u32,
            line: line as u32,
        };
        pieces.iter().enumerate().flat_map(move |(p, piece)| {
            let lines = piece.lines.iter().enumerate();
            let lines = lines.filter(|(_, l)| !l.places.is_empty());
            lines.map(move |(l, _)| at(p, l))
        })
    }

    pub(crate) fn all_lines(&self) -> impl Iterator<Item = At> + '_ {
        (0..self.page_count()).flat_map(|p| self.lines_of(p))
    }

    /// The reading order of two lines of one story.
    pub(crate) fn compare(&self, a: At, b: At) -> Ordering {
        let key = |at: At| {
            let start = self.line(at).start;
            (self.piece(at).paragraph, start, at.page, at.piece, at.line)
        };
        key(a).cmp(&key(b))
    }

    /// Whether a step from `at` can take the line `to`: it is of the same story. From a header row
    /// that is drawn again a step goes on on that page.
    pub(crate) fn is_story_line(&self, at: At, to: At) -> bool {
        let (from, p) = (self.piece(at), self.piece(to));
        p.story.goes_on_in(from.story) && (from.repeated || !p.repeated)
    }

    /// Piece and line of the lines of page `page` to which a step from the text `story` goes on,
    /// in reading order.
    fn order(&self, page: u32, story: Story) -> &[(u32, u32)] {
        let Some(loaded) = self.loaded(page) else {
            return &[];
        };
        let order = loaded.order.get_or_init(|| {
            let mut lines: Vec<At> = self.lines_of(page).collect();
            lines.sort_by(|a, b| self.compare(*a, *b));
            let mut texts: HashMap<Story, Vec<(u32, u32)>> = HashMap::new();
            for a in lines {
                let text = texts.entry(self.piece(a).story.steps_as()).or_default();
                text.push((a.piece, a.line));
            }
            texts
        });
        order.get(&story.steps_as()).map_or(&[], Vec::as_slice)
    }

    /// The lines of page `page` to which a step from the text `story` goes on, in reading order.
    pub(crate) fn ordered(
        &self,
        page: u32,
        story: Story,
    ) -> impl DoubleEndedIterator<Item = At> + '_ {
        let order = self.order(page, story).iter();
        order.map(move |&(piece, line)| At { page, piece, line })
    }

    /// The lines of the text of `at` on page `page` that stand after `at` in reading order, or before it: the nearest
    /// one first.
    pub(crate) fn beyond(&self, page: u32, at: At, dir: Dir) -> Box<dyn Iterator<Item = At> + '_> {
        let ahead = match dir {
            Dir::Forward => Ordering::Greater,
            Dir::Back => Ordering::Less,
        };
        let lines = self.order(page, self.piece(at).story);
        let to = move |&(piece, line): &(u32, u32)| At { page, piece, line };
        match dir {
            Dir::Forward => {
                let n = lines.partition_point(|l| self.compare(to(l), at) != ahead);
                Box::new(lines[n..].iter().map(to))
            }
            Dir::Back => {
                let n = lines.partition_point(|l| self.compare(to(l), at) == ahead);
                Box::new(lines[..n].iter().rev().map(to))
            }
        }
    }

    /// The top of the cell a line is in. A table in a cell stands where the row of that cell does.
    pub(crate) fn row_top(&self, at: At) -> Option<f32> {
        let loaded = self.loaded(at.page)?;
        let tops = loaded.row_tops.get_or_init(|| {
            let all = 0..loaded.page.pieces.len() as u32;
            let at = |piece| At {
                piece,
                line: 0,
                ..at
            };
            all.map(|i| self.find_row_top(at(i))).collect()
        });
        tops.get(at.piece as usize).copied().flatten()
    }

    fn find_row_top(&self, at: At) -> Option<f32> {
        let pieces = &self.loaded(at.page)?.page.pieces;
        let own = &pieces[at.piece as usize];
        let c = own.cell?;
        let (x, y) = (c.x + c.w / 2.0, c.y + c.h / 2.0);
        let cells = pieces.iter().filter(|p| {
            let first = p.lines.first().is_some_and(|l| !l.places.is_empty());
            first && p.story == own.story && (own.repeated || !p.repeated)
        });
        let around = cells.filter_map(|p| p.cell).filter(|c| c.holds(x, y));
        let outer = around.max_by(|a, b| a.area().total_cmp(&b.area()));
        outer.map(|c| c.y)
    }

    /// The line after or before `at` in reading order; `None` at the end of its story.
    pub(crate) fn line_beside(&self, at: At, dir: Dir) -> Result<Option<At>, NoAnswer> {
        let from = self.piece(at);
        let pages = match from.story.on_one_page() || from.repeated {
            true => at.page..at.page + 1,
            false => 0..self.page_count(),
        };
        let nearest = |p: u32| self.beyond(p, at, dir).find(|a| self.is_story_line(at, *a));
        let lines = pages.filter_map(nearest);
        let best = match dir {
            Dir::Forward => lines.min_by(|a, b| self.compare(*a, *b)),
            Dir::Back => lines.max_by(|a, b| self.compare(*a, *b)),
        };
        if from.story.on_one_page() || from.repeated {
            return Ok(best);
        }
        let sure = best.is_some_and(|b| match dir {
            Dir::Forward => self.is_joined(at, b),
            Dir::Back => self.is_joined(b, at),
        });
        if sure {
            return Ok(best);
        }
        // Something can stand between the two on a page that is not loaded: the rest of this
        // paragraph, or the rest of a cell whose row is cut by the page's end.
        let in_cell = |a: At| self.piece(a).cell.is_some();
        let line = self.line(at);
        let missing = |page, edge| self.missing_of(from.story, page, edge);
        let (next, previous) = if in_cell(at) || best.is_some_and(in_cell) {
            let other = best.map_or(at.page, |b| b.page);
            let (first, last) = (at.page.min(other), at.page.max(other));
            (
                self.missing_of_row(last, at, Dir::Forward),
                self.missing_of_row(first, at, Dir::Back),
            )
        } else {
            let next = (dir == Dir::Forward && line.ending != LineEnding::End)
                .then(|| missing(Some(at.page + 1), Edge::First));
            let previous = (dir == Dir::Back && line.start > 0)
                .then(|| missing(at.page.checked_sub(1), Edge::Last));
            (next.flatten(), previous.flatten())
        };
        let first = match dir {
            Dir::Forward => next.or(previous),
            Dir::Back => previous.or(next),
        };
        if let Some(e) = first {
            return Err(e);
        }
        // Or it is the next page that has text of this story.
        let gap = match dir {
            Dir::Forward => {
                let to = best.map_or(self.page_count(), |b| b.page);
                let mut pages = at.page + 1..to;
                pages.find_map(|p| missing(Some(p), Edge::First))
            }
            Dir::Back => {
                let from = best.map_or(0, |b| b.page + 1);
                let mut pages = (from..at.page).rev();
                pages.find_map(|p| missing(Some(p), Edge::Last))
            }
        };
        gap.map_or(Ok(best), Err)
    }

    /// The page that is not loaded and can have a part of a row on page `page`, that way from it. A
    /// row goes on over a page that has nothing else.
    fn missing_of_row(&self, page: u32, at: At, dir: Dir) -> Option<NoAnswer> {
        let mut page = page;
        loop {
            let (beside, edge) = match dir {
                Dir::Forward => (page.checked_add(1), Edge::First),
                Dir::Back => (page.checked_sub(1), Edge::Last),
            };
            if let Some(e) = self.missing(beside, edge) {
                return Some(e);
            }
            page = beside.filter(|p| self.has_page(*p))?;
            let own = self.lines_of(page).filter(|a| {
                let p = self.piece(*a);
                p.story == self.piece(at).story && !p.repeated
            });
            let mut tops = own.map(|a| self.row_top(a));
            let row = tops.next()??;
            if !tops.all(|t| t == Some(row)) {
                return None;
            }
        }
    }

    /// The line before `at` when it can be one of the same paragraph. Before the first character
    /// there is only a page break, so a page that is not loaded is not asked for.
    pub(crate) fn line_above(&self, at: At) -> Result<Option<At>, NoAnswer> {
        match self.line_beside(at, Dir::Back) {
            Err(_) if self.line(at).start == 0 => Ok(None),
            above => above,
        }
    }

    /// Whether nothing can stand between line `a` and line `b` after it.
    fn is_joined(&self, a: At, b: At) -> bool {
        let (p, q) = (self.piece(a).paragraph, self.piece(b).paragraph);
        let (a, b) = (self.line(a), self.line(b));
        match a.ending {
            LineEnding::End => q == p + 1 && b.start == 0,
            _ => q == p && b.start == a.end,
        }
    }

    /// Whether the end of `a` and the start of `b` are one offset, where the text only wraps or
    /// breaks to another page.
    fn is_one_offset(&self, a: At, b: At) -> bool {
        let same = self.piece(a).paragraph == self.piece(b).paragraph;
        let end = self.line(a).places.last().map(|p| p.offset);
        same && end == Some(self.line(b).places[0].offset)
    }

    /// Whether `b` is the line that `a` wraps to and its first place has the offset of the last
    /// one of `a`. One press of a key passes both.
    pub(crate) fn wraps_to(&self, a: At, b: At) -> bool {
        self.line(a).ending == LineEnding::Wrap && self.is_one_offset(a, b)
    }

    /// The characters between place `i` of a line and the next one.
    pub(crate) fn step_chars(&self, at: At, i: usize) -> &[char] {
        let places = &self.line(at).places;
        self.between(at, places[i].offset, places[i + 1].offset)
    }

    /// Whether the letters between place `i` and the next one are drawn from right to left and
    /// have no places.
    pub(crate) fn is_turned(&self, at: At, i: usize) -> bool {
        let line = self.line(at);
        if !line.gaps || i >= self.last(at) || line.turned.iter().any(|t| t.has_letter(i)) {
            return false;
        }
        let chars = self.step_chars(at, i);
        chars.len() > 1 && chars.iter().any(|c| chars::right_to_left(*c))
    }

    pub(crate) fn turned(&self, at: At, i: usize) -> NoAnswer {
        NoAnswer::RightToLeft {
            before: self.place_at((at, i)),
            after: self.place_at((at, i + 1)),
        }
    }

    /// The class of what stands between place `i` of a line and the next one. Text from right to
    /// left whose places are missing is passed in one go, as a word.
    pub(crate) fn class(&self, at: At, i: usize) -> Class {
        let step = self.step_chars(at, i);
        if self.is_turned(at, i) {
            return Class::Word;
        }
        if let [c] = step {
            let (chars, start) = self.text(at);
            let k = self.line(at).places[i].offset.saturating_sub(start) as usize;
            let before = k.checked_sub(1).and_then(|k| chars.get(k));
            let between = |is: fn(char) -> bool| {
                [before, chars.get(k + 1)]
                    .iter()
                    .all(|c| c.is_some_and(|c| is(*c)))
            };
            if (chars::apostrophe(*c) && between(chars::in_word))
                || (chars::in_number(*c) && between(char::is_numeric))
            {
                return Class::Word;
            }
        }
        chars::class_of(step)
    }
}

/// The top and the height of a line's text.
pub(crate) fn text_band(l: &Line) -> (f32, f32) {
    match l.ascent + l.descent > 0.0 {
        true => (l.baseline - l.ascent, l.ascent + l.descent),
        false => (l.top, l.bottom - l.top),
    }
}
