//! Footnotes and endnotes: the notes referenced from the body, in reference order, with the
//! number each reference mark shows (format, start value and restarts from the settings and
//! the section).

use super::drawing::FloatContent;
use super::numbering::format_number;
use super::read::{Block, Inline, StoryCtx};
use super::section::{NotePr, NoteRestart, Section};
use super::{StoryKind, StoryPara};

/// Footnote or endnote.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum NoteKind {
    Foot,
    End,
}

/// A note referenced from the body.
#[derive(Clone, Debug)]
pub(crate) struct Note {
    pub kind: NoteKind,
    /// `w:id` in `footnotes.xml` or `endnotes.xml`.
    pub xml_id: String,
    /// Section of the reference.
    pub section: usize,
    /// The reference has its own mark (`w:customMarkFollows`): no number is shown.
    pub custom: bool,
    pub label: String,
    pub blocks: Vec<Block>,
}

/// Word's `chicago` note numbering: `*`, `†`, `‡`, `§`, then doubled, tripled...
fn chicago(n: i64) -> String {
    const SYMBOLS: [char; 4] = ['*', '\u{2020}', '\u{2021}', '\u{00A7}'];
    if n < 1 {
        return n.to_string();
    }
    let i = (n - 1) as usize;
    let times = (i / 4 + 1).min(8);
    std::iter::repeat_n(SYMBOLS[i % 4], times).collect()
}

/// The label of note number `n` in format `fmt`.
pub(crate) fn note_label(n: i64, fmt: &str) -> String {
    match fmt {
        "chicago" => chicago(n),
        _ => format_number(n, fmt),
    }
}

/// Numbers the notes in reference order (separately for footnotes and endnotes).
pub(crate) fn assign_labels(notes: &mut [Note], sections: &[Section], foot: &NotePr, end: &NotePr) {
    for kind in [NoteKind::Foot, NoteKind::End] {
        let mut counter: Option<i64> = None;
        let mut section = usize::MAX;
        for n in notes.iter_mut().filter(|n| n.kind == kind) {
            let mut pr = if kind == NoteKind::Foot { foot } else { end }.clone();
            if let Some(s) = sections.get(n.section) {
                pr.apply(if kind == NoteKind::Foot {
                    &s.foot_pr
                } else {
                    &s.end_pr
                });
            }
            let restart = pr.restart != NoteRestart::Continuous && n.section != section;
            section = n.section;
            let value = match counter {
                Some(c) if !restart => c + 1,
                _ => pr.start,
            };
            counter = Some(value);
            n.label = if n.custom {
                String::new()
            } else {
                note_label(value, &pr.fmt)
            };
        }
    }
}

/// Writes the note labels into the reference marks of `blocks`.
pub(crate) fn fill_labels(blocks: &mut [Block], labels: &[String], depth: usize) {
    if depth > 32 {
        return;
    }
    for b in blocks {
        match b {
            Block::Para(p) => {
                for i in &mut p.inlines {
                    match i {
                        Inline::NoteRef { note, label, .. } => {
                            if let Some(l) = labels.get(*note) {
                                label.clone_from(l);
                            }
                        }
                        Inline::Float(f) => {
                            if let FloatContent::TextBox(..) = &f.content {
                                if let Some(f) = std::sync::Arc::get_mut(f) {
                                    if let FloatContent::TextBox(inner, _) = &mut f.content {
                                        fill_labels(inner, labels, depth + 1);
                                    }
                                }
                            }
                        }
                        _ => {}
                    }
                }
            }
            Block::Table(t) => {
                for r in &mut t.rows {
                    for c in &mut r.cells {
                        fill_labels(&mut c.blocks, labels, depth + 1);
                    }
                }
            }
        }
    }
}

/// Puts the reference labels into the texts of the body paragraphs of `blocks` and moves
/// their breaks: the page counts a label's characters, and so do the paragraph's text and
/// the offsets the editor reads (F-w-edit WE1).
pub(crate) fn label_texts(
    blocks: &[Block],
    texts: &mut [String],
    breaks: &mut Vec<(u32, u32)>,
    depth: usize,
) {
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
                            label_texts(inner, texts, breaks, depth + 1);
                        }
                    }
                }
                let Some(id) = p.id else { continue };
                let labelled = p
                    .inlines
                    .iter()
                    .any(|i| matches!(i, Inline::NoteRef { label, .. } if !label.is_empty()));
                let Some(slot) = texts.get_mut(id as usize).filter(|_| labelled) else {
                    continue;
                };
                let mut text = String::new();
                breaks.retain(|(pid, _)| *pid != id);
                for i in &p.inlines {
                    match i {
                        Inline::Text(t, _) | Inline::Field(_, _, t) => text.push_str(t),
                        Inline::NoteRef { label, .. } => text.push_str(label),
                        Inline::Image { .. } => text.push(super::read::OBJECT_CH),
                        Inline::PageBreak | Inline::ColumnBreak => {
                            breaks.push((id, text.chars().count() as u32))
                        }
                        _ => {}
                    }
                }
                *slot = text;
            }
            Block::Table(t) => {
                for r in &t.rows {
                    for c in &r.cells {
                        label_texts(&c.blocks, texts, breaks, depth + 1);
                    }
                }
            }
        }
    }
}

/// What the paragraphs of note `id` of `part` are addressed by (F-w-edit WE2): the notes part,
/// the note's `w:id` and the index inside the note.
pub(super) fn note_story(kind: NoteKind, part: &str, id: &str) -> StoryCtx {
    StoryCtx {
        kind: match kind {
            NoteKind::Foot => StoryKind::Footnote,
            NoteKind::End => StoryKind::Endnote,
        },
        part: Some(part.to_string()),
        note: Some(id.to_string()),
        host: 0,
        ordinal: 0,
        next: 0,
        tables: 0,
    }
}

/// Puts the label of a note's own mark into the texts of its story paragraphs, as
/// [`label_texts`] does for the body: the page draws it and the fragment offsets count it.
pub(crate) fn label_story_texts(blocks: &[Block], stories: &mut [StoryPara]) {
    fn walk(blocks: &[Block], stories: &mut [StoryPara], depth: usize) {
        if depth > 32 {
            return;
        }
        for b in blocks {
            match b {
                Block::Para(p) => {
                    let Some(slot) = p.sid.and_then(|s| stories.get_mut(s as usize)) else {
                        continue;
                    };
                    if !p
                        .inlines
                        .iter()
                        .any(|i| matches!(i, Inline::NoteRef { .. }))
                    {
                        continue;
                    }
                    let mut text = String::new();
                    for i in &p.inlines {
                        match i {
                            Inline::Text(t, _) | Inline::Field(_, _, t) => text.push_str(t),
                            Inline::NoteRef { label, .. } => text.push_str(label),
                            Inline::Image { .. } => text.push(super::read::OBJECT_CH),
                            _ => {}
                        }
                    }
                    slot.text = text;
                }
                Block::Table(t) => {
                    for r in &t.rows {
                        for c in &r.cells {
                            walk(&c.blocks, stories, depth + 1);
                        }
                    }
                }
            }
        }
    }
    walk(blocks, stories, 0);
}
