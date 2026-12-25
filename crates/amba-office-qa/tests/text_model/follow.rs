//! What a page viewer does with the lines of a page and their links: it looks up and follows. The
//! text model itself is not used here.

use amba_office::docx_layout::{TextLine, TextPiece};
use amba_office_view::{LineLinks, PieceLinks, Story, To};

use crate::docs::Laid;
use crate::text_of;

/// A caret place, as a viewer names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pos {
    pub line: To,
    /// Among the places of the line by offset.
    pub index: usize,
}

/// A step is a question for the session.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ask;

/// The places of a line.
pub struct Places {
    /// The offset and the x of each, by offset.
    pub all: Vec<(u32, f32)>,
    /// Index and x from left to right.
    order: Vec<(usize, f32)>,
    /// The characters from left to right: the place before each, and its edges.
    chars: Vec<(usize, f32, f32)>,
}

impl Places {
    fn of(line: &TextLine, links: &LineLinks) -> Places {
        let mut out = Places {
            all: Vec::new(),
            order: Vec::new(),
            chars: Vec::new(),
        };
        for (n, p) in line.places.iter().enumerate() {
            let i = out.all.len();
            out.all.push((p.offset, p.x));
            out.order.push((i, p.x));
            let Some(next) = line.places.get(n + 1) else {
                continue;
            };
            let Some(t) = links.turned.iter().find(|t| t.first as usize == i) else {
                out.chars.push((i, p.x, next.x));
                continue;
            };
            let mut at = p.offset;
            for step in &t.steps {
                at += step;
                out.all.push((at, 0.0));
            }
            let mut x = p.x;
            for (n, (width, letter, place)) in t.letters.iter().enumerate() {
                let right = x + *width as f32 / 128.0;
                out.chars.push((i + *letter as usize, x, right));
                x = right;
                if n + 1 < t.letters.len() {
                    out.all[i + *place as usize].1 = x;
                    out.order.push((i + *place as usize, x));
                }
            }
        }
        out
    }

    pub fn last(&self) -> usize {
        self.all.len() - 1
    }

    fn nearest(&self, x: f32) -> usize {
        let n = self.order.iter().take_while(|p| p.1 <= x).count();
        match (n.checked_sub(1).map(|i| self.order[i]), self.order.get(n)) {
            (Some(a), Some(b)) if x < (a.1 + b.1) / 2.0 => a.0,
            (_, Some(b)) => b.0,
            (Some(a), None) => a.0,
            (None, None) => 0,
        }
    }

    /// The place before the character under `x`.
    fn under(&self, x: f32) -> Option<usize> {
        let mut chars = self.chars.iter().rev();
        chars.find(|c| c.1 <= x && x < c.2).map(|c| c.0)
    }
}

impl Laid {
    fn text_piece(&self, l: To) -> (&TextPiece, &PieceLinks) {
        let (page, piece) = (l.page as usize, l.piece as usize);
        (
            &self.lines[page].pieces[piece],
            &self.links[page].pieces[piece],
        )
    }

    pub fn line(&self, l: To) -> (&TextLine, &LineLinks) {
        let (piece, links) = self.text_piece(l);
        (&piece.lines[l.line as usize], &links.lines[l.line as usize])
    }

    pub fn places(&self, l: To) -> Places {
        let (line, links) = self.line(l);
        Places::of(line, links)
    }

    fn unknown(&self, l: To, i: usize) -> bool {
        self.line(l).1.unknown.contains(&(i as u32))
    }

    /// ↑ (`up`) or ↓.
    pub fn up_down(&self, from: Pos, up: bool, goal_x: f32) -> Result<Pos, Ask> {
        let links = self.line(from.line).1;
        let links = if up { &links.up } else { &links.down };
        let Some(links) = links else {
            let index = if up { 0 } else { self.places(from.line).last() };
            return Ok(Pos { index, ..from });
        };
        let more = links.more.iter().rev().find(|m| m.0 <= goal_x);
        self.at_x(more.map_or(links.first, |m| m.1), goal_x)
    }

    fn at_x(&self, line: To, x: f32) -> Result<Pos, Ask> {
        let places = self.places(line);
        match places.under(x).is_some_and(|i| self.unknown(line, i)) {
            true => Err(Ask),
            false => Ok(Pos {
                line,
                index: places.nearest(x),
            }),
        }
    }

    pub fn right(&self, from: Pos) -> Pos {
        let last = self.places(from.line).last();
        let next = self.line(from.line).1.next;
        if let Some((line, true)) = next.filter(|_| from.index + 1 == last) {
            return Pos { line, index: 0 };
        }
        match next {
            _ if from.index < last => Pos {
                index: from.index + 1,
                ..from
            },
            Some((line, true)) => self.right(Pos { line, index: 0 }),
            Some((line, false)) => Pos { line, index: 0 },
            None => from,
        }
    }

