//! A viewer that only follows the links ([`crate::follow`]) goes where the model goes.

use amba_office_view::{Dir, LineEnding, NoAnswer, Place, Range, Side, Story, To};

use crate::docs::{all, Laid};
use crate::follow::Pos;
use crate::{area_of, over_all, Found};

impl Laid {
    pub fn pos(&self, p: Place) -> Pos {
        Pos {
            line: To {
                page: p.page,
                piece: p.piece,
                line: p.line,
            },
            index: self.model.spot(p).unwrap().index as usize,
        }
    }

    /// The place at `at`, also one the model finds elsewhere by its offset: on a row that is drawn
    /// again, or between two page breaks.
    pub fn place(&self, at: Pos) -> Place {
        let piece = &self.pages[at.line.page as usize].pieces[at.line.piece as usize];
        let line = &piece.lines[at.line.line as usize];
        let goes_on = matches!(line.ending, LineEnding::Wrap | LineEnding::PageBreak);
        let mut place = self.model.document_edge(Dir::Back).unwrap();
        (place.page, place.piece, place.line) = (at.line.page, at.line.piece, at.line.line);
        (place.paragraph, place.offset) = (piece.paragraph, line.places[at.index].offset);
        place.side = match goes_on && at.index + 1 == line.places.len() {
            true => Side::Before,
            false => Side::After,
        };
        place
    }

    pub fn all_lines(&self) -> Vec<To> {
        let pieces = self.pieces().flat_map(|(at, piece)| {
            (0..piece.lines.len() as u32).map(move |line| To {
                page: at.page,
                piece: at.piece,
                line,
            })
        });
        pieces.collect()
    }

    pub fn story(&self, l: To) -> Story {
        self.pages[l.page as usize].pieces[l.piece as usize].story
    }
}

fn dir(back: bool) -> Dir {
    if back {
        Dir::Back
    } else {
        Dir::Forward
    }
}

/// The places on the lines are the model's, those inside right-to-left text too.
#[test]
fn the_lines_have_the_places_of_the_model() {
    over_all("link places", |doc, found| {
        for l in doc.all_lines() {
            let line = &doc.pages[l.page as usize].pieces[l.piece as usize].lines[l.line as usize];
            let own: Vec<_> = line.places.iter().map(|p| (p.offset, p.x)).collect();
            let sent = doc.places(l).all;
            found.count("places", own.len());
            found.count("places inside", own.len() - doc.line(l).0.places.len());
            found.count("unknown", doc.line(l).1.unknown.len());
            found.check(own == sent, || format!("{l:?}: {own:?} is not {sent:?}"));
        }
    });
}

/// ↑ and ↓ from every line, at all x that matter: the column a person keeps decides.
#[test]
fn up_and_down_lead_where_the_model_goes() {
    over_all("up and down", |doc, found| {
        for l in doc.all_lines() {
            let from = Pos { line: l, index: 0 };
            let place = doc.place(from);
            let links = doc.line(l).1;
            for back in [true, false] {
                let mut goals: Vec<f32> = (0..30).map(|i| i as f32 * 21.7 - 10.0).collect();
                let ways = if back { &links.up } else { &links.down };
                for (limit, _) in ways.iter().flat_map(|w| &w.more) {
                    goals.extend([limit.next_down(), *limit, limit.next_up()]);
                }
                for x in goals {
                    let area = area_of(doc.story(l));
                    let model = doc.model.step_line(place, dir(back), x, area).unwrap();
                    found.count("steps", 1);
                    match doc.up_down(from, back, x) {
                        Ok(to) => found.check(to == doc.pos(model), || {
                            format!("{l:?} {back} x {x}: {to:?} is not {:?}", doc.pos(model))
                        }),
                        Err(_) => found.count("asked", 1),
                    }
                }
            }
        }
    });
}

/// ← and →, by character and by word, and the word at every place.
#[test]
fn left_right_and_words_are_those_of_the_model() {
    over_all("left and right", |doc, found| {
        for l in doc.all_lines() {
            let last = doc.places(l).last();
            for index in 0..=last {
                let from = Pos { line: l, index };
                let place = doc.place(from);
                found.count("places", 1);
                let m = &doc.model;
                for (back, to, by_word) in [
                    (true, doc.left(from), doc.marked(from, false, 2)),
                    (false, doc.right(from), doc.marked(from, true, 1)),
                ] {
                    let step = doc.pos(m.step_char(place, dir(back)).unwrap());
                    found.check(to == step, || {
                        format!("{from:?} {back}: {to:?}, not {step:?}")
                    });
                    let step = doc.pos(m.step_word(place, dir(back)).unwrap());
                    found.check(by_word == step, || {
                        format!("{from:?} {back} by word: {by_word:?}, not {step:?}")
                    });
                }
                if index == last && last > 0 {
                    continue;
                }
                match m.word_and_space(place) {
                    Ok(word) => same_word(doc, found, from, word),
                    Err(e) => found.unknown(e),
                }
            }
        }
    });
}

