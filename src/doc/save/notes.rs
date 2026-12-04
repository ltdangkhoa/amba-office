//! Footnotes and endnotes (BIN16): the note stories rewritten when notes are inserted,
//! deleted or edited, and their reference and text PLCs rebuilt.
//!
//! The n-th reference in the main text opens the n-th note text. The writer records where each
//! reference lands in the new text (an [`Anchor`]); when a note story changes (its docx part
//! differs, or the references no longer name the original notes in order) the whole story is
//! written again in reference order: an unchanged note copies its original CPs, an edited or
//! new note is written from the twin like any edited block (`blocks`). The story's closing
//! paragraph mark is copied. `PlcffndRef` / `PlcfendRef` are rebuilt from the anchors on every
//! save (an existing note keeps its `FRD`, a new one is auto-numbered); `PlcffndTxt` /
//! `PlcfendTxt` are rebuilt when their story was rewritten.

use std::ops::Range;

use super::blocks;
use super::encode::Names;
use super::twin::Block;
use super::{structure, Layout, Old, SaveError};
use crate::doc::fib::pair;
use crate::doc::model;
use crate::doc::plc::u16_at;
use crate::doc::subdoc::Ref;

/// A note reference in the new text: kept from the original, or written from the twin
/// (`endnote`, twin note id).
#[derive(Debug, Clone)]
pub(crate) enum Anchor {
    Old(Ref),
    Twin(bool, String),
}

/// One kind of note.
pub(super) struct NoteKind {
    pub endnote: bool,
    pub part: &'static str,
    pub refs: usize,
    pub txt: usize,
    pub fields: usize,
    /// The `FibRgLw97` slot of the story length.
    pub lw: usize,
}

pub(super) const KINDS: [NoteKind; 2] = [
    NoteKind {
        endnote: false,
        part: "word/footnotes.xml",
        refs: pair::PLCFFND_REF,
        txt: pair::PLCFFND_TXT,
        fields: pair::PLCF_FLD_FTN,
        lw: 4,
    },
    NoteKind {
        endnote: true,
        part: "word/endnotes.xml",
        refs: pair::PLCFEND_REF,
        txt: pair::PLCFEND_TXT,
        fields: pair::PLCF_FLD_EDN,
        lw: 8,
    },
];

/// Where a note of the new text comes from.
#[derive(Debug, Clone, PartialEq)]
enum Src {
    Old(usize),
    New(String),
}

/// The notes of one kind: the original story and notes, and the twin's notes before and after.
pub(super) struct Notes<'a> {
    pub kind: &'a NoteKind,
    /// The story's CPs in the original.
    pub story: Range<u32>,
    /// Each original note's CPs and model paragraphs.
    pub old: Vec<(Range<u32>, &'a [model::Para])>,
    pub base: Vec<(String, Vec<Block>)>,
    pub edited: Vec<(String, Vec<Block>)>,
    /// Each original reference's `FRD` (2 bytes).
    pub frd: Vec<u16>,
    /// Whether the story has fields (its field PLC is present).
    pub has_fields: bool,
}

/// The new notes story: the new start of each note, absolute.
pub(super) struct Written {
    pub starts: Vec<u32>,
}

