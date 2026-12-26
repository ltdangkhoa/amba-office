//! Where a key takes the caret.

use std::cmp::Ordering;

use crate::answer::{Area, Dir, Edge, NoAnswer, Place};
use crate::chars::{self, Class};
use crate::input::{LineEnding, Story};
use crate::model::{text_band, At, Pos, TextModel, NEAR};
use crate::ways::{covers, Ways};

/// Steps never leave the story they start in. At its ends they answer with the place they
/// started from. [`step_line`](TextModel::step_line) and [`step_page`](TextModel::step_page) differ
/// in both.
impl TextModel {
    /// One character. An accented letter, a joined emoji, a tab, a picture and the number a field
    /// shows are one each; so is text drawn from right to left whose letters have no places.
    ///
    /// Where a line wraps, a step onto the end of the upper line goes to the start of the lower
    /// one, which is the same offset. So each step changes the offset, but for the one over a page
    /// or column break.
    pub fn step_char(&self, from: Place, dir: Dir) -> Result<Place, NoAnswer> {
        let at = self.find(from)?;
        Ok(self.place_at(self.char_beside(at, dir)?.unwrap_or(at)))
    }

    /// One word: over what is no word, then to the word's far end. An empty paragraph is a stop of
    /// its own, and the pictures of a paragraph that has nothing else are a word. Text drawn from
    /// right to left whose letters have no places counts as one word, whatever it holds.
    pub fn step_word(&self, from: Place, dir: Dir) -> Result<Place, NoAnswer> {
        let mut at = self.find(from)?;
        let mut in_word = false;
        loop {
            let word = self.class_beside(at, dir)? == Class::Word;
            if in_word && !word {
                break;
            }
            in_word = word;
            match self.char_beside(at, dir)? {
                Some(next) => at = next,
                None => break,
            }
            if self.is_empty_paragraph(at.0)? {
                break;
            }
        }
        Ok(self.place_at(at))
    }

    /// One line up or down, to the place nearest to `goal_x` (page points). The caller keeps
    /// `goal_x` over several steps, so that a short line does not lose the column: it is the
    /// caret's x before the first one.
    ///
    /// In a table it goes to the cell below or above that holds `goal_x`. Where the page's end cuts
    /// a row, that is the rest of the cell on the other page, or the next row when it has none. From the bottom of a
    /// text column it goes to the top of the next one. From the first line of the story up it goes
    /// to the line's start, from the last line down to its end.
    ///
    /// `area` is what the person edits. Headers and footers are one row of texts then: from the
    /// header down to the footer of the page, and on to the next page's header. In the text no step
    /// ends in one of them, and a caret that stands in one steps out into the document's text.
    pub fn step_line(
        &self,
        from: Place,
        dir: Dir,
        goal_x: f32,
        area: Area,
    ) -> Result<Place, NoAnswer> {
        let (at, _) = self.find(from)?;
        Ok(match self.ways(at, dir, area)? {
            Some(ways) => {
                let to = ways.nearest(goal_x);
                self.place_at((to, self.nearest_place(to, goal_x)))
            }
            None => self.edge_of(at, dir),
        })
    }

    /// The lines one of which a step by line takes; `None` where it goes to the end of its own.
    pub(crate) fn ways(&self, at: At, dir: Dir, area: Area) -> Result<Option<Ways>, NoAnswer> {
        let mut to = None;
        if self.is_in(at, area) {
            to = self.line_below(at, dir)?;
        }
        if to.is_none() && self.leaves(at, area) {
            to = self.line_of_area(at, dir, area)?;
        }
        match to {
            Some(to) => self.ways_beside(at, to, dir),
            None => Ok(None),
        }
    }

