//! Where ← → and the keys by word go, and what a double click takes, found without the caret model
//! and without the links: from the places of the lines and the characters between them.

use std::collections::HashMap;
use std::ops::Range;

use amba_office_view::LineEnding;

use crate::grid::{Grid, Text};

/// Where a caret can stand. At a wrap it is on two lines, but one place in the text.
pub struct Stop {
    pub paragraph: u32,
    pub offset: u32,
    pub lines: Vec<usize>,
}

/// What stands between a stop and the next one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Unit {
    /// Letters and digits, and a sign inside a number or word.
    Word,
    Space,
    Sign,
    /// The end of a paragraph, a page or column break.
    Edge,
}

/// What a paragraph has for a step by word.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Words,
    Empty,
    Pictures,
    /// Spaces, signs, or a page break alone. The rule does not say whether a step stops there.
    NoWord,
}

pub struct Stops {
    pub all: Vec<Stop>,
    /// The stops of each line's places.
    pub of: HashMap<usize, Range<usize>>,
    texts: HashMap<u32, Vec<char>>,
    kinds: HashMap<u32, Kind>,
}

fn in_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || unicode_normalization::char::is_combining_mark(c)
}

fn from_right(c: char) -> bool {
    matches!(c, '\u{590}'..='\u{8FF}' | '\u{FB1D}'..='\u{FDFF}' | '\u{FE70}'..='\u{FEFC}')
}

impl Stops {
    pub fn new(grid: &Grid, text: Text) -> Stops {
        let mut out = Stops {
            all: Vec::new(),
            of: HashMap::new(),
            texts: HashMap::new(),
            kinds: HashMap::new(),
        };
        let mut wrapped = false;
        for i in &grid.texts[&text] {
            let r = &grid.lines[*i];
            let own = out.texts.entry(r.of.paragraph).or_default();
            let from = r.of.lines[0].start as usize;
            for (n, c) in r.of.text.chars().enumerate() {
                if own.len() <= from + n {
                    own.resize(from + n + 1, '\0');
                }
                own[from + n] = c;
            }
            let mut first = out.all.len();
            for (n, p) in r.is.places.iter().enumerate() {
                let same = |s: &&mut Stop| (s.paragraph, s.offset) == (r.of.paragraph, p.offset);
                let above = out.all.last_mut().filter(|_| wrapped && n == 0);
                if let Some(s) = above.filter(same) {
                    s.lines.push(*i);
                    first -= 1;
                    continue;
                }
                out.all.push(Stop {
                    paragraph: r.of.paragraph,
                    offset: p.offset,
                    lines: vec![*i],
                });
            }
            out.of.insert(*i, first..out.all.len());
            wrapped = r.is.ending == LineEnding::Wrap;
        }
        let mut count: HashMap<u32, usize> = HashMap::new();
        for s in &out.all {
            *count.entry(s.paragraph).or_default() += 1;
        }
        for (paragraph, text) in &out.texts {
            let kind = match text.as_slice() {
                [] if count[paragraph] == 1 => Kind::Empty,
                [] => Kind::NoWord,
                t if t.iter().all(|c| *c == '\u{FFFC}') => Kind::Pictures,
                t if t.iter().any(|c| in_word(*c)) => Kind::Words,
                _ => Kind::NoWord,
            };
            out.kinds.insert(*paragraph, kind);
        }
        out
    }

