//! Text drawn from right to left whose letters are known: their places on the line, and what is
//! under a point.
//!
//! On the page such letters stand in another order than in the text, so a place's x falls while its
//! offset grows. Each offset has one place, and each edge of a letter one offset. At the border of
//! the two directions, where an offset could have two places, it has the one of the text around: the
//! smaller offset stands at the left end, the larger one at the right end.

use crate::input::{CaretPlace, Line};

/// The finest step of an x, points: letters stand on whole steps from the left end, as the places
/// of a layout do.
const STEP: f32 = 1.0 / 128.0;

/// Text drawn from right to left, on a line whose places have it.
#[derive(Clone, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct Turned {
    /// The index of the place at its left end, in [`Line::places`]. The one at the right end is as
    /// many further on as there are letters.
    pub first: u32,
    /// The letters, left to right.
    pub letters: Vec<Letter>,
}

/// A letter of [`Turned`] text. Places are counted from the one at its left end.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct Letter {
    /// The letter stands between this place and the next one.
    pub letter: u32,
    /// The place at the letter's right edge.
    pub place: u32,
    /// The x of the right edge.
    pub right: f32,
}

impl Turned {
    pub(crate) fn last(&self) -> usize {
        self.first as usize + self.letters.len()
    }

    /// Whether the character between place `i` and the next one is a letter here.
    pub(crate) fn has_letter(&self, i: usize) -> bool {
        (self.first as usize..self.last()).contains(&i)
    }
}

impl Line {
    /// Puts in the places between letters drawn from right to left. `letters` are the ones between
    /// the places at the offsets `start` and `end`, from left to right: the offset before each, its
    /// width, and whether it reads from right to left (the digits of a number do not).
    ///
    /// Nothing is put in when the line has no such places, has others between them, or the offsets
    /// do not fit. `false` says so.
    pub fn turn(&mut self, start: u32, end: u32, letters: &[(u32, f32, bool)]) -> bool {
        let find = |offset: u32| self.places.binary_search_by_key(&offset, |p| p.offset);
        let (Ok(first), Ok(last)) = (find(start), find(end)) else {
            return false;
        };
        let mut offsets: Vec<u32> = letters.iter().map(|l| l.0).collect();
        offsets.sort_unstable();
        let n = letters.len();
        let fits = offsets.windows(2).all(|w| w[0] < w[1]) && offsets.first() == Some(&start);
        if last != first + 1 || n < 2 || !fits || offsets[n - 1] >= end {
            return false;
        }
        let (left, right) = (self.places[first].x, self.places[last].x);
        // The edges between the letters, both ends included.
        let mut edges = vec![left];
        let mut width = 0.0;
        for l in letters {
            width += l.1;
            let x = left + (width / STEP).round() * STEP;
            edges.push(x.clamp(edges[edges.len() - 1], right));
        }
        edges[n] = right;
        // Where each letter stands, and which way it reads.
        let mut stands = vec![(0, false); n];
        for (at, l) in letters.iter().enumerate() {
            let i = offsets.partition_point(|o| *o < l.0);
            stands[i] = (at, l.2);
        }
        let places = places(&stands);
        let turned = letters.iter().enumerate().map(|(at, l)| Letter {
            letter: offsets.partition_point(|o| *o < l.0) as u32,
            place: places.iter().position(|e| *e == at + 1).unwrap_or(n) as u32,
            right: edges[at + 1],
        });
        let turned = Turned {
            first: first as u32,
            letters: turned.collect(),
        };
        let inner = (1..n).map(|p| CaretPlace::new(offsets[p], edges[places[p]]));
        let inner: Vec<CaretPlace> = inner.collect();
        self.places.splice(last..last, inner);
        for t in &mut self.turned {
            if t.first as usize > first {
                t.first += n as u32 - 1;
            }
        }
        self.turned.push(turned);
        self.turned.sort_by_key(|t| t.first);
        true
    }

