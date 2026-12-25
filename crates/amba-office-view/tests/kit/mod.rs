//! Pages made by hand: every character is 6 points wide, every line 18 points high.
#![allow(dead_code)]

use amba_office_view::*;

pub const LEFT: f32 = 72.0;
pub const TOP: f32 = 72.0;
pub const CHAR: f32 = 6.0;
pub const LINE: f32 = 18.0;
pub const FWD: Dir = Dir::Forward;
pub const BACK: Dir = Dir::Back;
pub const TEXT: Area = Area::Text;

/// Characters that stay with the one before them.
fn joins(before: Option<char>, c: char) -> bool {
    let mark = matches!(c, '\u{300}'..='\u{36F}' | '\u{200D}' | '\u{FE0F}');
    let skin = matches!(c, '\u{1F3FB}'..='\u{1F3FF}');
    mark || skin || before == Some('\u{200D}')
}

/// The offsets a caret can take in `text`, which starts at `start`.
pub fn stops(text: &str, start: u32) -> Vec<u32> {
    let mut before = None;
    let mut out = Vec::new();
    for (i, c) in text.chars().enumerate() {
        if !joins(before, c) {
            out.push(start + i as u32);
        }
        before = Some(c);
    }
    out.push(start + text.chars().count() as u32);
    out
}

/// A line of `text` from offset `start` on, at `(x, top)`. A line break at its end is a character
/// without a place after it.
pub fn line(text: &str, start: u32, x: f32, top: f32, ending: LineEnding) -> Line {
    let mut l = Line::default();
    (l.start, l.end) = (start, start + text.chars().count() as u32);
    (l.ending, l.top, l.bottom, l.baseline) = (ending, top, top + LINE, top + 13.0);
    (l.ascent, l.descent) = (10.0, 3.0);
    let at = stops(text, start).into_iter().enumerate();
    l.places = at
        .map(|(i, o)| CaretPlace::new(o, x + CHAR * i as f32))
        .collect();
    if ending == LineEnding::Break {
        l.places.pop();
    }
    l
}

/// A line whose places are given as offset and x.
pub fn placed(end: u32, places: &[(u32, f32)]) -> Line {
    let mut l = line("", places[0].0, 0.0, TOP, LineEnding::End);
    l.end = end;
    l.places = places
        .iter()
        .map(|(o, x)| CaretPlace::new(*o, *x))
        .collect();
    l
}

/// Paragraph `paragraph` in `rect`, with the lines of `parts` from offset `start` on.
pub fn piece_from(paragraph: u32, rect: Rect, start: u32, parts: &[(&str, LineEnding)]) -> Piece {
    let mut p = Piece::default();
    (p.paragraph, p.rect) = (paragraph, rect);
    let (mut at, mut top) = (start, rect.y);
    for (text, ending) in parts {
        let l = line(text, at, rect.x, top, *ending);
        (at, top) = (l.end, top + LINE);
        p.text.push_str(text);
        p.lines.push(l);
    }
    p.rect.h = p.rect.h.max(top - rect.y);
    p
}

/// A paragraph whose lines wrap, one after the other.
pub fn piece(paragraph: u32, x: f32, y: f32, w: f32, lines: &[&str]) -> Piece {
    let ending = |i| match i + 1 == lines.len() {
        true => LineEnding::End,
        false => LineEnding::Wrap,
    };
    let parts = lines.iter().enumerate().map(|(i, t)| (*t, ending(i)));
    let parts: Vec<_> = parts.collect();
    piece_from(paragraph, Rect::new(x, y, w, 0.0), 0, &parts)
}

/// A paragraph with one line as given and this text.
pub fn piece_of(paragraph: u32, text: &str, line: Line) -> Piece {
    let mut p = piece_from(paragraph, Rect::new(LEFT, line.top, 468.0, LINE), 0, &[]);
    p.text = text.into();
    p.lines = vec![line];
    p
}

pub fn page(pieces: Vec<Piece>) -> Page {
    let mut p = Page::default();
    (p.height, p.pieces) = (792.0, pieces);
    p
}

pub fn model(pages: Vec<Vec<Piece>>) -> TextModel {
    let mut m = TextModel::new(pages.len() as u32);
    for (i, pieces) in pages.into_iter().enumerate() {
        m.set_page(i as u32, page(pieces));
    }
    m
}

/// Pages of paragraphs with one line each, one below the other.
pub fn plain(pages: &[&[&str]]) -> TextModel {
    let mut n = 0;
    let mut out = Vec::new();
    for texts in pages {
        let mut pieces = Vec::new();
        for (i, text) in texts.iter().enumerate() {
            pieces.push(piece(n, LEFT, TOP + LINE * i as f32, 468.0, &[text]));
            n += 1;
        }
        out.push(pieces);
    }
    model(out)
}

/// The middle of line `l` of such a page.
pub fn mid(l: u32) -> f32 {
    TOP + LINE * l as f32 + LINE / 2.0
}

/// The place at `offset` of a paragraph, the start of a line where there are two.
pub fn at(m: &TextModel, paragraph: u32, offset: u32) -> Place {
    m.place(paragraph, offset, Side::After, 0).unwrap()
}

/// Paragraph and offset.
pub fn po(p: Result<Place, NoAnswer>) -> (u32, u32) {
    let p = p.unwrap();
    (p.paragraph, p.offset)
}

/// Page, paragraph and offset.
pub fn ppo(p: Result<Place, NoAnswer>) -> (u32, u32, u32) {
    let p = p.unwrap();
    (p.page, p.paragraph, p.offset)
}

pub fn needs(page: u32, line: Edge) -> NoAnswer {
    NoAnswer::Page { page, line }
}

/// The text of a range that is known.
pub fn text(m: &TextModel, r: Result<Range, NoAnswer>) -> String {
    m.text_of(r.unwrap()).unwrap()
}

/// Each offset of the paragraph has a place that reads back as itself.
pub fn round_trips(m: &TextModel, paragraph: u32, len: u32) {
    for offset in 0..=len {
        assert_eq!(
            po(m.place(paragraph, offset, Side::After, 0)),
            (paragraph, offset)
        );
    }
}
