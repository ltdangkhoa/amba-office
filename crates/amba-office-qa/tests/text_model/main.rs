//! The caret model of `amba-office-view` over the pages of every Word fixture: what it answers is
//! what the text lines of the layout say.
//!
//! `cargo test -p amba-office-qa --test text_model -- --nocapture` prints what each document has
//! and what the model does not answer.
#![cfg(debug_assertions)]

mod cases;
mod docs;
mod follow;
mod grid;
mod links;
mod rule;
mod stops;
mod walk;

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use amba_office::docx_layout::{LineEnding, STORY_BASE};
use amba_office_view::{
    Area, CaretPlace, Dir, Line, NoAnswer, Page, Piece, Place, Range, Rect, Side, Story, TextModel,
};
use docs::{all, Laid, Shown};

/// What went wrong in a document, and what the model left open.
#[derive(Default)]
struct Found {
    wrong: Vec<String>,
    counts: BTreeMap<&'static str, usize>,
}

impl Found {
    fn count(&mut self, what: &'static str, n: usize) {
        *self.counts.entry(what).or_default() += n;
    }

    fn check(&mut self, right: bool, what: impl FnOnce() -> String) {
        if !right {
            self.wrong.push(what());
        }
    }

    fn unknown(&mut self, e: NoAnswer) {
        self.count(
            match e {
                NoAnswer::Page { .. } => "unknown: page",
                NoAnswer::RightToLeft { .. } => "unknown: right to left",
                _ => "unknown: nowhere",
            },
            1,
        );
    }
}

/// Runs `check` over all documents and fails with what it found in any of them.
fn over_all(name: &str, check: impl Fn(&Laid, &mut Found)) {
    let mut wrong = Vec::new();
    let mut sum: BTreeMap<&str, usize> = BTreeMap::new();
    for doc in all() {
        let mut found = Found::default();
        check(doc, &mut found);
        println!("{name} | {} | {:?}", doc.name, found.counts);
        for (what, n) in &found.counts {
            *sum.entry(what).or_default() += n;
        }
        let first = found.wrong.iter().take(4);
        let first: Vec<_> = first.map(|w| format!("  {w}")).collect();
        if !first.is_empty() {
            let n = found.wrong.len();
            wrong.push(format!("{} ({n}):\n{}", doc.name, first.join("\n")));
        }
    }
    println!("{name} | all | {sum:?}");
    assert!(wrong.is_empty(), "{name}\n{}", wrong.join("\n"));
}

pub fn area_of(story: Story) -> Area {
    match story {
        Story::Header(_) | Story::Footer(_) => Area::HeadersAndFooters,
        _ => Area::Text,
    }
}

/// All footnotes are one text to a caret, and so are all endnotes.
pub fn text_of(story: Story) -> Story {
    match story {
        Story::Footnote(_) => Story::Footnote(0),
        Story::Endnote(_) => Story::Endnote(0),
        other => other,
    }
}

fn holds(r: &Rect, x: f32, y: f32) -> bool {
    x >= r.x && x <= r.x + r.w && y >= r.y && y <= r.y + r.h
}

/// The pieces of the model are those of the layout, with the characters the lines count.
#[test]
fn the_pages_have_the_text_of_the_lines() {
    over_all("pages", |doc, found| {
        for (n, (page, lines)) in doc.pages.iter().zip(&doc.lines).enumerate() {
            assert_eq!(page.pieces.len(), lines.pieces.len(), "{}", doc.name);
            for (p, l) in page.pieces.iter().zip(&lines.pieces) {
                let chars = p.text.chars().count() as u32;
                let (from, to) = (p.lines[0].start, p.lines[p.lines.len() - 1].end);
                found.check(chars == to - from, || {
                    format!(
                        "page {n} paragraph {}: {from}..{to} is {:?}",
                        p.paragraph, p.text
                    )
                });
                assert_eq!((p.paragraph, p.lines.len()), (l.paragraph, l.lines.len()));
                found.count("lines", p.lines.len());
                found.count(
                    "lines drawn again",
                    if p.repeated { p.lines.len() } else { 0 },
                );
                found.count(
                    match p.story {
                        Story::Body if p.cell.is_some() => "paragraphs in cells",
                        Story::Body => "paragraphs",
                        Story::Header(_) | Story::Footer(_) => "headers and footers",
                        Story::TextBox(_) => "text boxes",
                        _ => "notes",
                    },
                    1,
                );
            }
        }
    });
}

