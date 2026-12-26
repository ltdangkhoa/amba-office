//! Which of the lines beside each other a step by line takes: the cells of a table's row, or the
//! parts of a line that a picture cuts.

use std::cmp::Ordering;

use crate::answer::{Dir, NoAnswer};
use crate::input::Rect;
use crate::model::{At, TextModel, NEAR};
use crate::steps::{edge_towards, towards};

/// The lines a step by line can end on, at least one. The x the caret keeps decides.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Ways(Vec<Way>);

#[derive(Clone, Copy, Debug, PartialEq)]
struct Way {
    to: At,
    /// From where to where it reaches.
    left: f32,
    right: f32,
    /// Of two that are equally near the narrower one is taken.
    width: f32,
}

impl Ways {
    /// The line nearest to `x`.
    pub(crate) fn nearest(&self, x: f32) -> At {
        let gap = |w: &Way| (w.left - x).max(x - w.right).max(0.0);
        let mut best = &self.0[0];
        for w in &self.0[1..] {
            let (new, known) = (gap(w), gap(best));
            if new < known || (new == known && w.width < best.width) {
                best = w;
            }
        }
        best.to
    }

    /// The same written down: the lines from left to right, and from which x on each is taken.
    pub(crate) fn limits(&self) -> (At, Vec<(f32, At)>) {
        if let [only] = self.0.as_slice() {
            return (only.to, Vec::new());
        }
        // Between two edges the answer changes once at most.
        let mut points: Vec<f32> = Vec::new();
        for edge in self.0.iter().flat_map(|w| [w.left, w.right]) {
            points.extend([edge.next_down(), edge, edge.next_up()]);
        }
        points.sort_by(f32::total_cmp);
        points.dedup();
        let first = self.nearest(points[0]);
        let mut last = first;
        let mut out = Vec::new();
        for w in points.windows(2) {
            let (mut from, end) = (w[0], w[1]);
            while self.nearest(end) != last {
                // The first x with another answer.
                let (mut same, mut other) = (key(from), key(end));
                while other - same > 1 {
                    let middle = same + (other - same) / 2;
                    match self.nearest(value(middle)) == last {
                        true => same = middle,
                        false => other = middle,
                    }
                }
                from = value(other);
                last = self.nearest(from);
                out.push((from, last));
            }
        }
        (first, out)
    }
}

/// The numbers in their order, one after the other.
fn key(x: f32) -> i64 {
    let bits = i64::from(x.to_bits() & 0x7FFF_FFFF);
    match x.is_sign_negative() {
        true => -bits,
        false => bits,
    }
}

fn value(key: i64) -> f32 {
    let x = f32::from_bits(key.unsigned_abs() as u32);
    match key < 0 {
        true => -x,
        false => x,
    }
}

/// A cell of a row, by its first line on the way of a step.
pub(crate) type Cell = (At, Rect);

/// What comes next in a column of a table.
enum Next {
    Cell(At, Rect),
    /// The text after the table.
    Text(At),
    /// Nothing more of the text.
    End,
    /// The table goes on in the next text column, where its cells have other x.
    Unknown,
}

/// Whether one of the cells stands in the columns of `own`.
pub(crate) fn covers(cells: &[Cell], own: &Rect) -> bool {
    let common = |c: &Rect| c.right().min(own.right()) - c.x.max(own.x);
    cells.iter().any(|(_, c)| common(c) > 2.0 * NEAR)
}

/// What the cells leave free between `left` and `right`.
fn free(cells: &[Cell], left: f32, right: f32) -> Vec<(f32, f32)> {
    let mut parts = vec![(left, right)];
    for (_, c) in cells {
        let cut = parts.iter().flat_map(|&(l, r)| {
            let beside = [(l, r.min(c.x)), (l.max(c.right()), r)];
            match c.x < r && c.right() > l {
                true => beside,
                false => [(l, r), (r, r)],
            }
        });
        parts = cut.filter(|(l, r)| r - l > 2.0 * NEAR).collect();
    }
    parts
}