    /// `distance` points up or down, such as the height of a view, over the pages laid one below
    /// the other without a space, to the place nearest to `goal_x`. At least one line, as
    /// [`step_line`](TextModel::step_line).
    pub fn step_page(
        &self,
        from: Place,
        dir: Dir,
        goal_x: f32,
        distance: f32,
        area: Area,
    ) -> Result<Place, NoAnswer> {
        let (at, _) = self.find(from)?;
        let leaves = self.leaves(at, area);
        let story = self.piece(at).story;
        let (mut page, mut y) = (at.page, text_band(self.line(at)).0);
        match dir {
            Dir::Forward => y += distance.max(0.0),
            Dir::Back => y -= distance.max(0.0),
        }
        if leaves || !story.on_one_page() {
            while y < 0.0 && page > 0 {
                page -= 1;
                y += self.height(page, Edge::Last)?;
            }
            while page + 1 < self.page_count() && y >= self.height(page, Edge::First)? {
                y -= self.height(page, Edge::First)?;
                page += 1;
            }
            self.height(page, Edge::First)?;
        }
        let repeated = self.piece(at).repeated;
        let to = self.nearest_line(page, goal_x, y, |a| match leaves {
            true => self.is_of_area(a, area),
            false => self.piece(a).story.goes_on_in(story) && (repeated || !self.piece(a).repeated),
        });
        let ahead = |to: &At| {
            let order = match leaves {
                true => {
                    let key = |a: At| (a.page, self.band(a));
                    key(*to).cmp(&key(at)).then(self.compare(*to, at))
                }
                false => self.compare(*to, at),
            };
            order == towards(dir)
        };
        match to.filter(ahead) {
            Some(to) => Ok(self.place_at((to, self.nearest_place(to, goal_x)))),
            None => self.step_line(from, dir, goal_x, area),
        }
    }

    /// The start or the end of the caret's line. The end of a line that wraps is the place
    /// [`Before`](crate::Side::Before): the caret stays on the line.
    pub fn line_edge(&self, from: Place, dir: Dir) -> Result<Place, NoAnswer> {
        let (at, _) = self.find(from)?;
        Ok(self.edge_of(at, dir))
    }

    /// The first or the last place of the document's own text.
    pub fn document_edge(&self, dir: Dir) -> Result<Place, NoAnswer> {
        self.edge_of_story(Story::Body, 0..self.page_count(), dir)
    }

    /// The first or the last place of the text `from` is in: of the document, or of the header,
    /// note or text box.
    pub fn story_edge(&self, from: Place, dir: Dir) -> Result<Place, NoAnswer> {
        let (mut at, _) = self.find(from)?;
        let story = self.piece(at).story;
        if story == Story::Body {
            return self.document_edge(dir);
        }
        while let Some(next) = self.line_beside(at, dir)? {
            if self.piece(next).story != story {
                break;
            }
            at = next;
        }
        Ok(self.edge_of(at, dir))
    }

    fn edge_of_story(
        &self,
        story: Story,
        mut pages: std::ops::Range<u32>,
        dir: Dir,
    ) -> Result<Place, NoAnswer> {
        let (edge, order) = match dir {
            Dir::Back => (Edge::First, Ordering::Less),
            Dir::Forward => (Edge::Last, Ordering::Greater),
        };
        loop {
            let page = match dir {
                Dir::Back => pages.next(),
                Dir::Forward => pages.next_back(),
            };
            let page = page.ok_or(NoAnswer::Nowhere)?;
            if let Some(e) = self.missing(Some(page), edge) {
                return Err(e);
            }
            let lines = self.lines_of(page).filter(|a| {
                let p = self.piece(*a);
                p.story == story && !p.repeated
            });
            let end = lines.reduce(|a, b| match self.compare(b, a) == order {
                true => b,
                false => a,
            });
            if let Some(at) = end {
                return Ok(self.edge_of(at, dir));
            }
        }
    }

    /// Whether the text a line belongs to is what `area` means.
    fn is_in(&self, at: At, area: Area) -> bool {
        self.piece(at).story.is_header_or_footer() == (area == Area::HeadersAndFooters)
    }

    /// Whether a step by line can leave the text it starts in.
    fn leaves(&self, at: At, area: Area) -> bool {
        area == Area::HeadersAndFooters || !self.is_in(at, area)
    }

    /// Whether such a step can end on the line: in the document's text, or in a header or footer.
    fn is_of_area(&self, at: At, area: Area) -> bool {
        let p = self.piece(at);
        let text = area == Area::HeadersAndFooters || p.story == Story::Body;
        self.is_in(at, area) && text && !p.repeated
    }

    /// The order of the texts of a page.
    pub(crate) fn band(&self, at: At) -> u8 {
        match self.piece(at).story {
            Story::Header(_) => 0,
            Story::Footer(_) => 2,
            _ => 1,
        }
    }