/// Every place of a line is found by its paragraph and offset, and has its bar there.
#[test]
fn every_caret_place_is_the_one_of_the_line() {
    over_all("places", |doc, found| {
        for (at, piece) in doc.pieces() {
            let lines = &doc.lines[at.page as usize].pieces[at.piece as usize].lines;
            for (n, engine) in lines.iter().enumerate() {
                let goes_on = matches!(engine.ending, LineEnding::Wrap | LineEnding::PageBreak);
                for (i, p) in engine.places.iter().enumerate() {
                    let side = match goes_on && i + 1 == engine.places.len() {
                        true => Side::Before,
                        false => Side::After,
                    };
                    let place = doc.model.place(piece.paragraph, p.offset, side, at.page);
                    let place = match place {
                        Ok(place) => place,
                        Err(e) => {
                            found.unknown(e);
                            found.check(false, || format!("{at:?} {}: {e:?}", p.offset));
                            continue;
                        }
                    };
                    found.count("places", 1);
                    if piece.repeated {
                        found.check(!doc.piece(&place).repeated, || format!("{at:?}: {place:?}"));
                        continue;
                    }
                    let empty = engine.places.len() == 1 && engine.start > 0;
                    if empty && engine.ending == LineEnding::PageBreak {
                        // Between two page breaks an offset has a third place.
                        found.count("places between two breaks", 1);
                        found.check(place.offset == p.offset, || format!("{at:?}: {place:?}"));
                        continue;
                    }
                    let own = (at.page, at.piece, n as u32, p.offset);
                    let is = (place.page, place.piece, place.line, place.offset);
                    found.check(own == is, || format!("{own:?} {side:?}: {place:?}"));
                    let caret = doc.model.caret(place).unwrap();
                    let bar = (caret.x, caret.y, caret.h);
                    let text = (
                        p.x,
                        engine.baseline - engine.ascent,
                        engine.ascent + engine.descent,
                    );
                    found.check(own != is || bar == text || text.2 <= 0.0, || {
                        format!("{own:?}: {bar:?} is not {text:?}")
                    });
                }
            }
            // Between two places it is the one before, but in text from right to left.
            let (first, last) = (&piece.lines[0], &piece.lines[piece.lines.len() - 1]);
            for offset in first.start..last.end {
                let place = doc
                    .model
                    .place(piece.paragraph, offset, Side::After, at.page);
                match place {
                    Ok(p) => found.check(p.offset <= offset, || format!("{offset}: {p:?}")),
                    Err(e) => {
                        found.unknown(e);
                        let gaps = piece.lines.iter().any(|l| l.gaps);
                        found.check(gaps, || format!("{at:?} {offset}: {e:?}"));
                    }
                }
            }
        }
    });
}

