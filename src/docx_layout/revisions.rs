//! Tracked changes in the page layout: the revisions of the body as the reader meets
//! them, the author colours, and how marked-up text is drawn.
//!
//! With [`super::LayoutOptions::markup`] ("All markup") inserted text is underlined and deleted
//! text struck through, both in their author's colour, deleted text takes its place in the
//! line, and every changed line gets a change bar in the left page margin. Without it ("Final",
//! no markup) insertions read as normal text and deletions are not laid out; a body paragraph
//! whose content and mark are all deleted, and a deleted table row, take no space (their
//! paragraph indexes are still counted, so indexes are the same in both views).

use crate::verifier::xml::El;
use serde::{Deserialize, Serialize};

use super::numbering::Suffix;
use super::props::{attr, RunFmt};
use super::read::{Inline, Reader};
use crate::color::Rgba;

/// What a tracked change does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RevisionKind {
    /// Inserted text (`w:ins`).
    Insert,
    /// Deleted text (`w:del`).
    Delete,
    /// Text moved away from here (`w:moveFrom`, a deletion).
    MoveFrom,
    /// Text moved here (`w:moveTo`, an insertion).
    MoveTo,
    /// An inserted paragraph mark (`w:pPr/w:rPr/w:ins`): rejecting it joins the paragraph
    /// with the next one.
    ParagraphInsert,
    /// A deleted paragraph mark: accepting it joins the paragraph with the next one.
    ParagraphDelete,
    /// Changed character formatting (`w:rPrChange`).
    Format,
    /// Changed paragraph formatting (`w:pPrChange`).
    ParagraphFormat,
    /// An inserted table row (`w:trPr/w:ins`).
    RowInsert,
    /// A deleted table row (`w:trPr/w:del`).
    RowDelete,
    /// Changed table, row or cell properties (`w:tblPrChange`, `w:trPrChange`, `w:tcPrChange`).
    TableFormat,
}

/// One tracked change of the body, where it is in the layout's paragraphs.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct Revision {
    /// The revision element's `w:id`: what accept and reject address.
    pub id: String,
    /// What the change does.
    pub kind: RevisionKind,
    /// `w:author`.
    pub author: String,
    /// `w:date` as written (ISO 8601), if any.
    pub date: Option<String>,
    /// First body paragraph it touches (layout index).
    pub paragraph: u32,
    /// Last body paragraph it touches (a table row's last paragraph; else `paragraph`).
    pub last_paragraph: u32,
    /// Characters `start..end` of `paragraph`'s text as laid out (deleted text takes room
    /// only in the markup view; a paragraph mark is the empty range at the paragraph's end).
    pub start: u32,
    /// One past the last character.
    pub end: u32,
    /// The same characters as the text lines count them, whole characters of the composed text
    /// ([`super::LayoutOptions::lines`] only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_range: Option<(u32, u32)>,
    /// The changed text, shortened.
    pub text: String,
    /// Index of the author's colour in [`AUTHOR_COLORS`].
    pub color: u8,
}

/// Author colours, in the order authors first appear in the body.
pub const AUTHOR_COLORS: [Rgba; 8] = [
    Rgba::rgb(0xB7, 0x1C, 0x1C),
    Rgba::rgb(0x15, 0x65, 0xC0),
    Rgba::rgb(0x2E, 0x7D, 0x32),
    Rgba::rgb(0x6A, 0x1B, 0x9A),
    Rgba::rgb(0xE6, 0x51, 0x00),
    Rgba::rgb(0x00, 0x83, 0x8F),
    Rgba::rgb(0xAD, 0x14, 0x57),
    Rgba::rgb(0x5D, 0x40, 0x37),
];

/// Colour of the change bars.
pub(crate) const BAR_COLOR: Rgba = Rgba::rgb(0x55, 0x55, 0x55);
/// Change bar width and its distance left of the page's left margin, points.
pub(crate) const BAR_W: f32 = 1.0;
pub(crate) const BAR_GAP: f32 = 14.0;