impl TextModel {
    /// The lines a step from `from` can take instead of `to`, the first one in reading order: in
    /// the cells of the same row, or the parts of the same line. `None`: the step ends on the line
    /// it starts from.
    pub(crate) fn ways_beside(&self, from: At, to: At, dir: Dir) -> Result<Option<Ways>, NoAnswer> {
        let (piece, line) = (self.piece(to), self.line(to));
        // Never a line that is not that way, or steps could go round for ever.
        let ahead = |a: &At| {
            let order = match self.is_story_line(from, *a) {
                true => Ordering::Equal,
                false => (a.page, self.band(*a)).cmp(&(from.page, self.band(from))),
            };
            order.then(self.compare(*a, from)) == towards(dir)
        };
        // Within a cell, and out of a table that stands in it, the next line is the one below.
        let within = |c: &Rect| {
            let from = self.piece(from).cell;
            from.is_some_and(|f| c.holds(f.x + f.w / 2.0, f.y + f.h / 2.0))
        };
        let part = |to: At| {
            let places = &self.line(to).places;
            let (left, right) = (places[0].x, places[places.len() - 1].x);
            Way {
                to,
                left,
                right,
                width: 0.0,
            }
        };
        let Some(cell) = piece.cell.filter(|c| to.page != from.page || !within(c)) else {
            let parts = (0..piece.lines.len() as u32).map(|line| At { line, ..to });
            let parts = parts.filter(|a| {
                let l = &piece.lines[a.line as usize];
                !l.places.is_empty() && ahead(a) && (l.top - line.top).abs() < NEAR
            });
            let parts: Vec<Way> = parts.map(part).collect();
            return Ok(Some(Ways(match parts.is_empty() {
                true => vec![part(to)],
                false => parts,
            })));
        };
        let way = |(to, c): &Cell| Way {
            to: *to,
            left: c.x,
            right: c.right(),
            width: c.w,
        };
        let cells = self.cells_of_row(from, to, cell, dir, ahead);
        let mut ways: Vec<Way> = cells.iter().map(way).collect();
        let own = self.piece(from).cell.filter(|own| !covers(&cells, own));
        let Some(own) = own else {
            return Ok(Some(Ways(ways)));
        };
        // The row has no text in the column the step starts in. Where the end of the page cuts it,
        // the text is that of the next row, or it is on the other page.
        if !self.is_story_line(from, to) || !self.can_be_cut(&cells, from, &own) {
            return Ok(Some(Ways(ways)));
        }
        let is_rest = dir == Dir::Forward && self.is_rest(&cells, from);
        match self.next_in_column(from, &own, &cells, dir)? {
            Next::Cell(a, c) => {
                for cell in self.cells_of_row(from, a, c, dir, ahead) {
                    let parts = free(&cells, cell.1.x, cell.1.right()).into_iter();
                    ways.extend(parts.map(|(left, right)| Way {
                        left,
                        right,
                        ..way(&cell)
                    }));
                }
            }
            // The rest of the last row, and the text after the table.
            Next::Text(a) if is_rest => ways.push(Way {
                left: own.x,
                right: own.right(),
                ..part(a)
            }),
            Next::End if is_rest => return Ok(None),
            _ => {}
        }
        Ok(Some(Ways(ways)))
    }

    /// Whether the text in the columns of `own` can be on the other side of the page's end: the page
    /// has none from the row of `cells` to there, since the page's end cuts the row or a merged cell.
    /// And the cells stand below or beside those of the table around `from`. In another text column
    /// of the page they do not, and there an x says nothing about the column of the table.
    fn can_be_cut(&self, cells: &[Cell], from: At, own: &Rect) -> bool {
        let (here, _) = cells[0];
        let at_end = |dir| {
            let mut rest = self.beyond(here.page, here, dir);
            rest.all(|a| {
                let p = self.piece(a);
                let beside = p.cell.is_some_and(|c| !covers(&[(a, c)], own));
                !p.story.goes_on_in(self.piece(here).story) || p.repeated || beside
            })
        };
        if !at_end(Dir::Back) && !at_end(Dir::Forward) {
            return false;
        }
        let around = self.table_lines(from).into_iter();
        let around: Vec<Rect> = around.filter_map(|a| self.piece(a).cell).collect();
        let fits = |x: f32| {
            let mut edges = around.iter().flat_map(|c| [c.x, c.right()]);
            edges.any(|e| (e - x).abs() < 2.0 * NEAR)
        };
        cells.iter().any(|(_, c)| fits(c.x) || fits(c.right()))
    }

    /// Whether the row of `cells` is certainly the rest of one that starts on the page of `from`,
    /// above: it has the end of a paragraph, or comes before text of that page.
    fn is_rest(&self, cells: &[Cell], from: At) -> bool {
        let (here, _) = cells[0];
        let mut above = self
            .lines_of(from.page)
            .filter(|a| self.is_story_line(here, *a));
        from.page < here.page
            && (self.line(here).start > 0
                || above.any(|a| self.compare(a, here) == Ordering::Greater))
    }

