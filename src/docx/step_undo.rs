//! Undo of an agent's write to a Word document, block by block (accept and undo of agent
//! changes for Word). Pure: it works on byte versions in memory and reads no file. The places
//! are the ones [`super::step_diff`] lists for the write (`pre` → `post`); undoing a place puts
//! the old block back in the *current* document:
//!
//! * a changed block is replaced by the block of `pre` (its whole XML, so runs and properties
//!   come back exactly);
//! * an added block is removed;
//! * a removed block is inserted again right after the unchanged block that preceded it.
//!
//! A place is *pending* while the current document still holds what the agent wrote there,
//! matched on kind and text, not on the index alone: the block is looked for next to its place,
//! so blocks added or removed elsewhere since do not hide it. Otherwise it is *superseded* and
//! left as it is. Nothing here touches the file: the host writes the result through the owner
//! write path (verification gate, revision, atomic write).

use sha2::{Digest, Sha256};

use super::step_diff::{
    blocks_of, body_blocks, diff_blocks, BlockChange, BlockKind, BlockOp, BlockText,
};
use super::Document;
use crate::edit_docx::DocEdited;
use crate::opc::EResult;

/// One place of a write, with the key the review marks and the pane use for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    /// Stable for the same write: the block number and a hash of what changed.
    pub key: String,
    pub change: BlockChange,
    /// Removed blocks: how many removed blocks of this write sit after the same anchor and
    /// before this one (they go back first, in order).
    pub nth: usize,
}

fn key_of(c: &BlockChange) -> String {
    let mut h = Sha256::new();
    h.update([c.op as u8, c.kind as u8]);
    h.update(c.old.as_bytes());
    h.update([0]);
    h.update(c.new.as_bytes());
    let d = h.finalize();
    format!(
        "{}:{}",
        c.block,
        d[..6]
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>()
    )
}

/// The places of the write `pre` → `post` from their blocks, in document order.
pub fn plan(pre: &[BlockText], post: &[BlockText]) -> Vec<Place> {
    let mut seen: Vec<Option<usize>> = vec![];
    diff_blocks(pre, post)
        .into_iter()
        .map(|change| {
            let mut nth = 0;
            if change.op == BlockOp::Removed {
                nth = seen.iter().filter(|a| **a == change.anchor).count();
                seen.push(change.anchor);
            }
            Place {
                key: key_of(&change),
                change,
                nth,
            }
        })
        .collect()
}

/// [`plan`] from two package versions.
pub fn plan_bytes(pre: &[u8], post: &[u8]) -> EResult<Vec<Place>> {
    Ok(plan(&body_blocks(pre)?, &body_blocks(post)?))
}

/// What undoing a place does to the current blocks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    /// Replace the block at this index with the old one.
    Replace(usize),
    /// Remove the block at this index.
    Remove(usize),
    /// Put the old block back at this index.
    Insert(usize),
}

fn nearest(blocks: &[BlockText], kind: BlockKind, text: &str, near: usize) -> Option<usize> {
    (0..blocks.len())
        .filter(|&j| blocks[j].kind == kind && blocks[j].text == text)
        .min_by_key(|&j| j.abs_diff(near))
}

/// Where undoing `p` (a place of the write that left `post`) goes in `current`, or `None`
/// when `current` no longer holds what the agent wrote there.
pub fn holds(current: &[BlockText], post: &[BlockText], p: &Place) -> Option<Target> {
    let c = &p.change;
    let near = (c.block as usize).saturating_sub(1);
    match c.op {
        BlockOp::Changed => nearest(current, c.kind, &c.new, near).map(Target::Replace),
        BlockOp::Added => nearest(current, c.kind, &c.new, near).map(Target::Remove),
        BlockOp::Removed => {
            let at = match c.anchor {
                None => 0,
                Some(a) => {
                    let b = post.get(a)?;
                    nearest(current, b.kind, &b.text, a)? + 1
                }
            };
            let back = BlockText {
                kind: c.kind,
                text: c.old.clone(),
            };
            let end = (at + p.nth + 1).min(current.len());
            (!current[at.min(end)..end].contains(&back)).then_some(Target::Insert(at))
        }
    }
}

/// One write to undo: its two versions and the places wanted (`None`: all of them).
pub struct Job<'a> {
    /// The file before the write.
    pub pre: &'a [u8],
    /// The file after the write.
    pub post: &'a [u8],
    /// Place keys wanted; `None` for every place.
    pub keys: Option<&'a [String]>,
}

/// An undo done in memory: the package for the gate, what went back and what did not.
pub struct Undone {
    pub edited: DocEdited,
    /// `(job index, place key)` of the places put back.
    pub undone: Vec<(usize, String)>,
    /// `(job index, place key)` of the places the document no longer holds.
    pub superseded: Vec<(usize, String)>,
}

/// Undoes the wanted places of `jobs` (newest write first) in `current`, all in one document
/// session so the verification gate sees one change set against `current`.
pub fn undo(current: &[u8], jobs: &[Job]) -> EResult<Undone> {
    let mut doc = Document::open(current.to_vec())?;
    let blocks_before = doc.content_blocks()?;
    let (mut undone, mut superseded) = (vec![], vec![]);
    for (ji, job) in jobs.iter().enumerate() {
        let post = body_blocks(job.post)?;
        let mut pre_doc = Document::open(job.pre.to_vec())?;
        let mut places: Vec<Place> = plan(&blocks_of(&mut pre_doc)?, &post)
            .into_iter()
            .filter(|p| job.keys.is_none_or(|k| k.contains(&p.key)))
            .collect();
        // Changes and additions first; removed blocks last, the later one first, so those
        // that share an anchor end up in their old order.
        places.sort_by_key(|p| match p.change.op {
            BlockOp::Removed => (1, usize::MAX - p.change.old_index.unwrap_or(0)),
            _ => (0, p.change.block as usize),
        });
        for p in places {
            let live = blocks_of(&mut doc)?;
            let target = holds(&live, &post, &p);
            let old = match (target, p.change.old_index) {
                (Some(Target::Replace(_) | Target::Insert(_)), Some(i)) => {
                    Some(pre_doc.block(i)?.clone())
                }
                (Some(Target::Replace(_) | Target::Insert(_)), None) => {
                    return Err("an old block is missing".into())
                }
                _ => None,
            };
            match (target, old) {
                (None, _) => {
                    superseded.push((ji, p.key));
                    continue;
                }
                (Some(Target::Replace(j)), Some(el)) => *doc.block_mut(j)? = el,
                (Some(Target::Remove(j)), _) => {
                    doc.remove_block(j)?;
                }
                (Some(Target::Insert(at)), Some(el)) => doc.insert_block(at, el)?,
                _ => return Err("an old block is missing".into()),
            }
            undone.push((ji, p.key));
        }
    }
    let scope = super::ops::DocScope {
        body_map: doc.origin.clone(),
        changed: doc.changed.clone(),
        ..Default::default()
    };
    let blocks_after = doc.content_blocks()?;
    let edited = DocEdited {
        bytes: doc.save()?,
        untracked: None,
        scope,
        applied: vec![format!("undid {} agent change(s)", undone.len())],
        blocks_before,
        blocks_after,
    };
    Ok(Undone {
        edited,
        undone,
        superseded,
    })
}

#[cfg(test)]
#[path = "step_undo_tests.rs"]
mod tests;