/// Longest change text kept.
const TEXT_CHARS: usize = 120;

/// How content inside a tracked change is drawn in the markup view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Mark {
    Inserted,
    Deleted,
    /// A formatting change: a change bar only.
    Bar,
}

/// An open tracked change around the content being read.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Open {
    pub mark: Mark,
    pub color: u8,
}

/// Underline or strike-through in the author's colour for every open insertion or deletion.
pub(crate) fn decorate(f: &mut RunFmt, open: &[Open]) {
    for o in open {
        let c = AUTHOR_COLORS[o.color as usize % AUTHOR_COLORS.len()];
        match o.mark {
            Mark::Inserted => {
                f.underline = true;
                f.color = Some(c);
            }
            Mark::Deleted => {
                f.strike = true;
                f.color = Some(c);
            }
            Mark::Bar => {}
        }
    }
}

/// The author list of a document, for stable colours.
#[derive(Clone, Debug, Default)]
pub(crate) struct Authors(Vec<String>);

impl Authors {
    pub(crate) fn color(&mut self, name: &str) -> u8 {
        let i = match self.0.iter().position(|a| a == name) {
            Some(i) => i,
            None => {
                self.0.push(name.to_string());
                self.0.len() - 1
            }
        };
        (i % AUTHOR_COLORS.len()) as u8
    }
}

/// `w:id`, `w:author` and `w:date` of a revision element.
pub(crate) fn meta(e: &El) -> (String, String, Option<String>) {
    (
        attr(e, "id").unwrap_or("").to_string(),
        attr(e, "author").unwrap_or("").to_string(),
        attr(e, "date").map(String::from),
    )
}

/// The text inside a revision element (deleted text too), shortened.
pub(crate) fn text_of(e: &El) -> String {
    let mut s = String::new();
    e.walk(&mut |x| match x.local() {
        "t" | "delText" if s.chars().count() < TEXT_CHARS => s.push_str(&x.text()),
        "tab" if s.chars().count() < TEXT_CHARS => s.push(' '),
        _ => {}
    });
    short(&s)
}

/// `s` cut to [`TEXT_CHARS`] characters (an ellipsis marks the cut).
pub(crate) fn short(s: &str) -> String {
    let s = s.replace(['\r', '\n', '\t'], " ");
    if s.chars().count() <= TEXT_CHARS {
        return s;
    }
    let mut out: String = s.chars().take(TEXT_CHARS - 1).collect();
    out.push('…');
    out
}

/// The paragraph-mark revision of `w:pPr/w:rPr`, if any: its element and kind.
pub(crate) fn mark_revision(p: &El) -> Option<(&El, RevisionKind)> {
    let rpr = p.child("pPr")?.child("rPr")?;
    rpr.els().find_map(|e| match e.local() {
        "ins" | "moveTo" => Some((e, RevisionKind::ParagraphInsert)),
        "del" | "moveFrom" => Some((e, RevisionKind::ParagraphDelete)),
        _ => None,
    })
}