impl Notes<'_> {
    /// The note each reference of this kind opens, in text order (main text only).
    fn sources(&self, anchors: &[(u32, Anchor)], main_end: u32) -> Result<Vec<Src>, SaveError> {
        let mut out = Vec::new();
        for (cp, a) in anchors {
            if *cp >= main_end {
                return Err(SaveError::new(
                    "doc_note_unsupported",
                    "a note reference outside the main text cannot be saved into a .doc",
                ));
            }
            let src = match a {
                Anchor::Old(Ref::Footnote(i)) if !self.kind.endnote => Src::Old(*i),
                Anchor::Old(Ref::Endnote(i)) if self.kind.endnote => Src::Old(*i),
                Anchor::Twin(e, id) if *e == self.kind.endnote => {
                    // The converter numbers the original notes 1..=n.
                    match id.parse::<usize>() {
                        Ok(n) if (1..=self.old.len()).contains(&n) => Src::Old(n - 1),
                        _ => Src::New(id.clone()),
                    }
                }
                _ => continue,
            };
            if out.contains(&src) {
                return Err(SaveError::new(
                    "doc_note_unsupported",
                    "two references to one note cannot be saved into a .doc",
                ));
            }
            out.push(src);
        }
        Ok(out)
    }

    fn blocks_of<'b>(list: &'b [(String, Vec<Block>)], id: &str) -> Option<&'b [Block]> {
        list.iter().find(|n| n.0 == id).map(|n| n.1.as_slice())
    }

    /// Whether the story must be written again for `srcs`.
    fn changed(&self, srcs: &[Src]) -> bool {
        let same_order =
            srcs.len() == self.old.len() && srcs.iter().enumerate().all(|(i, s)| *s == Src::Old(i));
        let keys = |l: &[(String, Vec<Block>)]| -> Vec<(String, Vec<String>)> {
            l.iter()
                .map(|n| (n.0.clone(), n.1.iter().map(|b| b.key.clone()).collect()))
                .collect()
        };
        !same_order || keys(&self.base) != keys(&self.edited)
    }

    /// Writes the story into `out`: copied when nothing changed (`None`), else rewritten.
    pub fn write(
        &self,
        anchors: &[(u32, Anchor)],
        main_end: u32,
        old: &mut Old<'_>,
        m: &model::Model,
        names: &Names<'_>,
        out: &mut Layout,
    ) -> Result<Option<Written>, SaveError> {
        let srcs = self.sources(anchors, main_end)?;
        if !self.changed(&srcs) {
            old.copy(self.story.clone(), out)?;
            return Ok(None);
        }
        if self.frd.contains(&0) {
            return Err(SaveError::new(
                "doc_note_unsupported",
                "notes with custom marks cannot be renumbered in a .doc yet; save a .docx copy",
            ));
        }
        if self.has_fields {
            return Err(SaveError::new(
                "doc_field_unsupported",
                "notes that hold fields cannot be edited in a .doc yet; save a .docx copy",
            ));
        }
        let (first, last) = match (self.old.first(), self.old.last()) {
            (Some(f), Some(l)) => (f, l),
            _ => return Err(structure("the notes story has no notes")),
        };
        let first_blocks = Self::blocks_of(&self.base, "1")
            .ok_or_else(|| structure("the converted notes do not match the file"))?;
        let mut starts = Vec::new();
        for src in &srcs {
            starts.push(out.units.len() as u32);
            let (base, paras, id) = match src {
                Src::Old(i) => {
                    let id = (i + 1).to_string();
                    let base = Self::blocks_of(&self.base, &id)
                        .ok_or_else(|| structure("the converted notes do not match the file"))?;
                    (base, self.old[*i].1, id)
                }
                Src::New(id) => (first_blocks, first.1, id.clone()),
            };
            let edited = Self::blocks_of(&self.edited, &id).ok_or_else(|| {
                SaveError::new("doc_note_unsupported", "a note reference lost its note")
            })?;
            let keys = |b: &[Block]| b.iter().map(|x| x.key.clone()).collect::<Vec<_>>();
            match src {
                Src::Old(i) if keys(base) == keys(edited) => {
                    old.copy(self.old[*i].0.clone(), out)?;
                }
                _ => {
                    if edited.is_empty() {
                        return Err(SaveError::new(
                            "doc_note_unsupported",
                            "a note without a paragraph cannot be saved into a .doc",
                        ));
                    }
                    let e = blocks::whole(base, edited, paras.to_vec())?;
                    blocks::write(&e, old, m, names, out)?;
                }
            }
        }
        // The story's closing paragraph mark.
        old.copy(last.0.end..self.story.end, out)?;
        Ok(Some(Written { starts }))
    }
}

/// The original `FRD` of each reference in a `Plcf*Ref`.
pub(super) fn frds(table: &[u8], (fc, lcb): (u32, u32)) -> Vec<u16> {
    let n = (lcb as usize).saturating_sub(4) / 6;
    let data = fc as usize + (n + 1) * 4;
    (0..n)
        .map(|i| u16_at(table, data + i * 2).unwrap_or(1))
        .collect()
}

/// A rebuilt `Plcf*Ref`: the main-text CP of each reference of this kind, the main text's
/// end, and an `FRD` per reference.
pub(super) fn ref_plc(
    n: &Notes<'_>,
    anchors: &[(u32, Anchor)],
    main_end: u32,
) -> Result<Vec<u8>, SaveError> {
    let srcs = n.sources(anchors, main_end)?;
    let cps: Vec<u32> = anchors
        .iter()
        .filter(|(_, a)| match a {
            Anchor::Old(Ref::Footnote(_)) => !n.kind.endnote,
            Anchor::Old(Ref::Endnote(_)) => n.kind.endnote,
            Anchor::Twin(e, _) => *e == n.kind.endnote,
            Anchor::Old(Ref::Comment(_)) => false,
        })
        .map(|(cp, _)| *cp)
        .collect();
    let mut out = Vec::new();
    for cp in cps.iter().chain([&main_end]) {
        out.extend_from_slice(&cp.to_le_bytes());
    }
    for s in &srcs {
        let frd = match s {
            Src::Old(i) => n.frd.get(*i).copied().unwrap_or(1),
            Src::New(_) => 1,
        };
        out.extend_from_slice(&frd.to_le_bytes());
    }
    Ok(out)
}

/// A rebuilt `Plcf*Txt`: each note's start, the closing mark and the end, story-relative.
pub(super) fn txt_plc(w: &Written, start: u32, end: u32) -> Vec<u8> {
    let mut out = Vec::new();
    for cp in w
        .starts
        .iter()
        .map(|s| s - start)
        .chain([end - start - 1, end - start])
    {
        out.extend_from_slice(&cp.to_le_bytes());
    }
    out
}