    /// The places from left to right: the index and the x.
    fn stops(&self) -> impl Iterator<Item = (usize, f32)> + '_ {
        let mut turned = self.turned.iter().peekable();
        let mut next = 0;
        let runs = std::iter::from_fn(move || {
            let i = next;
            let place = self.places.get(i)?;
            let own = turned.next_if(|t| t.first as usize == i);
            next = own.map_or(i + 1, |t| t.last());
            let inner = own.map_or(&[][..], |t| &t.letters[..t.letters.len() - 1]);
            let inner = inner.iter().map(move |l| (i + l.place as usize, l.right));
            Some(std::iter::once((i, place.x)).chain(inner))
        });
        runs.flatten()
    }

    /// The index of the place nearest to `x`.
    pub(crate) fn place_near(&self, x: f32) -> usize {
        let mut left: Option<(usize, f32)> = None;
        for (i, at) in self.stops() {
            if at <= x {
                left = Some((i, at));
                continue;
            }
            return match left {
                Some((l, from)) if x < (from + at) / 2.0 => l,
                _ => i,
            };
        }
        left.map_or(0, |l| l.0)
    }

    /// The index of the place before the character under `x`; `None` beside the line's text.
    pub(crate) fn letter_at(&self, x: f32) -> Option<usize> {
        let inside = |i: usize, j: usize| self.places[i].x <= x && x < self.places[j].x;
        if let Some(t) = (self.turned.iter()).find(|t| inside(t.first as usize, t.last())) {
            let l = t.letters.iter().find(|l| x < l.right)?;
            return Some((t.first + l.letter) as usize);
        }
        let known = |i: &usize| !self.turned.iter().any(|t| t.has_letter(*i));
        let steps = (0..self.places.len() - 1).filter(known);
        steps.rev().find(|i| inside(*i, i + 1))
    }

    /// The left and right edges of the characters between two places.
    pub(crate) fn parts(&self, from: usize, to: usize) -> Vec<(f32, f32)> {
        if self.turned.is_empty() {
            return Vec::from_iter((from < to).then(|| (self.places[from].x, self.places[to].x)));
        }
        let mut out: Vec<(f32, f32)> = Vec::new();
        let mut add = |i: usize, left: f32, right: f32| {
            if !(from..to).contains(&i) {
                return;
            }
            match out.last_mut().filter(|l| l.1 == left) {
                Some(last) => last.1 = right,
                None => out.push((left, right)),
            }
        };
        let mut i = 0;
        while i + 1 < self.places.len() {
            let mut left = self.places[i].x;
            match self.turned.iter().find(|t| t.first as usize == i) {
                Some(t) => {
                    for l in &t.letters {
                        add(i + l.letter as usize, left, l.right);
                        left = l.right;
                    }
                    i = t.last();
                }
                None => {
                    add(i, left, self.places[i + 1].x);
                    i += 1;
                }
            }
        }
        out
    }
}

/// For each place, from the first to the last one, the edge it stands at. Letter `i` stands between
/// the edges `stands[i].0` and the next one. The first place has the left end and the last one the
/// right end, so there are as many edges as places between them.
fn places(stands: &[(usize, bool)]) -> Vec<usize> {
    let n = stands.len();
    let mut out = vec![usize::MAX; n + 1];
    (out[0], out[n]) = (0, n);
    let mut free = vec![true; n + 1];
    (free[0], free[n]) = (false, false);
    for p in 1..n {
        let (before, after) = (stands[p - 1], stands[p]);
        let end_of = |(at, turned): (usize, bool)| if turned { at } else { at + 1 };
        let start_of = |(at, turned): (usize, bool)| if turned { at + 1 } else { at };
        // A number has both its ends: the text around it takes what is left.
        let mut edges = [end_of(before), start_of(after)];
        if !after.1 {
            edges.reverse();
        }
        if let Some(e) = edges.into_iter().find(|e| free[*e]) {
            (out[p], free[e]) = (e, false);
        }
    }
    let mut left = (1..n).filter(|e| free[*e]);
    for p in out.iter_mut().filter(|p| **p == usize::MAX) {
        *p = left.next().unwrap_or(n);
    }
    out
}
