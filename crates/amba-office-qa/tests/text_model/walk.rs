//! The keys → and ↓, and the ones the other way, from one end of a story to the other.

use std::collections::{HashMap, HashSet};

use amba_office_view::{Area, Dir, NoAnswer, Piece, Place, Story, TextModel};

use crate::docs::Laid;
use crate::{text_of, Found};

type LineOf = (u32, u32, u32);

/// A text of its own: its lines, a place in it, and how many places it has.
struct Whole {
    lines: Vec<LineOf>,
    some: Place,
    places: usize,
}

fn line_of(p: &Place) -> LineOf {
    (p.page, p.piece, p.line)
}

/// The offsets of the places of a piece.
pub fn offsets(piece: &Piece) -> Vec<u32> {
    let places = piece.lines.iter().flat_map(|l| &l.places);
    let mut out: Vec<u32> = places.map(|p| p.offset).collect();
    out.dedup();
    out
}

/// The text `p` is in; one that is drawn on each page is another one there.
fn key(p: &Place, piece: &Piece) -> (Story, Option<u32>) {
    let each = !matches!(
        piece.story,
        Story::Body | Story::Footnote(_) | Story::Endnote(_)
    );
    (text_of(piece.story), each.then_some(p.page))
}

/// The lines from `from` on, until a step changes nothing.
fn walk(
    m: &TextModel,
    from: Place,
    most: usize,
    step: impl Fn(&TextModel, Place) -> Result<Place, NoAnswer>,
) -> Result<(Vec<LineOf>, Place), String> {
    let (mut p, mut lines) = (from, vec![line_of(&from)]);
    for _ in 0..most {
        let next = step(m, p).map_err(|e| format!("{p:?}: {e:?}"))?;
        if next == p {
            return Ok((lines, p));
        }
        if lines.last() != Some(&line_of(&next)) {
            lines.push(line_of(&next));
        }
        p = next;
    }
    Err(format!("no end from {from:?}, now at {p:?}"))
}

pub fn check(doc: &Laid, found: &mut Found) {
    // The lines of each story, and one place in it.
    let mut stories: HashMap<(Story, Option<u32>), Whole> = HashMap::new();
    for (at, piece) in doc.pieces().filter(|(_, p)| !p.repeated) {
        let place = doc.model.place(
            piece.paragraph,
            piece.lines[0].places[0].offset,
            amba_office_view::Side::After,
            at.page,
        );
        let place = place.unwrap();
        let whole = stories.entry(key(&place, piece)).or_insert_with(|| Whole {
            lines: Vec::new(),
            some: place,
            places: 0,
        });
        for (n, l) in piece.lines.iter().enumerate() {
            whole.lines.push((at.page, at.piece, n as u32));
            whole.places += l.places.len();
        }
    }
    let m = &doc.model;
    for ((story, _), whole) in &stories {
        let Whole {
            lines,
            some,
            places,
        } = whole;
        // The ends of the text, past those of a single note.
        let edge = |dir| {
            let mut end = m.story_edge(*some, dir).unwrap();
            loop {
                let next = m.step_char(end, dir).unwrap();
                if next == end {
                    return end;
                }
                end = m.story_edge(next, dir).unwrap();
            }
        };
        for (dir, back) in [(Dir::Forward, Dir::Back), (Dir::Back, Dir::Forward)] {
            // By character every line comes once.
            match walk(m, edge(back), places + 2, |m, p| m.step_char(p, dir)) {
                Ok((seen, end)) => {
                    found.count("lines by character", seen.len());
                    found.check(end == edge(dir), || {
                        format!("{story:?} {dir:?} ends at {end:?}, not {:?}", edge(dir))
                    });
                    each_once(found, story, dir, &seen, lines, |_| true);
                }
                Err(e) => found.check(false, || format!("{story:?} {dir:?}: {e}")),
            }
            if matches!(story, Story::Header(_) | Story::Footer(_)) {
                continue;
            }
            down(doc, found, (*story, edge(back)), dir, lines, Area::Text);
        }
    }
    bands(doc, found);
}

/// By line, every line comes once but for the ones beside the way: other cells of a row, and the
/// other part of a line that a picture cuts.
fn down(
    doc: &Laid,
    found: &mut Found,
    (story, from): (Story, Place),
    dir: Dir,
    lines: &[LineOf],
    area: Area,
) {
    let x = doc.model.caret(from).unwrap().x;
    // The last step goes to the end of the line.
    let most = lines.len() + 2;
    match walk(&doc.model, from, most, |m, p| m.step_line(p, dir, x, area)) {
        Ok((seen, _)) => {
            found.count("lines by line", seen.len());
            let beside = |l: &LineOf| {
                let piece = &doc.pages[l.0 as usize].pieces[l.1 as usize];
                let top = |n: u32| piece.lines[n as usize].top;
                let part = |n: u32| n != l.2 && (top(n) - top(l.2)).abs() < 0.5;
                piece.cell.is_some() || (0..piece.lines.len() as u32).any(part)
            };
            each_once(found, &story, dir, &seen, lines, |l| !beside(l));
        }
        Err(e) => found.check(false, || format!("{story:?} by line {dir:?}: {e}")),
    }
}

/// While headers and footers are edited, ↓ goes through all of them.
fn bands(doc: &Laid, found: &mut Found) {
    let mut lines = Vec::new();
    for (at, piece) in doc.pieces().filter(|(_, p)| !p.repeated) {
        let band = match piece.story {
            Story::Header(_) => 0,
            Story::Footer(_) => 1,
            _ => continue,
        };
        for n in 0..piece.lines.len() as u32 {
            lines.push((at.page, band, piece.paragraph, n, at.piece));
        }
    }
    lines.sort_unstable();
    let (Some(first), Some(last)) = (lines.first().copied(), lines.last().copied()) else {
        return;
    };
    let lines: Vec<LineOf> = lines.iter().map(|l| (l.0, l.4, l.3)).collect();
    for (dir, (page, _, paragraph, ..)) in [(Dir::Forward, first), (Dir::Back, last)] {
        let side = amba_office_view::Side::After;
        let offset = match dir {
            Dir::Forward => 0,
            Dir::Back => u32::MAX,
        };
        let from = doc.model.place(paragraph, offset, side, page).unwrap();
        let story = doc.piece(&from).story;
        let area = Area::HeadersAndFooters;
        down(doc, found, (story, from), dir, &lines, area);
    }
}

fn each_once(
    found: &mut Found,
    story: &Story,
    dir: Dir,
    seen: &[LineOf],
    lines: &[LineOf],
    must: impl Fn(&LineOf) -> bool,
) {
    let once: HashSet<_> = seen.iter().collect();
    found.check(once.len() == seen.len(), || {
        format!("{story:?} {dir:?}: a line comes twice in {seen:?}")
    });
    let missed: Vec<_> = lines
        .iter()
        .filter(|l| !once.contains(l) && must(l))
        .collect();
    found.check(missed.is_empty(), || {
        format!("{story:?} {dir:?}: {missed:?} are passed over")
    });
    let other = once.iter().filter(|l| !lines.contains(l)).count();
    found.check(other == 0, || {
        format!("{story:?} {dir:?}: {other} lines of another story")
    });
}