    /// The first line of `area` on the way out of the text of `at`; `None` when there is none that
    /// way.
    fn line_of_area(&self, at: At, dir: Dir, area: Area) -> Result<Option<At>, NoAnswer> {
        let (step, edge) = (towards(dir), edge_towards(dir));
        let mut page = Some(at.page);
        while let Some(p) = page {
            if let Some(e) = self.missing(page, edge) {
                return Err(e);
            }
            let lines = self.lines_of(p).filter(|a| self.is_of_area(*a, area));
            let lines = lines.filter(|a| p != at.page || self.band(*a).cmp(&self.band(at)) == step);
            let order =
                |a: &At, b: &At| (self.band(*a).cmp(&self.band(*b))).then(self.compare(*a, *b));
            let first = match dir {
                Dir::Forward => lines.min_by(order),
                Dir::Back => lines.max_by(order),
            };
            if first.is_some() {
                return Ok(first);
            }
            page = self.page_beside(p, dir);
        }
        Ok(None)
    }

    pub(crate) fn page_beside(&self, page: u32, dir: Dir) -> Option<u32> {
        match dir {
            Dir::Forward => Some(page + 1).filter(|p| *p < self.page_count()),
            Dir::Back => page.checked_sub(1),
        }
    }

    fn height(&self, page: u32, edge: Edge) -> Result<f32, NoAnswer> {
        let loaded = self.loaded(page);
        let height = loaded.map(|l| l.page.height);
        height.ok_or(NoAnswer::Page { page, line: edge })
    }

    fn edge_of(&self, at: At, dir: Dir) -> Place {
        self.place_at(match dir {
            Dir::Back => (at, 0),
            Dir::Forward => (at, self.last(at)),
        })
    }

    /// The place one character on; `None` at the end of the story.
    fn char_beside(&self, (at, i): Pos, dir: Dir) -> Result<Option<Pos>, NoAnswer> {
        let last = self.last(at);
        match dir {
            Dir::Forward if i < last => {
                if i + 1 == last && self.line(at).ending == LineEnding::Wrap {
                    let next = self.line_beside(at, dir)?;
                    if let Some(next) = next.filter(|n| self.wraps_to(at, *n)) {
                        return Ok(Some((next, 0)));
                    }
                }
                Ok(Some((at, i + 1)))
            }
            Dir::Back if i > 0 => Ok(Some((at, i - 1))),
            Dir::Forward => match self.line_beside(at, dir)? {
                Some(next) if self.wraps_to(at, next) => self.char_beside((next, 0), dir),
                next => Ok(next.map(|n| (n, 0))),
            },
            Dir::Back => match self.line_beside(at, dir)? {
                Some(up) if self.wraps_to(up, at) => self.char_beside((up, self.last(up)), dir),
                up => Ok(up.map(|u| (u, self.last(u)))),
            },
        }
    }

    /// Whether a line is a whole paragraph without a character. A page break at its end is none.
    pub(crate) fn is_empty_paragraph(&self, at: At) -> Result<bool, NoAnswer> {
        let line = self.line(at);
        if line.start > 0 || line.end > 0 {
            return Ok(false);
        }
        Ok(match line.ending {
            LineEnding::End => true,
            LineEnding::PageBreak => {
                let next = self.line_beside(at, Dir::Forward)?;
                next.is_none_or(|n| self.piece(n).paragraph != self.piece(at).paragraph)
            }
            _ => false,
        })
    }

    /// [`class`](TextModel::class), but that pictures are a word when the whole paragraph is here
    /// and has nothing else.
    fn class_to_step(&self, at: At, i: usize) -> Class {
        let class = self.class(at, i);
        if class != Class::Other || self.step_chars(at, i) != [chars::PICTURE] {
            return class;
        }
        let lines = &self.piece(at).lines;
        let whole = lines[0].start == 0 && lines[lines.len() - 1].ending == LineEnding::End;
        let (text, _) = self.text(at);
        let mut rest = text.iter().filter(|c| !c.is_whitespace());
        match whole && rest.all(|c| *c == chars::PICTURE) {
            true => Class::Word,
            false => class,
        }
    }

    /// The class of the character the caret steps over; the end of a line that does not wrap
    /// counts as a space.
    pub(crate) fn class_beside(&self, (at, i): Pos, dir: Dir) -> Result<Class, NoAnswer> {
        let wraps = match dir {
            Dir::Forward if i < self.last(at) => return Ok(self.class_to_step(at, i)),
            Dir::Back if i > 0 => return Ok(self.class_to_step(at, i - 1)),
            Dir::Forward => self.line(at).ending == LineEnding::Wrap,
            Dir::Back => self.line(at).start > 0,
        };
        if !wraps {
            return Ok(Class::Space);
        }
        match (self.line_beside(at, dir)?, dir) {
            (Some(to), Dir::Forward) if self.wraps_to(at, to) => self.class_beside((to, 0), dir),
            (Some(to), Dir::Back) if self.wraps_to(to, at) => {
                self.class_beside((to, self.last(to)), dir)
            }
            _ => Ok(Class::Space),
        }
    }