    /// The first line that way in the columns of `own`, past the row of `cells`.
    fn next_in_column(
        &self,
        from: At,
        own: &Rect,
        cells: &[Cell],
        dir: Dir,
    ) -> Result<Next, NoAnswer> {
        let here = cells[0].0;
        let in_row =
            |a: At, c: &Rect| a.page == here.page && cells.iter().any(|known| known.1 == *c);
        let story_line = |a: &At| self.is_story_line(from, *a);
        let mut lines = self.beyond(here.page, here, dir);
        let (mut page, mut last) = (here.page, here);
        loop {
            for a in lines.by_ref().filter(story_line) {
                let Some(c) = self.piece(a).cell else {
                    return Ok(Next::Text(a));
                };
                if a.page == last.page && a.piece != last.piece && self.in_next_column(last, a, dir)
                {
                    return Ok(Next::Unknown);
                }
                last = a;
                if !in_row(a, &c) && covers(&[(a, c)], own) {
                    return Ok(Next::Cell(a, c));
                }
            }
            if self.piece(from).repeated || self.piece(from).story.on_one_page() {
                return Ok(Next::End);
            }
            let Some(next) = self.page_beside(page, dir) else {
                return Ok(Next::End);
            };
            if let Some(e) = self.missing_of(self.piece(from).story, Some(next), edge_towards(dir))
            {
                return Err(e);
            }
            page = next;
            let there = self.ordered(page, self.piece(from).story);
            lines = match dir {
                Dir::Forward => Box::new(there),
                Dir::Back => Box::new(there.rev()),
            };
        }
    }

    /// The cells of the row that starts, or going back ends, at the edge of `cell`, each with its
    /// first line that way; `to` is the one of `cell`. A merged cell counts in the row its edge is
    /// in; its text can stand in another one.
    fn cells_of_row(
        &self,
        from: At,
        to: At,
        cell: Rect,
        dir: Dir,
        ahead: impl Fn(&At) -> bool,
    ) -> Vec<Cell> {
        let edge = |c: &Rect| match dir {
            Dir::Forward => c.y,
            Dir::Back => c.bottom(),
        };
        let mut cells: Vec<Cell> = vec![(to, cell)];
        for a in self.table_lines(to).into_iter().filter(ahead) {
            let Some(c) = self.piece(a).cell else {
                continue;
            };
            // The cell around a table is none of the table's row, and nor is the one left.
            let around = c != cell && c.holds(cell.x + cell.w / 2.0, cell.y + cell.h / 2.0);
            let left = a.page == from.page && Some(c) == self.piece(from).cell;
            if around || left || (edge(&c) - edge(&cell)).abs() > 2.0 * NEAR {
                continue;
            }
            match cells.iter_mut().find(|known| known.1 == c) {
                Some(known) => {
                    if self.first_of([a, known.0].into_iter(), dir) == Some(a) {
                        known.0 = a;
                    }
                }
                None => cells.push((a, c)),
            }
        }
        cells
    }

    /// The lines of the table that `at` is in, on its page and in its column: those in cells, up to
    /// the first line in none and to where the next column starts.
    fn table_lines(&self, at: At) -> Vec<At> {
        let mut out = vec![at];
        for dir in [Dir::Back, Dir::Forward] {
            let mut last = at;
            let rest = self.beyond(at.page, at, dir);
            for a in rest.filter(|a| self.is_story_line(at, *a)) {
                let other = a.piece != last.piece;
                let cell = self.piece(a).cell;
                if cell.is_none() || (other && self.in_next_column(last, a, dir)) {
                    break;
                }
                out.push(a);
                last = a;
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Written down, the choice is the same at every x, also where two are equally near.
    #[test]
    fn the_limits_choose_as_the_lines_do() {
        let way = |line: u32, left: f32, width: f32| Way {
            to: At {
                page: 0,
                piece: 0,
                line,
            },
            left,
            right: left + width,
            width,
        };
        let rows: [&[Way]; 5] = [
            &[way(0, 72.0, 100.0)],
            &[way(0, 72.0, 100.0), way(1, 172.0, 80.0), way(2, 252.3, 7.1)],
            &[way(0, 300.0, 40.0), way(1, 72.1, 30.0), way(2, 150.0, 50.0)],
            // One in the other, and two in one place.
            &[way(0, 0.0, 400.0), way(1, 100.0, 50.0), way(2, 100.0, 50.0)],
            &[way(0, -20.0, 0.0), way(1, 20.0, 0.0), way(2, 0.0, 0.0)],
        ];
        for row in rows {
            let ways = Ways(row.to_vec());
            let (first, limits) = ways.limits();
            assert!(limits.windows(2).all(|w| w[0].0 < w[1].0), "{limits:?}");
            let steps = (-8_000..16_000).map(|i| i as f32 / 32.0);
            let near = limits.iter().map(|l| l.0);
            let near = near.flat_map(|x| [x.next_down(), x, x.next_up()]);
            for x in steps.chain(near) {
                let to = limits
                    .iter()
                    .rev()
                    .find(|l| l.0 <= x)
                    .map_or(first, |l| l.1);
                assert_eq!(to, ways.nearest(x), "x {x} in {row:?}");
            }
        }
    }
}
