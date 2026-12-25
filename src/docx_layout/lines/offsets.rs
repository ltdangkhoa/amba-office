//! From the characters a paragraph shows to the characters of its text. They are the same ones
//! for most paragraphs. They differ where capitals have more or fewer letters than the text (`ß`
//! shows as `SS`), where a field shows another number than the file has, and where a letter and
//! its accent stand in two runs or on both sides of a page break: shown apart, one composed
//! character of the text ([`Composed`], the rule of the edits too).
//!
//! The text is composed once for each paragraph, before it is measured, and only when text lines
//! are asked for ([`map_texts`]). Each measured segment then takes its part ([`TextOffsets::of`]).

use std::sync::Arc;

use unicode_normalization::UnicodeNormalization;

use super::super::drawing::FloatContent;
use super::super::measure::{shown, Brk, FieldText};
use super::super::read::{Block, DocModel, FieldKind, Inline};
use crate::compose::{may_join, Composed};

/// A shown character that starts inside a character of the text, or inside a field that shows
/// another number than the text has.
const INSIDE: u32 = u32::MAX;

/// How the characters a paragraph has in the file become those of its composed text.
#[derive(Clone, Debug, Default)]
pub(crate) enum TextMap {
    /// No text lines are asked for.
    #[default]
    Off,
    /// What is shown are the characters of the text, one for one.
    Same,
    /// The paragraph was composed as a whole.
    Composed(Arc<Whole>),
}

/// For each character of the file, and for the end ([`Composed::starts`], [`Composed::before`]).
#[derive(Debug)]
pub(crate) struct Whole {
    starts: Vec<Option<u32>>,
    before: Vec<u32>,
}

impl TextMap {
    /// Of a paragraph with these runs, which have their note numbers.
    pub(crate) fn of(inlines: &[Inline]) -> TextMap {
        let runs: Vec<&Inline> = inlines.iter().collect();
        // What a field shows is known on its page only.
        let cut = |i: &&Inline| {
            matches!(
                i,
                Inline::PageBreak | Inline::ColumnBreak | Inline::Field(..)
            )
        };
        let as_in_file = |_: FieldKind, cached: &str| cached.to_string();
        if !runs.iter().any(cut) && plain(&runs, &as_in_file) {
            return TextMap::Same;
        }
        let chars: Vec<char> = inlines.iter().flat_map(|i| in_file(i).chars()).collect();
        let whole = Composed::of(&chars);
        TextMap::Composed(Arc::new(Whole {
            starts: whole.starts(),
            before: whole.before(),
        }))
    }

    /// Whether text lines are asked for.
    pub(crate) fn asked(&self) -> bool {
        !matches!(self, TextMap::Off)
    }
}

/// Prepares every paragraph of `model` for text lines. The note numbers are filled in by now.
pub(crate) fn map_texts(model: &mut DocModel) {
    map_blocks(&mut model.body, 0);
    for blocks in model.stories.values_mut() {
        map_blocks(blocks, 0);
    }
    for note in &mut model.notes {
        map_blocks(&mut note.blocks, 0);
    }
}

fn map_blocks(blocks: &mut [Block], depth: usize) {
    if depth > 32 {
        return;
    }
    for b in blocks {
        match b {
            Block::Para(p) => {
                p.text_map = TextMap::of(&p.inlines);
                for i in &mut p.inlines {
                    let Inline::Float(f) = i else { continue };
                    // A picture or a shape is not copied to look into it.
                    if !matches!(
                        f.content,
                        FloatContent::TextBox(..) | FloatContent::Group(_)
                    ) {
                        continue;
                    }
                    match &mut Arc::make_mut(f).content {
                        FloatContent::TextBox(inner, _) => map_blocks(inner, depth + 1),
                        FloatContent::Group(parts) => {
                            for text in parts.iter_mut().filter_map(|p| p.text.as_mut()) {
                                map_blocks(&mut Arc::make_mut(text).0, depth + 1);
                            }
                        }
                        _ => {}
                    }
                }
            }
            Block::Table(t) => {
                for r in &mut t.rows {
                    for c in &mut r.cells {
                        map_blocks(&mut c.blocks, depth + 1);
                    }
                }
            }
        }
    }
}

/// The offset in the paragraph's composed (NFC) text of each shown character of a segment.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct TextOffsets {
    /// The index of the segment's first shown character.
    shown: u32,
    /// Its offset in the text.
    text: u32,
    /// The offset of each shown character and of the end, when they do not simply go on.
    table: Option<Arc<[u32]>>,
}

/// The characters `i` has in the file (a note's label as the page shows it).
fn in_file(i: &Inline) -> &str {
    match i {
        Inline::Text(t, _) | Inline::Field(_, _, t) => t,
        Inline::NoteRef { label, .. } => label,
        // `OBJECT_CH`.
        Inline::Image { .. } => "\u{FFFC}",
        Inline::PageBreak | Inline::ColumnBreak | Inline::Float(_) => "",
    }
}

/// Whether `t` shows one capital for each of its characters.
fn plain_capitals(t: &str) -> bool {
    t.is_ascii()
        || t.chars()
            .all(|c| !may_join(c) && c.to_uppercase().count() == 1)
}

/// Whether the runs show the characters of their text, one for one.
fn plain(runs: &[&Inline], field: FieldText<'_>) -> bool {
    runs.iter().all(|i| {
        let same = match i {
            Inline::Text(t, f) => !(f.caps || f.small_caps) || plain_capitals(t),
            Inline::Field(k, f, cached) => {
                field(*k, cached) == *cached
                    && (!(f.caps || f.small_caps) || plain_capitals(cached))
            }
            // No caret stands between the digits of a note's number.
            Inline::NoteRef { label, .. } => label.chars().nth(1).is_none(),
            _ => true,
        };
        // An accent at the start may belong to the run before.
        same && !in_file(i).chars().next().is_some_and(may_join)
    })
}

