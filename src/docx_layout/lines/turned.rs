//! The letters of text drawn from right to left. A line has no caret places between them
//! ([`TextLine::gaps`](super::TextLine::gaps)): the layout measures such text from left to right.
//! Here are the letters in the order they are drawn in, with the widths they were measured at. A
//! viewer that draws the text itself can place them a little differently, so an x worked out from
//! them is an estimate. The offsets are exact.

use std::ops::Range;

use crate::text::{turn, CaretStop};

/// Text of a line that is drawn from right to left as a whole, between two caret places of it.
#[derive(Clone, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct TurnedText {
    /// The piece: an index of [`PageLines::pieces`](super::PageLines::pieces).
    pub piece: u32,
    /// The line: an index of [`TextPiece::lines`](super::TextPiece::lines).
    pub line: u32,
    /// The offset of the first character: the caret place at the left end.
    pub start: u32,
    /// The offset after the last one: the caret place at the right end.
    pub end: u32,
    /// The letters from left to right on the page, at least two.
    pub letters: Vec<TurnedLetter>,
}

/// A letter with the accents on it, or a sign or a digit, in such text.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct TurnedLetter {
    /// The offset of its first character.
    pub offset: u32,
    /// Its width, points.
    pub width: f32,
    /// It reads from right to left. The digits of a number do not.
    pub right_to_left: bool,
}

/// The letters of `range`, which is a part of the span that starts at the first of `span` and has
/// the text of the second. `at` says the offset of a byte of the paragraph's text. `None` when a
/// letter has no offset of its own (a field's number, for example) or there is only one.
pub(super) fn letters(
    range: &Range<usize>,
    carets: &[CaretStop],
    (from, text): (usize, &str),
    at: impl Fn(usize) -> Option<u32>,
) -> Option<TurnedText> {
    let stops = carets
        .iter()
        .filter(|c| range.start <= c.offset && c.offset <= range.end);
    let stops: Vec<&CaretStop> = stops.collect();
    let (first, last) = (stops.first()?, stops.last()?);
    if stops.len() < 3 || first.offset != range.start || last.offset != range.end {
        return None;
    }
    let offsets: Option<Vec<u32>> = stops.iter().map(|c| at(c.offset)).collect();
    let offsets = offsets?;
    if offsets.windows(2).any(|w| w[0] >= w[1]) {
        return None;
    }
    let parts = turn::turned(text);
    // The part a letter is in, and which of the part's numbers.
    let side = |i: usize| {
        let (start, end) = (stops[i].offset - from, stops[i + 1].offset - from);
        let meets = |r: &Range<usize>| r.start < end && start < r.end;
        let part = parts.iter().position(|p| meets(&p.range))?;
        Some((part, parts[part].numbers.iter().position(meets)))
    };
    let sides: Vec<_> = (0..stops.len() - 1).map(side).collect();
    let mut order: Vec<usize> = Vec::with_capacity(sides.len());
    for part in sides.chunk_by(|a, b| a.map(|s| s.0) == b.map(|s| s.0)) {
        let start = order.len();
        order.extend(start..start + part.len());
        if part[0].is_none() {
            continue;
        }
        order[start..].reverse();
        // A number reads from left to right.
        let number = |i: &usize| sides[*i].and_then(|s| s.1);
        for n in order[start..].chunk_by_mut(|a, b| number(a).is_some() && number(a) == number(b)) {
            n.reverse();
        }
    }
    let letters = order.into_iter().map(|i| TurnedLetter {
        offset: offsets[i],
        width: (stops[i + 1].x - stops[i].x).max(0.0),
        right_to_left: matches!(sides[i], Some((_, None))),
    });
    Some(TurnedText {
        start: offsets[0],
        end: offsets[offsets.len() - 1],
        letters: letters.collect(),
        ..TurnedText::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The characters of `text` from left to right, each 2 points wide.
    fn drawn(text: &str) -> Option<String> {
        let ends = text.char_indices().map(|(at, _)| at).chain([text.len()]);
        let carets = ends.clone().enumerate().map(|(i, offset)| CaretStop {
            offset,
            x: 2.0 * i as f32,
        });
        let carets: Vec<_> = carets.collect();
        let ends: Vec<usize> = ends.collect();
        let at = |b: usize| ends.iter().position(|e| *e == b).map(|i| i as u32);
        let all = letters(&(0..text.len()), &carets, (0, text), at)?;
        assert!(all.letters.iter().all(|l| l.width == 2.0));
        let chars: Vec<char> = text.chars().collect();
        assert_eq!((all.start, all.end), (0, chars.len() as u32));
        Some(
            all.letters
                .iter()
                .map(|l| chars[l.offset as usize])
                .collect(),
        )
    }

    #[test]
    fn letters_come_in_the_order_they_are_drawn_in() {
        assert_eq!(drawn("אבגד").unwrap(), "דגבא");
        assert_eq!(drawn("אב גד").unwrap(), "דג בא");
        // A number inside reads from left to right.
        assert_eq!(drawn("אב 12 גד").unwrap(), "דג 12 בא");
        assert_eq!(drawn("א"), None);
    }

    /// A letter whose offset is not known makes the whole text unknown.
    #[test]
    fn no_offset_is_made_up() {
        let carets: Vec<_> = (0..4)
            .map(|i| CaretStop {
                offset: 2 * i,
                x: i as f32,
            })
            .collect();
        let text = "אבג";
        let of = |at: &dyn Fn(usize) -> Option<u32>| letters(&(0..6), &carets, (0, text), at);
        assert!(of(&|b| Some(b as u32 / 2)).is_some());
        assert_eq!(of(&|b| (b != 2).then_some(b as u32 / 2)), None);
        assert_eq!(of(&|b| Some(b as u32 / 4)), None);
    }
}