/// A point in a character belongs to the nearer of its two ends.
#[test]
fn a_point_in_a_character_is_one_of_its_ends() {
    over_all("points", |doc, found| {
        for (at, piece) in doc.pieces() {
            for (n, line) in piece.lines.iter().enumerate() {
                let y = (line.top + line.bottom) / 2.0;
                for (i, ends) in line.places.windows(2).enumerate() {
                    let (a, b) = (ends[0], ends[1]);
                    let inside = |t: &amba_office_view::Turned| {
                        let first = t.first as usize;
                        (first..first + t.letters.len()).contains(&i)
                    };
                    if line.turned.iter().any(inside) {
                        // See `every_place_in_text_from_right_to_left_is_reached`.
                        found.count("letters from right to left", 1);
                        continue;
                    }
                    if b.x - a.x < 0.05 {
                        found.count("characters without width", 1);
                        continue;
                    }
                    for (part, offset) in [(0.25, a.offset), (0.75, b.offset)] {
                        let x = a.x + (b.x - a.x) * part;
                        let covered = doc.covering(at, piece, n, x, y);
                        let hit = doc.model.hit(at.page, x, y, area_of(piece.story));
                        match hit {
                            Err(NoAnswer::RightToLeft { before, after }) => {
                                found.count("unknown: right to left", 1);
                                let own = (before.offset, after.offset) == (a.offset, b.offset);
                                found.check(own && line.gaps, || {
                                    format!("{at:?} line {n} {a:?} {b:?}: {before:?} {after:?}")
                                });
                            }
                            Err(e) => {
                                found.unknown(e);
                                found.check(false, || format!("{at:?} line {n}: {e:?}"));
                            }
                            Ok(p) => {
                                let own =
                                    (p.page, p.piece, p.line) == (at.page, at.piece, n as u32);
                                found.count("points", 1);
                                if !own && covered {
                                    found.count("points under other text", 1);
                                    continue;
                                }
                                found.check(own && p.offset == offset, || {
                                    format!("{at:?} line {n} {part} of {a:?} {b:?}: {p:?}")
                                });
                            }
                        }
                    }
                }
            }
        }
    });
}

/// The text of the document, and of each of its other stories, is that of its paragraphs.
#[test]
fn the_text_of_a_story_is_that_of_its_paragraphs() {
    over_all("text", |doc, found| {
        // The first part of each paragraph; the first page of a header stands for all.
        let mut stories: BTreeMap<u32, Place> = BTreeMap::new();
        for (at, piece) in doc.pieces().filter(|(_, p)| !p.repeated) {
            let start = piece.lines[0].start;
            let place = doc
                .model
                .place(piece.paragraph, start, Side::After, at.page);
            stories.entry(piece.paragraph).or_insert(place.unwrap());
        }
        for (paragraph, from) in &stories {
            let whole = doc.model.paragraph(*from).unwrap();
            let text = doc.model.text_of(whole).unwrap();
            let own = doc.text(*paragraph);
            found.count("paragraphs", 1);
            found.check(text == own, || {
                format!("paragraph {paragraph}: {text:?} is not {own:?}")
            });
        }
        let body: Vec<u32> = stories
            .keys()
            .copied()
            .filter(|p| *p < STORY_BASE)
            .collect();
        for p in 0..doc.laid.doc.texts.len() as u32 {
            if !stories.contains_key(&p) {
                let text = doc.text(p);
                found.count("paragraphs that are not drawn", 1);
                found.check(text.is_empty(), || format!("{p} is not drawn: {text:?}"));
            }
        }
        let edge = |dir| doc.model.document_edge(dir).unwrap();
        let all = Range::new(edge(Dir::Back), edge(Dir::Forward));
        let text = doc.model.text_of(all).unwrap();
        let own: Vec<String> = body.iter().map(|p| doc.text(*p)).collect();
        let own = own.join("\n");
        found.check(text == own, || {
            let same = text.chars().zip(own.chars());
            let same = same.take_while(|(a, b)| a == b).count();
            let near =
                |s: &str| -> String { s.chars().skip(same.saturating_sub(20)).take(50).collect() };
            format!("{:?} is not {:?}", near(&text), near(&own))
        });
    });
}