/// `n` shown characters that are one thing for the caret: it stands before or after them, as before
/// one letter.
fn as_one(n: usize) -> Vec<Option<usize>> {
    (0..n).map(|k| (k == 0).then_some(0)).collect()
}

/// For each character `i` shows, the character of the file that starts there (its index in the
/// run), when one does.
fn shown_starts(i: &Inline, field: FieldText<'_>) -> Vec<Option<usize>> {
    let chars: Vec<char> = in_file(i).chars().collect();
    let capitals = match i {
        Inline::Text(_, f) => f.caps || f.small_caps,
        Inline::Field(k, f, cached) => {
            let text = field(*k, cached);
            if text != *cached {
                return as_one(shown(&text, f).chars().count());
            }
            f.caps || f.small_caps
        }
        // The edits keep a note's number whole too.
        Inline::NoteRef { label, .. } => return as_one(label.chars().count()),
        _ => false,
    };
    if capitals {
        return capital_starts(&chars);
    }
    let mut out = Vec::with_capacity(chars.len());
    for g in Composed::of(&chars).groups {
        out.push(Some(g.from.start));
        out.extend(std::iter::repeat_n(None, g.to.len() - 1));
    }
    out
}

/// [`shown_starts`] of `chars` in capitals. A letter with more or fewer capitals than itself
/// loses the places inside it, and no other letter does.
fn capital_starts(chars: &[char]) -> Vec<Option<usize>> {
    let mut capitals = Vec::with_capacity(chars.len());
    // For each capital, the letter it is the first one of.
    let mut letter = Vec::with_capacity(chars.len());
    for (i, c) in chars.iter().enumerate() {
        for (k, u) in c.to_uppercase().enumerate() {
            capitals.push(u);
            letter.push((k == 0).then_some(i));
        }
    }
    let mut starts = vec![false; chars.len()];
    for g in Composed::of(chars).groups {
        starts[g.from.start] = true;
    }
    let mut out = Vec::with_capacity(capitals.len());
    for g in Composed::of(&capitals).groups {
        out.push(letter[g.from.start].filter(|&i| starts[i]));
        out.extend(std::iter::repeat_n(None, g.to.len() - 1));
    }
    out
}

impl TextOffsets {
    /// Of a text with these parts, each composed on its own and shown in capitals or as it is.
    pub(crate) fn of_parts<'a>(parts: impl Iterator<Item = (&'a str, bool)>) -> TextOffsets {
        let mut table = Vec::new();
        let (mut at, mut same) = (0, true);
        for (text, capitals) in parts {
            for c in text.chars() {
                let shown = if capitals {
                    c.to_uppercase().nfc().count()
                } else {
                    1
                };
                same &= shown == 1;
                table.push(at);
                table.extend(std::iter::repeat_n(INSIDE, shown - 1));
                at += 1;
            }
        }
        table.push(at);
        TextOffsets {
            table: (!same).then(|| table.into()),
            ..TextOffsets::default()
        }
    }

    /// Of a text that starts `by` characters later.
    #[cfg(test)]
    pub(crate) fn moved_for_tests(by: u32) -> TextOffsets {
        TextOffsets {
            text: by,
            ..TextOffsets::default()
        }
    }

    /// For segment `seg` of `segs`, whose first shown character has the index `shown`, in the
    /// paragraph `map` was made of. Without text lines nobody asks for an offset.
    pub(crate) fn of(
        map: &TextMap,
        segs: &[(Vec<&Inline>, Brk)],
        seg: usize,
        shown: u32,
        field: FieldText<'_>,
    ) -> TextOffsets {
        let same = TextOffsets {
            shown,
            text: 0,
            table: None,
        };
        // Of the whole paragraph: a letter before a break takes the accents after it.
        let TextMap::Composed(whole) = map else {
            return same;
        };
        let runs = &segs[seg].0;
        if segs.len() == 1 && plain(runs, field) {
            return same;
        }
        let (starts, before) = (&whole.starts, &whole.before);
        let len = |i: &&Inline| in_file(i).chars().count();
        let first: usize = segs[..seg].iter().flat_map(|(s, _)| s).map(len).sum();
        let mut table = Vec::new();
        let mut run = first;
        for i in runs {
            let of = |s: Option<usize>| s.and_then(|s| starts[run + s]).unwrap_or(INSIDE);
            table.extend(shown_starts(i, field).into_iter().map(of));
            run += len(i);
        }
        table.push(before[run]);
        // An accent whose letter stands before the break belongs to that side.
        table[0] = before[first];
        TextOffsets {
            shown,
            text: before[first],
            table: Some(table.into()),
        }
    }

    /// The offset of the shown character `at` (or of the end); `None` inside a character or a
    /// field, where no caret can stand.
    pub(crate) fn get(&self, at: u32) -> Option<u32> {
        let i = at.checked_sub(self.shown)?;
        match &self.table {
            None => Some(self.text + i),
            Some(t) => t.get(i as usize).copied().filter(|&o| o != INSIDE),
        }
    }

    /// The offset of the shown character `at`, or of the character or field it is inside of.
    pub(crate) fn floor(&self, at: u32) -> u32 {
        (self.shown..=at)
            .rev()
            .find_map(|a| self.get(a))
            .unwrap_or(self.text)
    }
}
