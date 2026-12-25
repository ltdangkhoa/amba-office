//! Breaks, tracked changes and comments in the numbers of the text lines: characters of a
//! paragraph's composed text, as an edit names them. The numbers read from the file count its
//! characters as they are written there, and leave out the numbers of note references.

use std::collections::HashMap;

use super::drawing::FloatContent;
use super::read::{Block, DocModel, Inline};
use super::revisions::Spot;
use crate::compose::{may_join, Composed};

/// A paragraph whose characters in the file are not those of its composed text.
struct Counted {
    /// The composed character each character of the file is part of, and the end.
    within: Vec<u32>,
    /// The composed characters that start before it.
    before: Vec<u32>,
}

pub(super) struct TextPlaces<'m> {
    model: &'m DocModel,
    /// The lengths of the note numbers of each paragraph that has some, in order.
    notes: HashMap<u32, Vec<u32>>,
    counted: HashMap<u32, Option<Counted>>,
}

fn note_numbers(blocks: &[Block], out: &mut HashMap<u32, Vec<u32>>, depth: usize) {
    if depth > 32 {
        return;
    }
    for b in blocks {
        match b {
            Block::Para(p) => {
                // The paragraphs of a frame are paragraphs of the body.
                for i in &p.inlines {
                    if let Inline::Float(f) = i {
                        if let FloatContent::TextBox(inner, _) = &f.content {
                            note_numbers(inner, out, depth + 1);
                        }
                    }
                }
                let numbers = p.inlines.iter().filter_map(|i| match i {
                    Inline::NoteRef { label, .. } => Some(label.chars().count() as u32),
                    _ => None,
                });
                let numbers: Vec<u32> = numbers.collect();
                if let Some(id) = p.id.filter(|_| !numbers.is_empty()) {
                    out.insert(id, numbers);
                }
            }
            Block::Table(t) => {
                for c in t.rows.iter().flat_map(|r| &r.cells) {
                    note_numbers(&c.blocks, out, depth + 1);
                }
            }
        }
    }
}

fn count(text: &str) -> Option<Counted> {
    if !text.chars().any(may_join) {
        return None;
    }
    let chars: Vec<char> = text.chars().collect();
    let whole = Composed::of(&chars);
    let mut at = 0;
    let within = whole.starts().into_iter().map(|s| {
        at = s.unwrap_or(at);
        at
    });
    Some(Counted {
        within: within.collect(),
        before: whole.before(),
    })
}

impl<'m> TextPlaces<'m> {
    pub(super) fn new(model: &'m DocModel) -> TextPlaces<'m> {
        let mut notes = HashMap::new();
        if !model.notes.is_empty() {
            note_numbers(&model.body, &mut notes, 0);
        }
        TextPlaces {
            model,
            notes,
            counted: HashMap::new(),
        }
    }

    /// The first and the last place of `paragraph` with whole characters between them; one place
    /// inside a character is after it.
    fn range(&mut self, paragraph: u32, first: u32, last: u32) -> (u32, u32) {
        let texts = &self.model.texts;
        let text = texts.get(paragraph as usize).map_or("", String::as_str);
        let counted = self.counted.entry(paragraph).or_insert_with(|| count(text));
        let Some(c) = counted else {
            return (first, last);
        };
        let of = |list: &[u32], at: u32| list[(at as usize).min(list.len() - 1)];
        let end = of(&c.before, last);
        match first == last {
            true => (end, end),
            false => (of(&c.within, first), end),
        }
    }

    /// A place as the paragraph's text counts, note numbers included.
    fn at(&self, paragraph: u32, spot: Spot) -> u32 {
        let numbers = self.notes.get(&paragraph).map_or(&[][..], Vec::as_slice);
        let before = numbers.iter().take(spot.notes as usize);
        spot.chars + before.sum::<u32>()
    }

    fn span(&mut self, paragraph: u32, (a, b): (Spot, Spot)) -> (u32, u32) {
        let (a, b) = (self.at(paragraph, a), self.at(paragraph, b));
        self.range(paragraph, a, b)
    }

    /// The page and column breaks.
    pub(super) fn breaks(&mut self) -> Vec<(u32, u32)> {
        let model = self.model;
        let breaks = model.breaks.iter();
        breaks
            .map(|&(p, at)| (p, self.range(p, at, at).0))
            .collect()
    }

    /// The start and end of each revision.
    pub(super) fn revisions(&mut self) -> Vec<(u32, u32)> {
        let model = self.model;
        let all = model.revisions.iter().zip(&model.revision_spots);
        all.map(|(r, &spots)| self.span(r.paragraph, spots))
            .collect()
    }

    /// The start and end of each comment that has a place: a paragraph and a place in it.
    pub(super) fn comments(&mut self) -> Vec<Option<[(u32, u32); 2]>> {
        let model = self.model;
        let all = model.comments.iter().zip(&model.comment_spots);
        all.map(|(c, &(a, b))| {
            let (p, q) = (c.start?.0, c.end?.0);
            if p == q {
                let (a, b) = self.span(p, (a, b));
                return Some([(p, a), (q, b)]);
            }
            // To the end of the first paragraph, and from the start of the last one.
            let chars = u32::MAX / 2;
            let first = self.span(p, (a, Spot { chars, ..a })).0;
            let last = self.span(q, (Spot::default(), b)).1;
            Some([(p, first), (q, last)])
        })
        .collect()
    }
}