/// Every line of every cell is drawn once, wherever a page or a column cuts the row: each begins
/// where the one before it in the paragraph ends. That no end and no whole paragraph is lost is in
/// `the_text_of_a_story_is_that_of_its_paragraphs`.
#[test]
fn every_line_of_a_cell_is_drawn_once() {
    over_all("cells", |doc, found| {
        let mut lines: BTreeMap<u32, Vec<(u32, u32, u32)>> = BTreeMap::new();
        let in_cells = |p: &Piece| p.cell.is_some() && p.story == Story::Body && !p.repeated;
        for (at, piece) in doc.pieces().filter(|(_, p)| in_cells(p)) {
            let own = piece.lines.iter().map(|l| (l.start, l.end, at.page));
            lines.entry(piece.paragraph).or_default().extend(own);
        }
        for (paragraph, mut own) in lines {
            own.sort_unstable();
            found.count("lines", own.len());
            let cut = own.first().map(|l| l.2) != own.last().map(|l| l.2);
            found.count("cut paragraphs", usize::from(cut));
            found.check(own[0].0 == 0, || format!("{paragraph} starts at {own:?}"));
            for w in own.windows(2) {
                found.check(w[0].1 == w[1].0, || format!("{paragraph}: {w:?}"));
            }
        }
    });
}

/// Words, paragraphs and steps by word at every place: what is not answered.
#[test]
fn what_is_not_answered_is_text_from_right_to_left() {
    over_all("words", |doc, found| {
        for (at, piece) in doc.pieces().filter(|(_, p)| !p.repeated) {
            for offset in walk::offsets(piece) {
                let place = doc
                    .model
                    .place(piece.paragraph, offset, Side::After, at.page);
                let place = place.unwrap();
                found.count("places", 1);
                let gaps = piece.lines.iter().any(|l| l.gaps);
                let m = &doc.model;
                let range = |r: Result<Range, NoAnswer>| r.map(|_| ());
                let answers = [
                    range(m.word(place)),
                    range(m.word_and_space(place)),
                    range(m.paragraph(place)),
                    m.step_word(place, Dir::Forward).map(|_| ()),
                    m.step_word(place, Dir::Back).map(|_| ()),
                ];
                for e in answers.into_iter().filter_map(Result::err) {
                    found.unknown(e);
                    found.check(gaps, || format!("{place:?}: {e:?}"));
                }
            }
        }
    });
}

#[test]
fn keys_visit_every_line_of_a_story_once() {
    over_all("walks", walk::check);
}

/// The documents have what the checks are for.
#[test]
fn the_documents_have_every_kind_of_text() {
    let mut kinds: HashMap<&str, usize> = HashMap::new();
    for doc in all() {
        for (_, p) in doc.pieces() {
            let mut has = |what, is: bool| *kinds.entry(what).or_default() += usize::from(is);
            has("cell", p.cell.is_some());
            has("header", matches!(p.story, Story::Header(_)));
            has("footer", matches!(p.story, Story::Footer(_)));
            has("text box", matches!(p.story, Story::TextBox(_)));
            has("footnote", matches!(p.story, Story::Footnote(_)));
            has("endnote", matches!(p.story, Story::Endnote(_)));
            has("drawn again", p.repeated);
            has("right to left", p.lines.iter().any(|l| l.gaps));
            has("picture", p.text.contains('\u{FFFC}'));
            has("tab", p.text.contains('\t'));
            has("line break", p.text.contains('\n'));
            let breaks =
                |l: &amba_office_view::Line| l.ending == amba_office_view::LineEnding::PageBreak;
            has("page break", p.lines.iter().any(breaks));
        }
        let mut has = |what, is: bool| *kinds.entry(what).or_default() += usize::from(is);
        has("tracked changes shown", doc.shown == Shown::Changes);
        has("decomposed", doc.decomposed());
        has("columns", doc.columns());
    }
    let missing: Vec<_> = kinds.iter().filter(|(_, n)| **n == 0).collect();
    assert!(missing.is_empty(), "{missing:?}");
}

/// Where a piece is.
#[derive(Clone, Copy, Debug)]
pub struct At {
    pub page: u32,
    pub piece: u32,
}