impl Reader<'_> {
    /// Index the next body paragraph will get (`None` outside the body).
    pub(super) fn next_para(&self) -> Option<u32> {
        self.next_id
    }

    /// Texts of body paragraphs `first..=last` read so far, joined by spaces.
    pub(super) fn texts_of(&self, first: u32, last: u32) -> String {
        let mut s = String::new();
        for t in self
            .texts
            .iter()
            .take(last as usize + 1)
            .skip(first as usize)
        {
            if !s.is_empty() {
                s.push(' ');
            }
            s.push_str(t);
            if s.len() > 1000 {
                break;
            }
        }
        s
    }

    /// Records a body revision (outside the body only its colour is looked up) and returns
    /// how its content is marked.
    pub(super) fn record(
        &mut self,
        e: &El,
        kind: RevisionKind,
        (start, end): (Spot, Spot),
        text: String,
    ) -> Open {
        let (id, author, date) = meta(e);
        let color = self.authors.color(&author);
        if let Some(paragraph) = self.next_id {
            self.revision_spots.push((start, end));
            self.revisions.push(Revision {
                id,
                kind,
                author,
                date,
                paragraph,
                last_paragraph: paragraph,
                start: start.chars,
                end: end.chars,
                text_range: None,
                text,
                color,
            });
        }
        let mark = match kind {
            RevisionKind::Insert
            | RevisionKind::MoveTo
            | RevisionKind::ParagraphInsert
            | RevisionKind::RowInsert => Mark::Inserted,
            RevisionKind::Delete
            | RevisionKind::MoveFrom
            | RevisionKind::ParagraphDelete
            | RevisionKind::RowDelete => Mark::Deleted,
            _ => Mark::Bar,
        };
        Open { mark, color }
    }

    /// An inline `w:ins`, `w:moveTo`, `w:del` or `w:moveFrom`: its content read (deletions
    /// only in the markup view) and marked, the revision recorded with its characters.
    pub(super) fn revision_inline(
        &mut self,
        e: &El,
        base: &RunFmt,
        out: &mut Vec<Inline>,
        depth: usize,
    ) {
        let kind = match e.local() {
            "ins" => RevisionKind::Insert,
            "moveTo" => RevisionKind::MoveTo,
            "del" => RevisionKind::Delete,
            _ => RevisionKind::MoveFrom,
        };
        let inserted = matches!(kind, RevisionKind::Insert | RevisionKind::MoveTo);
        let a = Spot::after(out);
        if self.markup || inserted {
            let (_, author, _) = meta(e);
            let color = self.authors.color(&author);
            let mark = if inserted {
                Mark::Inserted
            } else {
                Mark::Deleted
            };
            self.open.push(Open { mark, color });
            self.inlines(e, base, out, depth + 1);
            self.open.pop();
        }
        let b = Spot::after(out);
        self.record(e, kind, (a, b), text_of(e));
    }

    /// The paragraph's own revisions (its mark inserted or deleted, its properties changed),
    /// read after its content; returns whether every line gets a change bar.
    pub(super) fn paragraph_revisions(
        &mut self,
        p: &El,
        inlines: &[Inline],
        label: &mut Option<(String, RunFmt, Suffix)>,
    ) -> bool {
        let mut bar_all = self.markup && !self.open.is_empty();
        let end = Spot::after(inlines);
        if let Some((e, kind)) = mark_revision(p) {
            let open = self.record(e, kind, (end, end), String::new());
            if self.markup {
                self.bars.push((end.chars, end.chars));
                if kind == RevisionKind::ParagraphInsert {
                    if let Some(l) = label {
                        decorate(&mut l.1, &[open]);
                    }
                }
            }
        }
        if let Some(e) = p.child("pPr").and_then(|x| x.child("pPrChange")) {
            let text = short(&inline_text(inlines));
            let whole = (Spot::default(), end);
            self.record(e, RevisionKind::ParagraphFormat, whole, text);
            bar_all |= self.markup;
        }
        bar_all
    }
}

/// A place in the paragraph being read. The numbers of its note references are not known yet.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Spot {
    /// Characters of the paragraph's text before it, without note numbers.
    pub chars: u32,
    /// Note references before it.
    pub notes: u32,
}

impl Spot {
    /// The end of what is read so far.
    pub(crate) fn after(inlines: &[Inline]) -> Spot {
        let mut at = Spot::default();
        for i in inlines {
            match i {
                Inline::Text(t, _) | Inline::Field(_, _, t) => at.chars += t.chars().count() as u32,
                Inline::Image { .. } => at.chars += 1,
                Inline::NoteRef { .. } => at.notes += 1,
                _ => {}
            }
        }
        at
    }
}

fn inline_text(inlines: &[Inline]) -> String {
    let mut s = String::new();
    for i in inlines {
        match i {
            Inline::Text(t, _) | Inline::Field(_, _, t) => s.push_str(t),
            Inline::Image { .. } => s.push(super::read::OBJECT_CH),
            _ => {}
        }
    }
    s
}