/// Where a line wraps, a word's end is the same offset at two places.
fn same_word(doc: &Laid, found: &mut Found, from: Pos, word: Range) {
    let own = doc.word(from);
    let offset = |p: Pos| {
        let page = &doc.lines[p.line.page as usize];
        let places = doc.places(p.line);
        (
            page.pieces[p.line.piece as usize].paragraph,
            places.all[p.index].0,
        )
    };
    let is = (offset(own.0), offset(own.1));
    let must = (
        (word.from.paragraph, word.from.offset),
        (word.to.paragraph, word.to.offset),
    );
    found.check(is == must, || {
        format!("{from:?}: word {is:?}, not {must:?}")
    });
}

/// Clicks and double clicks all over the pages.
#[test]
fn points_are_looked_up_as_the_model_does() {
    over_all("clicks", |doc, found| {
        for page in 0..doc.pages.len() as u32 {
            for (i, j) in (0..22).flat_map(|i| (0..75).map(move |j| (i, j))) {
                let (x, y) = (i as f32 * 28.3 - 5.0, j as f32 * 11.3 - 3.0);
                for bands in [false, true] {
                    let area = match bands {
                        true => amba_office_view::Area::HeadersAndFooters,
                        false => amba_office_view::Area::Text,
                    };
                    let hit = doc.model.hit(page, x, y, area);
                    match (doc.click(page, x, y, bands), hit) {
                        (Some(Ok(own)), Ok(p)) => {
                            found.count("points", 1);
                            found.check(own == doc.pos(p), || {
                                format!("page {page} {x} {y}: {own:?}, not {:?}", doc.pos(p))
                            });
                        }
                        (None, Err(NoAnswer::Nowhere)) => found.count("no text", 1),
                        (Some(Err(_)), Err(NoAnswer::RightToLeft { .. })) => {
                            found.count("asked", 1);
                        }
                        (own, hit) => found.check(false, || {
                            format!("page {page} {x} {y}: {own:?}, not {hit:?}")
                        }),
                    }
                    let under = doc.model.under(page, x, y, area);
                    let word = under.and_then(|p| doc.model.word_and_space(p));
                    if let (Some(Ok(own)), Ok(word)) = (doc.double_click(page, x, y, bands), word) {
                        found.count("words", 1);
                        let paragraph = |p: Pos| {
                            let page = &doc.lines[p.line.page as usize];
                            let offset = doc.places(p.line).all[p.index].0;
                            (page.pieces[p.line.piece as usize].paragraph, offset)
                        };
                        let own = (paragraph(own.0), paragraph(own.1));
                        let must = (
                            (word.from.paragraph, word.from.offset),
                            (word.to.paragraph, word.to.offset),
                        );
                        found.check(own == must, || {
                            format!("page {page} {x} {y}: word {own:?}, not {must:?}")
                        });
                    }
                }
            }
        }
    });
}