impl Laid {
    pub fn pieces(&self) -> impl Iterator<Item = (At, &Piece)> {
        self.pages.iter().enumerate().flat_map(|(page, p)| {
            let pieces = p.pieces.iter().enumerate();
            pieces.map(move |(piece, p)| {
                let (page, piece) = (page as u32, piece as u32);
                (At { page, piece }, p)
            })
        })
    }

    pub fn piece(&self, p: &Place) -> &Piece {
        &self.pages[p.page as usize].pieces[p.piece as usize]
    }

    /// Whether a point of line `n` is on other text too, or is not drawn: a text box over it or
    /// one that cuts it off, a line drawn over it, text that reaches out of its cell.
    fn covering(&self, at: At, own: &Piece, n: usize, x: f32, y: f32) -> bool {
        if own.clip.is_some_and(|c| !holds(&c, x, y)) || own.cell.is_some_and(|c| !holds(&c, x, y))
        {
            return true;
        }
        let same = |s: Story| area_of(s) == area_of(own.story);
        let others = self.pages[at.page as usize].pieces.iter().enumerate();
        let mut others = others.filter(|(_, p)| same(p.story));
        others.any(|(i, p)| {
            let itself = i as u32 == at.piece;
            let boxed = p.clip.is_some_and(|c| holds(&c, x, y)) && p.clip != own.clip;
            let inner = p.cell.is_some_and(|c| holds(&c, x, y)) && p.cell != own.cell;
            let mut lines = p.lines.iter().enumerate();
            let line = lines.any(|(k, l)| {
                let r = Rect::new(p.rect.x, l.top, p.rect.w, l.bottom - l.top);
                !(itself && k == n) && holds(&r, x, y)
            });
            boxed || inner || line
        })
    }

    /// Whether the text goes on beside itself: a later line of the body stands higher up.
    fn columns(&self) -> bool {
        self.pages.iter().any(|p| {
            let body = p.pieces.iter();
            let body = body.filter(|p| p.story == Story::Body && p.cell.is_none());
            let tops: Vec<_> = body.map(|p| (p.rect.x, p.rect.y, p.rect.w)).collect();
            tops.windows(2)
                .any(|w| w[1].1 < w[0].1 && w[1].0 >= w[0].0 + w[0].2)
        })
    }
}

/// The cases the page viewer's tests read too, as this crate keeps them.
fn own_fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

/// The folder the page viewer's tests read them from. `None` where the engine is a packed crate: its
/// folder is not beside this one then.
fn engine_fixtures() -> Option<PathBuf> {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures");
    fixtures.join("text_links").exists().then_some(fixtures)
}

/// The words of the cases the page viewer reads too: a run between two borders that is no space and
/// no sign, in a paragraph of one line.
#[test]
fn the_shared_words_are_words() {
    #[derive(serde::Deserialize)]
    struct Words {
        text: String,
        words: Vec<(u32, u32)>,
    }
    let file = own_fixtures().join("words.json");
    let cases: Vec<Words> = serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap();
    for case in cases {
        let end = case.text.chars().count() as u32;
        let mut line = Line::default();
        (line.end, line.bottom) = (end, 18.0);
        let places = (0..=end).map(|o| CaretPlace::new(o, 6.0 * o as f32));
        line.places = places.collect();
        let mut piece = Piece::default();
        (piece.text, piece.lines) = (case.text.clone(), vec![line]);
        let mut page = Page::default();
        page.pieces.push(piece);
        let mut m = TextModel::new(1);
        m.set_page(0, page);
        let mut found = Vec::new();
        for (o, c) in case.text.chars().enumerate() {
            let place = m.place(0, o as u32, Side::After, 0).unwrap();
            let word = m.word(place).unwrap();
            let word = (word.from.offset, word.to.offset);
            if (c.is_alphanumeric() || c == '_') && found.last() != Some(&word) {
                found.push(word);
            }
        }
        assert_eq!(found, case.words, "{:?}", case.text);
    }
}