    pub fn left(&self, from: Pos) -> Pos {
        if let Some(index) = from.index.checked_sub(1) {
            return Pos { index, ..from };
        }
        let end = |line| Pos {
            line,
            index: self.places(line).last(),
        };
        match self.line(from.line).1.previous {
            Some((line, true)) => self.left(end(line)),
            Some((line, false)) => end(line),
            None => from,
        }
    }

    /// The next place that way with a mark of `bits`; else the end of the story.
    pub fn marked(&self, from: Pos, forward: bool, bits: u8) -> Pos {
        let mut line = from.line;
        let mut own = Some(from.index);
        loop {
            let links = self.line(line).1;
            let ahead = |m: &&(u32, u8)| {
                let i = m.0 as usize;
                m.1 & bits != 0 && own.is_none_or(|own| if forward { i > own } else { i < own })
            };
            let found = match forward {
                true => links.marks.iter().find(ahead),
                false => links.marks.iter().rev().find(ahead),
            };
            if let Some(m) = found {
                return Pos {
                    line,
                    index: m.0 as usize,
                };
            }
            let next = if forward { links.next } else { links.previous };
            let Some((next, _)) = next else {
                let index = if forward { self.places(line).last() } else { 0 };
                return Pos { line, index };
            };
            (line, own) = (next, None);
        }
    }

    /// The word a double click takes whose character stands after place `at`.
    pub fn word(&self, at: Pos) -> (Pos, Pos) {
        if self.places(at.line).last() == 0 {
            return (at, at);
        }
        let links = self.line(at.line).1;
        let here = |m: &&(u32, u8)| m.0 as usize == at.index && m.1 & 4 != 0;
        let from = match links.marks.iter().any(|m| here(&m)) {
            true => at,
            false => self.marked(at, false, 4),
        };
        let mut to = self.marked(at, true, 4);
        let marks = &self.line(to.line).1.marks;
        if (marks.iter()).any(|m| m.0 as usize == to.index && m.1 & 8 != 0) {
            to.index += 1;
        }
        (from, to)
    }

