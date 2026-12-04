//! Comments (BIN16): the comments story rewritten when comments are inserted, deleted or
//! edited, and the comment tables rebuilt.
//!
//! The n-th comment reference (0x05) in the main text opens the n-th comment text. The writer
//! records where each reference and each range mark lands in the new text (a [`Key`]). On
//! every save of a file with comments, `PlcfandRef` (the reference CPs and an `ATRDPre10` per
//! comment: initials, author index, range tag), the range bookmarks (`SttbfAtnBkmk`,
//! `PlcfAtnBkf`, `PlcfAtnBkl`) and the optional `ATRDPost10` table are rebuilt from them; an
//! existing comment keeps its ATRD bytes and tag. When the comments change (the twin's
//! `comments.xml` differs, or the references no longer name the original comments in order)
//! the story is written again in reference order like a notes story (`notes`): an unchanged
//! comment copies its CPs, an edited or new one is written from the twin, and `PlcfandTxt` is
//! rebuilt. New authors are appended to `GrpXstAtnOwners`. The first comment of a file and the
//! deletion of its last comment are refused.

use std::ops::Range;

use super::blocks;
use super::encode::{self, Names};
use super::twin::Comment;
use super::{structure, Layout, Old, SaveError};
use crate::doc::model;
use crate::doc::plc::{i32_at, u16_at};

/// A comment reference or range mark in the new text: kept from the original (its index) or
/// written from the twin (its `w:id`).
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Key {
    Old(usize),
    Twin(String),
}

/// Where a comment of the new text comes from.
#[derive(Debug, Clone, PartialEq)]
enum Src {
    Old(usize),
    New(String),
}

fn refuse(why: &str) -> SaveError {
    SaveError::new(
        "doc_comment_unsupported",
        format!("{why} cannot be saved into a .doc yet; save a .docx copy"),
    )
}

/// The comments of the file: the original story and comments, and the twin's before and after.
pub(super) struct Comments<'a> {
    pub story: Range<u32>,
    /// Each original comment's CPs and model paragraphs.
    pub old: Vec<(Range<u32>, &'a [model::Para])>,
    /// Each original comment's `ATRDPre10` (30 bytes).
    pub atrd: Vec<Vec<u8>>,
    pub base: Vec<Comment>,
    pub edited: Vec<Comment>,
    /// Whether the story has fields (its field PLC is present).
    pub has_fields: bool,
}

/// The rebuilt comment tables, by FIB pair.
pub(super) struct Tables {
    pub refs: Vec<u8>,
    pub owners: Option<Vec<u8>>,
    /// `SttbfAtnBkmk`, `PlcfAtnBkf`, `PlcfAtnBkl`; empty when no comment has a range.
    pub ranges: Option<[Vec<u8>; 3]>,
    pub extra: Option<Vec<u8>>,
}