/// Selections between places all over each story: the boxes on every page, and the text.
#[test]
fn a_selection_has_the_boxes_and_the_text_of_the_model() {
    over_all("selections", |doc, found| {
        let lines = doc.all_lines();
        // Some ends, not the same ones on each line.
        let n = (lines.len() / 40).max(1);
        let picked = lines.iter().enumerate().filter(|(i, _)| i % n == 0);
        let ends: Vec<(Pos, Place)> = picked
            .flat_map(|(i, l)| {
                let last = doc.places(*l).last();
                let some = [i % (last + 1), (i * 7 + 3) % (last + 1)];
                some.map(|index| Pos { line: *l, index })
            })
            .map(|p| (p, doc.place(p)))
            .filter(|(_, p)| {
                let found = doc.model.place(p.paragraph, p.offset, p.side, p.page);
                found == Ok(*p)
            })
            .collect();
        for (i, a) in ends.iter().enumerate() {
            for b in [i + 1, i + 5, i + 17].iter().filter_map(|k| ends.get(*k)) {
                let range = Range::new(a.1, b.1);
                let mut pages = vec![a.0.line.page, b.0.line.page];
                pages.push((pages[0] + pages[1]) / 2);
                for page in pages {
                    let Ok(must) = doc.model.rects(range, page) else {
                        found.count("other stories", 1);
                        continue;
                    };
                    let own = doc.boxes(a.0, b.0, page);
                    found.count("boxes", own.len());
                    let near = |a: f32, b: f32| (a - b).abs() < 0.01;
                    let same = own.len() == must.len()
                        && own.iter().zip(&must).all(|(o, m)| {
                            near(o[0], m.x)
                                && near(o[1], m.y)
                                && near(o[2], m.x + m.w)
                                && near(o[3], m.y + m.h)
                        });
                    found.check(same, || {
                        format!("{:?} to {:?} on {page}: {own:?}, not {must:?}", a.0, b.0)
                    });
                }
                let Ok(must) = doc.model.text_of(range) else {
                    continue;
                };
                let key = |p: &Place| {
                    let l = doc.line(doc.pos(*p).line).0;
                    (p.paragraph, l.start, doc.pos(*p).line, p.offset)
                };
                let (from, to) = match key(&a.1) <= key(&b.1) {
                    true => (a.0, b.0),
                    false => (b.0, a.0),
                };
                let own = doc.copy(from, to, |l, start, end| {
                    let piece = &doc.pages[l.page as usize].pieces[l.piece as usize];
                    let first = piece.lines[0].start;
                    let text = piece.text.chars().skip((start - first) as usize);
                    text.take((end - start) as usize).collect()
                });
                found.count("texts", 1);
                found.check(own == must, || {
                    format!("{from:?} to {to:?}: {own:?} is not {must:?}")
                });
            }
        }
    });
}

/// Text from right to left: a click at each place, → through all of them, a selection inside.
#[test]
fn every_place_in_text_from_right_to_left_is_reached() {
    let mut inside = 0;
    for doc in all() {
        for l in doc.all_lines() {
            let (line, links) = doc.line(l);
            if links.turned.is_empty()
                || doc.pages[l.page as usize].pieces[l.piece as usize].repeated
            {
                continue;
            }
            let places = doc.places(l);
            let y = (line.top + line.bottom) / 2.0;
            let bands = matches!(doc.story(l), Story::Header(_) | Story::Footer(_));
            for t in &links.turned {
                let (first, last) = (t.first as usize, t.first as usize + t.letters.len());
                let mut xs: Vec<f32> = places.all[first..=last].iter().map(|p| p.1).collect();
                xs.sort_by(f32::total_cmp);
                // A joined letter without a width has no x of its own.
                let own_x = xs.windows(2).all(|w| w[1] - w[0] > 0.05);
                let mut at = Pos {
                    line: l,
                    index: first,
                };
                for (index, place) in places.all.iter().enumerate().take(last + 1).skip(first) {
                    let is = Pos { line: l, index };
                    if index < last {
                        assert_eq!(at, is, "{}: →", doc.name);
                        at = doc.right(at);
                    }
                    if own_x {
                        let hit = doc.click(l.page, place.1, y, bands);
                        assert_eq!(hit, Some(Ok(is)), "{}: {l:?}", doc.name);
                        inside += 1;
                    }
                }
                // One letter is as wide in a selection as on the page.
                for (n, (width, letter, _)) in t.letters.iter().enumerate() {
                    let at = |k: u32| Pos {
                        line: l,
                        index: first + (letter + k) as usize,
                    };
                    let boxes = doc.boxes(at(0), at(1), l.page);
                    assert!(boxes.len() == 1 || *width == 0, "{}: {l:?} {n}", doc.name);
                }
            }
        }
    }
    println!("{inside} places in text from right to left");
    assert!(inside > 100);
}

/// `cargo test … how_large_the_links_are -- --nocapture`: the bytes of the pages without their
/// links and with them.
#[test]
fn how_large_the_links_are() {
    let mut sum = (0, 0, 0);
    for doc in all() {
        let (a, b) = (doc.sizes.iter()).fold((0, 0), |s, p| (s.0 + p.0, s.1 + p.1));
        let n = doc.sizes.len();
        println!(
            "{}: {n} pages, {} B a page, links {} B",
            doc.name,
            a / n,
            (b - a) / n
        );
        sum = (sum.0 + n, sum.1 + a, sum.2 + b - a);
    }
    println!(
        "all: {} pages, {} B, links {} B",
        sum.0,
        sum.1 / sum.0,
        sum.2 / sum.0
    );
    assert!(sum.2 < sum.1, "less than the page itself");
}