    /// The line a point of a page belongs to, among those of headers and footers or the others.
    fn line_under(&self, page: u32, x: f32, y: f32, bands: bool) -> Option<To> {
        let mut lines: Vec<(To, &TextPiece, &TextLine)> = Vec::new();
        let pieces = self.lines[page as usize].pieces.iter();
        for (n, (piece, links)) in pieces.zip(&self.links[page as usize].pieces).enumerate() {
            if matches!(links.story, Story::Header(_) | Story::Footer(_)) != bands {
                continue;
            }
            for (l, line) in piece.lines.iter().enumerate() {
                let to = To {
                    page,
                    piece: n as u32,
                    line: l as u32,
                };
                let shown = piece
                    .clip
                    .is_none_or(|c| line.bottom > c.y && line.top < c.y + c.h);
                if shown {
                    lines.push((to, piece, line));
                }
            }
        }
        type Boxed = Option<amba_office::display::Rect>;
        let smallest = |lines: &[(To, &TextPiece, &TextLine)], of: fn(&TextPiece) -> Boxed| {
            let boxes = lines.iter().filter_map(|l| of(l.1));
            let around = boxes.filter(|b| x >= b.x && x <= b.x + b.w && y >= b.y && y <= b.y + b.h);
            around.min_by(|a, b| (a.w * a.h).total_cmp(&(b.w * b.h)))
        };
        let clip = smallest(&lines, |p| p.clip);
        if clip.is_some() || lines.iter().any(|l| l.1.clip.is_none()) {
            lines.retain(|l| l.1.clip == clip);
        }
        if let Some(cell) = smallest(&lines, |p| p.cell) {
            lines.retain(|l| l.1.cell == Some(cell));
        }
        let far = |l: &(To, &TextPiece, &TextLine)| {
            let r = l.1.rect;
            let down = (l.2.top - y).max(y - l.2.bottom).max(0.0);
            (down + (r.x - x).max(x - (r.x + r.w)).max(0.0), r.w)
        };
        let nearest = lines.iter().min_by(|a, b| {
            let (a, b) = (far(a), far(b));
            a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1))
        });
        nearest.map(|l| l.0)
    }

    pub fn click(&self, page: u32, x: f32, y: f32, bands: bool) -> Option<Result<Pos, Ask>> {
        Some(self.at_x(self.line_under(page, x, y, bands)?, x))
    }

    /// The word under a point.
    pub fn double_click(
        &self,
        page: u32,
        x: f32,
        y: f32,
        bands: bool,
    ) -> Option<Result<(Pos, Pos), Ask>> {
        let line = self.line_under(page, x, y, bands)?;
        let places = self.places(line);
        let index = match places.under(x) {
            Some(i) => i,
            None if x < places.order[0].1 => 0,
            None => places.last().saturating_sub(1),
        };
        let (from, to) = self.word(Pos { line, index });
        Some(
            match self.lines_between(from, to).iter().any(|l| {
                let known = |i: &u32| {
                    let before = *l == from.line && (*i as usize) < from.index;
                    before || (*l == to.line && *i as usize >= to.index)
                };
                !self.line(*l).1.unknown.iter().all(known)
            }) {
                true => Err(Ask),
                false => Ok((from, to)),
            },
        )
    }

    /// The reading order of two places of a story.
    fn key(&self, p: Pos) -> (u32, u32, To, usize) {
        let paragraph = self.text_piece(p.line).0.paragraph;
        (paragraph, self.line(p.line).0.start, p.line, p.index)
    }

    fn lines_between(&self, from: Pos, to: Pos) -> Vec<To> {
        let mut out = vec![from.line];
        while out[out.len() - 1] != to.line {
            match self.line(out[out.len() - 1]).1.next {
                Some((next, _)) => out.push(next),
                None => break,
            }
        }
        out
    }

    /// The boxes of a selection on page `page`, from the lines of that page alone: left, top,
    /// right, bottom.
    pub fn boxes(&self, a: Pos, b: Pos, page: u32) -> Vec<[f32; 4]> {
        let (from, to) = match self.key(a) <= self.key(b) {
            true => (a, b),
            false => (b, a),
        };
        let text = text_of(self.text_piece(from.line).1.story);
        let mut lines = Vec::new();
        for (n, piece) in self.links[page as usize].pieces.iter().enumerate() {
            for l in 0..piece.lines.len() {
                let line = To {
                    page,
                    piece: n as u32,
                    line: l as u32,
                };
                let end = line == from.line || line == to.line;
                if end || (text_of(piece.story) == text && !piece.repeated) {
                    lines.push(line);
                }
            }
        }
        let key = |line| {
            let k = self.key(Pos { line, index: 0 });
            (k.0, k.1, k.2)
        };
        lines.retain(|l| key(from.line) <= key(*l) && key(*l) <= key(to.line));
        lines.sort_by_key(|l| key(*l));
        let mut out: Vec<[f32; 4]> = Vec::new();
        for l in lines {
            let (line, places) = (self.line(l).0, self.places(l));
            let start = if l == from.line { from.index } else { 0 };
            let end = if l == to.line {
                to.index
            } else {
                places.last()
            };
            let (top, bottom) = match line.ascent + line.descent > 0.0 {
                true => {
                    let top = line.baseline - line.ascent;
                    (top, top + (line.ascent + line.descent))
                }
                false => (line.top, line.bottom),
            };
            let mut parts: Vec<(f32, f32)> = Vec::new();
            for c in places.chars.iter().filter(|c| (start..end).contains(&c.0)) {
                match parts.last_mut().filter(|p| p.1 == c.1) {
                    Some(p) => p.1 = c.2,
                    None => parts.push((c.1, c.2)),
                }
            }
            for (left, right) in parts {
                let own = [left, top, right, bottom];
                match self.text_piece(l).0.clip {
                    None => out.push(own),
                    Some(c) => {
                        let cut = [
                            own[0].max(c.x),
                            own[1].max(c.y),
                            own[2].min(c.x + c.w),
                            own[3].min(c.y + c.h),
                        ];
                        if cut[2] > cut[0] && cut[3] > cut[1] {
                            out.push(cut);
                        }
                    }
                }
            }
        }
        out
    }

    /// The text from one place to a later one of the story. `text` has the characters of a
    /// paragraph from one offset to another.
    pub fn copy(&self, from: Pos, to: Pos, text: impl Fn(To, u32, u32) -> String) -> String {
        let mut out = String::new();
        let lines = self.lines_between(from, to);
        for (n, l) in lines.iter().enumerate() {
            let (line, links) = self.line(*l);
            let places = self.places(*l);
            let start = if *l == from.line {
                places.all[from.index].0
            } else {
                line.start
            };
            let end = if *l == to.line {
                places.all[to.index].0
            } else {
                line.end
            };
            out.extend(text(*l, start, end).chars().filter(|c| *c != '\u{FFFC}'));
            if links.breaks && n + 1 < lines.len() {
                out.push('\n');
            }
        }
        out
    }
}