    pub fn kinds(&self) -> impl Iterator<Item = Kind> + '_ {
        self.kinds.values().copied()
    }

    fn letter(&self, paragraph: u32, offset: Option<u32>) -> Option<char> {
        self.texts[&paragraph].get(offset? as usize).copied()
    }

    /// The first character between stop `s` and the next one.
    fn after(&self, s: usize) -> Option<char> {
        let s = self.all.get(s)?;
        self.letter(s.paragraph, Some(s.offset))
    }

    fn unit(&self, s: usize) -> Unit {
        let (a, b) = (&self.all[s], &self.all[s + 1]);
        if a.paragraph != b.paragraph || a.offset >= b.offset {
            return Unit::Edge;
        }
        let text = &self.texts[&a.paragraph];
        let end = (b.offset as usize).min(text.len());
        let own = &text[(a.offset as usize).min(end)..end];
        match own {
            [] => return Unit::Edge,
            [c] => {
                let before = self.letter(a.paragraph, a.offset.checked_sub(1));
                let next = self.letter(a.paragraph, Some(b.offset));
                let both = |is: fn(char) -> bool| before.is_some_and(is) && next.is_some_and(is);
                let joins = match *c {
                    '.' | ',' => both(|c| c.is_ascii_digit()),
                    '\'' | '’' => both(in_word),
                    _ => false,
                };
                if joins {
                    return Unit::Word;
                }
            }
            // Its letters have no places: it is passed as one word.
            _ if own.iter().any(|c| from_right(*c)) => return Unit::Word,
            _ => {}
        }
        if own.iter().all(|c| in_word(*c)) {
            Unit::Word
        } else if own.iter().all(|c| c.is_whitespace()) {
            Unit::Space
        } else {
            Unit::Sign
        }
    }

    /// The stop after or before `s`; `s` itself at the end of the text.
    pub fn beside(&self, s: usize, forward: bool) -> usize {
        match forward {
            true => (s + 1).min(self.all.len() - 1),
            false => s.saturating_sub(1),
        }
    }

    /// The stops of the paragraph of `s`.
    fn paragraph(&self, s: usize) -> Range<usize> {
        let own = |s: &usize| self.all[*s].paragraph;
        let first = (0..s).rev().take_while(|n| own(n) == own(&s)).last();
        let after = (s..self.all.len()).take_while(|n| own(n) == own(&s)).last();
        first.unwrap_or(s)..after.unwrap_or(s) + 1
    }

    /// Where a step by word may end: at the far end of the next word (so it is decided;
    /// others go to the start of the one after it), but not past an empty paragraph or one with
    /// only pictures.
    pub fn by_word(&self, s: usize, forward: bool) -> Vec<usize> {
        let mut out = Vec::new();
        if self.kinds[&self.all[s].paragraph] != Kind::Words {
            let ahead = |n: &usize| if forward { *n > s } else { *n < s };
            out.extend(self.paragraph(s).filter(ahead));
        }
        let (mut at, mut within) = (s, false);
        loop {
            let next = self.beside(at, forward);
            if next == at {
                break;
            }
            let word = self.unit(at.min(next)) == Unit::Word;
            if within && !word {
                break;
            }
            within = word;
            let other = self.all[at].paragraph != self.all[next].paragraph;
            at = next;
            if !other {
                continue;
            }
            match self.kinds[&self.all[at].paragraph] {
                Kind::Words => {}
                Kind::NoWord => out.extend(self.paragraph(at)),
                Kind::Empty | Kind::Pictures => {
                    out.extend(self.paragraph(at));
                    return out;
                }
            }
        }
        out.push(at);
        out
    }

    /// What a double click on the character after `s` takes, when that is in a word: from where, and
    /// to which of these. The space after it is taken when a word follows it, a tab never.
    pub fn word(&self, s: usize) -> Option<(usize, Vec<usize>)> {
        let is_word = |s: usize| s + 1 < self.all.len() && self.unit(s) == Unit::Word;
        if !is_word(s) {
            return None;
        }
        let (mut from, mut to) = (s, s + 1);
        while from > 0 && is_word(from - 1) {
            from -= 1;
        }
        while is_word(to) {
            to += 1;
        }
        let space = to + 1 < self.all.len() && self.unit(to) == Unit::Space;
        let ends = match self.after(to).filter(|_| space) {
            None | Some('\t') => vec![to],
            Some(' ') if is_word(to + 1) => vec![to + 1],
            Some(_) => vec![to, to + 1],
        };
        Some((from, ends))
    }
}