impl Comments<'_> {
    fn resolve(&self, k: &Key) -> Src {
        match k {
            Key::Old(i) => Src::Old(*i),
            Key::Twin(id) => match self.base.iter().position(|c| &c.id == id) {
                Some(i) => Src::Old(i),
                None => Src::New(id.clone()),
            },
        }
    }

    /// The comment each reference opens, in text order (main text only).
    fn sources(&self, refs: &[(u32, Key)], main_end: u32) -> Result<Vec<Src>, SaveError> {
        let mut out = Vec::new();
        for (cp, k) in refs {
            if *cp >= main_end {
                return Err(refuse("a comment outside the main text"));
            }
            let s = self.resolve(k);
            if out.contains(&s) {
                return Err(refuse("two references to one comment"));
            }
            out.push(s);
        }
        if out.is_empty() {
            return Err(refuse("deleting the last comment of a file"));
        }
        for c in &self.edited {
            if !out.contains(&self.resolve(&Key::Twin(c.id.clone()))) {
                return Err(refuse("a comment without its reference"));
            }
        }
        Ok(out)
    }

    fn edited_of(&self, src: &Src) -> Result<&Comment, SaveError> {
        let id = match src {
            Src::Old(i) => &self.base[*i].id,
            Src::New(id) => id,
        };
        self.edited
            .iter()
            .find(|c| &c.id == id)
            .ok_or_else(|| refuse("a comment reference without its comment"))
    }

    /// Writes the story into `out`: copied when nothing changed (`None`), else rewritten
    /// (the new start of each comment, absolute).
    pub fn write(
        &self,
        refs: &[(u32, Key)],
        main_end: u32,
        old: &mut Old<'_>,
        m: &model::Model,
        names: &Names<'_>,
        out: &mut Layout,
    ) -> Result<Option<Vec<u32>>, SaveError> {
        let srcs = self.sources(refs, main_end)?;
        let same_order =
            srcs.len() == self.old.len() && srcs.iter().enumerate().all(|(i, s)| *s == Src::Old(i));
        let keys = |l: &[Comment]| {
            l.iter()
                .map(|c| (c.id.clone(), c.key()))
                .collect::<Vec<_>>()
        };
        if same_order && keys(&self.base) == keys(&self.edited) {
            old.copy(self.story.clone(), out)?;
            return Ok(None);
        }
        if self.has_fields {
            return Err(SaveError::new(
                "doc_field_unsupported",
                "comments that hold fields cannot be edited in a .doc yet; save a .docx copy",
            ));
        }
        let (Some(first), Some(last)) = (self.old.first(), self.old.last()) else {
            return Err(structure("the comments story has no comments"));
        };
        let mut starts = Vec::new();
        for src in &srcs {
            starts.push(out.units.len() as u32);
            let edited = self.edited_of(src)?;
            let (base, paras) = match src {
                Src::Old(i) => {
                    let b = &self.base[*i];
                    if (&b.author, &b.initials) != (&edited.author, &edited.initials) {
                        return Err(refuse("a changed comment author"));
                    }
                    if b.key() == edited.key() {
                        old.copy(self.old[*i].0.clone(), out)?;
                        continue;
                    }
                    (b, self.old[*i].1)
                }
                Src::New(_) => (&self.base[0], first.1),
            };
            if edited.blocks.is_empty() {
                return Err(refuse("a comment without a paragraph"));
            }
            let e = blocks::whole(&base.blocks, &edited.blocks, paras.to_vec())?;
            blocks::write(&e, old, m, names, out)?;
        }
        // The story's closing paragraph mark.
        old.copy(last.0.end..self.story.end, out)?;
        Ok(Some(starts))
    }

    /// The comment tables for the references `refs` and range marks `marks` of the new text.
    /// `authors` is the original `GrpXstAtnOwners`, `tags` the original `SttbfAtnBkmk`
    /// entries, `extra` the original `ATRDPost10` table, `last` the closing CP of the range
    /// PLCs.
    #[allow(clippy::too_many_arguments)]
    pub fn tables(
        &self,
        refs: &[(u32, Key)],
        marks: &[(u32, bool, Key)],
        main_end: u32,
        authors: &[u8],
        tags: &[Vec<u8>],
        extra: Option<&[u8]>,
        last: u32,
    ) -> Result<Tables, SaveError> {
        let srcs = self.sources(refs, main_end)?;
        let mut owners = authors.to_vec();
        let mut names = xsts(authors);
        let mut next_tag = self
            .atrd
            .iter()
            .filter_map(|a| i32_at(a, 26))
            .max()
            .unwrap_or(0)
            .max(0);
        let mut plc = Vec::new();
        for cp in refs.iter().map(|r| r.0).chain([main_end]) {
            plc.extend_from_slice(&cp.to_le_bytes());
        }
        // (start, end, tag, original ATNBE) of each ranged comment.
        let mut ranged: Vec<(u32, u32, i32, Option<Vec<u8>>)> = Vec::new();
        for src in &srcs {
            let mine: Vec<&(u32, bool, Key)> = marks
                .iter()
                .filter(|m| self.resolve(&m.2) == *src)
                .collect();
            let range = match mine.as_slice() {
                [] => None,
                [a, b] if a.1 && !b.1 => Some((a.0, b.0)),
                [a, b] if !a.1 && b.1 && a.0 == b.0 => Some((a.0, a.0)),
                _ => return Err(refuse("a comment range without its start or end")),
            };
            let mut atrd = match src {
                Src::Old(i) => self.atrd[*i].clone(),
                Src::New(_) => {
                    let c = self.edited_of(src)?;
                    let ibst = match names.iter().position(|a| *a == c.author) {
                        Some(i) => i,
                        None => {
                            let u: Vec<u16> = c.author.encode_utf16().take(255).collect();
                            owners.extend_from_slice(&(u.len() as u16).to_le_bytes());
                            u.iter()
                                .for_each(|x| owners.extend_from_slice(&x.to_le_bytes()));
                            names.push(c.author.clone());
                            names.len() - 1
                        }
                    };
                    let mut a = vec![0u8; 30];
                    let ini: Vec<u16> = c.initials.encode_utf16().take(9).collect();
                    a[0..2].copy_from_slice(&(ini.len() as u16).to_le_bytes());
                    for (j, x) in ini.iter().enumerate() {
                        a[2 + j * 2..4 + j * 2].copy_from_slice(&x.to_le_bytes());
                    }
                    let ibst = u16::try_from(ibst).map_err(|_| refuse("this many authors"))?;
                    a[20..22].copy_from_slice(&ibst.to_le_bytes());
                    a
                }
            };
            let tag = match range {
                None => -1,
                Some((start, end)) => {
                    let old = i32_at(&atrd, 26).filter(|t| *t > 0);
                    let tag = old.unwrap_or_else(|| {
                        next_tag += 1;
                        next_tag
                    });
                    let atnbe = old.and_then(|t| tags.iter().find(|e| i32_at(e, 2) == Some(t)));
                    ranged.push((start, end, tag, atnbe.cloned()));
                    tag
                }
            };
            atrd[26..30].copy_from_slice(&tag.to_le_bytes());
            plc.extend_from_slice(&atrd);
        }
        let ranges = (!ranged.is_empty()).then(|| range_plcs(&mut ranged, last));
        let extra = extra.and_then(|x| self.extra(&srcs, x));
        Ok(Tables {
            refs: plc,
            owners: (owners.len() > authors.len()).then_some(owners),
            ranges,
            extra,
        })
    }

    /// `ATRDPost10` for `srcs` from the original table `x` (18 bytes per comment): an existing
    /// comment keeps its date, a new one gets the twin's; thread links are cleared when the
    /// comments were reordered or deleted. `None` drops a table that does not match.
    fn extra(&self, srcs: &[Src], x: &[u8]) -> Option<Vec<u8>> {
        if x.len() != 18 * self.old.len() {
            return None;
        }
        let kept = srcs
            .iter()
            .filter(|s| matches!(s, Src::Old(_)))
            .enumerate()
            .all(|(k, s)| *s == Src::Old(k))
            && srcs.iter().filter(|s| matches!(s, Src::Old(_))).count() == self.old.len();
        let mut out = Vec::new();
        for s in srcs {
            match s {
                Src::Old(i) => {
                    let mut e = x[i * 18..i * 18 + 18].to_vec();
                    if !kept {
                        e[6..14].fill(0);
                    }
                    out.extend_from_slice(&e);
                }
                Src::New(id) => {
                    let date = self
                        .edited
                        .iter()
                        .find(|c| &c.id == id)
                        .map(|c| c.date.as_str())
                        .unwrap_or_default();
                    out.extend_from_slice(&encode::dttm(date).to_le_bytes());
                    out.resize(out.len() + 14, 0);
                }
            }
        }
        Some(out)
    }
}