    /// The first line in reading order that is below (or above); `None` from the story's last (or
    /// first) line.
    fn line_below(&self, at: At, dir: Dir) -> Result<Option<At>, NoAnswer> {
        let from = self.piece(at);
        let line = self.line(at);
        // Lines beside this one are passed over: the other cells of the row, and the other part
        // of a line that a picture cuts in two.
        let below = |a: At| {
            let (p, l) = (self.piece(a), self.line(a));
            if a.piece == at.piece {
                return match dir {
                    Dir::Forward => l.top > line.top + NEAR,
                    Dir::Back => l.top < line.top - NEAR,
                };
            }
            // The rows below a header row that is drawn again stand under it, not in the text
            // column where the table starts.
            if let (true, Some(own), Some(c)) = (from.repeated, from.cell, p.cell) {
                if !covers(&[(a, c)], &own) {
                    return false;
                }
            }
            if p.paragraph == from.paragraph {
                return true; // It goes on in the next column.
            }
            // Text after a table in reading order is no other cell of the row. It can stand above
            // the table, when that has a position of its own, or in the next column.
            let Some(cell) = from.cell.filter(|_| p.cell.is_some()) else {
                return true;
            };
            let middle = (p.rect.x + p.rect.w / 2.0, (l.top + l.bottom) / 2.0);
            let there = match dir {
                Dir::Forward => l.top >= cell.bottom() - NEAR,
                Dir::Back => l.bottom <= cell.y + NEAR,
            };
            // The last line of a cell can reach out of it at the page's end.
            let own = p.cell == Some(cell);
            there || own || cell.holds(middle.0, middle.1) || self.in_next_column(at, a, dir)
        };
        let mut here = self.beyond(at.page, at, dir);
        if let Some(to) = here.find(|a| self.is_story_line(at, *a) && below(*a)) {
            return Ok(Some(to));
        }
        if from.story.on_one_page() || from.repeated {
            return Ok(None);
        }
        let edge = edge_towards(dir);
        let mut page = self.page_beside(at.page, dir);
        while let Some(p) = page {
            if let Some(e) = self.missing_of(from.story, page, edge) {
                return Err(e);
            }
            let mut there = self
                .ordered(p, from.story)
                .filter(|a| self.is_story_line(at, *a));
            let to = match dir {
                Dir::Forward => there.next(),
                Dir::Back => there.next_back(),
            };
            if to.is_some() {
                return Ok(to);
            }
            page = self.page_beside(p, dir);
        }
        Ok(None)
    }

    /// Whether the cell of `to`, which comes after the one of `from` in the text, stands clearly
    /// higher (going back, before it and lower): its row, or the rest of this one, is in the next
    /// column. Cells of one row start at one height, but for their borders; so a row that starts at
    /// the top of a column and goes on in the next one looks like two cells side by side.
    pub(crate) fn in_next_column(&self, from: At, to: At, dir: Dir) -> bool {
        let (Some(here), Some(there)) = (self.row_top(from), self.row_top(to)) else {
            return false;
        };
        let line = self.line(from);
        let clearly = (line.bottom - line.top) / 2.0;
        match dir {
            Dir::Forward => there < here - clearly,
            Dir::Back => there > here + clearly,
        }
    }

    /// The first line in reading order, going back the last one.
    pub(crate) fn first_of(&self, lines: impl Iterator<Item = At>, dir: Dir) -> Option<At> {
        match dir {
            Dir::Forward => lines.min_by(|a, b| self.compare(*a, *b)),
            Dir::Back => lines.max_by(|a, b| self.compare(*a, *b)),
        }
    }
}

/// How a line that lies that way compares with the one a step starts from.
pub(crate) fn towards(dir: Dir) -> Ordering {
    match dir {
        Dir::Forward => Ordering::Greater,
        Dir::Back => Ordering::Less,
    }
}

/// The line at which a text goes on, on a page that lies that way.
pub(crate) fn edge_towards(dir: Dir) -> Edge {
    match dir {
        Dir::Forward => Edge::First,
        Dir::Back => Edge::Last,
    }
}