/// `SttbfAtnBkmk` (extended, an `ATNBE` per range), `PlcfAtnBkf` and `PlcfAtnBkl` of
/// `ranged` (start, end, tag, original `ATNBE`), sorted by start.
fn range_plcs(ranged: &mut [(u32, u32, i32, Option<Vec<u8>>)], last: u32) -> [Vec<u8>; 3] {
    ranged.sort_by_key(|r| r.0);
    let mut ends: Vec<u32> = ranged.iter().map(|r| r.1).collect();
    ends.sort_unstable();
    let mut sttb = vec![0xFF, 0xFF];
    sttb.extend_from_slice(&(ranged.len() as u16).to_le_bytes());
    sttb.extend_from_slice(&10u16.to_le_bytes());
    let mut bkf = Vec::new();
    for cp in ranged.iter().map(|r| r.0).chain([last]) {
        bkf.extend_from_slice(&cp.to_le_bytes());
    }
    let mut taken = vec![false; ends.len()];
    for (_, end, tag, atnbe) in ranged.iter() {
        let k = (0..ends.len())
            .find(|k| ends[*k] == *end && !taken[*k])
            .unwrap_or(0);
        taken[k] = true;
        bkf.extend_from_slice(&(k as u16).to_le_bytes());
        bkf.extend_from_slice(&0u16.to_le_bytes());
        sttb.extend_from_slice(&0u16.to_le_bytes());
        match atnbe {
            Some(e) if e.len() == 10 => sttb.extend_from_slice(e),
            _ => {
                sttb.extend_from_slice(&0x0100u16.to_le_bytes());
                sttb.extend_from_slice(&tag.to_le_bytes());
                sttb.extend_from_slice(&0u32.to_le_bytes());
            }
        }
    }
    let mut bkl = Vec::new();
    for cp in ends.iter().copied().chain([last]) {
        bkl.extend_from_slice(&cp.to_le_bytes());
    }
    [sttb, bkf, bkl]
}

/// The names of a `GrpXstAtnOwners`.
fn xsts(b: &[u8]) -> Vec<String> {
    let mut out = Vec::new();
    let mut o = 0;
    while let Some(n) = u16_at(b, o) {
        let units: Vec<u16> = (0..n as usize)
            .map_while(|i| u16_at(b, o + 2 + i * 2))
            .collect();
        if units.len() < n as usize {
            break;
        }
        out.push(String::from_utf16_lossy(&units));
        o += 2 + n as usize * 2;
    }
    out
}

/// The original `ATRDPre10` of each comment of a `PlcfandRef`.
pub(super) fn atrds(table: &[u8], (fc, lcb): (u32, u32)) -> Vec<Vec<u8>> {
    let n = (lcb as usize).saturating_sub(4) / 34;
    let data = fc as usize + (n + 1) * 4;
    (0..n)
        .map(|i| {
            table
                .get(data + i * 30..data + i * 30 + 30)
                .map(|s| s.to_vec())
                .unwrap_or_else(|| vec![0; 30])
        })
        .collect()
}
